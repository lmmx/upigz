#![forbid(unsafe_code)]
//! Wave 5 Low-Thread Composition (`1T` & `2T`) benchmark & verification driver.
//!
//! Zero `unsafe`. Zero hardcoded `/home/antigravity` paths — reads `UPIGZ_CORPORA` env var.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_integration_candidate::m3a::{self, M3aStreamScratch, RewindSize};
use upigz_w5_lowthread::decoupled_spsc_2t::{
    decode_fresh_spsc_sized, decode_stream_spsc_sized, DecoupledScratch, CMDS_16K, CMDS_64K,
    LITS_16K, LITS_64K,
};
use upigz_w5_lowthread::direct_1t::{
    decode_fresh_l4_ring, decode_fresh_prealloc, decode_stream_l4_ring, pad_input, L4_RING_128K,
    L4_RING_192K,
};
use upigz_w5_lowthread::sha256::{sha256_hex, Sha256};
use upigz_w5_lowthread::split_direct_2t::{
    decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, ExecMode, SplitConfig,
    SplitStreamScratch, F_DEFAULT,
};

struct CountingSink {
    bytes: u64,
    hasher: Sha256,
    do_hash: bool,
}

impl CountingSink {
    fn new(do_hash: bool) -> Self {
        Self {
            bytes: 0,
            hasher: Sha256::new(),
            do_hash,
        }
    }
}

