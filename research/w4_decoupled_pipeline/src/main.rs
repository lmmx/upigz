#![forbid(unsafe_code)]
//! Wave 4 CP1 pricing harness for the Decoupled Functional Pipeline.

use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::lut_finder;
use upigz_integration_candidate::m3a::finder;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};
use upigz_w4_decoupled_pipeline::tokens_only::{ReplayWindow, TokenSlab, TokensOnlyParser};

use std::env;
use std::fs;

fn load_padded(path: &str) -> (Vec<u8>, usize) {
    let raw = fs::read(path).expect("read gz file");
    let len = raw.len();
    let padded = finder::pad_input(&raw);
    (padded, len)
}

fn slab_lits_for_cmds(cmds_cap: usize) -> usize {
    // Ratio-agnostic L2-aware cap: match lits buffer proportional to cmds.
    // 16K cmds (64 KiB) + 64 KiB lits = 128 KiB total (fits cleanly in 256 KiB L2).
    // 64K cmds (256 KiB) + 256 KiB lits = 512 KiB total (spills 256 KiB L2!).
    // 128K cmds (512 KiB) + 512 KiB lits = 1 MiB total (L3 resident).
    cmds_cap * 4
}

fn run_stats(path: &str) {
    let (padded, gz_len) = load_padded(path);
    let body = parse_header(&padded[..gz_len], 0).expect("header");
    let mut parser = TokensOnlyParser::default();
    let (slabs, end_pos, st) = parser
        .parse_all_to_slabs(&padded, body, 262144, 65536, true)
        .expect("parse_all_to_slabs");
    let mut rw = ReplayWindow::new(65536);
    for s in &slabs {
        rw.replay_slab_bce_crc(s).expect("replay");
    }
    let (crc, raw_len) = rw.finalize();
    verify_trailer(&padded[..gz_len], end_pos, crc, raw_len as u32).expect("trailer");

    let raw_f = st.raw_bytes as f64;
    let tok_bytes = st.lits_bytes + st.cmds_count * 4;
    let avg_match_len = if st.match_cmds > 0 {
        st.match_bytes as f64 / st.match_cmds as f64
    } else {
        0.0
    };
    let avg_lit_run = if st.cmds_count > 0 {
        st.sum_lit_run as f64 / st.cmds_count as f64
    } else {
        0.0
    };
    let avg_dist = if st.match_cmds > 0 {
        st.sum_dist as f64 / st.match_cmds as f64
    } else {
        0.0
    };
    println!(
        "{{\"file\":\"{}\",\"gz_bytes\":{},\"raw_bytes\":{},\"ratio\":{:.4},\
         \"blocks\":{},\"fixed_blocks\":{},\"dyn_blocks\":{},\"stored_blocks\":{},\"stored_bytes\":{},\
         \"lits_bytes\":{},\"cmds_count\":{},\"tok_bytes\":{},\
         \"lits_per_raw\":{:.4},\"cmds_per_raw\":{:.4},\"tok_bytes_per_raw\":{:.4},\
         \"blocks_per_mib\":{:.2},\"lit_only_cmds\":{},\"match_cmds\":{},\"match_bytes\":{},\
         \"avg_match_len\":{:.2},\"avg_lit_run\":{:.2},\"avg_dist\":{:.1},\
         \"short_lt8\":{},\"med_8_31\":{},\"long_ge32\":{},\
         \"dist_1\":{},\"dist_2_7\":{},\"dist_8_31\":{},\"dist_ge32\":{},\
         \"slabs_64k\":{},\"crc\":\"{:08x}\"}}",
        std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
        gz_len,
        st.raw_bytes,
        raw_f / gz_len as f64,
        st.blocks,
        st.fixed_blocks,
        st.dyn_blocks,
        st.stored_blocks,
        st.stored_bytes,
        st.lits_bytes,
        st.cmds_count,
        tok_bytes,
        st.lits_bytes as f64 / raw_f,
        st.cmds_count as f64 / raw_f,
        tok_bytes as f64 / raw_f,
        st.blocks as f64 / (raw_f / (1024.0 * 1024.0)),
        st.lit_only_cmds,
        st.match_cmds,
        st.match_bytes,
        avg_match_len,
        avg_lit_run,
        avg_dist,
        st.short_matches_lt8,
        st.med_matches_8_31,
        st.long_matches_ge32,
        st.dist_1,
        st.dist_2_7,
        st.dist_8_31,
        st.dist_ge32,
        slabs.len(),
        crc
    );
}

