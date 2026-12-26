#![forbid(unsafe_code)]
//! Wave 4 Decoupled Functional Pipeline CLI, verification, Cachegrind, and paired A/B harness.

use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::lut_finder;
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m1::m1_lin::{self, StreamScratch as M1StreamScratch};
use upigz_integration_candidate::m3a::finder;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::pipeline::{self as m3a_pipe, M3aStreamScratch};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};
use upigz_w4_decoupled_pipeline::pipeline::{self, DecoupledScratch};
use upigz_w4_decoupled_pipeline::tokens_only::{
    ReplayWindow, TokenSlab, TokensOnlyParser, DEFAULT_CMDS_CAP, DEFAULT_LITS_CAP,
};

use std::env;
use std::fs;
use std::io::{self, Write};
use std::time::Instant;

struct CountingSink(u64);
impl Write for CountingSink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Minimal pure-Rust SHA-256 (FIPS 180-4) for byte-exact corpus verification without external crates.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for v in h {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:08x}", v);
    }
    out
}

fn load_padded(path: &str) -> (Vec<u8>, usize) {
    let raw = fs::read(path).expect("read gz file");
    let len = raw.len();
    let padded = finder::pad_input(&raw);
    (padded, len)
}

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

fn slab_lits_for_cmds(cmds_cap: usize) -> usize {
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
        std::path::Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(path),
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
fn measure_m3a_p1(
    padded: &[u8],
    _gz_len: usize,
    starts: &[u64],
) -> (Vec<TokenStream>, Vec<Box<[u16; WINDOW]>>) {
    let n = starts.len() - 1;
    let mut dec = TokenDecoder::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut toks = Vec::with_capacity(n);
    let mut phis = Vec::with_capacity(n);
    for k in 0..n {
        let mut tok = TokenStream::default();
        let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        dec.run_tokens_fused_lin_start_bce(
            padded,
            starts[k],
            starts[k + 1],
            &mut tok,
            &mut ring,
            &mut phi,
        )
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
        let c = replay_u8_fast_bce_direct_crc_stripe(
            tok,
            &prev,
            hist_len,
            &mut chunk_buf[..tok.out_len],
        )
        .expect("m3a p2");
        crc ^= c;
        hist_len = resolve_phi_valid(phi, &prev, hist_len, tok.out_len, &mut next);
        std::mem::swap(&mut prev, &mut next);
        total += tok.out_len;
    }
    (crc, total)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    DirectU81t,
    Barrier1t,
    Decoupled2t,
    Decoupled2t64k,
    CrcOffload2t,
    M3aLin2t,
    M1Lin2t,
    M0Branchless2t,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Arm::DirectU81t => "direct_u8_1t",
            Arm::Barrier1t => "barrier_1t",
            Arm::Decoupled2t => "decoupled_2t",
            Arm::Decoupled2t64k => "decoupled_2t_64k",
            Arm::CrcOffload2t => "crc_offload_2t",
            Arm::M3aLin2t => "m3a_lin_composed_2t",
            Arm::M1Lin2t => "m1_lin_composed_2t",
            Arm::M0Branchless2t => "m0_branchless_composed_2t",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "direct_u8_1t" => Some(Arm::DirectU81t),
            "barrier_1t" => Some(Arm::Barrier1t),
            "decoupled_2t" => Some(Arm::Decoupled2t),
            "decoupled_2t_64k" => Some(Arm::Decoupled2t64k),
            "crc_offload_2t" => Some(Arm::CrcOffload2t),
            "m3a_lin_composed_2t" => Some(Arm::M3aLin2t),
            "m1_lin_composed_2t" => Some(Arm::M1Lin2t),
            "m0_branchless_composed_2t" => Some(Arm::M0Branchless2t),
            _ => None,
        }
    }
}

#[derive(Default)]
struct BenchPools {
    dec: DecoupledScratch,
    m3a: M3aStreamScratch,
    m1: M1StreamScratch,
    m0: M0StreamScratch,
}

const STREAM_ARMS: [Arm; 8] = [
    Arm::DirectU81t,
    Arm::Barrier1t,
    Arm::Decoupled2t,
    Arm::Decoupled2t64k,
    Arm::CrcOffload2t,
    Arm::M3aLin2t,
    Arm::M1Lin2t,
    Arm::M0Branchless2t,
];

