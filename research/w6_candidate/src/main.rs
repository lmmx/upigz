#![forbid(unsafe_code)]
//! Wave 6 Discovery Candidate CLI (`upigz_w6_candidate`).
//!
//! Subcommands:
//!   cg <fresh|stream|none> <arm> <path> <chunk_bytes> <threads> [--stats] [--repeat N]
//!   verify <corpora_dir> [spectest_n]
//!   adversarial
//!   spectest <N>
//!   zcat <file.gz> <threads> [chunk_KiB] [--fresh]

use std::io::{self, Write};
use std::sync::Arc;
use std::time::Instant;

use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_w5_candidate::lowthread::sha256::sha256_hex;
use upigz_w6_candidate::swar_finder::find_stored_block_swar;
use upigz_w6_candidate::{
    pad_input, run_fresh, run_stream, Arm, W6Pools, W6_DEFAULT_CHUNK_BYTES,
};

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

fn cmd_cg(args: &[String]) {
    if args.len() < 5 {
        eprintln!("usage: cg <fresh|stream|none> <arm> <path> <chunk_bytes> <threads> [--stats] [--repeat N]");
        std::process::exit(2);
    }
    let mode = &args[0];
    let arm = Arm::parse(&args[1]).unwrap_or_else(|| {
        eprintln!("unknown arm: {}", args[1]);
        std::process::exit(2);
    });
    let path = &args[2];
    let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
    let threads: usize = args[4].parse().expect("threads");
    let mut show_stats = false;
    let mut matched_pool = false;
    let mut repeat = 1usize;
    let mut idx = 5usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--stats" => show_stats = true,
            "--matched-pool" => matched_pool = true,
            "--repeat" => {
                idx += 1;
                repeat = args.get(idx).and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
            }
            other => {
                eprintln!("unknown flag: {other}");
                std::process::exit(2);
            }
        }
        idx += 1;
    }

    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let padded = pad_input(&raw);
    let padded_arc: Arc<[u8]> = Arc::from(padded.as_slice());

    if mode == "none" {
        println!("NOOP bytes={}", raw.len());
        return;
    }
    if mode == "none-matched" {
        let mut pools = W6Pools::default();
        pools.preinit_matched(threads, chunk_bytes);
        drop(pools);
        println!("NOOP_MATCHED bytes={}", raw.len());
        return;
    }

    let mut total_bytes = 0u64;
    let mut last_st = upigz_w6_candidate::pipeline::W6RunStats::default();
    let mut call_us = 0u64;
    let mut drop_us = 0u64;

    if mode == "fresh" {
        for _ in 0..repeat {
            let t0 = Instant::now();
            let (out, n, st) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes)
                .unwrap_or_else(|e| panic!("fresh fail arm={} t={threads} {path}: {e}", arm.name()));
            let t1 = Instant::now();
            drop(out);
            let t2 = Instant::now();
            call_us += t1.duration_since(t0).as_micros() as u64;
            drop_us += t2.duration_since(t1).as_micros() as u64;
            total_bytes = n;
            last_st = st;
        }
    } else if mode == "stream" {
        let mut pools = W6Pools::default();
        if matched_pool {
            pools.preinit_matched(threads, chunk_bytes);
        }
        for _ in 0..repeat {
            let mut sink = CountingSink(0);
            let t0 = Instant::now();
            let (n, st) = run_stream(
                arm,
                &padded,
                Some(&padded_arc),
                raw.len(),
                threads,
                chunk_bytes,
                &mut sink,
                &mut pools,
            )
            .unwrap_or_else(|e| panic!("stream fail arm={} t={threads} {path}: {e}", arm.name()));
            let t1 = Instant::now();
            call_us += t1.duration_since(t0).as_micros() as u64;
            total_bytes = n;
            last_st = st;
        }
        let td0 = Instant::now();
        drop(pools);
        drop_us = td0.elapsed().as_micros() as u64;
    } else {
        eprintln!("unknown mode: {mode}");
        std::process::exit(2);
    }

    if show_stats {
        println!(
            "STATS arm={} mode={} t={} cb={} repeat={} out={} call_us={} drop_us={} members={} chunks_found={} chunks_kept={} extinct={} extinct_stored={} direct_c0={} rf_chunks={} fp_rec={} spawned_max={} cv_waits={} cv_wakes={} notify_all={} affinity_hits={} finder_us={} c0_us={} w_max_us={} w_mean_us={} skew={:.3} bt_calls={} bt_extinct={} bt_aborted={} bt_cmds={} bt_bytes={} late_ext={} phi_hits={} rf_waits={}",
            arm.name(),
            mode,
            threads,
            chunk_bytes,
            repeat,
            total_bytes,
            call_us,
            drop_us,
            last_st.members,
            last_st.chunks_found,
            last_st.chunks_kept,
            last_st.extinct_chunks,
            last_st.extinct_by_stored,
            last_st.direct_c0_chunks,
            last_st.ringfree_chunks,
            last_st.fp_recoveries,
            last_st.spawned_workers_max,
            last_st.cv_waits,
            last_st.cv_wakes,
            last_st.notify_all_calls,
            last_st.affinity_hits,
            last_st.finder_us,
            last_st.c0_us,
            last_st.worker_max_us,
            last_st.worker_mean_us,
            last_st.skew_ratio,
            last_st.bt_calls,
            last_st.bt_extinct,
            last_st.bt_aborted,
            last_st.bt_cmds_visited,
            last_st.bt_bytes_walked,
            last_st.late_extinct,
            last_st.phi_ready_hits,
            last_st.rf_waits,
        );
    } else {
        println!("OK arm={} mode={} t={} out={total_bytes}", arm.name(), mode, threads);
    }
}