impl Write for CountingSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes += buf.len() as u64;
        if self.do_hash {
            self.hasher.update(buf);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn corpora_dir() -> PathBuf {
    env::var("UPIGZ_CORPORA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

struct CorpusEntry {
    name: &'static str,
    file: &'static str,
    raw_sha256: &'static str,
    raw_bytes: u64,
}

const ALL_12_CORPORA: &[CorpusEntry] = &[
    CorpusEntry {
        name: "wd-256",
        file: "wd-256.json.gz",
        raw_sha256: "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
        raw_bytes: 268385295,
    },
    CorpusEntry {
        name: "wd-64",
        file: "wd-64.json.gz",
        raw_sha256: "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
        raw_bytes: 67098931,
    },
    CorpusEntry {
        name: "source-small",
        file: "source-small.tar.gz",
        raw_sha256: "93e65f82222e080ce27a05da72eb1509c7b76ae624063b59f460f8e3f1ebcbd5",
        raw_bytes: 860160,
    },
    CorpusEntry {
        name: "source-32",
        file: "source-32.tar.gz",
        raw_sha256: "0cdb8cf36a022aa666b163f685eb68d482fcbee71125feb54bd57c5d4660a0df",
        raw_bytes: 35891200,
    },
    CorpusEntry {
        name: "binary-32",
        file: "binary-32.tar.gz",
        raw_sha256: "39f344e8196dc3b4faf212f26831b1031c41efbfcabaa470145ab673aaf1f848",
        raw_bytes: 33730560,
    },
    CorpusEntry {
        name: "heldout-wd-tail",
        file: "heldout-wd-tail.json.gz",
        raw_sha256: "46b2513374f03c779ed03598e46b04697d8a419b575a75728e2ca3c3799b2c67",
        raw_bytes: 67088724,
    },
    CorpusEntry {
        name: "heldout-docs",
        file: "heldout-docs.tar.gz",
        raw_sha256: "fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de",
        raw_bytes: 33720320,
    },
    CorpusEntry {
        name: "heldout-elf-l9",
        file: "heldout-elf-l9.tar.gz",
        raw_sha256: "05ee8d520b8ab63549ccadd0761d7f4b80c97946d01f9ea817b952a3e763cc59",
        raw_bytes: 25538560,
    },
    CorpusEntry {
        name: "heldout-logs-l1",
        file: "heldout-logs-l1.tar.gz",
        raw_sha256: "1e958f678d6cdcd1ee780351bec3aaa9c89af962a994a4f02458b6270fbed885",
        raw_bytes: 33554432,
    },
    CorpusEntry {
        name: "heldout-small-1m",
        file: "heldout-small-1m.tar.gz",
        raw_sha256: "3d9ebfdafa184b17fc7c9070b45edf504e35926bc9e73c512869a5aa6285d51e",
        raw_bytes: 1048576,
    },
    CorpusEntry {
        name: "heldout-multimember",
        file: "heldout-multimember.gz",
        raw_sha256: "c8e0ee0362b209efddc842e553434fc2d64ee51b77525e46d44f8461fb21b617",
        raw_bytes: 2097154,
    },
    CorpusEntry {
        name: "heldout-stored",
        file: "heldout-stored.gz",
        raw_sha256: "84905207df40dfdf63d542f62e51744c911193dc514574dc35b980d0b19c7e77",
        raw_bytes: 4194304,
    },
];

fn corpus_file_for(name: &str) -> String {
    match name {
        "cg_wd-16" => "cg_wd-16.json.gz".to_string(),
        "cg_source-8" => "cg_source-8.tar.gz".to_string(),
        "cg_binary-8" => "cg_binary-8.tar.gz".to_string(),
        "cg_heldout-docs-8" => "cg_heldout-docs-8.tar.gz".to_string(),
        "cg_heldout-elf-l9-8" => "cg_heldout-elf-l9-8.tar.gz".to_string(),
        "cg_heldout-logs-l1-8" => "cg_heldout-logs-l1-8.tar.gz".to_string(),
        other => {
            for e in ALL_12_CORPORA {
                if e.name == other {
                    return e.file.to_string();
                }
            }
            other.to_string()
        }
    }
}

fn load_padded(path: &Path) -> (Vec<u8>, usize) {
    let raw = fs::read(path).unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
    let len = raw.len();
    let padded = pad_input(&raw);
    (padded, len)
}

fn run_one_arm(
    arm: &str,
    mode: &str,
    padded: &[u8],
    data_len: usize,
    split_frac: f64,
    force_split: bool,
    do_hash: bool,
) -> Result<(u64, Option<String>), &'static str> {
    let small_fb = if force_split { 0 } else { 512 * 1024 };
    match (mode, arm) {
        (_, "none") => Ok((0, None)),
        ("fresh", "direct_1t") => {
            let (out, _) = decode_fresh_prealloc::<false>(padded, data_len)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("fresh", "direct_1t_sr") => {
            let (out, _) = decode_fresh_prealloc::<true>(padded, data_len)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("fresh", "direct_1t_l4_192k") => {
            let (out, _) = decode_fresh_l4_ring::<false>(padded, data_len, L4_RING_192K)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("fresh", "direct_1t_l4_128k") => {
            let (out, _) = decode_fresh_l4_ring::<false>(padded, data_len, L4_RING_128K)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("stream", "direct_1t") | ("stream", "direct_1t_l4_192k") => {
            let mut sink = CountingSink::new(do_hash);
            let (n, _) = decode_stream_l4_ring::<false, _>(padded, data_len, L4_RING_192K, &mut sink)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((n, h))
        }
        ("stream", "direct_1t_sr") => {
            let mut sink = CountingSink::new(do_hash);
            let (n, _) = decode_stream_l4_ring::<true, _>(padded, data_len, L4_RING_192K, &mut sink)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((n, h))
        }
        ("stream", "direct_1t_l4_128k") => {
            let mut sink = CountingSink::new(do_hash);
            let (n, _) = decode_stream_l4_ring::<false, _>(padded, data_len, L4_RING_128K, &mut sink)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((n, h))
        }
        ("stream", "direct_1t_prealloc") => {
            let (out, _) = decode_fresh_prealloc::<false>(padded, data_len)?;
            let mut sink = CountingSink::new(do_hash);
            let _ = sink.write_all(&out);
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((out.len() as u64, h))
        }
        ("fresh", "split_direct_2t_no6a") => {
            let cfg = SplitConfig {
                split_frac,
                small_fallback_gz: small_fb,
                use_6a: false,
                force_split,
                ..SplitConfig::default()
            };
            let (out, _) = decode_fresh_padded_with_stats(padded, data_len, cfg)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("stream", "split_direct_2t_no6a") => {
            let cfg = SplitConfig {
                split_frac,
                small_fallback_gz: small_fb,
                use_6a: false,
                force_split,
                ..SplitConfig::default()
            };
            let mut sink = CountingSink::new(do_hash);
            let mut sc = SplitStreamScratch::new();
            let st = decode_stream_padded_with_scratch(padded, data_len, cfg, &mut sink, &mut sc)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((st.out_bytes, h))
        }
        ("fresh", "split_direct_2t_6a") => {
            let cfg = SplitConfig {
                split_frac,
                small_fallback_gz: small_fb,
                use_6a: true,
                force_split,
                ..SplitConfig::default()
            };
            let (out, _) = decode_fresh_padded_with_stats(padded, data_len, cfg)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("stream", "split_direct_2t_6a") => {
            let cfg = SplitConfig {
                split_frac,
                small_fallback_gz: small_fb,
                use_6a: true,
                force_split,
                ..SplitConfig::default()
            };
            let mut sink = CountingSink::new(do_hash);
            let mut sc = SplitStreamScratch::new();
            let st = decode_stream_padded_with_scratch(padded, data_len, cfg, &mut sink, &mut sc)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((st.out_bytes, h))
        }
        ("stream", "split_direct_2t_barrier") => {
            let cfg = SplitConfig {
                split_frac,
                small_fallback_gz: small_fb,
                use_6a: true,
                exec_mode: ExecMode::Barrier,
                force_split,
                ..SplitConfig::default()
            };
            let mut sink = CountingSink::new(do_hash);
            let mut sc = SplitStreamScratch::new();
            let st = decode_stream_padded_with_scratch(padded, data_len, cfg, &mut sink, &mut sc)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((st.out_bytes, h))
        }
        ("fresh", "decoupled_spsc_2t_16k") => {
            let (out, _) = decode_fresh_spsc_sized(padded, data_len, CMDS_16K, LITS_16K)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("stream", "decoupled_spsc_2t_16k") => {
            let mut sink = CountingSink::new(do_hash);
            let mut sc = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
            let st = decode_stream_spsc_sized(padded, data_len, CMDS_16K, LITS_16K, &mut sink, &mut sc)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((st.out_bytes, h))
        }
        ("fresh", "decoupled_spsc_2t_64k") => {
            let (out, _) = decode_fresh_spsc_sized(padded, data_len, CMDS_64K, LITS_64K)?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("stream", "decoupled_spsc_2t_64k") => {
            let mut sink = CountingSink::new(do_hash);
            let mut sc = DecoupledScratch::with_slab_size(CMDS_64K, LITS_64K);
            let st = decode_stream_spsc_sized(padded, data_len, CMDS_64K, LITS_64K, &mut sink, &mut sc)?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((st.out_bytes, h))
        }
        ("fresh", "m3a_lin_composed_2t") => {
            let (out, _) = m3a::decode_fresh_padded_composed_stats(
                padded,
                data_len,
                2,
                1024 * 1024,
                RewindSize::R192K,
            )?;
            let h = do_hash.then(|| sha256_hex(&out));
            Ok((out.len() as u64, h))
        }
        ("stream", "m3a_lin_composed_2t") => {
            let mut sink = CountingSink::new(do_hash);
            let mut sc = M3aStreamScratch::default();
            m3a::decode_stream_padded_composed_with_scratch(
                padded,
                data_len,
                2,
                1024 * 1024,
                4,
                RewindSize::R192K,
                &mut sink,
                &mut sc,
            )?;
            let h = do_hash.then(|| sink.hasher.finalize_hex());
            Ok((sink.bytes, h))
        }
        _ => Err("unknown mode/arm combination"),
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

fn cmd_verify() {
    // 1. 545/545 adversarial suite.
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic_cnt, mut gap) = (0, 0, 0, 0);
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => pass += 1,
            adversarial_suite::Outcome::Fail => {
                eprintln!("ADV FAIL [{}] {}: {}", r.category, r.id, r.detail);
                fail += 1;
            }
            adversarial_suite::Outcome::Panic => {
                eprintln!("ADV PANIC [{}] {}: {}", r.category, r.id, r.detail);
                panic_cnt += 1;
            }
            adversarial_suite::Outcome::KnownGap => {
                eprintln!("ADV GAP [{}] {}: {}", r.category, r.id, r.detail);
                gap += 1;
            }
        }
    }
    println!(
        "ADV_SUMMARY total={} pass={pass} fail={fail} panic={panic_cnt} known_gap={gap}",
        results.len()
    );
    assert_eq!((results.len(), fail, panic_cnt, gap), (545, 0, 0, 0));

    // 2. Differential spectest 1000 (levels 0..=10, >=600 < 32 KiB, stored/fixed/dynamic, multi-member).
    let mut seed = 0x5735_4C4F_5754_0001u64;
    let streams = 1000usize;
    let mut short_lt32k = 0usize;
    let mut checks = 0usize;
    let mut failures = 0usize;

    for i in 0..streams {
        let len = if i < 600 {
            short_lt32k += 1;
            match i % 6 {
                0 => 0,
                1 => (xorshift64(&mut seed) % 64) as usize,
                2 => (xorshift64(&mut seed) % 4096) as usize,
                3 => 32767,
                4 => (xorshift64(&mut seed) % 32767) as usize,
                _ => 1 + (xorshift64(&mut seed) % 2000) as usize,
            }
        } else {
            32768 + (xorshift64(&mut seed) % 98304) as usize
        };
        let mut raw = Vec::with_capacity(len);
        let pattern = i % 5;
        for j in 0..len {
            let b = match pattern {
                0 => (xorshift64(&mut seed) & 0xff) as u8, // incompressible/high-entropy
                1 => b"abcdefghijklmnopqrstuvwxyz0123456789\n"[j % 37],
                2 => b'A', // dist=1 RLE storm
                3 => ((j / 4) ^ (j % 13)) as u8,
                _ => {
                    if j % 97 == 0 {
                        (xorshift64(&mut seed) & 0xff) as u8
                    } else {
                        (j % 17) as u8
                    }
                }
            };
            raw.push(b);
        }
        let level = (i % 11) as u8;
        let def = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let mut gz = wrap_gzip(&def, &raw, &GzipOpts::default());
        let mut want = raw.clone();
        if i % 10 == 0 {
            let extra = b"member2_payload_".repeat((i % 20) + 1);
            let def2 = miniz_oxide::deflate::compress_to_vec(&extra, (i % 7) as u8);
            gz.extend_from_slice(&wrap_gzip(&def2, &extra, &GzipOpts::default()));
            want.extend_from_slice(&extra);
        }
        let padded = pad_input(&gz);
        let dlen = gz.len();

        let test_arms: &[(&str, &str)] = &[
            ("fresh", "direct_1t"),
            ("stream", "direct_1t_l4_192k"),
            ("stream", "direct_1t_sr"),
            ("fresh", "split_direct_2t_no6a"),
            ("stream", "split_direct_2t_6a"),
            ("stream", "decoupled_spsc_2t_16k"),
            ("fresh", "decoupled_spsc_2t_64k"),
        ];
        let want_hash = sha256_hex(&want);
        for &(mode, arm) in test_arms {
            checks += 1;
            match run_one_arm(arm, mode, &padded, dlen, F_DEFAULT, i % 17 == 0, true) {
                Ok((n, Some(h))) if n == want.len() as u64 && h == want_hash => {}
                Ok((n, h)) => {
                    eprintln!("SPECTEST MISMATCH i={i} {mode}/{arm} len={n}/{} hash={h:?}", want.len());
                    failures += 1;
                }
                Err(e) => {
                    eprintln!("SPECTEST ERR i={i} {mode}/{arm}: {e}");
                    failures += 1;
                }
            }
        }
    }
    println!(
        "SPECTEST_SUMMARY streams={streams} short_lt32k={short_lt32k} checks={checks} failures={failures}"
    );
    assert_eq!(failures, 0);

    // 3. Strict RFC 1952 invalid-stream parity incl. `gz.len() - 1`.
    let p_inv = b"RFC1952 invalid parity test stream ".repeat(20);
    let d_inv = miniz_oxide::deflate::compress_to_vec(&p_inv, 6);
    let gz_inv = wrap_gzip(
        &d_inv,
        &p_inv,
        &GzipOpts {
            fhcrc: true,
            fname: Some(b"inv.bin"),
            ..GzipOpts::default()
        },
    );
    let hdr_end = upigz_integration_candidate::m3a::gzip::parse_header(&gz_inv, 0).unwrap();
    let mut bad_cases: Vec<(&str, Vec<u8>)> = Vec::new();
    for cut in [0usize, 1, 9, hdr_end - 1, gz_inv.len() - 8, gz_inv.len() - 4, gz_inv.len() - 1] {
        bad_cases.push(("trunc", gz_inv[..cut].to_vec()));
    }
    let mut bcrc = gz_inv.clone();
    let bl = bcrc.len();
    bcrc[bl - 8] ^= 0x55;
    bad_cases.push(("bad_crc", bcrc));
    let mut bsz = gz_inv.clone();
    bsz[bl - 1] ^= 0x01;
    bad_cases.push(("bad_isize", bsz));
    let mut bgarb = gz_inv.clone();
    bgarb.extend_from_slice(b"trailing");
    bad_cases.push(("trailing_garbage", bgarb));
    let mut bfhcrc = gz_inv.clone();
    bfhcrc[hdr_end - 1] ^= 0x01;
    bad_cases.push(("bad_fhcrc", bfhcrc));
    let mut bflg = gz_inv.clone();
    bflg[3] |= 0x40;
    bad_cases.push(("reserved_flg", bflg));

    let inv_arms: &[(&str, &str)] = &[
        ("fresh", "direct_1t"),
        ("stream", "direct_1t_l4_192k"),
        ("fresh", "split_direct_2t_no6a"),
        ("stream", "split_direct_2t_6a"),
        ("fresh", "decoupled_spsc_2t_16k"),
        ("stream", "decoupled_spsc_2t_16k"),
    ];
    let mut inv_checks = 0usize;
    let mut inv_fail = 0usize;
    for (cname, bad) in &bad_cases {
        let bp = pad_input(bad);
        for &(mode, arm) in inv_arms {
            inv_checks += 1;
            if run_one_arm(arm, mode, &bp, bad.len(), F_DEFAULT, false, false).is_ok() {
                eprintln!("INVALID PARITY FAIL {cname} len={} {mode}/{arm} returned Ok!", bad.len());
                inv_fail += 1;
            }
        }
    }
    println!("INVALID_PARITY_SUMMARY cases={} checks={inv_checks} failures={inv_fail}", bad_cases.len());
    assert_eq!(inv_fail, 0);

    // 4. All 12 calibration + held-out corpora SHA-256 (`fresh` & `stream`).
    let dir = corpora_dir();
    let corpus_arms: &[(&str, &str)] = &[
        ("fresh", "direct_1t"),
        ("fresh", "direct_1t_sr"),
        ("fresh", "direct_1t_l4_192k"),
        ("stream", "direct_1t_l4_192k"),
        ("stream", "direct_1t_l4_128k"),
        ("stream", "direct_1t_sr"),
        ("fresh", "split_direct_2t_no6a"),
        ("stream", "split_direct_2t_no6a"),
        ("fresh", "split_direct_2t_6a"),
        ("stream", "split_direct_2t_6a"),
        ("stream", "split_direct_2t_barrier"),
        ("fresh", "decoupled_spsc_2t_16k"),
        ("stream", "decoupled_spsc_2t_16k"),
        ("fresh", "decoupled_spsc_2t_64k"),
        ("stream", "decoupled_spsc_2t_64k"),
    ];
    let mut c_checks = 0usize;
    let mut c_fail = 0usize;
    for entry in ALL_12_CORPORA {
        let path = dir.join(entry.file);
        if !path.exists() {
            panic!("missing corpus {}", path.display());
        }
        let (padded, dlen) = load_padded(&path);
        for &(mode, arm) in corpus_arms {
            c_checks += 1;
            match run_one_arm(arm, mode, &padded, dlen, F_DEFAULT, false, true) {
                Ok((n, Some(h))) if n == entry.raw_bytes && h == entry.raw_sha256 => {}
                Ok((n, h)) => {
                    eprintln!(
                        "CORPUS MISMATCH {} {mode}/{arm}: len={n}/{} hash={h:?}",
                        entry.name, entry.raw_bytes
                    );
                    c_fail += 1;
                }
                Err(e) => {
                    eprintln!("CORPUS ERR {} {mode}/{arm}: {e}", entry.name);
                    c_fail += 1;
                }
            }
        }
    }
    println!(
        "CORPUS_SUMMARY corpora={} checks={c_checks} failures={c_fail} status={}",
        ALL_12_CORPORA.len(),
        if c_fail == 0 { "PASS" } else { "FAIL" }
    );
    assert_eq!(c_fail, 0);
}

fn cmd_bench(rounds: usize, out_csv: &str) {
    let dir = corpora_dir();
    let corpora = [
        "wd-64",
        "source-32",
        "binary-32",
        "wd-256",
        "heldout-wd-tail",
        "heldout-docs",
        "heldout-elf-l9",
        "heldout-logs-l1",
        "heldout-small-1m",
        "heldout-multimember",
        "heldout-stored",
    ];
    let arms = [
        "direct_1t",
        "split_direct_2t_no6a",
        "split_direct_2t_6a",
        "split_direct_2t_barrier",
        "decoupled_spsc_2t_16k",
        "decoupled_spsc_2t_64k",
        "m3a_lin_composed_2t",
    ];
    let mut csv = String::from("mode,corpus,arm,round,gz_bytes,raw_bytes,elapsed_ms\n");
    let mut rng = 0xBEEF_CAFE_55AA_1234u64;

    for mode in ["stream", "fresh"] {
        for &corp in &corpora {
            let path = dir.join(corpus_file_for(corp));
            let (padded, dlen) = load_padded(&path);
            let raw_bytes = ALL_12_CORPORA
                .iter()
                .find(|e| e.name == corp)
                .map(|e| e.raw_bytes)
                .unwrap_or(0);
            for r in 0..rounds {
                let mut order: Vec<usize> = (0..arms.len()).collect();
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut rng) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for idx in order {
                    let arm = arms[idx];
                    // Skip barrier in fresh mode (not implemented there).
                    if mode == "fresh" && arm == "split_direct_2t_barrier" {
                        continue;
                    }
                    let t0 = Instant::now();
                    let (n, _) = run_one_arm(arm, mode, &padded, dlen, F_DEFAULT, false, false)
                        .unwrap_or_else(|e| panic!("bench {mode}/{corp}/{arm}: {e}"));
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    assert_eq!(n, raw_bytes, "size mismatch {mode}/{corp}/{arm}");
                    csv.push_str(&format!("{mode},{corp},{arm},{r},{dlen},{raw_bytes},{ms:.4}\n"));
                }
            }
        }
    }
    fs::write(out_csv, csv).unwrap();
    println!("Wrote {out_csv}");
}

fn cmd_sweep_f(rounds: usize, out_csv: &str) {
    let dir = corpora_dir();
    let corpora = [
        "wd-64",
        "source-32",
        "binary-32",
        "heldout-docs",
        "heldout-elf-l9",
        "heldout-logs-l1",
    ];
    let f_vals = [0.48, 0.52, 0.55, 0.57, 0.60, 0.63, 0.67];
    let mut csv = String::from("arm,corpus,f,round,raw_bytes,elapsed_ms\n");
    let mut rng = 0x1234_ABCD_5678_9EF0u64;

    for arm in ["split_direct_2t_no6a", "split_direct_2t_6a"] {
        for &corp in &corpora {
            let path = dir.join(corpus_file_for(corp));
            let (padded, dlen) = load_padded(&path);
            let raw_bytes = ALL_12_CORPORA
                .iter()
                .find(|e| e.name == corp)
                .map(|e| e.raw_bytes)
                .unwrap();
            for r in 0..rounds {
                let mut order: Vec<usize> = (0..f_vals.len()).collect();
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut rng) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for idx in order {
                    let f = f_vals[idx];
                    let t0 = Instant::now();
                    let (n, _) = run_one_arm(arm, "stream", &padded, dlen, f, false, false).unwrap();
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    assert_eq!(n, raw_bytes);
                    csv.push_str(&format!("{arm},{corp},{f:.2},{r},{raw_bytes},{ms:.4}\n"));
                }
            }
        }
    }
    fs::write(out_csv, csv).unwrap();
    println!("Wrote {out_csv}");
}

fn cmd_sweep_b2(rounds: usize, prefix_dir: &str, out_csv: &str) {
    let dir = PathBuf::from(prefix_dir);
    let mut csv = String::from("file,arm,round,gz_bytes,raw_bytes,elapsed_ms\n");
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("gz") {
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            files.push((name, p));
        }
    }
    files.sort();
    let arms = [
        "direct_1t",
        "split_direct_2t_no6a",
        "split_direct_2t_6a",
        "decoupled_spsc_2t_16k",
    ];
    let mut rng = 0xCAFE_BABE_DEAD_0001u64;

    for (name, path) in &files {
        let (padded, dlen) = load_padded(path);
        let (ref_n, _) = run_one_arm("direct_1t", "stream", &padded, dlen, F_DEFAULT, false, false).unwrap();
        for r in 0..rounds {
            let mut order: Vec<usize> = (0..arms.len()).collect();
            for i in (1..order.len()).rev() {
                let j = (xorshift64(&mut rng) as usize) % (i + 1);
                order.swap(i, j);
            }
            for idx in order {
                let arm = arms[idx];
                let t0 = Instant::now();
                let (n, _) = run_one_arm(arm, "stream", &padded, dlen, F_DEFAULT, true, false).unwrap();
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                assert_eq!(n, ref_n);
                csv.push_str(&format!("{name},{arm},{r},{dlen},{ref_n},{ms:.4}\n"));
            }
        }
    }
    fs::write(out_csv, csv).unwrap();
    println!("Wrote {out_csv}");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: w5_lowthread <verify|cg|cg-f|cg-b2|bench|sweep-f|sweep-b2> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "verify" => cmd_verify(),
        "cg" => {
            let corp = &args[2];
            let mode = &args[3];
            let arm = &args[4];
            let path = corpora_dir().join(corpus_file_for(corp));
            let (padded, dlen) = load_padded(&path);
            let (n, _) = run_one_arm(arm, mode, &padded, dlen, F_DEFAULT, false, false)
                .unwrap_or_else(|e| panic!("cg {corp}/{mode}/{arm}: {e}"));
            println!("CG_DONE corp={corp} mode={mode} arm={arm} out_bytes={n}");
        }
        "cg-f" => {
            let corp = &args[2];
            let mode = &args[3];
            let arm = &args[4];
            let f: f64 = args[5].parse().unwrap();
            let path = corpora_dir().join(corpus_file_for(corp));
            let (padded, dlen) = load_padded(&path);
            let (n, _) = run_one_arm(arm, mode, &padded, dlen, f, false, false)
                .unwrap_or_else(|e| panic!("cg-f {corp}/{mode}/{arm}@{f}: {e}"));
            println!("CGF_DONE corp={corp} mode={mode} arm={arm} f={f:.2} out_bytes={n}");
        }
        "cg-b2" => {
            let path = PathBuf::from(&args[2]);
            let mode = &args[3];
            let arm = &args[4];
            let (padded, dlen) = load_padded(&path);
            let (n, _) = run_one_arm(arm, mode, &padded, dlen, F_DEFAULT, true, false)
                .unwrap_or_else(|e| panic!("cg-b2 {}/{mode}/{arm}: {e}", path.display()));
            println!("CGB2_DONE file={} mode={mode} arm={arm} out_bytes={n}", path.display());
        }
        "bench" => {
            let rounds: usize = args[2].parse().unwrap();
            cmd_bench(rounds, &args[3]);
        }
        "sweep-f" => {
            let rounds: usize = args[2].parse().unwrap();
            cmd_sweep_f(rounds, &args[3]);
        }
        "sweep-b2" => {
            let rounds: usize = args[2].parse().unwrap();
            cmd_sweep_b2(rounds, &args[3], &args[4]);
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