const FRESH_ARMS: [Arm; 6] = [
    Arm::DirectU81t,
    Arm::Barrier1t,
    Arm::Decoupled2t,
    Arm::M3aLin2t,
    Arm::M1Lin2t,
    Arm::M0Branchless2t,
];

fn run_stream_arm(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    pools: &mut BenchPools,
) -> Result<u64, &'static str> {
    let mut sink = CountingSink(0);
    match arm {
        Arm::DirectU81t => {
            pipeline::decode_direct_u8_1t_stream(padded, data_len, &mut sink)?;
        }
        Arm::Barrier1t => {
            pipeline::decode_barrier_1t_stream(padded, data_len, &mut sink, &mut pools.dec)?;
        }
        Arm::Decoupled2t => {
            pipeline::decode_decoupled_2t_stream(padded, data_len, &mut sink)?;
        }
        Arm::Decoupled2t64k => {
            pipeline::decode_decoupled_2t_stream_sized(
                padded, data_len, 262144, 65536, &mut sink,
            )?;
        }
        Arm::CrcOffload2t => {
            pipeline::decode_crc_offload_2t_stream(padded, data_len, &mut sink)?;
        }
        Arm::M3aLin2t => {
            m3a_pipe::decode_stream_padded_composed_with_scratch(
                padded,
                data_len,
                2,
                chunk_bytes,
                4,
                RewindSize::R192K,
                &mut sink,
                &mut pools.m3a,
            )?;
        }
        Arm::M1Lin2t => {
            m1_lin::decode_stream_padded_with_scratch(
                padded,
                data_len,
                2,
                chunk_bytes,
                4,
                &mut sink,
                &mut pools.m1,
            )?;
        }
        Arm::M0Branchless2t => {
            m0_e2e::decode_stream_padded(
                padded,
                data_len,
                2,
                chunk_bytes,
                4,
                ResolveMode::BranchlessComposed,
                &mut sink,
                &mut pools.m0,
            )?;
        }
    }
    Ok(sink.0)
}

fn run_fresh_arm(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
) -> Result<Vec<u8>, &'static str> {
    match arm {
        Arm::DirectU81t => Ok(pipeline::decode_direct_u8_1t_fresh(padded, data_len)?.0),
        Arm::Barrier1t => Ok(pipeline::decode_barrier_1t_fresh(padded, data_len)?.0),
        Arm::Decoupled2t => Ok(pipeline::decode_decoupled_2t_fresh(padded, data_len)?.0),
        Arm::Decoupled2t64k => Ok(pipeline::decode_decoupled_2t_fresh_sized(
            padded, data_len, 262144, 65536,
        )?
        .0),
        Arm::CrcOffload2t => Err("crc_offload_2t is stream-only"),
        Arm::M3aLin2t => Ok(m3a_pipe::decode_fresh_padded_composed_stats(
            padded,
            data_len,
            2,
            chunk_bytes,
            RewindSize::R192K,
        )?
        .0),
        Arm::M1Lin2t => Ok(m1_lin::decode_fresh_padded(padded, data_len, 2, chunk_bytes)?.0),
        Arm::M0Branchless2t => Ok(m0_e2e::decode_fresh_padded(
            padded,
            data_len,
            2,
            chunk_bytes,
            ResolveMode::BranchlessComposed,
        )?
        .0),
    }
}

