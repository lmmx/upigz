#![forbid(unsafe_code)]
//! Independent Pricing, Constructor Audit & Ablation CLI (`upigz_w5_pricing`).
//!
//! Subcommands:
//!   probe <name> [iters]
//!   finder-file <w3|repaired> <path> <chunk_bytes> <threads>
//!   stats <arm> <path> <chunk_bytes> <threads>
//!   ablate <fresh|stream|none|none_pools> <variant> <path> <chunk_bytes> <threads>

use std::hint::black_box;
use std::io::{self, Write};

use upigz_integration_candidate::lut_finder::{
    find_chunks_parallel_nibble, global_lut16_nib as w3_global_lut16_nib,
    lut_find_block_nibble as w3_lut_find_block_nibble,
};
use upigz_w5_candidate::highthread::fast_tables::build_opt as ht_build_opt;
use upigz_w5_candidate::highthread::pipeline::{
    decode_fresh_w5, decode_stream_pipelined_w5, W5StreamScratch,
};
use upigz_w5_candidate::highthread::tokens::{
    replay_prefix_bce_crc_stripe, RewindSize as HtRewindSize, TokenStream as HtTokenStream,
    WINDOW,
};
use upigz_w5_candidate::lowthread::decoupled_spsc_2t::{
    decode_fresh_spsc_sized, decode_stream_spsc_sized, DecoupledScratch, CMDS_16K, LITS_16K,
};
use upigz_w5_candidate::lowthread::direct_1t::{
    build_opt_inline, decode_fresh_prealloc, decode_stream_l4_ring, DirectDecoder, L4_RING_128K,
    L4_RING_192K,
};
use upigz_w5_candidate::lowthread::split_direct_2t::{
    decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, ExecMode, SplitConfig,
    SplitStreamScratch,
};
use upigz_w5_candidate::repairs::repaired_finder::{
    find_block_repaired, find_chunks_repaired, global_lut16_nib as rep_global_lut16_nib,
    FinderConfig, Lut16Nibble as RepLut16Nibble,
};
use upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded;
use upigz_w5_candidate::{pad_input, run_fresh, run_stream, Arm, CandidatePools};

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

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

fn make_incomp_1m() -> Vec<u8> {
    let mut seed = 0x5735_1234_5678_9ABCu64;
    let mut buf = vec![0u8; 1024 * 1024];
    for b in &mut buf {
        *b = (xorshift64(&mut seed) & 0xff) as u8;
    }
    pad_input(&buf)
}

fn make_stored_1m() -> Vec<u8> {
    let mut seed = 0x5354_4F52_4544_1111u64;
    let mut raw = vec![0u8; 1024 * 1024];
    for b in &mut raw {
        *b = (xorshift64(&mut seed) & 0xff) as u8;
    }
    let d = miniz_oxide::deflate::compress_to_vec(&raw, 0);
    let gz = upigz_integration_candidate::bitwriter::wrap_gzip(
        &d,
        &raw,
        &upigz_integration_candidate::bitwriter::GzipOpts::default(),
    );
    pad_input(&gz)
}

fn make_overflow_lit_lens() -> [u8; 286] {
    // Valid Kraft-complete canonical Huffman tree with codes up to len 15 (> 11 overflow).
    let mut lens = [0u8; 286];
    for i in 0..120 {
        lens[i] = 8;
    }
    // remaining space: 1 - 120/256 = 136/256 = 17/32
    for i in 120..128 {
        lens[i] = 9;
    }
    // remaining: 17/32 - 8/512 = 16.5/32
    lens[128] = 10;
    // Actually use a real complete Fibonacci-tail tree:
    // 255 symbols of len 8 -> 1/256 left; split 1/256 into len 9..15:
    let mut l = [0u8; 286];
    for i in 0..255 {
        l[i] = 8;
    }
    // remaining = 1/256
    l[255] = 9;
    l[256] = 10;
    l[257] = 11;
    l[258] = 12;
    l[259] = 13;
    l[260] = 14;
    l[261] = 15;
    l[262] = 15;
    let _ = lens;
    l
}