#[inline(never)]
fn measure_direct_u8(padded: &[u8], gz_len: usize, do_crc: bool) -> (usize, u32) {
    let body = parse_header(&padded[..gz_len], 0).expect("header");
    let raw_hint = u32::from_le_bytes(padded[gz_len - 4..gz_len].try_into().unwrap()) as usize;
    let out_cap = raw_hint + fast_bce::OUT_MARGIN + 64;
    let mut out = vec![0u8; out_cap];
    let mut dec = fast_bce::Decoder::default();
    let (n, end_pos) = dec.decode(padded, body, &mut out, out_cap).expect("decode");
    let crc = if do_crc {
        let mut h = crc32fast::Hasher::new();
        h.update(&out[..n]);
        let c = h.finalize();
        verify_trailer(&padded[..gz_len], end_pos, c, n as u32).expect("trailer");
        c
    } else {
        out[n.saturating_sub(1)] as u32
    };
    (n, crc)
}

#[inline(never)]
fn measure_crc_only(buf: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(buf);
    h.finalize()
}

#[inline(never)]
fn measure_replay_only(slabs: &[TokenSlab], win_cap: usize) -> (u32, usize) {
    let mut rw = ReplayWindow::new(win_cap);
    for s in slabs {
        rw.replay_slab_bce_crc(s).expect("replay");
    }
    rw.finalize()
}

#[inline(never)]
fn measure_m3a_finder(padded: &[u8], gz_len: usize) -> usize {
    let body = parse_header(&padded[..gz_len], 0).expect("header");
    let s = lut_finder::find_chunks_parallel_nibble(padded, body, gz_len - 8, 1 << 20, 1);
    s.len()
}

#[inline(never)]
fn measure_m3a_p1(padded: &[u8], _gz_len: usize, starts: &[u64]) -> (Vec<TokenStream>, Vec<Box<[u16; WINDOW]>>) {
    let n = starts.len() - 1;
    let mut dec = TokenDecoder::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut toks = Vec::with_capacity(n);
    let mut phis = Vec::with_capacity(n);
    for k in 0..n {
        let mut tok = TokenStream::default();
        let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        dec.run_tokens_fused_lin_start_bce(padded, starts[k], starts[k + 1], &mut tok, &mut ring, &mut phi)
            .expect("m3a p1");
        tok.finalize_cmds();
        toks.push(tok);
        phis.push(phi);
    }
    (toks, phis)
}