fn run_spectest(n_streams: usize) {
    let mut seed = 0x5736_59EC_7E57_0001u64;
    let mut checks = 0usize;
    let mut fail = 0usize;
    let arms = [
        Arm::W6Candidate,
        Arm::W6M1,
        Arm::W6M2,
        Arm::W6M4,
        Arm::W6M5,
        Arm::W6M6a,
        Arm::W6M7,
        Arm::W6StreamHtSfTokLastDirect,
        Arm::W6StreamHtSfTokLastSlab,
        Arm::W6StreamHtSfTokDirect,
        Arm::W6StreamHtSfTokSlab,
        Arm::W6StreamHtSfTokAllDirect,
        Arm::W6StreamHtSfTokAllSlab,
        Arm::W6StreamHtProbe384kLast,
        Arm::W6StreamHtProbe384kSel,
        Arm::W6StreamHtProbe384kAll,
        Arm::W6StreamHtS1iLast,
        Arm::W6StreamHtS1iSel,
        Arm::W6StreamHtS1iAll,
    ];
    for i in 0..n_streams {
        let len = if i % 5 < 3 {
            (xorshift64(&mut seed) as usize) % 30000
        } else {
            32768 + ((xorshift64(&mut seed) as usize) % 80000)
        };
        let mode = i % 4;
        let mut raw = vec![0u8; len];
        match mode {
            0 => {
                for b in &mut raw {
                    *b = (xorshift64(&mut seed) & 0xFF) as u8;
                }
            }
            1 => {
                let pat = b"{\"k\":\"wave6_spec_value_0123456789\"}\n";
                for (j, b) in raw.iter_mut().enumerate() {
                    *b = pat[j % pat.len()];
                }
            }
            2 => {
                let period = 1 + ((xorshift64(&mut seed) as usize) % 12);
                let base: Vec<u8> = (0..period).map(|_| xorshift64(&mut seed) as u8).collect();
                for (j, b) in raw.iter_mut().enumerate() {
                    *b = base[j % period];
                }
            }
            _ => {
                let alpha = b"abcdefghijklmnopqrstuvwxyz0123456789{}[],: \n";
                for b in &mut raw {
                    *b = alpha[(xorshift64(&mut seed) as usize) % alpha.len()];
                }
            }
        }
        let lvl = (i % 11) as u8;
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, lvl);
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);
        let padded_arc: Arc<[u8]> = Arc::from(padded.as_slice());
        let want_sha = sha256_hex(&raw);
        let t = match i % 4 {
            0 => 1,
            1 => 2,
            2 => 3,
            _ => 4,
        };
        let chunk_bytes = if i % 2 == 0 { 16384 } else { 65536 };
        for arm in arms {
            let (out, n, _) = match run_fresh(arm, &padded, gz.len(), t, chunk_bytes) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("SPECTEST FAIL fresh idx={i} arm={} t={t}: {e}", arm.name());
                    fail += 1;
                    continue;
                }
            };
            if n as usize != raw.len() || sha256_hex(&out) != want_sha {
                eprintln!("SPECTEST MISMATCH fresh idx={i} arm={} t={t}", arm.name());
                fail += 1;
            }
            checks += 1;

            let mut sout = Vec::new();
            let mut pools = W6Pools::default();
            match run_stream(arm, &padded, Some(&padded_arc), gz.len(), t, chunk_bytes, &mut sout, &mut pools) {
                Ok((sn, _)) => {
                    if sn as usize != raw.len() || sha256_hex(&sout) != want_sha {
                        eprintln!("SPECTEST MISMATCH stream idx={i} arm={} t={t}", arm.name());
                        fail += 1;
                    }
                }
                Err(e) => {
                    eprintln!("SPECTEST FAIL stream idx={i} arm={} t={t}: {e}", arm.name());
                    fail += 1;
                }
            }
            checks += 1;
        }
    }
    println!("SPECTEST_SUMMARY streams={n_streams} checks={checks} failures={fail}");
    if fail > 0 {
        std::process::exit(1);
    }
}

