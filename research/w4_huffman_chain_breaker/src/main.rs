#![forbid(unsafe_code)]
//! CLI driver for Wave 4 Peer 5 (`w4_huffman_chain_breaker`).
//!
//! Subcommands:
//! - `census [out.json]`: Exact DEFLATE Huffman block-tree & symbol-stream census.
//! - `run <arm> <gz_path> [iters]`: Single-arm decode (for deterministic Cachegrind profiling).
//! - `verify`: Full exactness gate (545/545 adversarial, spectest 600, all 12 corpora, invalid streams).
//! - `bench <iters> [out.csv]`: Indicative shuffled paired A/B wall-clock timings (round 0 dropped).

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use upigz_integration_candidate::adversarial_suite::{self, Outcome};
use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
use upigz_integration_candidate::m3a::finder::pad_input;
use w4_huffman_chain_breaker::baseline::decode_fast_bce_crc_prealloc_1t;
use w4_huffman_chain_breaker::census::{analyze_gzip, CensusStats};
use w4_huffman_chain_breaker::v5a::{decode_v5a_crc_prealloc_1t, DecoderV5a, OUT_MARGIN};
use w4_huffman_chain_breaker::v5b::{decode_v5b_crc_prealloc_1t, DecoderV5b};
use w4_huffman_chain_breaker::v5c::{decode_v5c_crc_prealloc_1t, DecoderV5c};

const CORPORA: &[(&str, &str, &str, u64)] = &[
    ("wd-64", "wd-64.json.gz", "calibration", 67098931),
    ("wd-256", "wd-256.json.gz", "calibration", 268385295),
    ("source-small", "source-small.tar.gz", "calibration", 849920),
    ("source-32", "source-32.tar.gz", "calibration", 35891200),
    ("binary-32", "binary-32.tar.gz", "calibration", 33730560),
    ("heldout-wd-tail", "heldout-wd-tail.json.gz", "heldout", 67088724),
    ("heldout-docs", "heldout-docs.tar.gz", "heldout", 33720320),
    ("heldout-elf-l9", "heldout-elf-l9.tar.gz", "heldout", 25538560),
    ("heldout-logs-l1", "heldout-logs-l1.tar.gz", "heldout", 33554432),
    ("heldout-small-1m", "heldout-small-1m.tar.gz", "heldout", 1048576),
    ("heldout-multimember", "heldout-multimember.gz", "heldout", 2097154),
    ("heldout-stored", "heldout-stored.gz", "heldout", 4194304),
];

const ARMS: &[&str] = &["fast_bce_crc_1t", "v5a_ungated", "v5a_k8", "v5b", "v5c"];

fn dispatch_arm(
    arm: &str,
    padded: &[u8],
    data_len: usize,
    out: &mut [u8],
) -> Result<(usize, u32), &'static str> {
    match arm {
        "none" => Ok((std::hint::black_box(data_len), std::hint::black_box(0))),
        "fast_bce_crc_1t" => decode_fast_bce_crc_prealloc_1t(padded, data_len, out),
        "v5a_ungated" => decode_v5a_crc_prealloc_1t::<false>(padded, data_len, out),
        "v5a_k8" => decode_v5a_crc_prealloc_1t::<true>(padded, data_len, out),
        "v5b" => decode_v5b_crc_prealloc_1t(padded, data_len, out),
        "v5c" => decode_v5c_crc_prealloc_1t(padded, data_len, out),
        _ => Err("unknown arm"),
    }
}