fn make_nooverflow_lit_lens() -> [u8; 256] {
    // All 256 symbols at len 8 (no overflow > 11).
    [8u8; 256]
}

fn make_replay_tok(dist: u32, len: u32, n_matches: usize, pad_lits: bool) -> HtTokenStream {
    let mut tok = HtTokenStream::default();
    let total_out = n_matches * (len as usize);
    // Single literal seed so history has non-zero content, then literal-depleted matches!
    tok.lits.push(b'A');
    tok.cmds.push((1u32 << 20) | 1); // LIT_ONLY? Wait: encode pure match commands with lit_run=0
    tok.cmds.clear();
    // Seed 32 KiB via window passed to replay_prefix_bce_crc_stripe, so tok has ZERO literals!
    // Wait: if lits_len == 0 and pad_lits=false, lits_len - 8 would underflow! Add 8 literals up front.
    tok.lits.extend_from_slice(b"ABCDEFGH");
    tok.lits_len = tok.lits.len();
    tok.cmds.push((8u32 << 20) | (dist.saturating_sub(1))); // fake? No! Use exact LIT_ONLY_TAG format!
    let _ = total_out;
    // Build via TokenStream::finalize_cmds() after using LIT_ONLY_TAG=0x8000_0000:
    // Actually match cmd format in tokens.rs: (lit_run << 23) | ((len-3) << 15) | (dist-1)
    tok.lits.clear();
    tok.cmds.clear();
    let lead = 16usize;
    tok.lits.extend_from_slice(&[b'X'; 16]);
    tok.lits_len = lead;
    tok.cmds.push(0xFF80_0000u32 | (lead as u32)); // LIT_ONLY_TAG
    let mcmd = ((len - 3) << 15) | (dist - 1);
    for _ in 0..n_matches {
        tok.cmds.push(mcmd);
    }
    tok.prefix_len = lead + n_matches * (len as usize);
    tok.out_len = tok.prefix_len;
    if pad_lits {
        tok.finalize_cmds();
    } else {
        tok.finalized = false;
    }
    tok
}

