#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use upigz_integration_candidate::adversarial_suite::{self, Outcome};
use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::gzip::parse_header;

use upigz_w5_highthread::pipeline::W5StreamScratch;
use upigz_w5_highthread::sha256::Sha256;
use upigz_w5_highthread::{decode_fresh_arm, decode_stream_arm, Arm};

struct CountingSink {
    bytes: u64,
    hasher: Option<Sha256>,
}

impl CountingSink {
    fn counting() -> Self {
        Self {
            bytes: 0,
            hasher: None,
        }
    }
    fn hashing() -> Self {
        Self {
            bytes: 0,
            hasher: Some(Sha256::default()),
        }
    }
    fn finish_hex(self) -> (u64, String) {
        let hex = self.hasher.map(|h| h.finalize_hex()).unwrap_or_default();
        (self.bytes, hex)
    }
}

impl Write for CountingSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.bytes += buf.len() as u64;
        if let Some(ref mut h) = self.hasher {
            h.update(buf);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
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

fn cmd_adv() -> Result<(), String> {
    let results = adversarial_suite::run_all();
    let total = results.len();
    let (mut pass, mut fail, mut panic_cnt, mut gap) = (0usize, 0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            Outcome::Pass => pass += 1,
            Outcome::Fail => {
                eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
                fail += 1;
            }
            Outcome::Panic => {
                eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
                panic_cnt += 1;
            }
            Outcome::KnownGap => {
                eprintln!("KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
                gap += 1;
            }
        }
    }
    println!(
        "ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
        total, pass, fail, panic_cnt, gap
    );
    if total != 545 || fail != 0 || panic_cnt != 0 || gap != 0 {
        return Err("adversarial suite failed".into());
    }
    Ok(())
}

fn cmd_invalid() -> Result<(), String> {
    let arms = [
        Arm::M3aW3Matched,
        Arm::M3aPlusL2,
        Arm::M3aPlus6a,
        Arm::M3aL26a,
        Arm::M3aL26aC0,
    ];
    let payload = b"RFC 1952 invalid-stream parity corpus with realistic patterns!\n".repeat(120);
    let opts = GzipOpts {
        fextra: Some(b"EX"),
        fname: Some(b"file.dat"),
        fcomment: Some(b"comment"),
        fhcrc: true,
        ..GzipOpts::default()
    };
    let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let good = wrap_gzip(&deflate, &payload, &opts);
    let hdr_end = parse_header(&good, 0).map_err(|e| e.to_string())?;

    let mut cases: Vec<(&str, Vec<u8>)> = Vec::new();
    cases.push(("empty", Vec::new()));
    cases.push(("trunc_1", good[..1].to_vec()));
    cases.push(("trunc_9", good[..9].to_vec()));
    cases.push(("trunc_hdr_m1", good[..hdr_end - 1].to_vec()));
    cases.push(("trunc_hdr_p1", good[..hdr_end + 1].to_vec()));
    cases.push(("trunc_body_end", good[..good.len() - 9].to_vec()));
    cases.push(("trunc_trailer_m4", good[..good.len() - 4].to_vec()));
    cases.push(("trunc_trailer_m1", good[..good.len() - 1].to_vec()));

    let mut bad_magic = good.clone();
    bad_magic[0] ^= 0xFF;
    cases.push(("bad_magic", bad_magic));

    let mut bad_cm = good.clone();
    bad_cm[2] = 9;
    cases.push(("bad_cm", bad_cm));

    let mut bad_flg = good.clone();
    bad_flg[3] |= 0x20;
    cases.push(("reserved_flg", bad_flg));

    let mut bad_fhcrc = good.clone();
    bad_fhcrc[hdr_end - 1] ^= 0x01;
    cases.push(("bad_fhcrc", bad_fhcrc));

    let mut bad_crc = good.clone();
    bad_crc[good.len() - 8] ^= 0x01;
    cases.push(("bad_crc", bad_crc));

    let mut bad_isize = good.clone();
    bad_isize[good.len() - 1] ^= 0x01;
    cases.push(("bad_isize", bad_isize));

    let mut spoof_isize = good.clone();
    let n = spoof_isize.len();
    spoof_isize[n - 4..n].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    cases.push(("spoofed_isize_4g", spoof_isize));

    let mut garb = good.clone();
    garb.extend_from_slice(b"trailing");
    cases.push(("trailing_garbage", garb));

    // Dynamic header with HLIT > 286 (287).
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(2, 2);
        bw.put_bits(30, 5); // hlit = 287
        bw.put_bits(0, 5);
        bw.put_bits(0, 4);
        bw.put_bits(0, 12);
        cases.push(("hlit_gt_286", wrap_gzip(&bw.finish(), b"", &GzipOpts::default())));
    }
    // Dynamic header with HDIST > 30 (31).
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(2, 2);
        bw.put_bits(0, 5);
        bw.put_bits(30, 5); // hdist = 31
        bw.put_bits(0, 4);
        bw.put_bits(0, 12);
        cases.push(("hdist_gt_30", wrap_gzip(&bw.finish(), b"", &GzipOpts::default())));
    }
    // Reserved DEFLATE block type 3.
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(3, 2);
        cases.push(("bad_block_type_3", wrap_gzip(&bw.finish(), b"", &GzipOpts::default())));
    }
    // Stored block with LEN != !NLEN.
    {
        let mut raw = vec![1u8, 0, 0, 0, 0];
        raw[0] = 1; // BFINAL=1, BTYPE=0
        raw[1..3].copy_from_slice(&4u16.to_le_bytes());
        raw[3..5].copy_from_slice(&4u16.to_le_bytes());
        cases.push(("stored_nlen_mismatch", wrap_gzip(&raw, b"", &GzipOpts::default())));
    }
    // Truncated stored block reading past data_len into IN_PAD.
    {
        let mut raw = vec![1u8, 0, 0, 0, 0, 0xAA, 0xBB];
        let len: u16 = 32;
        raw[1..3].copy_from_slice(&len.to_le_bytes());
        raw[3..5].copy_from_slice(&(!len).to_le_bytes());
        cases.push(("stored_trunc_into_pad", wrap_gzip(&raw, b"", &GzipOpts::default())));
    }

    let mut checks = 0usize;
    let mut failures = 0usize;
    for (name, data) in &cases {
        let padded = pad_input(data);
        for &arm in &arms {
            checks += 1;
            let rf = std::panic::catch_unwind(|| decode_fresh_arm(arm, &padded, data.len(), 4, 512));
            if !matches!(rf, Ok(Err(_))) {
                eprintln!("INVALID_FAIL fresh case={} arm={} res={:?}", name, arm.name(), rf.is_ok());
                failures += 1;
            }
            for &barrier in &[false, true] {
                checks += 1;
                let rs = std::panic::catch_unwind(|| {
                    let mut sink = CountingSink::counting();
                    decode_stream_arm(
                        arm,
                        &padded,
                        data.len(),
                        4,
                        512,
                        6,
                        barrier,
                        &mut sink,
                        &mut W5StreamScratch::default(),
                    )
                });
                if !matches!(rs, Ok(Err(_))) {
                    eprintln!(
                        "INVALID_FAIL stream barrier={} case={} arm={}",
                        barrier,
                        name,
                        arm.name()
                    );
                    failures += 1;
                }
            }
        }
    }
    println!(
        "INVALID_PARITY_SUMMARY cases={} checks={} failures={}",
        cases.len(),
        checks,
        failures
    );
    if failures != 0 {
        return Err("invalid parity failed".into());
    }
    Ok(())
}

