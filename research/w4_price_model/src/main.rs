#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::time::Instant;
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m1::m1_lin::{self, StreamScratch as M1OrigScratch};
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::{self, M3aStreamScratch, RewindSize};
use upigz_w4_price_model::bypass::{self, BypassScratch};
use upigz_w4_price_model::census;
use upigz_w4_price_model::direct_u8::{self, DirectStreamScratch};
use upigz_w4_price_model::probes;
use upigz_w4_price_model::scheduler::{
    decode_fresh_matched, decode_stream_matched, ArmScratch, M0Arm, M1Arm, M3aArm, SchedMode,
};
use upigz_w4_price_model::verify;
use upigz_w4_price_model::CountingSink;

fn parse_sched(s: &str) -> Option<SchedMode> {
    match s {
        "barrier" => Some(SchedMode::Barrier),
        "pipelined_t" => Some(SchedMode::PipelinedT),
        "pipelined_t_plus_1" => Some(SchedMode::PipelinedTPlus1),
        _ => None,
    }
}

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn shuffle<T>(slice: &mut [T], seed: &mut u64) {
    let n = slice.len();
    for i in (1..n).rev() {
        let j = (xorshift64(seed) as usize) % (i + 1);
        slice.swap(i, j);
    }
}

fn chunk_bytes_for(name: &str) -> usize {
    if name.contains("wd") || name.contains("logs") {
        1024 * 1024
    } else if name.contains("source") || name.contains("small") || name.contains("multimember") {
        64 * 1024
    } else {
        256 * 1024
    }
}