#[inline(never)]
fn measure_m3a_p2(toks: &[TokenStream], phis: &[Box<[u16; WINDOW]>]) -> (u32, usize) {
    let mut prev: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut next: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut hist_len = 0usize;
    let mut total = 0usize;
    let mut crc = 0u32;
    let max_out = toks.iter().map(|t| t.out_len).max().unwrap_or(0);
    let mut chunk_buf = vec![0u8; max_out];
    for (tok, phi) in toks.iter().zip(phis.iter()) {
        let c = replay_u8_fast_bce_direct_crc_stripe(tok, &prev, hist_len, &mut chunk_buf[..tok.out_len])
            .expect("m3a p2");
        crc = crc32fast::Hasher::new().finalize() ^ c; // placeholder combine ignored in isolated replay cost
        hist_len = resolve_phi_valid(phi, &prev, hist_len, tok.out_len, &mut next);
        std::mem::swap(&mut prev, &mut next);
        total += tok.out_len;
    }
    (crc, total)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: {} <stats|cp1_cg> ...", args[0]);
        std::process::exit(2);
    }
    match args[1].as_str() {
        "stats" => run_stats(&args[2]),
        "cp1_cg" => {
            let mode = args[2].as_str();
            let path = args[3].as_str();
            let (padded, gz_len) = load_padded(path);
            let body = parse_header(&padded[..gz_len], 0).expect("header");
            match mode {
                "none" => {
                    std::hint::black_box(padded.len());
                }
                "direct_u8" => {
                    let r = measure_direct_u8(&padded, gz_len, false);
                    std::hint::black_box(r);
                }
                "direct_u8_crc" => {
                    let r = measure_direct_u8(&padded, gz_len, true);
                    std::hint::black_box(r);
                }
                "crc_only" => {
                    let raw_hint =
                        u32::from_le_bytes(padded[gz_len - 4..gz_len].try_into().unwrap()) as usize;
                    let mut out = vec![0u8; raw_hint + fast_bce::OUT_MARGIN + 64];
                    let mut dec = fast_bce::Decoder::default();
                    let out_cap = out.len();
                    let (n, _) = dec.decode(&padded, body, &mut out, out_cap).unwrap();
                    let c = measure_crc_only(&out[..n]);
                    std::hint::black_box(c);
                }
                "parse_vec" => {
                    let mut p = TokensOnlyParser::default();
                    let mut lits = Vec::with_capacity(1 << 20);
                    let mut cmds = Vec::with_capacity(1 << 18);
                    let r = p.parse_stream_vec(&padded, body, &mut lits, &mut cmds).unwrap();
                    std::hint::black_box(r);
                }
                "parse_slab_16k" | "parse_slab_64k" | "parse_slab_128k" => {
                    let cmds_cap = match mode {
                        "parse_slab_16k" => 16384,
                        "parse_slab_64k" => 65536,
                        _ => 131072,
                    };
                    let mut p = TokensOnlyParser::default();
                    let mut slab = TokenSlab::new(slab_lits_for_cmds(cmds_cap), cmds_cap);
                    let r = p.parse_stream_reuse_slab(&padded, body, &mut slab).unwrap();
                    std::hint::black_box(r);
                }
                "replay_16k" | "replay_64k" | "replay_128k" | "replay_prep_16k" | "replay_prep_64k" | "replay_prep_128k" => {
                    let cmds_cap = if mode.ends_with("16k") {
                        16384
                    } else if mode.ends_with("64k") {
                        65536
                    } else {
                        131072
                    };
                    let mut p = TokensOnlyParser::default();
                    let (slabs, _, _) = p
                        .parse_all_to_slabs(&padded, body, slab_lits_for_cmds(cmds_cap), cmds_cap, false)
                        .unwrap();
                    if mode.starts_with("replay_prep_") {
                        std::hint::black_box(slabs.len());
                    } else {
                        let win_cap = 65536;
                        let r = measure_replay_only(&slabs, win_cap);
                        std::hint::black_box(r);
                    }
                }
                "m3a_finder" => {
                    let r = measure_m3a_finder(&padded, gz_len);
                    std::hint::black_box(r);
                }
                "m3a_p1" | "m3a_p2" | "m3a_p2_prep" => {
                    let starts = lut_finder::find_chunks_parallel_nibble(
                        &padded,
                        body,
                        gz_len - 8,
                        1 << 20,
                        1,
                    );
                    if mode == "m3a_p1" {
                        let r = measure_m3a_p1(&padded, gz_len, &starts);
                        std::hint::black_box(r.0.len());
                    } else {
                        let (toks, phis) = measure_m3a_p1(&padded, gz_len, &starts);
                        if mode == "m3a_p2_prep" {
                            std::hint::black_box(toks.len());
                        } else {
                            let r = measure_m3a_p2(&toks, &phis);
                            std::hint::black_box(r);
                        }
                    }
                }
                "direct_u8_prep" => {
                    // For subtracting out raw_hint alloc cost from crc_only
                    let raw_hint =
                        u32::from_le_bytes(padded[gz_len - 4..gz_len].try_into().unwrap()) as usize;
                    let mut out = vec![0u8; raw_hint + fast_bce::OUT_MARGIN + 64];
                    let mut dec = fast_bce::Decoder::default();
                    let out_cap = out.len();
                    let (n, _) = dec.decode(&padded, body, &mut out, out_cap).unwrap();
                    std::hint::black_box(n);
                }
                _ => {
                    eprintln!("unknown mode: {mode}");
                    std::process::exit(2);
                }
            }
        }
        _ => {
            eprintln!("unknown command: {}", args[1]);
            std::process::exit(2);
        }
    }
}