fn cmd_spectest(count: usize) -> Result<(), String> {
    let arms = [
        Arm::M3aW3Matched,
        Arm::M3aPlusL2,
        Arm::M3aPlus6a,
        Arm::M3aL26a,
        Arm::M3aL26aC0,
    ];
    let mut seed = 0x5735_4854_434F_4D50u64;
    let mut short_lt32k = 0usize;
    let mut checks = 0usize;
    let mut failures = 0usize;

    for idx in 0..count {
        let kind = idx % 10;
        let (gz, want) = match kind {
            0 => {
                // Stored block (mix of <32K and >=32K).
                let len = if idx % 20 == 0 {
                    32768 + (xorshift64(&mut seed) as usize % 20000)
                } else {
                    (xorshift64(&mut seed) as usize % 4000).min(32767)
                };
                let mut raw = vec![0u8; len];
                for b in &mut raw {
                    *b = (xorshift64(&mut seed) & 0xFF) as u8;
                }
                let mut bw = BitWriter::new();
                bw.stored_block(true, &raw);
                (wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw)
            }
            1 => {
                // Overlapping matches dist 1..=16.
                let dist = 1 + (xorshift64(&mut seed) as usize % 16);
                let mut ops = Vec::new();
                for _ in 0..dist {
                    ops.push(Op::Lit((xorshift64(&mut seed) & 0x7F) as u8));
                }
                let reps = 20 + (xorshift64(&mut seed) as usize % 180);
                for _ in 0..reps {
                    let len = 3 + (xorshift64(&mut seed) as usize % 256);
                    ops.push(Op::Match(len, dist));
                }
                let raw = apply_ops(&[], &ops).map_err(|e| e.to_string())?;
                let mut bw = BitWriter::new();
                bw.fixed_block(true, &ops);
                (wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw)
            }
            2 => {
                // Multi-member concat with empty + short + compressed.
                let mut gz = Vec::new();
                let mut want = Vec::new();
                let parts = 2 + (xorshift64(&mut seed) as usize % 3);
                for p in 0..parts {
                    let raw = if p == 0 && idx % 3 == 0 {
                        Vec::new()
                    } else {
                        let len = 1 + (xorshift64(&mut seed) as usize % 12000);
                        (0..len)
                            .map(|j| ((xorshift64(&mut seed) as usize + j / 8) % 16) as u8 + b'a')
                            .collect()
                    };
                    let lvl = (xorshift64(&mut seed) % 10) as u8;
                    let d = miniz_oxide::deflate::compress_to_vec(&raw, lvl);
                    gz.extend_from_slice(&wrap_gzip(&d, &raw, &GzipOpts::default()));
                    want.extend_from_slice(&raw);
                }
                (gz, want)
            }
            3 => {
                // Stored block >= 32K followed by fixed block referencing across boundary.
                let slen = 32767 + (xorshift64(&mut seed) as usize % 1024);
                let mut raw = vec![0u8; slen];
                for b in &mut raw {
                    *b = (xorshift64(&mut seed) & 0x3F) as u8 + b'0';
                }
                let mut ops = Vec::new();
                ops.push(Op::Lit(b'!'));
                ops.push(Op::Match(100, 32768.min(slen)));
                ops.push(Op::Match(50, 7));
                let tail = apply_ops(&raw, &ops).map_err(|e| e.to_string())?;
                let mut bw = BitWriter::new();
                bw.stored_block(false, &raw);
                bw.fixed_block(true, &ops);
                raw.extend_from_slice(&tail);
                (wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw)
            }
            _ => {
                // Compressed at levels 0..=10 with variable length & compressibility.
                let lvl = (idx % 11) as u8;
                let len = if idx % 5 == 0 {
                    33000 + (xorshift64(&mut seed) as usize % 150_000)
                } else {
                    xorshift64(&mut seed) as usize % 32768
                };
                let alphabet = 2 + (xorshift64(&mut seed) as usize % 64);
                let mut raw = Vec::with_capacity(len);
                let mut run_b = b'a';
                for _ in 0..len {
                    if xorshift64(&mut seed) % 5 == 0 {
                        run_b = (xorshift64(&mut seed) as usize % alphabet) as u8;
                    }
                    raw.push(run_b);
                }
                let d = miniz_oxide::deflate::compress_to_vec(&raw, lvl);
                (wrap_gzip(&d, &raw, &GzipOpts::default()), raw)
            }
        };
        if want.len() < 32768 {
            short_lt32k += 1;
        }
        let padded = pad_input(&gz);
        let chunk_bytes = [512usize, 2048, 8192, 65536][idx % 4];
        let threads = [1usize, 2, 4][idx % 3];
        let cap = threads + 2;

        for &arm in &arms {
            checks += 1;
            match decode_fresh_arm(arm, &padded, gz.len(), threads, chunk_bytes) {
                Ok((out, _)) if out == want => {}
                Ok(_) => {
                    eprintln!("SPECTEST_MISMATCH fresh idx={idx} arm={}", arm.name());
                    failures += 1;
                }
                Err(e) => {
                    eprintln!("SPECTEST_ERR fresh idx={idx} arm={} err={e}", arm.name());
                    failures += 1;
                }
            }
            checks += 1;
            let mut sout = Vec::with_capacity(want.len());
            match decode_stream_arm(
                arm,
                &padded,
                gz.len(),
                threads,
                chunk_bytes,
                cap,
                idx % 2 == 1,
                &mut sout,
                &mut W5StreamScratch::default(),
            ) {
                Ok(_) if sout == want => {}
                Ok(_) => {
                    eprintln!("SPECTEST_MISMATCH stream idx={idx} arm={}", arm.name());
                    failures += 1;
                }
                Err(e) => {
                    eprintln!("SPECTEST_ERR stream idx={idx} arm={} err={e}", arm.name());
                    failures += 1;
                }
            }
        }
    }
    println!(
        "SPECTEST_SUMMARY streams={} short_lt32k={} checks={} failures={}",
        count, short_lt32k, checks, failures
    );
    if failures != 0 {
        return Err("spectest failed".into());
    }
    Ok(())
}