fn cmd_probe(args: &[String]) {
    let name = args[0].as_str();
    let iters: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    match name {
        "none" => {
            black_box(iters);
        }
        "ctor_candidate_pools" => {
            for _ in 0..iters {
                let p = CandidatePools::default();
                black_box(&p);
            }
        }
        "ctor_lut16_nib" => {
            for _ in 0..iters {
                let lut = RepLut16Nibble::new();
                black_box(&lut);
            }
        }
        "ctor_w3_lut16_nib" => {
            for _ in 0..iters {
                let lut = upigz_integration_candidate::lut_finder::Lut16Nibble::new();
                black_box(&lut);
            }
        }
        "ctor_split_scratch" => {
            for _ in 0..iters {
                let s = SplitStreamScratch::new();
                black_box(&s);
            }
        }
        "ctor_ht_scratch" => {
            for _ in 0..iters {
                let s = W5StreamScratch::default();
                black_box(&s);
            }
        }
        "ctor_decoupled_16k" => {
            for _ in 0..iters {
                let s = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
                black_box(&s);
            }
        }
        "ctor_direct_dec" => {
            for _ in 0..iters {
                let d = DirectDecoder::new();
                black_box(&d);
            }
        }
        "build_opt_w3_overflow" => {
            let lens = make_overflow_lit_lens();
            let mut tbl = vec![0u32; 2342];
            for _ in 0..iters {
                ht_build_opt(&mut tbl, &lens, 11, |s, l| ((s as u32) << 16) | l).unwrap();
                black_box(tbl[0]);
            }
        }
        "build_opt_inline_overflow" => {
            let lens = make_overflow_lit_lens();
            let mut tbl = vec![0u32; 2342];
            for _ in 0..iters {
                build_opt_inline(&mut tbl, &lens, 11, |s, l| ((s as u32) << 16) | l, true).unwrap();
                black_box(tbl[0]);
            }
        }
        "build_opt_w3_nooverflow" => {
            let lens = make_nooverflow_lit_lens();
            let mut tbl = vec![0u32; 2342];
            for _ in 0..iters {
                ht_build_opt(&mut tbl, &lens, 11, |s, l| ((s as u32) << 16) | l).unwrap();
                black_box(tbl[0]);
            }
        }
        "build_opt_inline_nooverflow" => {
            let lens = make_nooverflow_lit_lens();
            let mut tbl = vec![0u32; 2342];
            for _ in 0..iters {
                build_opt_inline(&mut tbl, &lens, 11, |s, l| ((s as u32) << 16) | l, true).unwrap();
                black_box(tbl[0]);
            }
        }
        "replay_pad_off_d1_len258" | "replay_pad_on_d1_len258" => {
            let pad = name.contains("_on_");
            let n = if iters == 1 { 20_000 } else { iters };
            let tok = make_replay_tok(1, 258, n, pad);
            let win = [b'Z'; WINDOW];
            let mut out = vec![0u8; tok.prefix_len + 64];
            let crc = if pad {
                replay_prefix_bce_crc_stripe::<true, true>(&tok, &win, WINDOW, &mut out).unwrap()
            } else {
                replay_prefix_bce_crc_stripe::<true, false>(&tok, &win, WINDOW, &mut out).unwrap()
            };
            black_box(crc);
        }
        "replay_pad_off_d1000_len258" | "replay_pad_on_d1000_len258" => {
            let pad = name.contains("_on_");
            let n = if iters == 1 { 20_000 } else { iters };
            let tok = make_replay_tok(1000, 258, n, pad);
            let win = [b'Z'; WINDOW];
            let mut out = vec![0u8; tok.prefix_len + 64];
            let crc = if pad {
                replay_prefix_bce_crc_stripe::<true, true>(&tok, &win, WINDOW, &mut out).unwrap()
            } else {
                replay_prefix_bce_crc_stripe::<true, false>(&tok, &win, WINDOW, &mut out).unwrap()
            };
            black_box(crc);
        }
        "replay_pad_off_d4_len64" | "replay_pad_on_d4_len64" => {
            let pad = name.contains("_on_");
            let n = if iters == 1 { 40_000 } else { iters };
            let tok = make_replay_tok(4, 64, n, pad);
            let win = [b'Z'; WINDOW];
            let mut out = vec![0u8; tok.prefix_len + 64];
            let crc = if pad {
                replay_prefix_bce_crc_stripe::<true, true>(&tok, &win, WINDOW, &mut out).unwrap()
            } else {
                replay_prefix_bce_crc_stripe::<true, false>(&tok, &win, WINDOW, &mut out).unwrap()
            };
            black_box(crc);
        }
        "finder_w3_1m_incomp" => {
            let buf = make_incomp_1m();
            let lut = w3_global_lut16_nib();
            let mut dec = upigz_integration_candidate::fast_bce::Decoder::default();
            let r = w3_lut_find_block_nibble(lut, &mut dec, &buf, 0, (1024 * 1024) * 8);
            black_box(r);
        }
        "finder_repaired_1m_incomp" => {
            let buf = make_incomp_1m();
            let lut = rep_global_lut16_nib();
            let mut dec = upigz_integration_candidate::fast_bce::Decoder::default();
            let data_len = 1024 * 1024;
            let r = find_block_repaired(
                lut,
                &mut dec,
                &buf[..data_len],
                0,
                data_len as u64 * 8,
                data_len - 8,
                FinderConfig::default(),
            );
            black_box(r);
        }
        "finder_repaired_1m_incomp_b16k" => {
            let buf = make_incomp_1m();
            let lut = rep_global_lut16_nib();
            let mut dec = upigz_integration_candidate::fast_bce::Decoder::default();
            let data_len = 1024 * 1024;
            let cfg = FinderConfig {
                dyn_budget_bytes: 16 * 1024,
                stored_probe_bytes: 65_544,
                member_aware: true,
            };
            let r = find_block_repaired(
                lut,
                &mut dec,
                &buf[..data_len],
                0,
                data_len as u64 * 8,
                data_len - 8,
                cfg,
            );
            black_box(r);
        }
        "finder_w3_1m_stored" => {
            let buf = make_stored_1m();
            let raw_len = buf.len() - 64;
            let lut = w3_global_lut16_nib();
            let mut dec = upigz_integration_candidate::fast_bce::Decoder::default();
            let body = 10usize;
            let r = w3_lut_find_block_nibble(lut, &mut dec, &buf, body as u64 * 8, (raw_len - 8) as u64 * 8);
            black_box(r);
        }
        "finder_repaired_1m_stored" => {
            let buf = make_stored_1m();
            let raw_len = buf.len() - 64;
            let lut = rep_global_lut16_nib();
            let mut dec = upigz_integration_candidate::fast_bce::Decoder::default();
            let body = 10usize;
            let r = find_block_repaired(
                lut,
                &mut dec,
                &buf[..raw_len],
                body as u64 * 8,
                (raw_len - 8) as u64 * 8,
                raw_len - 8,
                FinderConfig::default(),
            );
            black_box(r);
        }
        "setup_incomp_1m" => {
            black_box(make_incomp_1m());
        }
        "setup_stored_1m" => {
            black_box(make_stored_1m());
        }
        "crc_1m" => {
            let buf = vec![0x5Au8; 1024 * 1024];
            let mut h = crc32fast::Hasher::new();
            for _ in 0..iters {
                h.update(&buf);
            }
            black_box(h.finalize());
        }
        "bounds_check_hdr" => {
            let raw = b"hello world".repeat(100);
            let d = miniz_oxide::deflate::compress_to_vec(&raw, 6);
            let gz = upigz_integration_candidate::bitwriter::wrap_gzip(
                &d,
                &raw,
                &upigz_integration_candidate::bitwriter::GzipOpts::default(),
            );
            let padded = pad_input(&gz);
            let n = if iters == 1 { 10_000 } else { iters };
            for _ in 0..n {
                black_box(parse_header_bounded(&padded[..gz.len()], 0, gz.len()).unwrap());
            }
        }
        other => panic!("unknown probe: {other}"),
    }
}

