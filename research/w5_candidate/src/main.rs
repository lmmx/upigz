#![forbid(unsafe_code)]
//! Wave 5 Integration Candidate CLI & Benchmark Harness (`upigz_w5_candidate`).
//!
//! Subcommands:
//!   verify <corpora_dir> [spectest_n]
//!   spectest <N>
//!   bench <corpora_dir> [rounds] [threads_csv] [arms_csv]
//!   cg <fresh|stream|none> <arm> <path> <chunk_bytes> <threads>
//!   zcat <file.gz> <threads> [chunk_KiB] [--fresh]

use std::io::{self, Write};
use std::time::Instant;

use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_w5_candidate::lowthread::sha256::sha256_hex;
use upigz_w5_candidate::{
    pad_input, run_fresh, run_fresh_ht_stats, run_fresh_split_stats, run_stream,
    run_stream_ht_stats, run_stream_split_stats, select_path, Arm, CandidatePools, SelectedPath,
    W5_DEFAULT_CHUNK_BYTES,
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

const COMPARE_ARMS: [Arm; 5] = [
    Arm::W5Candidate,
    Arm::W3M3aComposed,
    Arm::W3M1Composed,
    Arm::W3M0Branchless,
    Arm::W3M0Master,
];

fn run_spectest(n_streams: usize) {
    let mut seed = 0x5735_59EC_7E57_0001u64;
    let mut checks = 0usize;
    let mut short_lt32k = 0usize;
    let mut fail = 0usize;
    let arms = [
        Arm::W5Candidate,
        Arm::W5Direct1t,
        Arm::W5SplitDirect2t,
        Arm::W5DecoupledSpsc2t,
        Arm::W5HighThread,
    ];
    for i in 0..n_streams {
        let len = if i % 5 < 3 {
            short_lt32k += 1;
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
                let pat = b"{\"k\":\"wave5_spec_value_0123456789\"}\n";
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
        let want_sha = sha256_hex(&raw);
        let t = match i % 3 {
            0 => 1,
            1 => 2,
            _ => 4,
        };
        let chunk_bytes = if i % 2 == 0 { 16384 } else { 65536 };
        for arm in arms {
            let (out, n) = match run_fresh(arm, &padded, gz.len(), t, chunk_bytes) {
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
            let mut pools = CandidatePools::default();
            match run_stream(arm, &padded, gz.len(), t, chunk_bytes, &mut sout, &mut pools) {
                Ok(sn) => {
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
    println!("SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_lt32k} checks={checks} failures={fail}");
    if fail > 0 {
        std::process::exit(1);
    }
}

fn cmd_verify(args: &[String]) {
    let dir = args
        .first()
        .map(String::as_str)
        .unwrap_or(".");
    let spec_n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);

    // 1. Adversarial suite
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
    println!("ADV_SUMMARY total={} pass={pass} fail={fail} panic={panic_cnt} known_gap={gap}", results.len());
    if fail > 0 || panic_cnt > 0 || gap > 0 {
        std::process::exit(1);
    }

    // 2. Spectest
    run_spectest(spec_n);

    // 3. All 12 calibration + held-out corpora exact SHA-256 against W3 reference
    let corpora = [
        ("wd-64", "wd-64.json.gz", 1024 * 1024),
        ("wd-256", "wd-256.json.gz", 1024 * 1024),
        ("source-small", "source-small.tar.gz", 64 * 1024),
        ("source-32", "source-32.tar.gz", 1024 * 1024),
        ("binary-32", "binary-32.tar.gz", 1024 * 1024),
        ("heldout-wd-tail", "heldout-wd-tail.json.gz", 1024 * 1024),
        ("heldout-docs", "heldout-docs.tar.gz", 1024 * 1024),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 1024 * 1024),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 1024 * 1024),
        ("heldout-small-1m", "heldout-small-1m.tar.gz", 256 * 1024),
        ("heldout-multimember", "heldout-multimember.gz", 64 * 1024),
        ("heldout-stored", "heldout-stored.gz", 1024 * 1024),
    ];
    let mut checks = 0usize;
    let mut failures = 0usize;
    for (name, fname, csz) in corpora {
        let path = format!("{dir}/{fname}");
        let Ok(raw) = std::fs::read(&path) else {
            eprintln!("CORPUS_MISSING {path}");
            failures += 1;
            continue;
        };
        let padded = pad_input(&raw);
        let (ref_bytes, _) = run_fresh(Arm::W3M3aComposed, &padded, raw.len(), 2, csz)
            .expect("w3 reference decode");
        let want_sha = sha256_hex(&ref_bytes);
        for &t in &[1usize, 2, 4] {
            for arm in [Arm::W5Candidate, Arm::W5Direct1t, Arm::W5SplitDirect2t, Arm::W5DecoupledSpsc2t, Arm::W5HighThread] {
                let (out, n) = run_fresh(arm, &padded, raw.len(), t, csz)
                    .unwrap_or_else(|e| panic!("{name} {} fresh t={t}: {e}", arm.name()));
                if n as usize != ref_bytes.len() || sha256_hex(&out) != want_sha {
                    eprintln!("CORPUS_FAIL {name} {} fresh t={t}", arm.name());
                    failures += 1;
                }
                checks += 1;
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                let sn = run_stream(arm, &padded, raw.len(), t, csz, &mut sout, &mut pools)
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
    println!("CORPUS_SUMMARY corpora={} checks={checks} failures={failures} status={}", corpora.len(), if failures == 0 { "PASS" } else { "FAIL" });
    if failures > 0 {
        std::process::exit(1);
    }
}

fn cmd_bench(args: &[String]) {
    let dir = &args[0];
    let rounds: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(8);
    let threads: Vec<usize> = args
        .get(2)
        .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 2, 4]);
    let arms: Vec<Arm> = args
        .get(3)
        .map(|s| s.split(',').filter_map(Arm::parse).collect())
        .unwrap_or_else(|| COMPARE_ARMS.to_vec());

    let corpora = [
        ("wd-256", "wd-256.json.gz", 1024 * 1024),
        ("wd-64", "wd-64.json.gz", 1024 * 1024),
        ("source-small", "source-small.tar.gz", 64 * 1024),
        ("source-32", "source-32.tar.gz", 1024 * 1024),
        ("binary-32", "binary-32.tar.gz", 1024 * 1024),
        ("heldout-wd-tail", "heldout-wd-tail.json.gz", 1024 * 1024),
        ("heldout-docs", "heldout-docs.tar.gz", 1024 * 1024),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 1024 * 1024),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 1024 * 1024),
        ("heldout-small-1m", "heldout-small-1m.tar.gz", 256 * 1024),
        ("heldout-multimember", "heldout-multimember.gz", 64 * 1024),
        ("heldout-stored", "heldout-stored.gz", 1024 * 1024),
    ];

    println!("mode,corpus,chunk_bytes,threads,round,arm,dec_ms,drop_ms,tot_ms,out_bytes");
    let mut seed = 0xCAFE_BABE_5735_0001u64;
    for (cname, fname, chunk_bytes) in corpora {
        let raw = std::fs::read(format!("{dir}/{fname}")).expect("read corpus");
        let padded = pad_input(&raw);
        for &t in &threads {
            for round in 0..rounds {
                let mut order = arms.clone();
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let (out, n) = run_fresh(arm, &padded, raw.len(), t, chunk_bytes).expect("fresh");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let td = Instant::now();
                    drop(out);
                    let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "fresh,{cname},{chunk_bytes},{t},{round},{},{dec_ms:.4},{drop_ms:.4},{:.4},{n}",
                        arm.name(),
                        dec_ms + drop_ms
                    );
                }
            }
            let mut pools = CandidatePools::default();
            for round in 0..rounds {
                let mut order = arms.clone();
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let mut sink = CountingSink(0);
                    let t0 = Instant::now();
                    let n = run_stream(arm, &padded, raw.len(), t, chunk_bytes, &mut sink, &mut pools)
                        .expect("stream");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "stream,{cname},{chunk_bytes},{t},{round},{},{dec_ms:.4},0.0000,{dec_ms:.4},{n}",
                        arm.name()
                    );
                }
            }
        }
    }
}