fn run_spectest(n_streams: usize) {
    let mut seed = 0x5EED_C0DE_9876_5432u64;
    let mut short_hist = 0usize;
    let mut multi_member = 0usize;
    let mut checked = 0usize;
    let mut failures = 0usize;
    for i in 0..n_streams {
        let is_multi = i % 10 == 0;
        let parts = if is_multi {
            multi_member += 1;
            3
        } else {
            1
        };
        let mut gz = Vec::new();
        let mut want = Vec::new();
        for p in 0..parts {
            let len = if is_multi && p == 0 {
                0
            } else {
                match (i + p) % 5 {
                    0 => (xorshift64(&mut seed) % 4096) as usize,
                    1 => 32768 + (xorshift64(&mut seed) % 40000) as usize,
                    2 => 65536 + (xorshift64(&mut seed) % 80000) as usize,
                    3 => 500 + (xorshift64(&mut seed) % 10000) as usize,
                    _ => (xorshift64(&mut seed) % 24000) as usize,
                }
            };
            if len < 32768 && p == 0 {
                short_hist += 1;
            }
            let mut raw = Vec::with_capacity(len);
            let mode = (i + p) % 4;
            for j in 0..len {
                let b = match mode {
                    0 => (xorshift64(&mut seed) & 0xFF) as u8,
                    1 => b"abcdefghijklmnopqrstuvwxyz0123456789\n"[j % 37],
                    2 => {
                        if j % 40 < 20 {
                            b'A' + ((j / 40) % 26) as u8
                        } else {
                            (xorshift64(&mut seed) & 0x0F) as u8
                        }
                    }
                    _ => {
                        if xorshift64(&mut seed) % 3 == 0 {
                            (xorshift64(&mut seed) & 0xFF) as u8
                        } else {
                            b'a' + (j % 8) as u8
                        }
                    }
                };
                raw.push(b);
            }
            let lvl = ((i + p) % 10) as u8; // includes level 0 stored, fixed, dynamic!
            let d = miniz_oxide::deflate::compress_to_vec(&raw, lvl);
            gz.extend_from_slice(&wrap_gzip(&d, &raw, &GzipOpts::default()));
            want.extend_from_slice(&raw);
        }
        let padded = finder::pad_input(&gz);
        let mut sc = DecoupledScratch::default();
        let (f2, _) = pipeline::decode_decoupled_2t_fresh(&padded, gz.len()).unwrap();
        let mut s2 = Vec::new();
        pipeline::decode_decoupled_2t_stream(&padded, gz.len(), &mut s2).unwrap();
        let (fb, _) = pipeline::decode_barrier_1t_fresh(&padded, gz.len()).unwrap();
        let mut sb = Vec::new();
        pipeline::decode_barrier_1t_stream(&padded, gz.len(), &mut sb, &mut sc).unwrap();
        let mut sco = Vec::new();
        pipeline::decode_crc_offload_2t_stream(&padded, gz.len(), &mut sco).unwrap();
        if f2 != want || s2 != want || fb != want || sb != want || sco != want {
            failures += 1;
            eprintln!("SPECTEST FAIL i={i} len={} multi={is_multi}", want.len());
        }
        checked += 5;
    }
    println!(
        "SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_hist} multi_member={multi_member} checks={checked} failures={failures}"
    );
    if failures != 0 {
        std::process::exit(1);
    }
}

fn run_verify(corpora_dir: &str) {
    let manifest_text = fs::read_to_string(format!("{corpora_dir}/MANIFEST.json")).unwrap();
    // Lightweight exact corpus list matching MANIFEST.json (file, expected raw_sha256 checked via JSON parse)
    let files = [
        ("wd-64", "wd-64.json.gz"),
        ("wd-256", "wd-256.json.gz"),
        ("source-small", "source-small.tar.gz"),
        ("source-32", "source-32.tar.gz"),
        ("binary-32", "binary-32.tar.gz"),
        ("heldout-wd-tail", "heldout-wd-tail.json.gz"),
        ("heldout-docs", "heldout-docs.tar.gz"),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz"),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz"),
        ("heldout-small-1m", "heldout-small-1m.tar.gz"),
        ("heldout-multimember", "heldout-multimember.gz"),
        ("heldout-stored", "heldout-stored.gz"),
    ];
    let mut checks = 0usize;
    for (name, fname) in files {
        let path = format!("{corpora_dir}/{fname}");
        let (padded, len) = load_padded(&path);
        // Extract raw_sha256 for this corpus from MANIFEST.json
        let marker = format!("\"{name}\":");
        let start = manifest_text.find(&marker).expect("corpus in manifest");
        let sub = &manifest_text[start..];
        let sm = "\"raw_sha256\": \"";
        let sidx = sub.find(sm).unwrap() + sm.len();
        let want_sha = &sub[sidx..sidx + 64];

        let (f2, st) = pipeline::decode_decoupled_2t_fresh(&padded, len).expect("decoupled fresh");
        let got_sha = sha256_hex(&f2);
        assert_eq!(got_sha, want_sha, "SHA-256 mismatch on {name} decoupled_2t fresh");
        checks += 1;

        let mut s2 = Vec::with_capacity(f2.len());
        pipeline::decode_decoupled_2t_stream(&padded, len, &mut s2).expect("decoupled stream");
        assert_eq!(s2, f2, "decoupled stream != fresh on {name}");
        checks += 1;

        let (fb, _) = pipeline::decode_barrier_1t_fresh(&padded, len).expect("barrier fresh");
        assert_eq!(fb, f2, "barrier fresh != decoupled on {name}");
        checks += 1;

        let mut sb = Vec::with_capacity(f2.len());
        let mut sc = DecoupledScratch::default();
        pipeline::decode_barrier_1t_stream(&padded, len, &mut sb, &mut sc).expect("barrier stream");
        assert_eq!(sb, f2, "barrier stream != decoupled on {name}");
        checks += 1;

        let mut sco = Vec::with_capacity(f2.len());
        pipeline::decode_crc_offload_2t_stream(&padded, len, &mut sco).expect("crc_offload stream");
        assert_eq!(sco, f2, "crc_offload stream != decoupled on {name}");
        checks += 1;

        let (fd, _) = pipeline::decode_direct_u8_1t_fresh(&padded, len).expect("direct fresh");
        assert_eq!(fd, f2, "direct fresh != decoupled on {name}");
        checks += 1;

        let mut sd = Vec::with_capacity(f2.len());
        pipeline::decode_direct_u8_1t_stream(&padded, len, &mut sd).expect("direct stream");
        assert_eq!(sd, f2, "direct stream != decoupled on {name}");
        checks += 1;

        // Also cross-check 1T & 2T on m3a_lin_composed (exactness on all held-out corpora!).
        let (m3, _) = m3a_pipe::decode_fresh_padded_composed_stats(
            &padded,
            len,
            2,
            1 << 20,
            RewindSize::R192K,
        )
        .expect("m3a 2T");
        assert_eq!(m3, f2, "m3a 2T != decoupled on {name}");
        checks += 1;

        println!(
            "VERIFY_OK {name:<20} raw={:>10} members={:>2} slabs={:>4} stored={:>3} sha256={}",
            st.out_bytes,
            st.members,
            st.slabs,
            st.stored_blocks,
            &got_sha[..16]
        );
    }
    println!("CORPUS_VERIFY_SUMMARY corpora={} checks={checks} status=PASS", files.len());
}

