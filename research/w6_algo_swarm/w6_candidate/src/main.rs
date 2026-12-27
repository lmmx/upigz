#![forbid(unsafe_code)]
//! CLI harness for `upigz_w6_candidate` (matches W3/W5 `cg` / `bench` / `verify` interfaces).

use std::env;
use std::fs;
use std::hint::black_box;
use std::io;
use std::time::Instant;

use upigz_w6_candidate::base::adversarial_suite::{run_all, Outcome};
use upigz_w6_candidate::base::pad_input;
use upigz_w6_candidate::base::sha256::sha256_hex;
use upigz_w6_candidate::{
    decode_fresh_arm, decode_fresh_padded_arm, decode_stream_arm, decode_stream_padded_arm, Arm,
    W6StreamScratch,
};

fn usage() -> ! {
    eprintln!(
        "usage:\n  upigz_w6_candidate cg <none|stream|fresh> <arm> <path> <chunk_bytes> <threads>\n  upigz_w6_candidate bench <stream|fresh> <arm> <path> <chunk_bytes> <threads> <rounds>\n  upigz_w6_candidate verify <arm> <path> <chunk_bytes> <threads>\n  upigz_w6_candidate adv"
    );
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        usage();
    }
    match args[1].as_str() {
        "cg" => {
            if args.len() < 7 {
                usage();
            }
            let mode = args[2].as_str();
            let arm = Arm::parse(&args[3]).unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(2);
            });
            let path = &args[4];
            let cb: usize = args[5].parse().unwrap();
            let threads: usize = args[6].parse().unwrap();
            let data = fs::read(path).expect("read input");
            let padded = pad_input(&data);
            if mode == "none" {
                black_box(padded.len());
                return;
            }
            match mode {
                "stream" => {
                    let mut sc = W6StreamScratch::default();
                    let mut sink = io::sink();
                    let st = decode_stream_padded_arm(
                        arm,
                        &padded,
                        data.len(),
                        cb,
                        threads,
                        &mut sc,
                        &mut sink,
                    )
                    .expect("stream decode");
                    black_box(st.out_bytes);
                    black_box(st.crc32_last);
                }
                "fresh" => {
                    let (out, st) =
                        decode_fresh_padded_arm(arm, &padded, data.len(), cb, threads)
                            .expect("fresh decode");
                    black_box(out.len());
                    black_box(st.crc32_last);
                }
                _ => usage(),
            }
        }
        "bench" => {
            if args.len() < 8 {
                usage();
            }
            let mode = args[2].as_str();
            let arm = Arm::parse(&args[3]).unwrap();
            let path = &args[4];
            let cb: usize = args[5].parse().unwrap();
            let threads: usize = args[6].parse().unwrap();
            let rounds: usize = args[7].parse().unwrap();
            let data = fs::read(path).expect("read input");
            let padded = pad_input(&data);
            let mut sc = W6StreamScratch::default();
            let mut times_ms = Vec::with_capacity(rounds);
            let mut drop_times_ms = Vec::with_capacity(rounds);
            let mut last_st = None;
            for r in 0..=rounds {
                match mode {
                    "stream" => {
                        let mut sink = io::sink();
                        let t0 = Instant::now();
                        let st = decode_stream_padded_arm(
                            arm,
                            &padded,
                            data.len(),
                            cb,
                            threads,
                            &mut sc,
                            &mut sink,
                        )
                        .expect("stream decode");
                        let dt = t0.elapsed().as_secs_f64() * 1000.0;
                        black_box(st.crc32_last);
                        if r > 0 {
                            times_ms.push(dt);
                            drop_times_ms.push(dt);
                        }
                        last_st = Some(st);
                    }
                    "fresh" => {
                        let t0 = Instant::now();
                        let (out, st) =
                            decode_fresh_padded_arm(arm, &padded, data.len(), cb, threads)
                                .expect("fresh decode");
                        let dt_call = t0.elapsed().as_secs_f64() * 1000.0;
                        black_box(out.len());
                        drop(out);
                        let dt_drop = t0.elapsed().as_secs_f64() * 1000.0;
                        if r > 0 {
                            times_ms.push(dt_call);
                            drop_times_ms.push(dt_drop);
                        }
                        last_st = Some(st);
                    }
                    _ => usage(),
                }
            }
            times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
            drop_times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let med = times_ms[times_ms.len() / 2];
            let med_drop = drop_times_ms[drop_times_ms.len() / 2];
            let st = last_st.unwrap();
            let gbps = (st.out_bytes as f64) / (med * 1e6);
            println!(
                "arm={} mode={} t={} cb={} out={} med_ms={:.3} drop_ms={:.3} gbps={:.3} chunks={}/{} pal_b={} conc_b={} rf={} coll={} bail={}",
                arm.name(),
                mode,
                threads,
                cb,
                st.out_bytes,
                med,
                med_drop,
                gbps,
                st.chunks_kept,
                st.chunks_found,
                st.palette_bytes,
                st.concrete_bytes,
                st.ringfree_chunks,
                st.collisions,
                st.bailouts
            );
        }
        "verify" => {
            if args.len() < 6 {
                usage();
            }
            let arm = Arm::parse(&args[2]).unwrap();
            let path = &args[3];
            let cb: usize = args[4].parse().unwrap();
            let threads: usize = args[5].parse().unwrap();
            let data = fs::read(path).expect("read input");
            let (fresh_out, f_st) = decode_fresh_arm(arm, &data, cb, threads).expect("fresh");
            let mut stream_out = Vec::new();
            let mut sc = W6StreamScratch::default();
            let s_st = decode_stream_arm(arm, &data, cb, threads, &mut sc, &mut stream_out)
                .expect("stream");
            assert_eq!(fresh_out, stream_out, "fresh != stream");
            let h = sha256_hex(&fresh_out);
            println!(
                "VERIFY_OK arm={} t={} cb={} out={} sha256={} f_chunks={}/{} s_chunks={}/{} s_pal_b={} s_conc_b={} s_rf={} f_rf={} coll={} bail={}",
                arm.name(),
                threads,
                cb,
                fresh_out.len(),
                h,
                f_st.chunks_kept,
                f_st.chunks_found,
                s_st.chunks_kept,
                s_st.chunks_found,
                s_st.palette_bytes,
                s_st.concrete_bytes,
                s_st.ringfree_chunks,
                f_st.ringfree_chunks,
                s_st.collisions,
                s_st.bailouts
            );
        }
        "adv" => {
            let results = run_all();
            let mut pass = 0usize;
            let mut fail = 0usize;
            let mut panic_cnt = 0usize;
            let mut gap = 0usize;
            for r in &results {
                match r.outcome {
                    Outcome::Pass => pass += 1,
                    Outcome::Fail => {
                        fail += 1;
                        eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
                    }
                    Outcome::Panic => {
                        panic_cnt += 1;
                        eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
                    }
                    Outcome::KnownGap => gap += 1,
                }
            }
            println!(
                "ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
                results.len(),
                pass,
                fail,
                panic_cnt,
                gap
            );
            if fail > 0 || panic_cnt > 0 || gap > 0 {
                std::process::exit(1);
            }
        }
        _ => usage(),
    }
}