fn cmd_cg(args: &[String]) {
    let mode = &args[0];
    let arm_name = &args[1];
    let path = &args[2];
    let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
    let threads: usize = args[4].parse().expect("threads");
    let raw = std::fs::read(path).expect("read corpus");
    let padded = pad_input(&raw);
    if mode == "none" {
        return;
    }
    let arm = Arm::parse(arm_name).expect("unknown arm");
    let is_split = matches!(arm, Arm::W5SplitDirect2t | Arm::W5SplitDirect2tBarrier)
        || (arm == Arm::W5Candidate
            && select_path(threads, raw.len(), chunk_bytes) == SelectedPath::SplitDirect2t);
    let is_ht_stream = matches!(arm, Arm::W5HighThread | Arm::W5HighThreadBarrier)
        || (arm == Arm::W5Candidate
            && select_path(threads, raw.len(), chunk_bytes) == SelectedPath::HighThread);
    let is_ht_fresh = matches!(arm, Arm::W5HighThread | Arm::W5HighThreadBarrier);
    if mode == "fresh" {
        if is_split {
            let (out, st) = run_fresh_split_stats(arm, &padded, raw.len(), threads, chunk_bytes)
                .expect("fresh split");
            assert_eq!(out.len() as u64, st.out_bytes);
            println!(
                "cg fresh {arm_name} t={threads} bytes={} split_hits={} barrier_syncs={} prefix_bytes={} suffix_a_bytes={} suffix_b_bytes={} extinct_hits_a={} extinct_hits_b={} fp_fallbacks={} c1_fallbacks={}",
                st.out_bytes, st.split_hits, st.barrier_syncs, st.prefix_bytes, st.suffix_a_bytes,
                st.suffix_b_bytes, st.extinct_hits_a, st.extinct_hits_b, st.fp_fallbacks, st.c1_fallbacks
            );
        } else if is_ht_fresh {
            let (out, st) = run_fresh_ht_stats(&padded, raw.len(), threads, chunk_bytes)
                .expect("fresh ht");
            assert_eq!(out.len() as u64, st.out_bytes);
            println!(
                "cg fresh {arm_name} t={threads} bytes={} chunks_found={} chunks_kept={} extinct_chunks={} fp_recoveries={}",
                st.out_bytes, st.chunks_found, st.chunks_kept, st.extinct_chunks, st.fp_recoveries
            );
        } else {
            let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
            assert_eq!(out.len() as u64, n);
            println!("cg fresh {arm_name} t={threads} bytes={n}");
        }
    } else if mode == "stream" {
        let mut sink = CountingSink(0);
        let mut pools = CandidatePools::default();
        if is_split {
            let st = run_stream_split_stats(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream split");
            println!(
                "cg stream {arm_name} t={threads} bytes={} split_hits={} barrier_syncs={} prefix_bytes={} suffix_a_bytes={} suffix_b_bytes={} extinct_hits_a={} extinct_hits_b={} fp_fallbacks={} c1_fallbacks={}",
                st.out_bytes, st.split_hits, st.barrier_syncs, st.prefix_bytes, st.suffix_a_bytes,
                st.suffix_b_bytes, st.extinct_hits_a, st.extinct_hits_b, st.fp_fallbacks, st.c1_fallbacks
            );
        } else if is_ht_stream {
            let st = run_stream_ht_stats(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream ht");
            println!(
                "cg stream {arm_name} t={threads} bytes={} chunks_found={} chunks_kept={} extinct_chunks={} fp_recoveries={}",
                st.out_bytes, st.chunks_found, st.chunks_kept, st.extinct_chunks, st.fp_recoveries
            );
        } else {
            let n = run_stream(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream");
            println!("cg stream {arm_name} t={threads} bytes={n}");
        }
    } else {
        panic!("unknown mode {mode}");
    }
}

fn cmd_zcat(args: &[String]) {
    if args.len() < 2 {
        eprintln!("usage: zcat <file.gz> <threads> [chunk_KiB] [--fresh]");
        std::process::exit(2);
    }
    let path = &args[0];
    let threads: usize = args[1].parse().expect("threads");
    let mut chunk_bytes = W5_DEFAULT_CHUNK_BYTES;
    let mut fresh = false;
    for a in &args[2..] {
        if a == "--fresh" {
            fresh = true;
        } else if let Ok(kib) = a.parse::<usize>() {
            chunk_bytes = kib.max(1) * 1024;
        }
    }
    let raw = std::fs::read(path).expect("read input");
    let padded = pad_input(&raw);
    let mut lock = io::BufWriter::with_capacity(1 << 20, io::stdout());
    if fresh {
        let (out, _) = run_fresh(Arm::W5Candidate, &padded, raw.len(), threads, chunk_bytes)
            .unwrap_or_else(|e| {
                eprintln!("zcat fresh failed: {e}");
                std::process::exit(1);
            });
        lock.write_all(&out).expect("write stdout");
    } else {
        let mut pools = CandidatePools::default();
        run_stream(
            Arm::W5Candidate,
            &padded,
            raw.len(),
            threads,
            chunk_bytes,
            &mut lock,
            &mut pools,
        )
        .unwrap_or_else(|e| {
            eprintln!("zcat stream failed: {e}");
            std::process::exit(1);
        });
    }
    lock.flush().expect("flush stdout");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_w5_candidate <verify|spectest|bench|cg|zcat> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "verify" => cmd_verify(&args[2..]),
        "spectest" => {
            let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
            run_spectest(n);
        }
        "bench" => cmd_bench(&args[2..]),
        "cg" => cmd_cg(&args[2..]),
        "zcat" => cmd_zcat(&args[2..]),
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