fn run_bench(corpora_dir: &str, rounds: usize) {
    let targets = [
        ("wd-64", "wd-64.json.gz", 1 << 20),
        ("wd-256", "wd-256.json.gz", 1 << 20),
        ("source-32", "source-32.tar.gz", 1 << 20),
        ("binary-32", "binary-32.tar.gz", 1 << 20),
        ("heldout-wd-tail", "heldout-wd-tail.json.gz", 1 << 20),
        ("heldout-docs", "heldout-docs.tar.gz", 1 << 20),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 1 << 20),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 1 << 20),
        ("heldout-small-1m", "heldout-small-1m.tar.gz", 1 << 20),
        ("heldout-multimember", "heldout-multimember.gz", 1 << 20),
        ("heldout-stored", "heldout-stored.gz", 1 << 20),
    ];
    println!("mode,corpus,chunk_bytes,round,arm,dec_ms,drop_ms,out_bytes");
    let mut seed = 0xBADC_0FFE_E123_4567u64;
    let mut pools = BenchPools::default();

    for (name, fname, chunk_bytes) in targets {
        let path = format!("{corpora_dir}/{fname}");
        let (padded, len) = load_padded(&path);

        // Stream mode (paired shuffled rounds)
        for r in 0..=rounds {
            let mut order = STREAM_ARMS.to_vec();
            for i in (1..order.len()).rev() {
                let j = (xorshift64(&mut seed) as usize) % (i + 1);
                order.swap(i, j);
            }
            for arm in order {
                let t0 = Instant::now();
                let out_b = run_stream_arm(arm, &padded, len, chunk_bytes, &mut pools).unwrap();
                let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                println!(
                    "stream,{name},{chunk_bytes},{r},{},{dec_ms:.4},0.0000,{out_b}",
                    arm.name()
                );
            }
        }

        // Fresh mode (paired shuffled rounds, drop_ms outside call timer)
        for r in 0..=rounds {
            let mut order = FRESH_ARMS.to_vec();
            for i in (1..order.len()).rev() {
                let j = (xorshift64(&mut seed) as usize) % (i + 1);
                order.swap(i, j);
            }
            for arm in order {
                let t0 = Instant::now();
                let out = run_fresh_arm(arm, &padded, len, chunk_bytes).unwrap();
                let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                let out_b = out.len();
                let td = Instant::now();
                drop(out);
                let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                println!(
                    "fresh,{name},{chunk_bytes},{r},{},{dec_ms:.4},{drop_ms:.4},{out_b}",
                    arm.name()
                );
            }
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: {} <stats|cp1_cg|verify|spectest|cg|bench> ...", args[0]);
        std::process::exit(2);
    }
    match args[1].as_str() {
        "stats" => run_stats(&args[2]),
        "verify" => run_verify(&args[2]),
        "spectest" => run_spectest(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000)),
        "bench" => run_bench(&args[2], args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10)),
        "cg" => {
            let mode = args[2].as_str();
            let arm_s = args[3].as_str();
            let path = args[4].as_str();
            let chunk_bytes: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(1 << 20);
            let (padded, len) = load_padded(path);
            if mode == "none" {
                std::hint::black_box(padded.len());
                return;
            }
            let arm = Arm::parse(arm_s).expect("unknown arm");
            if mode == "stream" {
                let mut pools = BenchPools::default();
                let n = run_stream_arm(arm, &padded, len, chunk_bytes, &mut pools).unwrap();
                std::hint::black_box(n);
            } else if mode == "fresh" {
                let out = run_fresh_arm(arm, &padded, len, chunk_bytes).unwrap();
                std::hint::black_box(out.len());
            } else {
                panic!("unknown cg mode {mode}");
            }
        }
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
                    std::hint::black_box(measure_direct_u8(&padded, gz_len, false));
                }
                "direct_u8_crc" => {
                    std::hint::black_box(measure_direct_u8(&padded, gz_len, true));
                }
                "direct_u8_prep" => {
                    let raw_hint =
                        u32::from_le_bytes(padded[gz_len - 4..gz_len].try_into().unwrap()) as usize;
                    let mut out = vec![0u8; raw_hint + fast_bce::OUT_MARGIN + 64];
                    let mut dec = fast_bce::Decoder::default();
                    let out_cap = out.len();
                    let (n, _) = dec.decode(&padded, body, &mut out, out_cap).unwrap();
                    std::hint::black_box(n);
                }
                "crc_only" => {
                    let raw_hint =
                        u32::from_le_bytes(padded[gz_len - 4..gz_len].try_into().unwrap()) as usize;
                    let mut out = vec![0u8; raw_hint + fast_bce::OUT_MARGIN + 64];
                    let mut dec = fast_bce::Decoder::default();
                    let out_cap = out.len();
                    let (n, _) = dec.decode(&padded, body, &mut out, out_cap).unwrap();
                    std::hint::black_box(measure_crc_only(&out[..n]));
                }
                "parse_vec" => {
                    let mut p = TokensOnlyParser::default();
                    let mut lits = Vec::with_capacity(1 << 20);
                    let mut cmds = Vec::with_capacity(1 << 18);
                    std::hint::black_box(p.parse_stream_vec(&padded, body, &mut lits, &mut cmds).unwrap());
                }
                "parse_slab_16k" | "parse_slab_64k" | "parse_slab_128k" => {
                    let cmds_cap = match mode {
                        "parse_slab_16k" => DEFAULT_CMDS_CAP,
                        "parse_slab_64k" => 65536,
                        _ => 131072,
                    };
                    let mut p = TokensOnlyParser::default();
                    let mut slab = TokenSlab::new(slab_lits_for_cmds(cmds_cap), cmds_cap);
                    std::hint::black_box(p.parse_stream_reuse_slab(&padded, body, &mut slab).unwrap());
                }
                "replay_16k" | "replay_64k" | "replay_128k" | "replay_prep_16k"
                | "replay_prep_64k" | "replay_prep_128k" => {
                    let cmds_cap = if mode.ends_with("16k") {
                        DEFAULT_CMDS_CAP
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
                        std::hint::black_box(measure_replay_only(&slabs, DEFAULT_LITS_CAP));
                    }
                }
                "m3a_finder" => {
                    std::hint::black_box(measure_m3a_finder(&padded, gz_len));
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
                        std::hint::black_box(measure_m3a_p1(&padded, gz_len, &starts).0.len());
                    } else {
                        let (toks, phis) = measure_m3a_p1(&padded, gz_len, &starts);
                        if mode == "m3a_p2_prep" {
                            std::hint::black_box(toks.len());
                        } else {
                            std::hint::black_box(measure_m3a_p2(&toks, &phis));
                        }
                    }
                }
                _ => panic!("unknown cp1_cg mode {mode}"),
            }
        }
        _ => panic!("unknown command {}", args[1]),
    }
}