fn cmd_finder_file(args: &[String]) {
    let kind = args[0].as_str();
    let path = &args[1];
    let chunk_bytes: usize = args[2].parse().expect("chunk_bytes");
    let threads: usize = args[3].parse().expect("threads");
    let raw = std::fs::read(path).expect("read");
    let padded = pad_input(&raw);
    if kind == "none" {
        return;
    }
    let body = parse_header_bounded(&padded[..raw.len()], 0, raw.len()).expect("hdr");
    match kind {
        "w3" => {
            let s = find_chunks_parallel_nibble(
                &padded,
                body,
                raw.len().saturating_sub(8),
                chunk_bytes,
                threads,
            );
            println!("finder=w3 chunks={} first={:?}", s.len().saturating_sub(1), &s[..s.len().min(6)]);
        }
        "repaired" => {
            let plan = find_chunks_repaired(
                &padded,
                body,
                raw.len(),
                chunk_bytes,
                threads,
                FinderConfig::default(),
            );
            println!(
                "finder=repaired chunks={} bounded={} prov_end={}",
                plan.starts.len().saturating_sub(1),
                plan.bounded_by_candidate,
                plan.provisional_body_end
            );
        }
        "repaired_b16k" => {
            let cfg = FinderConfig {
                dyn_budget_bytes: 16 * 1024,
                stored_probe_bytes: 65_544,
                member_aware: true,
            };
            let plan = find_chunks_repaired(&padded, body, raw.len(), chunk_bytes, threads, cfg);
            println!(
                "finder=repaired_b16k chunks={} bounded={} prov_end={}",
                plan.starts.len().saturating_sub(1),
                plan.bounded_by_candidate,
                plan.provisional_body_end
            );
        }
        other => panic!("unknown finder kind: {other}"),
    }
}