fn run_w6_adversarial() {
    // 1. Existing W3 adversarial suite (545 cases)
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic_cnt, mut gap) = (0usize, 0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => pass += 1,
            adversarial_suite::Outcome::Fail => fail += 1,
            adversarial_suite::Outcome::Panic => panic_cnt += 1,
            adversarial_suite::Outcome::KnownGap => gap += 1,
        }
    }
    println!("W3_ADV_SUMMARY total={} pass={pass} fail={fail} panic={panic_cnt} known_gap={gap}", results.len());
    if fail > 0 || panic_cnt > 0 || gap > 0 {
        std::process::exit(1);
    }

    // 2. W6-specific malformed, multi-member, fake-header, stored-chain, and SWAR-edge tests across t in {1,2,3,4,8}
    let mut w6_checks = 0usize;
    let mut w6_fail = 0usize;
    let test_arms = [
        Arm::W6Candidate,
        Arm::W6StreamHt,
        Arm::W6FreshW3Swar,
        Arm::W6M2,
        Arm::W6M2c,
        Arm::W6M4,
        Arm::W6M5,
        Arm::W6M6a,
        Arm::W6M7,
        Arm::W6StreamHtSfTokLastDirect,
        Arm::W6StreamHtSfTokLastSlab,
        Arm::W6StreamHtSfTokDirect,
        Arm::W6StreamHtSfTokSlab,
        Arm::W6StreamHtSfTokAllDirect,
        Arm::W6StreamHtSfTokAllSlab,
        Arm::W6StreamHtProbe384kLast,
        Arm::W6StreamHtProbe384kSel,
        Arm::W6StreamHtProbe384kAll,
        Arm::W6StreamHtS1iLast,
        Arm::W6StreamHtS1iSel,
        Arm::W6StreamHtS1iAll,
    ];
    let threads_set = [1usize, 2, 3, 4, 8];

    // Case A: Fake `1f 8b 08` gzip header embedded inside a real uncompressed stored payload!
    let mut payload_fake_hdr = Vec::new();
    let fake_gz = [
        0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0x03, // fake header
        0x01, 0x00, 0x00, 0xff, 0xff, // fake valid stored block header!
        0, 0, 0, 0, 0, 0, 0, 0,
    ];
    for i in 0..8000 {
        if i % 64 == 13 {
            payload_fake_hdr.extend_from_slice(&fake_gz);
        } else {
            payload_fake_hdr.extend_from_slice(&((i * 131 + 7) as u32).to_le_bytes());
        }
    }
    let deflate_a = miniz_oxide::deflate::compress_to_vec(&payload_fake_hdr, 0);
    let gz_a = wrap_gzip(&deflate_a, &payload_fake_hdr, &GzipOpts::default());

    // Case B: Multi-member mix (stored + dynamic + empty + fixed + fake header member)
    let mut raw_b_all = Vec::new();
    let mut gz_b = Vec::new();
    let parts: [Vec<u8>; 4] = [
        (0..200_000).map(|i| ((i * 37) ^ (i >> 3)) as u8).collect(),
        b"repeated-member-data-".repeat(12_000),
        Vec::new(),
        b"short final member\n".repeat(4096),
    ];
    let lvls = [0u8, 6, 6, 1];
    for (p, &lvl) in parts.iter().zip(lvls.iter()) {
        let d = miniz_oxide::deflate::compress_to_vec(p, lvl);
        let m = wrap_gzip(&d, p, &GzipOpts::default());
        gz_b.extend_from_slice(&m);
        raw_b_all.extend_from_slice(p);
    }

    // Case C: Multi-member stored-only (many 64 KiB blocks)
    let mut raw_c = vec![0u8; 512 * 1024];
    let mut sd = 0xdead_beef_cafe_babeu64;
    for b in &mut raw_c {
        *b = (xorshift64(&mut sd) & 0xff) as u8;
    }
    let d_c = miniz_oxide::deflate::compress_to_vec(&raw_c, 0);
    let gz_c = wrap_gzip(&d_c, &raw_c, &GzipOpts::default());

    let valid_cases = [
        ("fake_hdr_in_stored", &gz_a, &payload_fake_hdr, 65_536usize),
        ("mixed_multimember", &gz_b, &raw_b_all, 65_536usize),
        ("stored_512k", &gz_c, &raw_c, 65_536usize),
    ];

    for (name, gz, want, cb) in valid_cases {
        let padded = pad_input(gz);
        let padded_arc: Arc<[u8]> = Arc::from(padded.as_slice());
        let want_sha = sha256_hex(want);
        for &arm in &test_arms {
            for &t in &threads_set {
                let (out, n, _) = match run_fresh(arm, &padded, gz.len(), t, cb) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("W6_ADV FAIL fresh {name} arm={} t={t}: {e}", arm.name());
                        w6_fail += 1;
                        continue;
                    }
                };
                if n as usize != want.len() || sha256_hex(&out) != want_sha {
                    eprintln!("W6_ADV MISMATCH fresh {name} arm={} t={t}", arm.name());
                    w6_fail += 1;
                }
                w6_checks += 1;

                let mut sout = Vec::new();
                let mut pools = W6Pools::default();
                match run_stream(arm, &padded, Some(&padded_arc), gz.len(), t, cb, &mut sout, &mut pools) {
                    Ok((sn, _)) => {
                        if sn as usize != want.len() || sha256_hex(&sout) != want_sha {
                            eprintln!("W6_ADV MISMATCH stream {name} arm={} t={t}", arm.name());
                            w6_fail += 1;
                        }
                    }
                    Err(e) => {
                        eprintln!("W6_ADV FAIL stream {name} arm={} t={t}: {e}", arm.name());
                        w6_fail += 1;
                    }
                }
                w6_checks += 1;
            }
        }
    }

    // Case D: Malformed inputs MUST return Err (never panic or silently succeed).
    let mut bad_crc = gz_c.clone();
    let clen = bad_crc.len();
    bad_crc[clen - 6] ^= 0xff;
    let mut bad_isize = gz_c.clone();
    bad_isize[clen - 1] ^= 0x01;
    let trunc_body = gz_c[..gz_c.len() / 2].to_vec();
    let trunc_trailer = gz_c[..gz_c.len() - 3].to_vec();
    let mut trailing_junk = gz_c.clone();
    trailing_junk.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
    let bad_magic = vec![0x1f, 0x8b, 0x09, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut bad_stored_nlen = gz_c.clone();
    bad_stored_nlen[13] ^= 0x01;
    let empty_buf: Vec<u8> = Vec::new();

    let bad_cases: [(&str, &Vec<u8>); 8] = [
        ("bad_crc", &bad_crc),
        ("bad_isize", &bad_isize),
        ("trunc_body", &trunc_body),
        ("trunc_trailer", &trunc_trailer),
        ("trailing_junk", &trailing_junk),
        ("bad_magic", &bad_magic),
        ("bad_stored_nlen", &bad_stored_nlen),
        ("empty", &empty_buf),
    ];

    for (name, bad) in bad_cases {
        let padded = pad_input(bad);
        let padded_arc: Arc<[u8]> = Arc::from(padded.as_slice());
        for &arm in &test_arms {
            for &t in &[1usize, 2, 4, 8] {
                if run_fresh(arm, &padded, bad.len(), t, 65_536).is_ok() {
                    eprintln!("W6_ADV BAD_ACCEPTED fresh {name} arm={} t={t}", arm.name());
                    w6_fail += 1;
                }
                w6_checks += 1;
                let mut sink = CountingSink(0);
                let mut pools = W6Pools::default();
                if run_stream(arm, &padded, Some(&padded_arc), bad.len(), t, 65_536, &mut sink, &mut pools).is_ok() {
                    eprintln!("W6_ADV BAD_ACCEPTED stream {name} arm={} t={t}", arm.name());
                    w6_fail += 1;
                }
                w6_checks += 1;
            }
        }
    }

    // Case E: Verify SWAR stored-block detector directly against scalar reference on edge offsets.
    let mut swar_buf = vec![0xaa; 1024];
    for i in 0..3 {
        let p = 100 + i * 25;
        swar_buf[p] = if i == 2 { 1 } else { 0 };
        swar_buf[p + 1..p + 3].copy_from_slice(&20u16.to_le_bytes());
        swar_buf[p + 3..p + 5].copy_from_slice(&(!20u16).to_le_bytes());
    }
    let got_swar = find_stored_block_swar(&swar_buf, 0, (swar_buf.len() as u64) * 8, 175);
    let want_scalar = upigz_w5_candidate::repairs::repaired_finder::find_stored_block_bounded(
        &swar_buf, 0, (swar_buf.len() as u64) * 8, 175,
    );
    if got_swar != want_scalar {
        eprintln!("W6_ADV SWAR_MISMATCH got={got_swar:?} want={want_scalar:?}");
        w6_fail += 1;
    }
    w6_checks += 1;

    println!("W6_ADV_SUMMARY checks={w6_checks} failures={w6_fail} status={}", if w6_fail == 0 { "PASS" } else { "FAIL" });
    if w6_fail > 0 {
        std::process::exit(1);
    }
}