fn cmd_corpora(dir: &str) -> Result<(), String> {
    // 12 pinned calibration + held-out corpora matching MANIFEST.json.
    let entries: &[(&str, &str, u64, &str)] = &[
        ("wd-256", "wd-256.json.gz", 268385295, "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868"),
        ("wd-64", "wd-64.json.gz", 67098931, "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3"),
        ("source-small", "source-small.tar.gz", 860160, "93e65f82222e080ce27a05da72eb1509c7b76ae624063b59f460f8e3f1ebcbd5"),
        ("source-32", "source-32.tar.gz", 35891200, "0cdb8cf36a022aa666b163f685eb68d482fcbee71125feb54bd57c5d4660a0df"),
        ("binary-32", "binary-32.tar.gz", 33730560, "39f344e8196dc3b4faf212f26831b1031c41efbfcabaa470145ab673aaf1f848"),
        ("heldout-wd-tail", "heldout-wd-tail.json.gz", 67088724, "46b2513374f03c779ed03598e46b04697d8a419b575a75728e2ca3c3799b2c67"),
        ("heldout-docs", "heldout-docs.tar.gz", 33720320, "fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de"),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 25538560, "05ee8d520b8ab63549ccadd0761d7f4b80c97946d01f9ea817b952a3e763cc59"),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 33554432, "1e958f678d6cdcd1ee780351bec3aaa9c89af962a994a4f02458b6270fbed885"),
        ("heldout-small-1m", "heldout-small-1m.tar.gz", 1048576, "3d9ebfdafa184b17fc7c9070b45edf504e35926bc9e73c512869a5aa6285d51e"),
        ("heldout-multimember", "heldout-multimember.gz", 2097154, "c8e0ee0362b209efddc842e553434fc2d64ee51b77525e46d44f8461fb21b617"),
        ("heldout-stored", "heldout-stored.gz", 4194304, "84905207df40dfdf63d542f62e51744c911193dc514574dc35b980d0b19c7e77"),
    ];
    let arms = [
        Arm::M3aW3Matched,
        Arm::M3aPlusL2,
        Arm::M3aPlus6a,
        Arm::M3aL26a,
        Arm::M3aL26aC0,
    ];
    let chunk_bytes = 1024 * 1024;
    let mut checks = 0usize;
    let mut failures = 0usize;

    for &(name, file, want_len, want_sha) in entries {
        let path = Path::new(dir).join(file);
        let data = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let padded = pad_input(&data);
        for &arm in &arms {
            for &t in &[1usize, 2, 4] {
                checks += 1;
                match decode_fresh_arm(arm, &padded, data.len(), t, chunk_bytes) {
                    Ok((out, _)) => {
                        let mut h = Sha256::default();
                        h.update(&out);
                        let got_sha = h.finalize_hex();
                        if out.len() as u64 != want_len || got_sha != want_sha {
                            eprintln!("CORPORA_FAIL fresh {name} {} t={t}", arm.name());
                            failures += 1;
                        }
                    }
                    Err(e) => {
                        eprintln!("CORPORA_ERR fresh {name} {} t={t}: {e}", arm.name());
                        failures += 1;
                    }
                }
                checks += 1;
                let mut sink = CountingSink::hashing();
                match decode_stream_arm(
                    arm,
                    &padded,
                    data.len(),
                    t,
                    chunk_bytes,
                    t + 2,
                    false,
                    &mut sink,
                    &mut W5StreamScratch::default(),
                ) {
                    Ok(_) => {
                        let (got_len, got_sha) = sink.finish_hex();
                        if got_len != want_len || got_sha != want_sha {
                            eprintln!("CORPORA_FAIL stream {name} {} t={t}", arm.name());
                            failures += 1;
                        }
                    }
                    Err(e) => {
                        eprintln!("CORPORA_ERR stream {name} {} t={t}: {e}", arm.name());
                        failures += 1;
                    }
                }
            }
        }
        println!("CORPORA_OK {name} arms={} threads=1,2,4 modes=fresh,stream", arms.len());
    }
    println!(
        "CORPORA_SUMMARY corpora={} checks={} failures={}",
        entries.len(),
        checks,
        failures
    );
    if failures != 0 {
        return Err("corpora verification failed".into());
    }
    Ok(())
}