fn run_bench_one(
    mode: &str,
    sched: &str,
    arm: &str,
    threads: usize,
    chunk_bytes: usize,
    gz_path: &str,
) -> Result<(), &'static str> {
    let raw = fs::read(gz_path).map_err(|_| "read failed")?;
    let padded = pad_input(&raw);
    if mode == "none" {
        println!("{{\"mode\":\"none\",\"gz_bytes\":{}}}", raw.len());
        return Ok(());
    }
    let cap = threads.max(1) + 2;
    let out_bytes: u64;
    let crc: u32;
    match (mode, sched, arm) {
        ("fresh", _, "direct_u8") => {
            let (o, st) = direct_u8::decode_fresh_padded(&padded, raw.len())?;
            out_bytes = o.len() as u64;
            crc = st.crc32_last;
        }
        ("stream", _, "direct_u8") => {
            let mut sc = DirectStreamScratch::default();
            let mut sink = CountingSink(0);
            let st = direct_u8::decode_stream_padded(&padded, raw.len(), &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        ("fresh", _, "direct_chunk0_bypass") => {
            let (o, st) = bypass::decode_fresh_bypass_with_threshold(&padded, raw.len(), threads, chunk_bytes, 0)?;
            out_bytes = o.len() as u64;
            crc = st.crc32_last;
        }
        ("stream", _, "direct_chunk0_bypass") => {
            let mut sc = BypassScratch::default();
            let mut sink = CountingSink(0);
            let st = bypass::decode_stream_bypass_with_threshold(&padded, raw.len(), threads, chunk_bytes, cap, 0, &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        ("stream", "orig", "m3a_lin_composed") => {
            let mut sc = M3aStreamScratch::default();
            let mut sink = CountingSink(0);
            let st = m3a::decode_stream_padded_composed_with_scratch(&padded, raw.len(), threads, chunk_bytes, cap, RewindSize::R192K, &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        ("stream", "orig", "m1_lin_composed") => {
            let mut sc = M1OrigScratch::default();
            let mut sink = CountingSink(0);
            let st = m1_lin::decode_stream_padded_with_scratch(&padded, raw.len(), threads, chunk_bytes, cap, &mut sink, &mut sc)?;
            out_bytes = st.total_out_bytes;
            crc = 0;
        }
        ("stream", "orig", "m0_branchless_composed") => {
            let mut sc = M0StreamScratch::default();
            let mut sink = CountingSink(0);
            let st = m0_e2e::decode_stream_padded(&padded, raw.len(), threads, chunk_bytes, cap, ResolveMode::BranchlessComposed, &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        ("fresh", _, "m3a_lin_composed") => {
            let (o, st) = decode_fresh_matched::<M3aArm>(&padded, raw.len(), threads, chunk_bytes)?;
            out_bytes = o.len() as u64;
            crc = st.crc32_last;
        }
        ("fresh", _, "m1_lin_composed") => {
            let (o, st) = decode_fresh_matched::<M1Arm>(&padded, raw.len(), threads, chunk_bytes)?;
            out_bytes = o.len() as u64;
            crc = st.crc32_last;
        }
        ("fresh", _, "m0_branchless_composed") => {
            let (o, st) = decode_fresh_matched::<M0Arm>(&padded, raw.len(), threads, chunk_bytes)?;
            out_bytes = o.len() as u64;
            crc = st.crc32_last;
        }
        ("stream", sm, "m3a_lin_composed") => {
            let m = parse_sched(sm).ok_or("unknown scheduler")?;
            let mut sc = ArmScratch::<M3aArm>::default();
            let mut sink = CountingSink(0);
            let st = decode_stream_matched::<M3aArm>(m, &padded, raw.len(), threads, chunk_bytes, cap, &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        ("stream", sm, "m1_lin_composed") => {
            let m = parse_sched(sm).ok_or("unknown scheduler")?;
            let mut sc = ArmScratch::<M1Arm>::default();
            let mut sink = CountingSink(0);
            let st = decode_stream_matched::<M1Arm>(m, &padded, raw.len(), threads, chunk_bytes, cap, &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        ("stream", sm, "m0_branchless_composed") => {
            let m = parse_sched(sm).ok_or("unknown scheduler")?;
            let mut sc = ArmScratch::<M0Arm>::default();
            let mut sink = CountingSink(0);
            let st = decode_stream_matched::<M0Arm>(m, &padded, raw.len(), threads, chunk_bytes, cap, &mut sink, &mut sc)?;
            out_bytes = st.out_bytes;
            crc = st.crc32_last;
        }
        _ => return Err("unsupported mode/scheduler/arm combo"),
    }
    println!(
        "{{\"mode\":\"{mode}\",\"sched\":\"{sched}\",\"arm\":\"{arm}\",\"threads\":{threads},\"out_bytes\":{out_bytes},\"crc\":{crc}}}"
    );
    Ok(())
}

fn run_bench_ab(corpora_dir: &Path, rounds: usize) -> Result<(), String> {
    let manifest = fs::read_to_string(corpora_dir.join("MANIFEST.json"))
        .map_err(|e| format!("read manifest: {e}"))?;
    // Selected representative calibration + heldout corpora for matched-scheduler ablation
    let targets = [
        ("wd-64", "wd-64.json.gz"),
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
    let _ = manifest;

    println!("mode,corpus,threads,round,chunk_bytes,sched,arm,out_bytes,dec_ms,drop_ms,tot_ms");
    let mut seed = 0x2026_1226_CAFE_1234u64;

    // 1. Streaming ablation matrix (barrier vs pipelined_t vs pipelined_t_plus_1 vs orig)
    let stream_combos: Vec<(&str, &str)> = vec![
        ("none", "direct_u8"),
        ("pipelined_t", "direct_chunk0_bypass"),
        ("barrier", "m3a_lin_composed"),
        ("barrier", "m1_lin_composed"),
        ("barrier", "m0_branchless_composed"),
        ("pipelined_t", "m3a_lin_composed"),
        ("pipelined_t", "m1_lin_composed"),
        ("pipelined_t", "m0_branchless_composed"),
        ("pipelined_t_plus_1", "m3a_lin_composed"),
        ("pipelined_t_plus_1", "m1_lin_composed"),
        ("pipelined_t_plus_1", "m0_branchless_composed"),
        ("orig", "m3a_lin_composed"),
    ];
    let fresh_combos: Vec<(&str, &str)> = vec![
        ("none", "direct_u8"),
        ("barrier", "direct_chunk0_bypass"),
        ("barrier", "m3a_lin_composed"),
        ("barrier", "m1_lin_composed"),
        ("barrier", "m0_branchless_composed"),
    ];

    for &(cname, fname) in &targets {
        let gz = fs::read(corpora_dir.join(fname)).map_err(|e| format!("read {fname}: {e}"))?;
        let padded = pad_input(&gz);
        let cb = chunk_bytes_for(cname);
        for &t in &[1usize, 2, 4] {
            let cap = t + 2;
            // Reusable warmed scratch pools per (corpus, threads)
            let mut sc_dir = DirectStreamScratch::default();
            let mut sc_byp = BypassScratch::default();
            let mut sc_m3a_b = ArmScratch::<M3aArm>::default();
            let mut sc_m1_b = ArmScratch::<M1Arm>::default();
            let mut sc_m0_b = ArmScratch::<M0Arm>::default();
            let mut sc_m3a_p = ArmScratch::<M3aArm>::default();
            let mut sc_m1_p = ArmScratch::<M1Arm>::default();
            let mut sc_m0_p = ArmScratch::<M0Arm>::default();
            let mut sc_m3a_p1 = ArmScratch::<M3aArm>::default();
            let mut sc_m1_p1 = ArmScratch::<M1Arm>::default();
            let mut sc_m0_p1 = ArmScratch::<M0Arm>::default();
            let mut sc_m3a_orig = M3aStreamScratch::default();

            for r in 0..rounds {
                let mut order = stream_combos.clone();
                shuffle(&mut order, &mut seed);
                for (sched, arm) in order {
                    let mut sink = CountingSink(0);
                    let t0 = Instant::now();
                    let out_b = match (sched, arm) {
                        ("none", "direct_u8") => {
                            direct_u8::decode_stream_padded(&padded, gz.len(), &mut sink, &mut sc_dir)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t", "direct_chunk0_bypass") => {
                            bypass::decode_stream_bypass_with_threshold(&padded, gz.len(), t, cb, cap, 0, &mut sink, &mut sc_byp)
                                .map(|s| s.out_bytes)
                        }
                        ("barrier", "m3a_lin_composed") => {
                            decode_stream_matched::<M3aArm>(SchedMode::Barrier, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m3a_b)
                                .map(|s| s.out_bytes)
                        }
                        ("barrier", "m1_lin_composed") => {
                            decode_stream_matched::<M1Arm>(SchedMode::Barrier, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m1_b)
                                .map(|s| s.out_bytes)
                        }
                        ("barrier", "m0_branchless_composed") => {
                            decode_stream_matched::<M0Arm>(SchedMode::Barrier, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m0_b)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t", "m3a_lin_composed") => {
                            decode_stream_matched::<M3aArm>(SchedMode::PipelinedT, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m3a_p)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t", "m1_lin_composed") => {
                            decode_stream_matched::<M1Arm>(SchedMode::PipelinedT, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m1_p)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t", "m0_branchless_composed") => {
                            decode_stream_matched::<M0Arm>(SchedMode::PipelinedT, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m0_p)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t_plus_1", "m3a_lin_composed") => {
                            decode_stream_matched::<M3aArm>(SchedMode::PipelinedTPlus1, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m3a_p1)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t_plus_1", "m1_lin_composed") => {
                            decode_stream_matched::<M1Arm>(SchedMode::PipelinedTPlus1, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m1_p1)
                                .map(|s| s.out_bytes)
                        }
                        ("pipelined_t_plus_1", "m0_branchless_composed") => {
                            decode_stream_matched::<M0Arm>(SchedMode::PipelinedTPlus1, &padded, gz.len(), t, cb, cap, &mut sink, &mut sc_m0_p1)
                                .map(|s| s.out_bytes)
                        }
                        ("orig", "m3a_lin_composed") => {
                            m3a::decode_stream_padded_composed_with_scratch(&padded, gz.len(), t, cb, cap, RewindSize::R192K, &mut sink, &mut sc_m3a_orig)
                                .map(|s| s.out_bytes)
                        }
                        _ => unreachable!(),
                    }
                    .map_err(|e| format!("{cname} t={t} {sched}/{arm}: {e}"))?;
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    println!("stream,{cname},{t},{r},{cb},{sched},{arm},{out_b},{dec_ms:.4},0.0000,{dec_ms:.4}");
                }
            }

            // Fresh ablation (strict `t` threads, call-only vs drop-included)
            for r in 0..rounds {
                let mut order = fresh_combos.clone();
                shuffle(&mut order, &mut seed);
                for (sched, arm) in order {
                    let t0 = Instant::now();
                    let buf = match (sched, arm) {
                        ("none", "direct_u8") => direct_u8::decode_fresh_padded(&padded, gz.len()).map(|(v, _)| v),
                        ("barrier", "direct_chunk0_bypass") => {
                            bypass::decode_fresh_bypass_with_threshold(&padded, gz.len(), t, cb, 0).map(|(v, _)| v)
                        }
                        ("barrier", "m3a_lin_composed") => decode_fresh_matched::<M3aArm>(&padded, gz.len(), t, cb).map(|(v, _)| v),
                        ("barrier", "m1_lin_composed") => decode_fresh_matched::<M1Arm>(&padded, gz.len(), t, cb).map(|(v, _)| v),
                        ("barrier", "m0_branchless_composed") => decode_fresh_matched::<M0Arm>(&padded, gz.len(), t, cb).map(|(v, _)| v),
                        _ => unreachable!(),
                    }
                    .map_err(|e| format!("fresh {cname} t={t} {sched}/{arm}: {e}"))?;
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let out_b = buf.len();
                    let td = Instant::now();
                    drop(buf);
                    let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                    let tot_ms = dec_ms + drop_ms;
                    println!("fresh,{cname},{t},{r},{cb},{sched},{arm},{out_b},{dec_ms:.4},{drop_ms:.4},{tot_ms:.4}");
                }
            }
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_w4_price_model <census|probe|bench-direct|verify|bench-one|bench-ab> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "census" => {
            let chunk_bytes: usize = args.get(3).map(|s| s.parse().expect("bad chunk_bytes")).unwrap_or(1024 * 1024);
            let raw = fs::read(&args[2]).expect("read gz");
            match census::analyze_gzip(&raw, chunk_bytes) {
                Ok(c) => println!("{}", c.to_json()),
                Err(e) => {
                    eprintln!("census error: {e}");
                    std::process::exit(1);
                }
            }
        }
        "probe" => match probes::run_probe(&args[2], &args[3]) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("probe error: {e}");
                std::process::exit(1);
            }
        },
        "bench-direct" => {
            let mode = args[2].as_str();
            let raw = fs::read(&args[3]).expect("read gz");
            let padded = pad_input(&raw);
            match mode {
                "none" => println!("{{\"mode\":\"none\",\"gz_bytes\":{}}}", raw.len()),
                "fresh" => {
                    let (out, st) = direct_u8::decode_fresh_padded(&padded, raw.len()).expect("fresh");
                    println!(
                        "{{\"mode\":\"fresh\",\"out_bytes\":{},\"crc\":{},\"exact_hint\":{},\"fallback\":{}}}",
                        out.len(), st.crc32_last, st.exact_hint_used, st.fallback_used
                    );
                }
                "stream" => {
                    let mut sc = DirectStreamScratch::default();
                    let mut sink = CountingSink(0);
                    let st = direct_u8::decode_stream_padded(&padded, raw.len(), &mut sink, &mut sc).expect("stream");
                    println!(
                        "{{\"mode\":\"stream\",\"out_bytes\":{},\"crc\":{},\"blocks\":{}}}",
                        st.out_bytes, st.crc32_last, st.blocks
                    );
                }
                _ => std::process::exit(2),
            }
        }
        "verify" => {
            let corpora = Path::new(&args[2]);
            let sp_n: usize = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(1000);
            verify::check_adversarial_545().expect("adv 545");
            verify::check_invalid_streams_parity().expect("invalid parity");
            verify::check_spectest(sp_n).expect("spectest");
            verify::check_all_corpora(corpora).expect("corpora");
        }
        "bench-one" => {
            if args.len() < 8 {
                eprintln!("usage: bench-one <mode> <sched> <arm> <threads> <chunk_bytes> <gz_path>");
                std::process::exit(2);
            }
            let t: usize = args[5].parse().unwrap();
            let cb: usize = args[6].parse().unwrap();
            run_bench_one(&args[2], &args[3], &args[4], t, cb, &args[7]).expect("bench-one");
        }
        "bench-ab" => {
            let corpora = Path::new(&args[2]);
            let rounds: usize = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(6);
            run_bench_ab(corpora, rounds).expect("bench-ab");
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