fn cmd_verify(args: &[String]) {
    let dir = args.first().map(String::as_str).unwrap_or(".");
    let spec_n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    run_w6_adversarial();
    run_spectest(spec_n);

    // Strictly the 5 calibration corpora ONLY for W6-CP1 (zero leakage!).
    let cal_corpora = [
        ("cg_wd-16", "cg_wd-16.json.gz", 1024 * 1024),
        ("cg_source-8", "cg_source-8.tar.gz", 1024 * 1024),
        ("cg_binary-8", "cg_binary-8.tar.gz", 1024 * 1024),
        ("source-small", "source-small.tar.gz", 64 * 1024),
        ("cal_wd-2", "cal_wd-2.json.gz", 256 * 1024),
    ];
    let arms = [
        Arm::W6Candidate,
        Arm::W6StreamHt,
        Arm::W6FreshW3Swar,
        Arm::W6M1,
        Arm::W6M2,
        Arm::W6M2c,
        Arm::W6M3a,
        Arm::W6M3b,
        Arm::W6M4,
        Arm::W6M4B0,
        Arm::W6M4B4k,
        Arm::W6M5,
        Arm::W6M6a,
        Arm::W6M6b,
        Arm::W6M7,
    ];
    let mut checks = 0usize;
    let mut failures = 0usize;
    for (name, fname, csz) in cal_corpora {
        let path = format!("{dir}/{fname}");
        let Ok(raw) = std::fs::read(&path) else {
            eprintln!("CORPUS_MISSING {path}");
            failures += 1;
            continue;
        };
        let padded = pad_input(&raw);
        let padded_arc: Arc<[u8]> = Arc::from(padded.as_slice());
        let (ref_bytes, _, _) = run_fresh(Arm::W3M3aComposed, &padded, raw.len(), 2, csz)
            .expect("w3 reference decode");
        let want_sha = sha256_hex(&ref_bytes);
        for &t in &[1usize, 2, 4, 8] {
            for &arm in &arms {
                let (out, n, _) = run_fresh(arm, &padded, raw.len(), t, csz)
                    .unwrap_or_else(|e| panic!("{name} {} fresh t={t}: {e}", arm.name()));
                if n as usize != ref_bytes.len() || sha256_hex(&out) != want_sha {
                    eprintln!("CORPUS_FAIL {name} {} fresh t={t}", arm.name());
                    failures += 1;
                }
                checks += 1;
                let mut sout = Vec::new();
                let mut pools = W6Pools::default();
                let (sn, _) = run_stream(arm, &padded, Some(&padded_arc), raw.len(), t, csz, &mut sout, &mut pools)
                    .unwrap_or_else(|e| panic!("{name} {} stream t={t}: {e}", arm.name()));
                if sn as usize != ref_bytes.len() || sha256_hex(&sout) != want_sha {
                    eprintln!("CORPUS_FAIL {name} {} stream t={t}", arm.name());
                    failures += 1;
                }
                checks += 1;
            }
        }
        println!("  CORPUS_OK {name} bytes={} sha={}", ref_bytes.len(), &want_sha[..12]);
    }
    println!(
        "CORPUS_SUMMARY corpora={} checks={checks} failures={failures} status={}",
        cal_corpora.len(),
        if failures == 0 { "PASS" } else { "FAIL" }
    );
    if failures > 0 {
        std::process::exit(1);
    }
}

fn cmd_zcat(args: &[String]) {
    if args.len() < 2 {
        eprintln!("usage: zcat <file.gz> <threads> [chunk_KiB] [--fresh]");
        std::process::exit(2);
    }
    let path = &args[0];
    let threads: usize = args[1].parse().expect("threads");
    let chunk_bytes = args
        .get(2)
        .and_then(|s| s.parse::<usize>().ok())
        .map(|k| k * 1024)
        .unwrap_or(W6_DEFAULT_CHUNK_BYTES);
    let fresh = args.iter().any(|a| a == "--fresh");
    let raw = std::fs::read(path).expect("read");
    let padded = pad_input(&raw);
    if fresh {
        let (out, _, _) = run_fresh(Arm::W6Candidate, &padded, raw.len(), threads, chunk_bytes)
            .expect("decode failed");
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        handle.write_all(&out).expect("write");
    } else {
        let mut pools = W6Pools::default();
        let mut stdout = io::stdout();
        run_stream(Arm::W6Candidate, &padded, None, raw.len(), threads, chunk_bytes, &mut stdout, &mut pools)
            .expect("decode failed");
    }
}

fn cmd_sha(args: &[String]) {
    if args.len() < 5 {
        eprintln!("usage: sha <fresh|stream> <arm> <path> <chunk_bytes> <threads>");
        std::process::exit(2);
    }
    let mode = &args[0];
    let arm = Arm::parse(&args[1]).unwrap_or_else(|| {
        eprintln!("unknown arm: {}", args[1]);
        std::process::exit(2);
    });
    let path = &args[2];
    let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
    let threads: usize = args[4].parse().expect("threads");
    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let padded = pad_input(&raw);
    let padded_arc: Arc<[u8]> = Arc::from(padded.as_slice());
    if mode == "fresh" {
        let (out, n, _) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes)
            .unwrap_or_else(|e| panic!("fresh fail arm={} t={threads} {path}: {e}", arm.name()));
        println!("SHA {} {n}", sha256_hex(&out));
    } else if mode == "stream" {
        let mut out = Vec::new();
        let mut pools = W6Pools::default();
        let (n, _) = run_stream(
            arm,
            &padded,
            Some(&padded_arc),
            raw.len(),
            threads,
            chunk_bytes,
            &mut out,
            &mut pools,
        )
        .unwrap_or_else(|e| panic!("stream fail arm={} t={threads} {path}: {e}", arm.name()));
        println!("SHA {} {n}", sha256_hex(&out));
    } else {
        eprintln!("unknown mode: {mode}");
        std::process::exit(2);
    }
}