fn cmd_run(args: &[String], is_bench: bool) -> Result<(), String> {
    if args.len() < (if is_bench { 7 } else { 6 }) {
        return Err("usage: cg|bench <arm> <mode> <threads> <chunk_kib> <gz_path> <pipe|bar> [reps]".into());
    }
    let arm = Arm::parse(&args[0]).ok_or_else(|| format!("unknown arm: {}", args[0]))?;
    let mode = &args[1];
    let threads: usize = args[2].parse().map_err(|_| "bad threads")?;
    let chunk_bytes: usize = args[3].parse::<usize>().map_err(|_| "bad chunk_kib")? * 1024;
    let gz_path = &args[4];
    let barrier = match args[5].as_str() {
        "pipe" => false,
        "bar" => true,
        other => return Err(format!("bad sched flag: {other}")),
    };
    let reps: usize = if is_bench {
        args[6].parse().map_err(|_| "bad reps")?
    } else {
        1
    };
    let data = fs::read(gz_path).map_err(|e| format!("read {gz_path}: {e}"))?;
    let padded = pad_input(&data);
    let cap = threads + 2;

    if !is_bench {
        let stats = if mode == "stream" {
            let mut sink = CountingSink::counting();
            decode_stream_arm(
                arm,
                &padded,
                data.len(),
                threads,
                chunk_bytes,
                cap,
                barrier,
                &mut sink,
                &mut W5StreamScratch::default(),
            )
            .map_err(|e| e.to_string())?
        } else if mode == "fresh" {
            let (out, st) = decode_fresh_arm(arm, &padded, data.len(), threads, chunk_bytes)
                .map_err(|e| e.to_string())?;
            std::hint::black_box(out.len());
            st
        } else {
            return Err(format!("unknown mode: {mode}"));
        };
        println!(
            "CG_OK arm={} mode={} t={} chunk_kib={} sched={} out={} prefix={} tail={} tok={} extinct={} c0={} fp={} crc={:08x}",
            arm.name(),
            mode,
            threads,
            chunk_bytes / 1024,
            if barrier { "bar" } else { "pipe" },
            stats.out_bytes,
            stats.prefix_bytes,
            stats.tail_bytes,
            stats.tok_bytes,
            stats.extinct_chunks,
            stats.direct_c0_chunks,
            stats.fp_recoveries,
            stats.crc32_last
        );
        return Ok(());
    }

    let mut scratch = W5StreamScratch::default();
    for r in 0..reps {
        let t0 = Instant::now();
        let stats = if mode == "stream" {
            let mut sink = CountingSink::counting();
            decode_stream_arm(
                arm,
                &padded,
                data.len(),
                threads,
                chunk_bytes,
                cap,
                barrier,
                &mut sink,
                &mut scratch,
            )
            .map_err(|e| e.to_string())?
        } else if mode == "fresh" {
            let (out, st) = decode_fresh_arm(arm, &padded, data.len(), threads, chunk_bytes)
                .map_err(|e| e.to_string())?;
            std::hint::black_box(out.len());
            st
        } else {
            return Err(format!("unknown mode: {mode}"));
        };
        let ns = t0.elapsed().as_nanos();
        println!(
            "BENCH rep={} arm={} mode={} t={} chunk_kib={} sched={} ns={} out={} crc={:08x}",
            r,
            arm.name(),
            mode,
            threads,
            chunk_bytes / 1024,
            if barrier { "bar" } else { "pipe" },
            ns,
            stats.out_bytes,
            stats.crc32_last
        );
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_w5_highthread <adv|invalid|spectest N|corpora DIR|cg ...|bench ...>");
        std::process::exit(2);
    }
    let res = match args[1].as_str() {
        "adv" => cmd_adv(),
        "invalid" => cmd_invalid(),
        "spectest" => {
            let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
            cmd_spectest(n)
        }
        "corpora" => {
            let dir = args
                .get(2)
                .cloned()
                .or_else(|| env::var("UPIGZ_CORPORA").ok())
                .unwrap_or_default();
            if dir.is_empty() {
                Err("missing corpora dir (arg or UPIGZ_CORPORA)".into())
            } else {
                cmd_corpora(&dir)
            }
        }
        "cg" => cmd_run(&args[2..], false),
        "bench" => cmd_run(&args[2..], true),
        other => Err(format!("unknown subcommand: {other}")),
    };
    if let Err(e) = res {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