fn stats_to_json(s: &CensusStats, split: &str) -> String {
    let mut parts = Vec::new();
    parts.push(format!("\"corpus\":\"{}\"", s.corpus));
    parts.push(format!("\"split\":\"{}\"", split));
    parts.push(format!("\"gz_bytes\":{}", s.gz_bytes));
    parts.push(format!("\"raw_bytes\":{}", s.raw_bytes));
    parts.push(format!("\"members\":{}", s.members));
    parts.push(format!("\"blocks_total\":{}", s.blocks_total));
    parts.push(format!("\"blocks_stored\":{}", s.blocks_stored));
    parts.push(format!("\"blocks_fixed\":{}", s.blocks_fixed));
    parts.push(format!("\"blocks_dynamic\":{}", s.blocks_dynamic));
    parts.push(format!("\"total_lits\":{}", s.total_lits));
    parts.push(format!("\"total_matches\":{}", s.total_matches));
    parts.push(format!("\"total_match_bytes\":{}", s.total_match_bytes));
    parts.push(format!("\"total_lit_sub_hits\":{}", s.total_lit_sub_hits));
    parts.push(format!("\"total_dist_sub_hits\":{}", s.total_dist_sub_hits));
    parts.push(format!("\"total_lit_bits\":{}", s.total_lit_bits));
    parts.push(format!("\"total_len_bits\":{}", s.total_len_bits));
    parts.push(format!("\"total_len_extra_bits\":{}", s.total_len_extra_bits));
    parts.push(format!("\"total_dist_bits\":{}", s.total_dist_bits));
    parts.push(format!("\"total_dist_extra_bits\":{}", s.total_dist_extra_bits));
    parts.push(format!("\"lit_run_hist\":{:?}", s.lit_run_hist));
    parts.push(format!("\"lit_runs_count\":{}", s.lit_runs_count));
    parts.push(format!("\"adj_lit_lit\":{}", s.adj_lit_lit));
    parts.push(format!("\"adj_lit_len\":{}", s.adj_lit_len));
    parts.push(format!("\"adj_len_lit\":{}", s.adj_len_lit));
    parts.push(format!("\"adj_len_len\":{}", s.adj_len_len));
    parts.push(format!("\"sum_count_1_5\":{}", s.sum_count_1_5));
    parts.push(format!("\"sum_count_1_6\":{}", s.sum_count_1_6));
    parts.push(format!("\"blocks_c15_ge_1\":{}", s.blocks_c15_ge_1));
    parts.push(format!("\"blocks_c15_ge_2\":{}", s.blocks_c15_ge_2));
    parts.push(format!("\"blocks_c15_ge_4\":{}", s.blocks_c15_ge_4));
    parts.push(format!("\"blocks_c15_ge_8\":{}", s.blocks_c15_ge_8));
    parts.push(format!("\"blocks_c15_ge_16\":{}", s.blocks_c15_ge_16));
    parts.push(format!("\"sum_short_lit_count_11\":{}", s.sum_short_lit_count_11));
    parts.push(format!("\"sum_short_lit_count_12\":{}", s.sum_short_lit_count_12));
    parts.push(format!("\"pairs_ll_static_11\":{}", s.pairs_ll_static_11));
    parts.push(format!("\"pairs_ll_writes_11\":{}", s.pairs_ll_writes_11));
    parts.push(format!("\"pairs_ll_static_12\":{}", s.pairs_ll_static_12));
    parts.push(format!("\"pairs_ll_writes_12\":{}", s.pairs_ll_writes_12));
    parts.push(format!("\"dyn_lit_lookups_11\":{}", s.dyn_lit_lookups_11));
    parts.push(format!("\"dyn_lit_2hit_11\":{}", s.dyn_lit_2hit_11));
    parts.push(format!("\"dyn_lit_lookups_12\":{}", s.dyn_lit_lookups_12));
    parts.push(format!("\"dyn_lit_2hit_12\":{}", s.dyn_lit_2hit_12));
    parts.push(format!("\"dyn_lit_2hit_11_k2\":{}", s.dyn_lit_2hit_11_k2));
    parts.push(format!("\"dyn_lit_2hit_11_k4\":{}", s.dyn_lit_2hit_11_k4));
    parts.push(format!("\"dyn_lit_2hit_11_k8\":{}", s.dyn_lit_2hit_11_k8));
    parts.push(format!("\"pairs_ll_writes_11_k2\":{}", s.pairs_ll_writes_11_k2));
    parts.push(format!("\"pairs_ll_writes_11_k4\":{}", s.pairs_ll_writes_11_k4));
    parts.push(format!("\"pairs_ll_writes_11_k8\":{}", s.pairs_ll_writes_11_k8));
    parts.push(format!("\"pairs_ll_static_11_k2\":{}", s.pairs_ll_static_11_k2));
    parts.push(format!("\"pairs_ll_static_11_k4\":{}", s.pairs_ll_static_11_k4));
    parts.push(format!("\"pairs_ll_static_11_k8\":{}", s.pairs_ll_static_11_k8));
    parts.push(format!("\"pairs_lm_static_11\":{}", s.pairs_lm_static_11));
    parts.push(format!("\"pairs_lm_writes_11\":{}", s.pairs_lm_writes_11));
    parts.push(format!("\"pairs_lm_static_12\":{}", s.pairs_lm_static_12));
    parts.push(format!("\"pairs_lm_writes_12\":{}", s.pairs_lm_writes_12));
    parts.push(format!("\"dyn_lm_2hit_11\":{}", s.dyn_lm_2hit_11));
    parts.push(format!("\"dyn_lm_2hit_12\":{}", s.dyn_lm_2hit_12));
    parts.push(format!("\"dyn_combined_lookups_11\":{}", s.dyn_combined_lookups_11));
    parts.push(format!("\"dyn_combined_lookups_12\":{}", s.dyn_combined_lookups_12));
    parts.push(format!("\"sim_refills_base\":{}", s.sim_refills_base));
    parts.push(format!("\"sim_refills_5b_single\":{}", s.sim_refills_5b_single));
    parts.push(format!("\"sim_match_cond_refills_base\":{}", s.sim_match_cond_refills_base));
    parts.push(format!("\"sim_dist_exc_refills\":{}", s.sim_dist_exc_refills));
    parts.push(format!("\"sim_lit_sub_hits_fast\":{}", s.sim_lit_sub_hits_fast));
    parts.push(format!("\"sim_dist_sub_hits_fast\":{}", s.sim_dist_sub_hits_fast));
    parts.push(format!("\"sim_lit_fast_3step_full\":{}", s.sim_lit_fast_3step_full));
    parts.push(format!("\"sim_lit_fast_2step_exit\":{}", s.sim_lit_fast_2step_exit));
    parts.push(format!("\"sim_lit_fast_1step_exit\":{}", s.sim_lit_fast_1step_exit));
    parts.push(format!("\"sim_lit_fast_0step_exit\":{}", s.sim_lit_fast_0step_exit));
    parts.push(format!("\"sim_5a_3step_full\":{}", s.sim_5a_3step_full));
    parts.push(format!("\"sim_5a_2step_exit\":{}", s.sim_5a_2step_exit));
    parts.push(format!("\"sim_5a_1step_exit\":{}", s.sim_5a_1step_exit));
    parts.push(format!("\"sim_5a_0step_exit\":{}", s.sim_5a_0step_exit));
    parts.push(format!("\"sim_5a_refills\":{}", s.sim_5a_refills));
    parts.push(format!("\"sim_5a_lit_sub_hits\":{}", s.sim_5a_lit_sub_hits));
    parts.push(format!("\"sum_lit_syms_nonzero\":{}", s.sum_lit_syms_nonzero));
    parts.push(format!("\"sum_dist_syms_nonzero\":{}", s.sum_dist_syms_nonzero));
    parts.push(format!("\"sum_precode_syms_nonzero\":{}", s.sum_precode_syms_nonzero));
    parts.push(format!("\"sum_lit_max_len\":{}", s.sum_lit_max_len));
    parts.push(format!("\"sum_lit_min_len\":{}", s.sum_lit_min_len));
    parts.push(format!("\"sum_lit_sub_entries\":{}", s.sum_lit_sub_entries));
    parts.push(format!("\"sum_dist_sub_entries\":{}", s.sum_dist_sub_entries));
    parts.push(format!("\"sum_lit_doubling_bytes_2048\":{}", s.sum_lit_doubling_bytes_2048));
    parts.push(format!("\"sum_lit_doubling_bytes_4096\":{}", s.sum_lit_doubling_bytes_4096));
    format!("{{{}}}", parts.join(","))
}