fn cmd_price_sftok(args: &[String]) {
    use upigz_w5_candidate::repairs::repaired_finder::FinderConfig;
    use upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded;
    use upigz_w6_candidate::swar_finder::find_chunks_swar;
    use upigz_w6_candidate::tokens::{
        advance_window, replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RfSlabs,
        RingLinear, TokenDecoder, TokenStream, WINDOW,
    };

    if args.len() < 3 {
        eprintln!("usage: price-sftok <none|ctor_bridge|ctor_rf_direct|ctor_rf_slab|total_bridge|total_rf_direct|total_rf_slab> <path> <chunk_bytes>");
        std::process::exit(2);
    }
    let mode = args[0].as_str();
    let path = &args[1];
    let chunk_bytes: usize = args[2].parse().expect("chunk_bytes");

    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let padded = pad_input(&raw);
    let body = parse_header_bounded(&padded[..raw.len()], 0, raw.len())
        .unwrap_or_else(|e| panic!("parse header {path}: {e}"));
    let fcfg = FinderConfig {
        dyn_budget_bytes: 0,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    let plan = find_chunks_swar(&padded, body, raw.len(), chunk_bytes, 1, fcfg);
    let body_end = plan.provisional_body_end;

    if mode == "none" {
        println!(
            "PRICE_NOOP bytes={} chunks={}",
            raw.len(),
            plan.starts.len().saturating_sub(2)
        );
        return;
    }

    let (is_rf, use_slab, do_replay) = match mode {
        "ctor_bridge" => (false, false, false),
        "ctor_rf_direct" => (true, false, false),
        "ctor_rf_slab" => (true, true, false),
        "total_bridge" => (false, false, true),
        "total_rf_direct" => (true, false, true),
        "total_rf_slab" => (true, true, true),
        other => {
            eprintln!("unknown price-sftok mode: {other}");
            std::process::exit(2);
        }
    };

    let mut dec = TokenDecoder::default();
    let mut tok = TokenStream::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
    let mut slabs = RfSlabs::default();
    let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut out_buf: Vec<u8> = Vec::new();

    let mut ok_chunks = 0usize;
    let mut err_chunks = 0usize;
    let mut extinct_chunks = 0usize;
    let mut extinct_stored = 0usize;
    let mut prefix_b = 0u64;
    let mut tail_b = 0u64;
    let mut tok_b = 0u64;
    let mut crc_sink = 0u32;

    if plan.starts.len() >= 3 {
        for k in 1..plan.starts.len() - 1 {
            let start_bp = plan.starts[k];
            let stop_bp = plan.starts[k + 1];
            let res = if is_rf {
                if use_slab {
                    dec.run_start_ringfree::<true>(
                        &padded,
                        body_end,
                        start_bp,
                        stop_bp,
                        &mut tok,
                        &mut slabs,
                    )
                } else {
                    dec.run_start_ringfree::<false>(
                        &padded,
                        body_end,
                        start_bp,
                        stop_bp,
                        &mut tok,
                        &mut slabs,
                    )
                }
            } else {
                dec.run_start::<true, true, false>(
                    &padded,
                    body_end,
                    start_bp,
                    stop_bp,
                    &mut tok,
                    &mut ring,
                    &mut phi,
                )
            };
            if res.is_err() {
                err_chunks += 1;
                continue;
            }
            if !tok.extinct {
                tok.finalize_cmds();
            } else {
                extinct_chunks += 1;
                if tok.extinct_by_stored {
                    extinct_stored += 1;
                }
            }
            ok_chunks += 1;
            prefix_b += tok.prefix_len as u64;
            tail_b += tok.tail_len as u64;
            tok_b += tok.tok_bytes() as u64;

            if do_replay {
                let plen = tok.prefix_len;
                if out_buf.len() < plen {
                    out_buf.resize(plen, 0);
                }
                let p_crc = replay_prefix_bce_crc_stripe::<true, true>(
                    &tok,
                    &prev_win,
                    WINDOW,
                    &mut out_buf[..plen],
                )
                .unwrap_or_else(|e| panic!("price-sftok replay fail {path} chunk={k}: {e}"));
                if tok.extinct {
                    let t_crc = tok.finalize_tail_crc();
                    let end = WINDOW + tok.tail_len;
                    next_win.copy_from_slice(&tok.tail_buf[end - WINDOW..end]);
                    crc_sink ^= p_crc ^ t_crc;
                } else if is_rf {
                    let _ = advance_window(&prev_win, WINDOW, &out_buf[..plen], &mut next_win);
                    crc_sink ^= p_crc;
                } else {
                    let _ = resolve_phi_valid(&phi, &prev_win, WINDOW, tok.out_len, &mut next_win);
                    crc_sink ^= p_crc;
                }
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }
    }

    println!(
        "PRICE_OK mode={mode} ok_chunks={ok_chunks} err_chunks={err_chunks} extinct={extinct_chunks} extinct_stored={extinct_stored} prefix_b={prefix_b} tail_b={tail_b} tok_b={tok_b} crc={crc_sink:08x}"
    );
}

fn cmd_diagnose_ext(args: &[String]) {
    use upigz_w5_candidate::repairs::repaired_finder::FinderConfig;
    use upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded;
    use upigz_w6_candidate::sftok_ext::RfExtMode;
    use upigz_w6_candidate::swar_finder::find_chunks_swar;
    use upigz_w6_candidate::tokens::{
        advance_window, replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RfSlabs,
        RingLinear, TokenDecoder, TokenStream, WINDOW,
    };

    if args.len() < 2 {
        eprintln!("usage: diagnose-ext <path> <chunk_bytes>");
        std::process::exit(2);
    }
    let path = &args[0];
    let chunk_bytes: usize = args[1].parse().expect("chunk_bytes");
    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let padded = pad_input(&raw);
    let body = parse_header_bounded(&padded[..raw.len()], 0, raw.len())
        .unwrap_or_else(|e| panic!("parse header {path}: {e}"));
    let fcfg = FinderConfig {
        dyn_budget_bytes: 0,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    let plan = find_chunks_swar(&padded, body, raw.len(), chunk_bytes, 1, fcfg);
    let body_end = plan.provisional_body_end;

    let modes = [
        ("bridge", None),
        ("rf_none", Some(RfExtMode::None)),
        ("s1", Some(RfExtMode::ScalarClean)),
        ("s1_inline", Some(RfExtMode::ScalarCleanInline)),
        ("s3_cut_512k", Some(RfExtMode::ExactBitsetCutoff(512 * 1024))),
        ("hyb_s1i_s3_256k", Some(RfExtMode::HybridS1InlineS3(256 * 1024))),
        ("hyb_s1i_s3_512k", Some(RfExtMode::HybridS1InlineS3(512 * 1024))),
        ("probe_160k", Some(RfExtMode::ProbeBridgeToRf(160 * 1024))),
        ("probe_256k", Some(RfExtMode::ProbeBridgeToRf(256 * 1024))),
        ("probe_384k", Some(RfExtMode::ProbeBridgeToRf(384 * 1024))),
        ("probe_512k", Some(RfExtMode::ProbeBridgeToRf(512 * 1024))),
        ("probe_160k_s1i", Some(RfExtMode::ProbeBridgeToRfS1(160 * 1024))),
        ("probe_256k_s1i", Some(RfExtMode::ProbeBridgeToRfS1(256 * 1024))),
        ("probe_384k_s1i", Some(RfExtMode::ProbeBridgeToRfS1(384 * 1024))),
    ];

    // Record exact reference per-chunk CRCs and outgoing windows from BridgePhi
    let mut ref_crcs: Vec<(usize, u32, usize, [u8; WINDOW])> = Vec::new();
    let mut dec = TokenDecoder::default();
    let mut tok = TokenStream::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
    let mut slabs = RfSlabs::default();
    let dummy_win: Box<[u8; WINDOW]> = vec![0x5Au8; WINDOW].try_into().unwrap();
    let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut out_buf: Vec<u8> = Vec::new();

    if plan.starts.len() >= 3 {
        for k in 1..plan.starts.len() - 1 {
            let sbp = plan.starts[k];
            let ebp = plan.starts[k + 1];
            if dec
                .run_start::<true, true, false>(&padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi)
                .is_err()
            {
                continue;
            }
            if !tok.extinct {
                tok.finalize_cmds();
            }
            let plen = tok.prefix_len;
            if out_buf.len() < plen {
                out_buf.resize(plen, 0);
            }
            let p_crc = replay_prefix_bce_crc_stripe::<true, true>(&tok, &dummy_win, WINDOW, &mut out_buf[..plen])
                .expect("bridge replay");
            let mut full_crc = p_crc;
            if tok.extinct {
                let tl = tok.tail_len;
                let t_crc = tok.finalize_tail_crc();
                let mut h = crc32fast::Hasher::new_with_initial_len(p_crc, plen as u64);
                h.combine(&crc32fast::Hasher::new_with_initial_len(t_crc, tl as u64));
                full_crc = h.finalize();
                let end = WINDOW + tl;
                next_win.copy_from_slice(&tok.tail_buf[end - WINDOW..end]);
            } else {
                let _ = resolve_phi_valid(&phi, &dummy_win, WINDOW, tok.out_len, &mut next_win);
            }
            ref_crcs.push((k, full_crc, tok.out_len, *next_win));
        }
    }

    for (label, ext_opt) in modes {
        let mut ok_chunks = 0usize;
        let mut ext_cnt = 0usize;
        let mut ext_st = 0usize;
        let mut prefix_b = 0u64;
        let mut tail_b = 0u64;
        let mut tok_b = 0u64;
        let mut mat_b = 0u64;
        let mut k1 = 0usize;
        let mut k2 = 0usize;
        let mut k3 = 0usize;
        let mut k4 = 0usize;
        let mut parity_fail = 0usize;

        for (idx, &(k, want_crc, want_len, ref want_win)) in ref_crcs.iter().enumerate() {
            let sbp = plan.starts[k];
            let ebp = plan.starts[k + 1];
            let res = match ext_opt {
                None => dec.run_start::<true, true, false>(
                    &padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi,
                ),
                Some(RfExtMode::ProbeBridgeToRf(limit)) => dec.run_start_probe_rf::<false>(
                    &padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi, &mut slabs, limit,
                ),
                Some(RfExtMode::ProbeBridgeToRfS1(limit)) => dec.run_start_probe_rf::<true>(
                    &padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi, &mut slabs, limit,
                ),
                Some(em) => dec.run_start_ringfree_ext::<false>(
                    &padded, body_end, sbp, ebp, &mut tok, &mut slabs, em,
                ),
            };
            res.unwrap_or_else(|e| panic!("diag {label} chunk {k}: {e}"));
            if !tok.extinct {
                tok.finalize_cmds();
            } else {
                ext_cnt += 1;
                if tok.extinct_by_stored {
                    ext_st += 1;
                }
            }
            if ext_opt.is_some() {
                mat_b += slabs.ext_mat_bytes as u64;
                match slabs.ext_kind {
                    1 => k1 += 1,
                    2 => k2 += 1,
                    3 => k3 += 1,
                    4 => k4 += 1,
                    _ => {}
                }
            }
            let plen = tok.prefix_len;
            if out_buf.len() < plen {
                out_buf.resize(plen, 0);
            }
            let p_crc = replay_prefix_bce_crc_stripe::<true, true>(&tok, &dummy_win, WINDOW, &mut out_buf[..plen])
                .expect("diag replay");
            let mut full_crc = p_crc;
            if tok.extinct {
                let tl = tok.tail_len;
                let t_crc = tok.finalize_tail_crc();
                let mut h = crc32fast::Hasher::new_with_initial_len(p_crc, plen as u64);
                h.combine(&crc32fast::Hasher::new_with_initial_len(t_crc, tl as u64));
                full_crc = h.finalize();
                let end = WINDOW + tl;
                next_win.copy_from_slice(&tok.tail_buf[end - WINDOW..end]);
            } else if tok.ringfree {
                let _ = advance_window(&dummy_win, WINDOW, &out_buf[..plen], &mut next_win);
            } else {
                let _ = resolve_phi_valid(&phi, &dummy_win, WINDOW, tok.out_len, &mut next_win);
            }
            if full_crc != want_crc || tok.out_len != want_len || *next_win != *want_win {
                parity_fail += 1;
                eprintln!("DIAG_PARITY_FAIL mode={label} idx={idx} chunk={k} got_len={} want_len={want_len}", tok.out_len);
            }
            ok_chunks += 1;
            prefix_b += tok.prefix_len as u64;
            tail_b += tok.tail_len as u64;
            tok_b += tok.tok_bytes() as u64;
        }
        println!(
            "DIAG mode={label} ok={ok_chunks} ext={ext_cnt} ext_st={ext_st} prefix_b={prefix_b} tail_b={tail_b} tok_b={tok_b} mat_b={mat_b} k1={k1} k2={k2} k3={k3} k4={k4} pfail={parity_fail}"
        );
        if parity_fail > 0 {
            std::process::exit(1);
        }
    }
}

fn cmd_price_ext(args: &[String]) {
    use upigz_w5_candidate::repairs::repaired_finder::FinderConfig;
    use upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded;
    use upigz_w6_candidate::sftok_ext::RfExtMode;
    use upigz_w6_candidate::swar_finder::find_chunks_swar;
    use upigz_w6_candidate::tokens::{
        advance_window, replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RfSlabs,
        RingLinear, TokenDecoder, TokenStream, WINDOW,
    };

    if args.len() < 3 {
        eprintln!("usage: price-ext <none|ctor_bridge|total_bridge|ctor_<ext>|total_<ext>> <path> <chunk_bytes>");
        std::process::exit(2);
    }
    let mode_str = args[0].as_str();
    let path = &args[1];
    let chunk_bytes: usize = args[2].parse().expect("chunk_bytes");

    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let padded = pad_input(&raw);
    let body = parse_header_bounded(&padded[..raw.len()], 0, raw.len())
        .unwrap_or_else(|e| panic!("parse header {path}: {e}"));
    let fcfg = FinderConfig {
        dyn_budget_bytes: 0,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    let plan = find_chunks_swar(&padded, body, raw.len(), chunk_bytes, 1, fcfg);
    let body_end = plan.provisional_body_end;

    if mode_str == "none" {
        println!(
            "PRICE_EXT_NOOP bytes={} chunks={}",
            raw.len(),
            plan.starts.len().saturating_sub(2)
        );
        return;
    }

    let (ext_opt, do_replay) = if mode_str == "ctor_bridge" {
        (None, false)
    } else if mode_str == "total_bridge" {
        (None, true)
    } else if let Some(rest) = mode_str.strip_prefix("ctor_") {
        let em = RfExtMode::parse(rest).unwrap_or_else(|| {
            eprintln!("unknown ext mode: {rest}");
            std::process::exit(2);
        });
        (Some(em), false)
    } else if let Some(rest) = mode_str.strip_prefix("total_") {
        let em = RfExtMode::parse(rest).unwrap_or_else(|| {
            eprintln!("unknown ext mode: {rest}");
            std::process::exit(2);
        });
        (Some(em), true)
    } else {
        eprintln!("unknown price-ext mode: {mode_str}");
        std::process::exit(2);
    };

    let mut dec = TokenDecoder::default();
    let mut tok = TokenStream::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
    let mut slabs = RfSlabs::default();
    let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut out_buf: Vec<u8> = Vec::new();

    let mut ok_chunks = 0usize;
    let mut err_chunks = 0usize;
    let mut ext_cnt = 0usize;
    let mut ext_st = 0usize;
    let mut prefix_b = 0u64;
    let mut tail_b = 0u64;
    let mut tok_b = 0u64;
    let mut mat_b = 0u64;
    let mut crc_sink = 0u32;

    if plan.starts.len() >= 3 {
        for k in 1..plan.starts.len() - 1 {
            let start_bp = plan.starts[k];
            let stop_bp = plan.starts[k + 1];
            let res = match ext_opt {
                None => dec.run_start::<true, true, false>(
                    &padded, body_end, start_bp, stop_bp, &mut tok, &mut ring, &mut phi,
                ),
                Some(RfExtMode::None) => dec.run_start_ringfree::<false>(
                    &padded, body_end, start_bp, stop_bp, &mut tok, &mut slabs,
                ),
                Some(RfExtMode::ProbeBridgeToRf(limit)) => dec.run_start_probe_rf::<false>(
                    &padded, body_end, start_bp, stop_bp, &mut tok, &mut ring, &mut phi, &mut slabs, limit,
                ),
                Some(RfExtMode::ProbeBridgeToRfS1(limit)) => dec.run_start_probe_rf::<true>(
                    &padded, body_end, start_bp, stop_bp, &mut tok, &mut ring, &mut phi, &mut slabs, limit,
                ),
                Some(em) => dec.run_start_ringfree_ext::<false>(
                    &padded, body_end, start_bp, stop_bp, &mut tok, &mut slabs, em,
                ),
            };
            if res.is_err() {
                err_chunks += 1;
                continue;
            }
            if !tok.extinct {
                tok.finalize_cmds();
            } else {
                ext_cnt += 1;
                if tok.extinct_by_stored {
                    ext_st += 1;
                }
            }
            if matches!(ext_opt, Some(em) if !matches!(em, RfExtMode::None)) {
                mat_b += slabs.ext_mat_bytes as u64;
            }
            ok_chunks += 1;
            prefix_b += tok.prefix_len as u64;
            tail_b += tok.tail_len as u64;
            tok_b += tok.tok_bytes() as u64;

            if do_replay {
                let plen = tok.prefix_len;
                if out_buf.len() < plen {
                    out_buf.resize(plen, 0);
                }
                let p_crc = replay_prefix_bce_crc_stripe::<true, true>(
                    &tok,
                    &prev_win,
                    WINDOW,
                    &mut out_buf[..plen],
                )
                .unwrap_or_else(|e| panic!("price-ext replay fail {path} chunk={k}: {e}"));
                if tok.extinct {
                    let t_crc = tok.finalize_tail_crc();
                    let end = WINDOW + tok.tail_len;
                    next_win.copy_from_slice(&tok.tail_buf[end - WINDOW..end]);
                    crc_sink ^= p_crc ^ t_crc;
                } else if tok.ringfree {
                    let _ = advance_window(&prev_win, WINDOW, &out_buf[..plen], &mut next_win);
                    crc_sink ^= p_crc;
                } else {
                    let _ = resolve_phi_valid(&phi, &prev_win, WINDOW, tok.out_len, &mut next_win);
                    crc_sink ^= p_crc;
                }
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }
    }

    println!(
        "PRICE_EXT mode={mode_str} ok={ok_chunks} err={err_chunks} ext={ext_cnt} ext_st={ext_st} prefix_b={prefix_b} tail_b={tail_b} tok_b={tok_b} mat_b={mat_b} crc={crc_sink:08x}"
    );
}

fn cmd_diagnose_parplay(args: &[String]) {
    if args.len() < 2 {
        eprintln!("usage: diagnose-parplay <chunk_bytes> <path...>");
        std::process::exit(2);
    }
    let cb: usize = args[0].parse().expect("chunk_bytes");
    let fcfg = upigz_w5_candidate::repairs::repaired_finder::FinderConfig {
        dyn_budget_bytes: 0,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    let checkpoints = [32_768usize, 65_536, 131_072, 262_144, 524_288, 1_048_576];
    let mut dec = upigz_w6_candidate::tokens::TokenDecoder::default();
    let mut tok = upigz_w6_candidate::tokens::TokenStream::default();
    let mut ring = upigz_w6_candidate::tokens::RingLinear::new(upigz_w6_candidate::tokens::RewindSize::R192K);
    let mut phi: Box<[u16; upigz_w6_candidate::tokens::WINDOW]> =
        vec![0u16; upigz_w6_candidate::tokens::WINDOW].try_into().unwrap();
    let mut slabs = upigz_w6_candidate::tokens::RfSlabs::default();

    for path in &args[1..] {
        let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let padded = pad_input(&raw);
        let body = upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded(&padded[..raw.len()], 0, raw.len())
            .expect("hdr");
        let plan = upigz_w6_candidate::swar_finder::find_chunks_swar(&padded, body, raw.len(), cb, 4, fcfg);
        let n_chunks = plan.starts.len().saturating_sub(1);
        let body_end = raw.len() - 8;
        for k in 1..n_chunks {
            let sbp = plan.starts[k];
            let ebp = if k + 1 < n_chunks { plan.starts[k + 1] } else { u64::MAX };
            tok.clear();
            let r = dec.run_start_probe_rf::<false>(
                &padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024,
            );
            if r.is_err() || tok.extinct || !tok.ringfree {
                continue;
            }
            let (res, samples) = upigz_w6_candidate::sftok_parplay::backtrace_decay_profile(
                &tok, &mut ring.buf, &mut phi, &checkpoints,
            );
            let prof_s: Vec<String> = samples
                .iter()
                .map(|s| format!("{}:{}:{}", s.back_bytes, s.live, s.active_pos))
                .collect();
            println!(
                "DECAY path={path} k={k} prefix={} cmds={} completed={} concrete={} walked={} steps={} prof={}",
                tok.prefix_len,
                tok.cmds.len(),
                res.completed as u8,
                res.concrete_window as u8,
                res.bytes_walked,
                res.work_steps,
                prof_s.join(","),
            );
        }
    }
}

fn cmd_price_parplay(args: &[String]) {
    if args.len() < 4 {
        eprintln!("usage: price-parplay <mode> <chunk_bytes> <stage:ctor|phi|all> <path...>");
        std::process::exit(2);
    }
    let mode_str = &args[0];
    let cb: usize = args[1].parse().expect("chunk_bytes");
    let stage = &args[2];
    let do_phi = stage == "phi" || stage == "all";
    let do_rep = stage == "all";
    let fcfg = upigz_w5_candidate::repairs::repaired_finder::FinderConfig {
        dyn_budget_bytes: 0,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    let mut dec = upigz_w6_candidate::tokens::TokenDecoder::default();
    let mut tok = upigz_w6_candidate::tokens::TokenStream::default();
    let mut ring = upigz_w6_candidate::tokens::RingLinear::new(upigz_w6_candidate::tokens::RewindSize::R192K);
    let mut phi: Box<[u16; upigz_w6_candidate::tokens::WINDOW]> =
        vec![0u16; upigz_w6_candidate::tokens::WINDOW].try_into().unwrap();
    let mut slabs = upigz_w6_candidate::tokens::RfSlabs::default();
    let mut out_buf: Vec<u8> = Vec::with_capacity(2 * cb);
    let mut prev_win = [0x5Au8; upigz_w6_candidate::tokens::WINDOW];
    let mut next_win = [0u8; upigz_w6_candidate::tokens::WINDOW];

    let mut ok = 0u64;
    let mut ext = 0u64;
    let mut late_ext = 0u64;
    let mut bt_ab = 0u64;
    let mut bt_steps = 0u64;
    let mut prefix_b = 0u64;
    let mut tail_b = 0u64;
    let mut crc_sink = 0u32;

    for path in &args[3..] {
        let raw = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let padded = pad_input(&raw);
        let body = upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded(&padded[..raw.len()], 0, raw.len())
            .expect("hdr");
        let plan = upigz_w6_candidate::swar_finder::find_chunks_swar(&padded, body, raw.len(), cb, 4, fcfg);
        let n_chunks = plan.starts.len().saturating_sub(1);
        let body_end = raw.len() - 8;
        for k in 1..n_chunks {
            let sbp = plan.starts[k];
            let ebp = if k + 1 < n_chunks { plan.starts[k + 1] } else { u64::MAX };
            tok.clear();
            let r = match mode_str.as_str() {
                "bridge" => dec.run_start::<true, true, false>(&padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi),
                "rf_none" => dec.run_start_ringfree::<false>(&padded, body_end, sbp, ebp, &mut tok, &mut slabs),
                "probe_384k" | "probe_384k_bt" | "probe_384k_bt_budget" | "probe_384k_fwdphi" => {
                    dec.run_start_probe_rf::<false>(&padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024)
                }
                "probe_384k_bt_late" => {
                    dec.run_start_probe_rf_late::<1>(&padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024)
                }
                "probe_384k_s1late" => {
                    dec.run_start_probe_rf_late::<2>(&padded, body_end, sbp, ebp, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024)
                }
                other => panic!("unknown price-parplay mode: {other}"),
            };
            if r.is_err() {
                continue;
            }
            if do_phi && tok.ringfree && !tok.extinct {
                match mode_str.as_str() {
                    "probe_384k_bt" | "probe_384k_bt_late" | "probe_384k_s1late" => {
                        let res = upigz_w6_candidate::sftok_parplay::backtrace_phi(
                            &tok, &mut ring.buf, &mut phi, usize::MAX, usize::MAX,
                        );
                        bt_steps += res.work_steps as u64;
                        if res.completed {
                            tok.phi_ready = true;
                        } else {
                            bt_ab += 1;
                        }
                    }
                    "probe_384k_bt_budget" => {
                        let res = upigz_w6_candidate::sftok_parplay::backtrace_phi(
                            &tok, &mut ring.buf, &mut phi, 256 * 1024, 128 * 1024,
                        );
                        bt_steps += res.work_steps as u64;
                        if res.completed {
                            tok.phi_ready = true;
                        } else {
                            bt_ab += 1;
                        }
                    }
                    "probe_384k_fwdphi" => {
                        upigz_w6_candidate::sftok_parplay::forward_replay_phi(&tok, &mut ring, &mut phi);
                        tok.phi_ready = true;
                    }
                    _ => {}
                }
            }
            ok += 1;
            if tok.extinct {
                ext += 1;
            }
            late_ext += tok.late_extinct;
            prefix_b += tok.prefix_len as u64;
            tail_b += tok.tail_len as u64;

            if do_rep {
                if !tok.extinct {
                    tok.finalize_cmds();
                }
                let plen = tok.prefix_len;
                if out_buf.len() < plen {
                    out_buf.resize(plen, 0);
                }
                let p_crc = upigz_w6_candidate::tokens::replay_prefix_bce_crc_stripe::<true, true>(
                    &tok, &prev_win, upigz_w6_candidate::tokens::WINDOW, &mut out_buf[..plen],
                ).expect("replay");
                if tok.extinct {
                    let end = upigz_w6_candidate::tokens::WINDOW + tok.tail_len;
                    next_win.copy_from_slice(&tok.tail_buf[end - upigz_w6_candidate::tokens::WINDOW..end]);
                    crc_sink ^= p_crc ^ tok.finalize_tail_crc();
                } else if tok.ringfree && !tok.phi_ready {
                    let _ = upigz_w6_candidate::tokens::advance_window(&prev_win, upigz_w6_candidate::tokens::WINDOW, &out_buf[..plen], &mut next_win);
                    crc_sink ^= p_crc;
                } else {
                    let _ = upigz_w6_candidate::tokens::resolve_phi_valid(&phi, &prev_win, upigz_w6_candidate::tokens::WINDOW, tok.out_len, &mut next_win);
                    crc_sink ^= p_crc;
                }
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }
    }
    println!(
        "PRICE_PARPLAY mode={mode_str} stage={stage} ok={ok} ext={ext} late_ext={late_ext} bt_ab={bt_ab} bt_steps={bt_steps} prefix_b={prefix_b} tail_b={tail_b} crc={crc_sink:08x}"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("usage: upigz_w6_candidate <cg|verify|adversarial|spectest|zcat|price-sftok|diagnose-ext|price-ext|diagnose-parplay|price-parplay|sha> ...");
        std::process::exit(2);
    };
    match cmd {
        "cg" => cmd_cg(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "adversarial" => run_w6_adversarial(),
        "spectest" => {
            let n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
            run_spectest(n);
        }
        "zcat" => cmd_zcat(&args[1..]),
        "price-sftok" => cmd_price_sftok(&args[1..]),
        "diagnose-ext" => cmd_diagnose_ext(&args[1..]),
        "price-ext" => cmd_price_ext(&args[1..]),
        "diagnose-parplay" => cmd_diagnose_parplay(&args[1..]),
        "price-parplay" => cmd_price_parplay(&args[1..]),
        "sha" => cmd_sha(&args[1..]),
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