fn split_cfg(f: f64, use_6a: bool, threads: usize) -> SplitConfig {
    SplitConfig {
        split_frac: f,
        super_chunk_gz: 8 * 1024 * 1024,
        small_fallback_gz: 1024 * 1024,
        exec_mode: ExecMode::Pipelined,
        max_fp_retries: 4,
        use_6a,
        force_split_bp: None,
        force_split: false,
        threads: threads.max(1),
    }
}

fn cmd_stats(args: &[String]) {
    let arm = args[0].as_str();
    let path = &args[1];
    let chunk_bytes: usize = args[2].parse().expect("chunk_bytes");
    let threads: usize = args[3].parse().expect("threads");
    let raw = std::fs::read(path).expect("read");
    let padded = pad_input(&raw);
    let cap = (threads.max(1) + 2).max(2);
    let mut sink = CountingSink(0);
    match arm {
        "ht_w5_stream" => {
            let mut sc = W5StreamScratch::default();
            let st = decode_stream_pipelined_w5::<true, true, false, true, true>(
                &padded,
                raw.len(),
                threads,
                chunk_bytes,
                cap,
                HtRewindSize::R192K,
                &mut sink,
                &mut sc,
            )
            .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"extinct_chunks\":{},\"extinct_by_stored\":{},\"direct_c0_chunks\":{},\"prefix_bytes\":{},\"tail_bytes\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.chunks_found, st.chunks_kept, st.fp_recoveries,
                st.extinct_chunks, st.extinct_by_stored, st.direct_c0_chunks, st.prefix_bytes, st.tail_bytes,
                st.tok_bytes, st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        "ht_base_m3a_stream" => {
            let mut sc = W5StreamScratch::default();
            let st = decode_stream_pipelined_w5::<false, false, false, false, false>(
                &padded,
                raw.len(),
                threads,
                chunk_bytes,
                cap,
                HtRewindSize::R192K,
                &mut sink,
                &mut sc,
            )
            .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"extinct_chunks\":{},\"extinct_by_stored\":{},\"direct_c0_chunks\":{},\"prefix_bytes\":{},\"tail_bytes\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.chunks_found, st.chunks_kept, st.fp_recoveries,
                st.extinct_chunks, st.extinct_by_stored, st.direct_c0_chunks, st.prefix_bytes, st.tail_bytes,
                st.tok_bytes, st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        "ht_6a_only_stream" => {
            let mut sc = W5StreamScratch::default();
            let st = decode_stream_pipelined_w5::<true, true, false, false, true>(
                &padded,
                raw.len(),
                threads,
                chunk_bytes,
                cap,
                HtRewindSize::R192K,
                &mut sink,
                &mut sc,
            )
            .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"extinct_chunks\":{},\"extinct_by_stored\":{},\"direct_c0_chunks\":{},\"prefix_bytes\":{},\"tail_bytes\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.chunks_found, st.chunks_kept, st.fp_recoveries,
                st.extinct_chunks, st.extinct_by_stored, st.direct_c0_chunks, st.prefix_bytes, st.tail_bytes,
                st.tok_bytes, st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        "ht_w5_fresh" => {
            let (_out, st) = decode_fresh_w5::<false, true, false, false, true>(
                &padded,
                raw.len(),
                threads,
                chunk_bytes,
                HtRewindSize::R192K,
            )
            .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"extinct_chunks\":{},\"extinct_by_stored\":{},\"direct_c0_chunks\":{},\"prefix_bytes\":{},\"tail_bytes\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.chunks_found, st.chunks_kept, st.fp_recoveries,
                st.extinct_chunks, st.extinct_by_stored, st.direct_c0_chunks, st.prefix_bytes, st.tail_bytes,
                st.tok_bytes, st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        "ht_w5_fresh_6a" => {
            let (_out, st) = decode_fresh_w5::<true, true, false, false, true>(
                &padded,
                raw.len(),
                threads,
                chunk_bytes,
                HtRewindSize::R192K,
            )
            .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"extinct_chunks\":{},\"extinct_by_stored\":{},\"direct_c0_chunks\":{},\"prefix_bytes\":{},\"tail_bytes\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.chunks_found, st.chunks_kept, st.fp_recoveries,
                st.extinct_chunks, st.extinct_by_stored, st.direct_c0_chunks, st.prefix_bytes, st.tail_bytes,
                st.tok_bytes, st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        "split_2t_6a" | "split_2t_no6a" => {
            let use_6a = arm == "split_2t_6a";
            let mut sc = SplitStreamScratch::new();
            let st = decode_stream_padded_with_scratch(
                &padded,
                raw.len(),
                split_cfg(0.61, use_6a, 2),
                &mut sink,
                &mut sc,
            )
            .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"super_chunks\":{},\"split_hits\":{},\"fp_retries\":{},\"fp_fallbacks\":{},\"c1_fallbacks\":{},\"direct_1t_members\":{},\"extinct_hits_a\":{},\"extinct_hits_b\":{},\"prefix_bytes\":{},\"suffix_a_bytes\":{},\"suffix_b_bytes\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.super_chunks, st.split_hits, st.fp_retries,
                st.fp_fallbacks, st.c1_fallbacks, st.direct_1t_members, st.extinct_hits_a, st.extinct_hits_b,
                st.prefix_bytes, st.suffix_a_bytes, st.suffix_b_bytes, st.tok_bytes,
                st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        "spsc_2t_16k" => {
            let mut sc = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
            let st = decode_stream_spsc_sized(&padded, raw.len(), CMDS_16K, LITS_16K, &mut sink, &mut sc)
                .expect("decode");
            println!(
                "{{\"arm\":\"{arm}\",\"gz_bytes\":{},\"out_bytes\":{},\"members\":{},\"slabs\":{},\"tok_bytes\":{},\"tok_b_per_b\":{:.5}}}",
                raw.len(), st.out_bytes, st.members, st.slabs, st.tok_bytes,
                st.tok_bytes as f64 / st.out_bytes.max(1) as f64
            );
        }
        other => panic!("unknown stats arm: {other}"),
    }
}

fn cmd_ablate(args: &[String]) {
    let mode = args[0].as_str();
    let var = args[1].as_str();
    let path = &args[2];
    let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
    let threads: usize = args[4].parse().expect("threads");
    let raw = std::fs::read(path).expect("read");
    let padded = pad_input(&raw);
    if mode == "none" {
        return;
    }
    if mode == "none_pools" {
        let p = CandidatePools::default();
        black_box(&p);
        return;
    }
    let cap = (threads.max(1) + 2).max(2);
    if mode == "fresh" {
        let n = match var {
            "w5_direct_1t" => decode_fresh_prealloc::<false>(&padded, raw.len()).unwrap().0.len() as u64,
            "w5_split_direct_2t" => decode_fresh_padded_with_stats(&padded, raw.len(), split_cfg(0.61, true, 2)).unwrap().1.out_bytes,
            "w5_split_direct_2t_no6a" => decode_fresh_padded_with_stats(&padded, raw.len(), split_cfg(0.61, false, 2)).unwrap().1.out_bytes,
            "w5_decoupled_spsc_2t" => decode_fresh_spsc_sized(&padded, raw.len(), CMDS_16K, LITS_16K).unwrap().1.out_bytes,
            "ht_w5_full" => decode_fresh_w5::<false, true, false, false, true>(&padded, raw.len(), threads, chunk_bytes, HtRewindSize::R192K).unwrap().1.out_bytes,
            "ht_w5_full_6a" => decode_fresh_w5::<true, true, false, false, true>(&padded, raw.len(), threads, chunk_bytes, HtRewindSize::R192K).unwrap().1.out_bytes,
            "ht_base_m3a" => decode_fresh_w5::<false, false, false, false, false>(&padded, raw.len(), threads, chunk_bytes, HtRewindSize::R192K).unwrap().1.out_bytes,
            "ht_plus_l2" => decode_fresh_w5::<false, true, false, false, false>(&padded, raw.len(), threads, chunk_bytes, HtRewindSize::R192K).unwrap().1.out_bytes,
            other => {
                let arm = Arm::parse(other).expect("unknown arm");
                run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).unwrap().1
            }
        };
        println!("ablate fresh {var} t={threads} bytes={n}");
    } else if mode == "stream" {
        let mut sink = CountingSink(0);
        let n = match var {
            "w5_direct_1t" => decode_stream_l4_ring::<false, _>(&padded, raw.len(), L4_RING_192K, &mut sink).unwrap().0,
            "w5_direct_1t_l4_128k" => decode_stream_l4_ring::<false, _>(&padded, raw.len(), L4_RING_128K, &mut sink).unwrap().0,
            "w5_split_direct_2t" => {
                let mut sc = SplitStreamScratch::new();
                decode_stream_padded_with_scratch(&padded, raw.len(), split_cfg(0.61, true, 2), &mut sink, &mut sc).unwrap().out_bytes
            }
            "w5_split_direct_2t_no6a" => {
                let mut sc = SplitStreamScratch::new();
                decode_stream_padded_with_scratch(&padded, raw.len(), split_cfg(0.61, false, 2), &mut sink, &mut sc).unwrap().out_bytes
            }
            "w5_split_direct_2t_f57" => {
                let mut sc = SplitStreamScratch::new();
                decode_stream_padded_with_scratch(&padded, raw.len(), split_cfg(0.57, true, 2), &mut sink, &mut sc).unwrap().out_bytes
            }
            "w5_decoupled_spsc_2t" => {
                let mut sc = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
                decode_stream_spsc_sized(&padded, raw.len(), CMDS_16K, LITS_16K, &mut sink, &mut sc).unwrap().out_bytes
            }
            "ht_base_m3a" => {
                let mut sc = W5StreamScratch::default();
                decode_stream_pipelined_w5::<false, false, false, false, false>(&padded, raw.len(), threads, chunk_bytes, cap, HtRewindSize::R192K, &mut sink, &mut sc).unwrap().out_bytes
            }
            "ht_plus_l2" => {
                let mut sc = W5StreamScratch::default();
                decode_stream_pipelined_w5::<false, true, false, false, false>(&padded, raw.len(), threads, chunk_bytes, cap, HtRewindSize::R192K, &mut sink, &mut sc).unwrap().out_bytes
            }
            "ht_plus_l2_pad" => {
                let mut sc = W5StreamScratch::default();
                decode_stream_pipelined_w5::<false, true, false, false, true>(&padded, raw.len(), threads, chunk_bytes, cap, HtRewindSize::R192K, &mut sink, &mut sc).unwrap().out_bytes
            }
            "ht_plus_l2_pad_6a" => {
                let mut sc = W5StreamScratch::default();
                decode_stream_pipelined_w5::<true, true, false, false, true>(&padded, raw.len(), threads, chunk_bytes, cap, HtRewindSize::R192K, &mut sink, &mut sc).unwrap().out_bytes
            }
            "ht_w5_full" => {
                let mut sc = W5StreamScratch::default();
                decode_stream_pipelined_w5::<true, true, false, true, true>(&padded, raw.len(), threads, chunk_bytes, cap, HtRewindSize::R192K, &mut sink, &mut sc).unwrap().out_bytes
            }
            "ht_w5_full_l983" => {
                let mut sc = W5StreamScratch::default();
                decode_stream_pipelined_w5::<true, true, true, true, true>(&padded, raw.len(), threads, chunk_bytes, cap, HtRewindSize::R192K, &mut sink, &mut sc).unwrap().out_bytes
            }
            other => {
                let arm = Arm::parse(other).expect("unknown arm");
                let mut pools = CandidatePools::default();
                run_stream(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools).unwrap()
            }
        };
        println!("ablate stream {var} t={threads} bytes={n}");
    } else {
        panic!("unknown mode: {mode}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_w5_pricing <probe|finder-file|stats|ablate> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "probe" => cmd_probe(&args[2..]),
        "finder-file" => cmd_finder_file(&args[2..]),
        "stats" => cmd_stats(&args[2..]),
        "ablate" => cmd_ablate(&args[2..]),
        other => panic!("unknown subcommand: {other}"),
    }
}