fn cmd_census(args: &[String]) -> Result<(), String> {
    let corpora_dir = PathBuf::from(env::var("UPIGZ_CORPORA").unwrap_or_else(|_| ".".to_string()));
    let out_path = args.first().map(PathBuf::from);
    let mut rows = Vec::new();
    println!(
        "{:<20} {:>6} {:>9} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7} {:>7}",
        "corpus", "blks", "avg_B", "lits%", "mLen", "c15", "2l11%", "w11/b", "lm11%", "lk_sav%"
    );
    for &(name, file, split, _) in CORPORA {
        let path = corpora_dir.join(file);
        let data = fs::read(&path).map_err(|e| format!("read {}: {}", path.display(), e))?;
        let st = analyze_gzip(name, &data).map_err(|e| format!("{name}: {e}"))?;
        let hblks = (st.blocks_fixed + st.blocks_dynamic).max(1) as f64;
        let syms = (st.total_lits + st.total_matches).max(1) as f64;
        let avg_b = st.raw_bytes as f64 / st.blocks_total.max(1) as f64;
        let lit_pct = 100.0 * st.total_lits as f64 / st.raw_bytes.max(1) as f64;
        let mlen = st.total_match_bytes as f64 / st.total_matches.max(1) as f64;
        let c15 = st.sum_count_1_5 as f64 / hblks;
        let hit2_pct = 100.0 * st.dyn_lit_2hit_11 as f64 / st.dyn_lit_lookups_11.max(1) as f64;
        let w11_b = st.pairs_ll_writes_11 as f64 / hblks;
        let lm_pct = 100.0 * st.dyn_lm_2hit_11 as f64 / st.total_matches.max(1) as f64;
        let lk_sav = 100.0 * st.dyn_lit_2hit_11 as f64 / syms;
        println!(
            "{:<20} {:>6} {:>9.0} {:>5.1}% {:>6.2} {:>6.2} {:>5.1}% {:>7.1} {:>6.1}% {:>6.2}%",
            name, st.blocks_total, avg_b, lit_pct, mlen, c15, hit2_pct, w11_b, lm_pct, lk_sav
        );
        rows.push(stats_to_json(&st, split));
    }
    if let Some(p) = out_path {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&p, format!("[\n{}\n]\n", rows.join(",\n")))
            .map_err(|e| format!("write {}: {e}", p.display()))?;
    }
    Ok(())
}

fn cmd_run(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: run <arm> <gz_path> [iters]".into());
    }
    let arm = args[0].as_str();
    let gz_path = PathBuf::from(&args[1]);
    let iters: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let data = fs::read(&gz_path).map_err(|e| format!("read {}: {e}", gz_path.display()))?;
    let padded = pad_input(&data);
    let raw_cap = (data.len() * 10).max(20 * 1024 * 1024) + OUT_MARGIN + 1024;
    let mut out = vec![0u8; raw_cap];
    let mut total = 0usize;
    let mut crc = 0u32;
    for _ in 0..iters {
        let (n, c) = dispatch_arm(arm, &padded, data.len(), &mut out).map_err(|e| e.to_string())?;
        total = std::hint::black_box(n);
        crc = std::hint::black_box(c);
    }
    println!("arm={arm} bytes={total} crc={crc:08x}");
    Ok(())
}

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

fn cmd_verify() -> Result<(), String> {
    // 1. 545/545 adversarial suite (baseline crate)
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic_c, mut gap) = (0, 0, 0, 0);
    for r in &results {
        match r.outcome {
            Outcome::Pass => pass += 1,
            Outcome::Fail => fail += 1,
            Outcome::Panic => panic_c += 1,
            Outcome::KnownGap => gap += 1,
        }
    }
    println!("ADV_SUMMARY total={} pass={pass} fail={fail} panic={panic_c} known_gap={gap}", results.len());
    if results.len() != 545 || fail != 0 || panic_c != 0 || gap != 0 {
        return Err("adversarial suite failed".into());
    }

    // 2. spectest 600 across ALL 5 arms (levels 0..=10, <32 KiB, stored/fixed/dynamic, overlaps, multi-member)
    let mut rng = 0xCAFE_BABE_1234_5678u64;
    let mut spec_checks = 0usize;
    let mut out_buf = vec![0u8; 131072 + OUT_MARGIN + 64];
    for idx in 0..600usize {
        let len = if idx < 360 {
            (xorshift64(&mut rng) % 32000) as usize
        } else {
            (xorshift64(&mut rng) % 98000) as usize + 1
        };
        let level = (idx % 11) as u8;
        let alpha = match idx % 4 {
            0 => 4u64,   // heavily skewed JSON-like -> triggers 2-lit heavily!
            1 => 12u64,  // medium skew
            2 => 64u64,  // source-like
            _ => 256u64, // binary-like
        };
        let mut raw = Vec::with_capacity(len);
        while raw.len() < len {
            let v = (xorshift64(&mut rng) % alpha) as u8;
            let b = if idx % 4 == 0 {
                b"\",:Q"[v as usize % 4]
            } else {
                v
            };
            raw.push(b);
            if raw.len() < len && (xorshift64(&mut rng) & 3) == 0 {
                let back = (xorshift64(&mut rng) as usize % raw.len().min(32768)) + 1;
                let rlen = ((xorshift64(&mut rng) % 32) as usize + 3).min(len - raw.len());
                for _ in 0..rlen {
                    let x = raw[raw.len() - back];
                    raw.push(x);
                }
            }
        }
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);
        let want_crc = crc32fast::hash(&raw);
        for &arm in ARMS {
            let (n, crc) = dispatch_arm(arm, &padded, gz.len(), &mut out_buf)
                .map_err(|e| format!("spectest idx={idx} arm={arm} level={level}: {e}"))?;
            if n != raw.len() || crc != want_crc || &out_buf[..n] != raw.as_slice() {
                return Err(format!("spectest mismatch idx={idx} arm={arm} len={n}/{}", raw.len()));
            }
            spec_checks += 1;
        }
    }
    // Overlapping copies dist=1..=12 len=258 across all 5 arms
    for dist in 1usize..=12 {
        let mut ops = Vec::new();
        for b in 0..dist {
            ops.push(Op::Lit(b'A' + b as u8));
        }
        for _ in 0..40 {
            ops.push(Op::Match(258, dist));
        }
        let raw = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &ops);
        let d = bw.finish();
        let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);
        let want_crc = crc32fast::hash(&raw);
        for &arm in ARMS {
            let (n, crc) = dispatch_arm(arm, &padded, gz.len(), &mut out_buf)
                .map_err(|e| format!("overlap dist={dist} arm={arm}: {e}"))?;
            if n != raw.len() || crc != want_crc || &out_buf[..n] != raw.as_slice() {
                return Err(format!("overlap mismatch dist={dist} arm={arm}"));
            }
            spec_checks += 1;
        }
    }
    println!("SPECTEST_SUMMARY streams=612 checks={spec_checks} failures=0");

    // 3. Strict RFC 1952 invalid-stream & limit <= OUT_MARGIN parity on every variant decoder
    let payload = b"{\"a\":\"QQQ\",\"b\":\"QQQ\",\"c\":\"12345\"}".repeat(20);
    let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let opts = GzipOpts {
        fextra: Some(b"ABCD"),
        fname: Some(b"test.bin"),
        fcomment: Some(b"w4-p5"),
        fhcrc: true,
        ..GzipOpts::default()
    };
    let gz = wrap_gzip(&deflate, &payload, &opts);
    let padded_deflate = pad_input(&deflate);
    for &lim in &[0usize, 1, 2, 3, 16, 64, 321, 322, 323, 512, payload.len() + 64] {
        let mut buf = vec![0u8; lim + OUT_MARGIN + 32];
        let r0 = DecoderV5a::<false>::default().decode(&padded_deflate, 0, &mut buf, lim);
        let r1 = DecoderV5a::<true>::default().decode(&padded_deflate, 0, &mut buf, lim);
        let r2 = DecoderV5b::default().decode(&padded_deflate, 0, &mut buf, lim);
        let r3 = DecoderV5c::default().decode(&padded_deflate, 0, &mut buf, lim);
        for (nm, r) in [("v5a", r0), ("v5a_k8", r1), ("v5b", r2), ("v5c", r3)] {
            if lim < payload.len() {
                if r.is_ok() {
                    return Err(format!("{nm} accepted lim={lim} < {}", payload.len()));
                }
            } else {
                let (n, _) = r.map_err(|e| format!("{nm} failed lim={lim}: {e}"))?;
                if n != payload.len() || &buf[..n] != payload.as_slice() {
                    return Err(format!("{nm} mismatch lim={lim}"));
                }
            }
        }
    }
    let hdr_end = upigz_integration_candidate::m3a::gzip::parse_header(&gz, 0).unwrap();
    let mut bad_fhcrc = gz.clone();
    bad_fhcrc[hdr_end - 1] ^= 0xff;
    let bad_pad = pad_input(&bad_fhcrc);
    let mut garb = gz.clone();
    garb.extend_from_slice(b"junk");
    let garb_pad = pad_input(&garb);
    let mut bad_crc = gz.clone();
    let gl = bad_crc.len();
    bad_crc[gl - 8] ^= 0x01;
    let bad_crc_pad = pad_input(&bad_crc);
    let mut bad_isize = gz.clone();
    bad_isize[gl - 1] ^= 0x01;
    let bad_isize_pad = pad_input(&bad_isize);
    let mut tiny_out = vec![0u8; 4096];
    for &arm in ARMS {
        let ok_pad = pad_input(&gz);
        let (n, _) = dispatch_arm(arm, &ok_pad, gz.len(), &mut tiny_out).map_err(|e| e.to_string())?;
        if n != payload.len() || &tiny_out[..n] != payload.as_slice() {
            return Err(format!("fhcrc valid failed arm={arm}"));
        }
        if dispatch_arm(arm, &bad_pad, bad_fhcrc.len(), &mut tiny_out).is_ok() {
            return Err(format!("bad FHCRC accepted arm={arm}"));
        }
        if dispatch_arm(arm, &garb_pad, garb.len(), &mut tiny_out).is_ok() {
            return Err(format!("trailing garbage accepted arm={arm}"));
        }
        if dispatch_arm(arm, &bad_crc_pad, bad_crc.len(), &mut tiny_out).is_ok() {
            return Err(format!("bad CRC accepted arm={arm}"));
        }
        if dispatch_arm(arm, &bad_isize_pad, bad_isize.len(), &mut tiny_out).is_ok() {
            return Err(format!("bad ISIZE accepted arm={arm}"));
        }
        for cut in [0usize, 1, 5, hdr_end - 1, hdr_end + 1, gz.len() - 9, gz.len() - 1] {
            let tp = pad_input(&gz[..cut]);
            if dispatch_arm(arm, &tp, cut, &mut tiny_out).is_ok() {
                return Err(format!("truncation cut={cut} accepted arm={arm}"));
            }
        }
    }
    // Invalid dynamic header: hlit > 286 and hdist > 30 must return Err cleanly.
    // Bits (LSB first): bfinal=1 (1b), btype=2 (2b), hlit-257=30 (5b -> hlit=287), hdist-1=0 (5b), hclen-4=0 (4b)
    let mut bad_hlit_d = [0u8; 32];
    let bits_hlit: u32 = 1 | (2 << 1) | (30 << 3) | (0 << 8);
    bad_hlit_d[..4].copy_from_slice(&bits_hlit.to_le_bytes());
    let mut bad_hdist_d = [0u8; 32];
    let bits_hdist: u32 = 1 | (2 << 1) | (0 << 3) | (30 << 8); // hdist = 31
    bad_hdist_d[..4].copy_from_slice(&bits_hdist.to_le_bytes());
    for (nm, bd) in [("hlit>286", &bad_hlit_d), ("hdist>30", &bad_hdist_d)] {
        let bp = pad_input(bd);
        let r0 = upigz_integration_candidate::fast_bce::Decoder::default().decode(&bp, 0, &mut tiny_out, 1024);
        let r1 = DecoderV5a::<false>::default().decode(&bp, 0, &mut tiny_out, 1024);
        let r2 = DecoderV5a::<true>::default().decode(&bp, 0, &mut tiny_out, 1024);
        let r3 = DecoderV5b::default().decode(&bp, 0, &mut tiny_out, 1024);
        let r4 = DecoderV5c::default().decode(&bp, 0, &mut tiny_out, 1024);
        if r0.is_ok() || r1.is_ok() || r2.is_ok() || r3.is_ok() || r4.is_ok() {
            return Err(format!("{nm} accepted by a decoder"));
        }
    }
    println!("RFC1952_INVALID_SUMMARY checks={} failures=0", ARMS.len() * 14);

    // 4. All 12 calibration + held-out corpora byte-exact vs baseline fast_bce + crc32fast
    let corpora_dir = PathBuf::from(env::var("UPIGZ_CORPORA").unwrap_or_else(|_| ".".to_string()));
    let mut corp_checks = 0usize;
    for &(name, file, _, raw_est) in CORPORA {
        let path = corpora_dir.join(file);
        let data = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let padded = pad_input(&data);
        let cap = raw_est as usize + OUT_MARGIN + 4096;
        let mut ref_out = vec![0u8; cap];
        let (rn, rcrc) = decode_fast_bce_crc_prealloc_1t(&padded, data.len(), &mut ref_out)
            .map_err(|e| format!("{name} ref: {e}"))?;
        let mut arm_out = vec![0u8; cap];
        for &arm in &ARMS[1..] {
            let (n, crc) = dispatch_arm(arm, &padded, data.len(), &mut arm_out)
                .map_err(|e| format!("{name} arm={arm}: {e}"))?;
            if n != rn || crc != rcrc || arm_out[..n] != ref_out[..rn] {
                return Err(format!("corpus mismatch {name} arm={arm}"));
            }
            corp_checks += 1;
        }
        corp_checks += 1;
        println!("CORPUS_OK {name:<20} bytes={rn:>10} crc={rcrc:08x}");
    }
    println!("CORPUS_SUMMARY corpora=12 checks={corp_checks} status=PASS");
    Ok(())
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let rounds: usize = args.first().and_then(|s| s.parse().ok()).unwrap_or(11);
    let out_path = args.get(1).map(PathBuf::from);
    let corpora_dir = PathBuf::from(env::var("UPIGZ_CORPORA").unwrap_or_else(|_| ".".to_string()));
    let bench_corpora = [
        ("wd-64", "wd-64.json.gz", 67098931usize),
        ("source-32", "source-32.tar.gz", 35891200usize),
        ("binary-32", "binary-32.tar.gz", 33730560usize),
        ("heldout-docs", "heldout-docs.tar.gz", 33720320usize),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 25538560usize),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 33554432usize),
    ];
    let mut csv_lines = vec!["corpus,round,arm,ms,gbs".to_string()];
    let mut rng = 0x5EED_1234_ABCD_9999u64;
    for &(name, file, raw_est) in &bench_corpora {
        let data = fs::read(corpora_dir.join(file)).map_err(|e| format!("read {file}: {e}"))?;
        let padded = pad_input(&data);
        let mut out = vec![0u8; raw_est + OUT_MARGIN + 4096];
        for r in 0..rounds {
            let mut order: Vec<&str> = ARMS.to_vec();
            for i in (1..order.len()).rev() {
                let j = (xorshift64(&mut rng) as usize) % (i + 1);
                order.swap(i, j);
            }
            for arm in order {
                let t0 = Instant::now();
                let (n, crc) = dispatch_arm(arm, &padded, data.len(), &mut out)
                    .map_err(|e| format!("{name} {arm}: {e}"))?;
                let dt = t0.elapsed().as_secs_f64();
                let _ = std::hint::black_box((n, crc));
                let ms = dt * 1000.0;
                let gbs = (n as f64 / 1e9) / dt;
                csv_lines.push(format!("{name},{r},{arm},{ms:.4},{gbs:.4}"));
            }
        }
        eprintln!("benched {name} ({rounds} rounds, round 0 warmup)");
    }
    if let Some(p) = out_path {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&p, csv_lines.join("\n") + "\n").map_err(|e| format!("write: {e}"))?;
    } else {
        for l in &csv_lines {
            println!("{l}");
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let res = match args.first().map(|s| s.as_str()) {
        Some("census") => cmd_census(&args[1..]),
        Some("run") => cmd_run(&args[1..]),
        Some("verify") => cmd_verify(),
        Some("bench") => cmd_bench(&args[1..]),
        _ => {
            eprintln!("usage: w4_huffman_chain_breaker <census|run|verify|bench> ...");
            std::process::exit(2);
        }
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
