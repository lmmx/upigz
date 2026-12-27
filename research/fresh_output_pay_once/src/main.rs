#![forbid(unsafe_code)]
//! CLI harness for fresh-output pay-once census, Cachegrind, `strace`, parity,
//! and isolated single-call measurements (strictly separating fresh vs streaming).

use std::env;
use std::fs;
use std::hint::black_box;
use std::io::Sink;
use std::time::Instant;

use upigz_fresh_pay_once::census::{fnv1a_64, run_w3_fresh_census};
use upigz_fresh_pay_once::proc_metrics::{delta_snap, read_proc_snap};
use upigz_w5_candidate::{pad_input, run_fresh, run_stream, Arm, CandidatePools};

fn print_census_json(rep: &upigz_fresh_pay_once::census::CensusReport) {
    println!(
        "{{\"corpus\":{:?},\"threads\":{},\"chunk_bytes\":{},\"gz_bytes\":{},\"out_bytes\":{},\
         \"members\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\
         \"crc32_last\":{},\"out_hash_fnv\":{},\
         \"ring_alloc_zero_bytes\":{},\"phi_alloc_zero_bytes\":{},\
         \"tok_lits_live_bytes\":{},\"tok_cmds_live_bytes\":{},\"tok_live_bytes\":{},\
         \"tok_lits_cap_bytes\":{},\"tok_cmds_cap_bytes\":{},\"tok_cap_bytes\":{},\
         \"tok_discarded_fp_cap_bytes\":{},\"tok_vec_realloc_copy_est_bytes\":{},\
         \"tok_mmap_regions_ge128k\":{},\"tok_mmap_bytes_ge128k\":{},\
         \"chunk0_out_bytes\":{},\"chunk0_tok_live_bytes\":{},\"chunk0_tok_cap_bytes\":{},\
         \"windows_alloc_bytes\":{},\"out_calloc_demand_zero_bytes\":{},\
         \"out_eager_zero_bytes\":{},\"out_realloc_copy_bytes\":{},\"out_pages_4k\":{},\
         \"thread_scopes_spawned\":{},\
         \"finder_ms\":{:.3},\"finder_minflt\":{},\
         \"pass1_ms\":{:.3},\"pass1_minflt\":{},\"pass1_worker_sum_ms\":{:.3},\"pass1_worker_max_ms\":{:.3},\
         \"chain_fp_ms\":{:.3},\"chain_fp_minflt\":{},\
         \"out_alloc_ms\":{:.3},\"out_alloc_minflt\":{},\
         \"window_map_ms\":{:.3},\"window_map_minflt\":{},\
         \"pass2_ms\":{:.3},\"pass2_minflt\":{},\"pass2_worker_sum_ms\":{:.3},\"pass2_worker_max_ms\":{:.3},\
         \"crc_trailer_ms\":{:.3},\"drop_intermediates_ms\":{:.3},\
         \"call_total_ms\":{:.3},\"call_total_minflt\":{},\
         \"call_vol_ctxsw\":{},\"call_nonvol_ctxsw\":{},\
         \"caller_drop_out_ms\":{:.3},\"drop_inc_total_ms\":{:.3},\
         \"rss_before_kib\":{},\"rss_peak_inside_call_kib\":{},\
         \"rss_after_call_kib\":{},\"rss_after_drop_kib\":{},\"hwm_after_call_kib\":{}}}",
        rep.corpus,
        rep.threads,
        rep.chunk_bytes,
        rep.gz_bytes,
        rep.out_bytes,
        rep.members,
        rep.chunks_found,
        rep.chunks_kept,
        rep.fp_recoveries,
        rep.crc32_last,
        rep.out_hash_fnv,
        rep.ring_alloc_zero_bytes,
        rep.phi_alloc_zero_bytes,
        rep.tok_lits_live_bytes,
        rep.tok_cmds_live_bytes,
        rep.tok_live_bytes,
        rep.tok_lits_cap_bytes,
        rep.tok_cmds_cap_bytes,
        rep.tok_cap_bytes,
        rep.tok_discarded_fp_cap_bytes,
        rep.tok_vec_realloc_copy_est_bytes,
        rep.tok_mmap_regions_ge128k,
        rep.tok_mmap_bytes_ge128k,
        rep.chunk0_out_bytes,
        rep.chunk0_tok_live_bytes,
        rep.chunk0_tok_cap_bytes,
        rep.windows_alloc_bytes,
        rep.out_calloc_demand_zero_bytes,
        rep.out_eager_zero_bytes,
        rep.out_realloc_copy_bytes,
        rep.out_pages_4k,
        rep.thread_scopes_spawned,
        rep.finder_ms,
        rep.finder_minflt,
        rep.pass1_ms,
        rep.pass1_minflt,
        rep.pass1_worker_sum_ms,
        rep.pass1_worker_max_ms,
        rep.chain_fp_ms,
        rep.chain_fp_minflt,
        rep.out_alloc_ms,
        rep.out_alloc_minflt,
        rep.window_map_ms,
        rep.window_map_minflt,
        rep.pass2_ms,
        rep.pass2_minflt,
        rep.pass2_worker_sum_ms,
        rep.pass2_worker_max_ms,
        rep.crc_trailer_ms,
        rep.drop_intermediates_ms,
        rep.call_total_ms,
        rep.call_total_minflt,
        rep.call_vol_ctxsw,
        rep.call_nonvol_ctxsw,
        rep.caller_drop_out_ms,
        rep.drop_inc_total_ms,
        rep.rss_before_kib,
        rep.rss_peak_inside_call_kib,
        rep.rss_after_call_kib,
        rep.rss_after_drop_kib,
        rep.hwm_after_call_kib,
    );
}

fn parse_arm(name: &str) -> Arm {
    Arm::parse(name).unwrap_or_else(|| {
        eprintln!("unknown arm: {name}");
        std::process::exit(2);
    })
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_fresh_pay_once <census|single|cg> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "census" => {
            // census <corpus_name> <path> <threads> <chunk_bytes>
            let corpus = &args[2];
            let path = &args[3];
            let threads: usize = args[4].parse().unwrap();
            let chunk_bytes: usize = args[5].parse().unwrap();
            let raw = fs::read(path).expect("read corpus");
            let padded = pad_input(&raw);
            let data_len = raw.len();
            drop(raw);

            let (out, mut rep) =
                run_w3_fresh_census(corpus, &padded, data_len, threads, chunk_bytes)
                    .expect("census decode failed");
            let t_drop = Instant::now();
            drop(black_box(out));
            rep.caller_drop_out_ms = t_drop.elapsed().as_secs_f64() * 1000.0;
            rep.drop_inc_total_ms = rep.call_total_ms + rep.caller_drop_out_ms;
            rep.rss_after_drop_kib = read_proc_snap().vm_rss_kib;
            print_census_json(&rep);
        }
        "single" => {
            // single <arm> <fresh|stream> <path> <threads> <chunk_bytes>
            let arm_name = &args[2];
            let mode = &args[3];
            let path = &args[4];
            let threads: usize = args[5].parse().unwrap();
            let chunk_bytes: usize = args[6].parse().unwrap();
            let raw = fs::read(path).expect("read corpus");
            let padded = pad_input(&raw);
            let data_len = raw.len();
            drop(raw);

            let arm = parse_arm(arm_name);
            if mode == "fresh" {
                let s0 = read_proc_snap();
                let t0 = Instant::now();
                let (out, n) =
                    run_fresh(arm, &padded, data_len, threads, chunk_bytes).expect("fresh decode");
                let call_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let s1 = read_proc_snap();
                let d_call = delta_snap(s0, s1);
                let hash = fnv1a_64(&out);
                let t_drop = Instant::now();
                drop(black_box(out));
                let drop_ms = t_drop.elapsed().as_secs_f64() * 1000.0;
                let s2 = read_proc_snap();
                let d_drop = delta_snap(s1, s2);
                println!(
                    "{{\"arm\":{:?},\"mode\":\"fresh\",\"threads\":{},\"chunk_bytes\":{},\
                     \"gz_bytes\":{},\"out_bytes\":{},\"fnv\":{},\
                     \"call_ms\":{:.3},\"drop_ms\":{:.3},\"drop_inc_ms\":{:.3},\
                     \"call_minflt\":{},\"call_utime_ticks\":{},\"call_stime_ticks\":{},\
                     \"drop_stime_ticks\":{},\"call_vol_ctxsw\":{},\"call_nonvol_ctxsw\":{},\
                     \"rss_before_kib\":{},\"rss_after_call_kib\":{},\"hwm_after_call_kib\":{},\
                     \"rss_after_drop_kib\":{}}}",
                    arm_name,
                    threads,
                    chunk_bytes,
                    data_len,
                    n,
                    hash,
                    call_ms,
                    drop_ms,
                    call_ms + drop_ms,
                    d_call.minflt,
                    d_call.utime_ticks,
                    d_call.stime_ticks,
                    d_drop.stime_ticks,
                    d_call.vol_ctxsw,
                    d_call.nonvol_ctxsw,
                    s0.vm_rss_kib,
                    s1.vm_rss_kib,
                    s1.vm_hwm_kib,
                    s2.vm_rss_kib,
                );
            } else if mode == "stream" {
                // Warm scratch once (separate streaming boundary: reused bounded scratch).
                let mut pools = CandidatePools::default();
                let mut sink: Sink = std::io::sink();
                let _ = run_stream(arm, &padded, data_len, threads, chunk_bytes, &mut sink, &mut pools)
                    .expect("stream warmup");
                let s0 = read_proc_snap();
                let t0 = Instant::now();
                let n = run_stream(arm, &padded, data_len, threads, chunk_bytes, &mut sink, &mut pools)
                    .expect("stream decode");
                let call_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let s1 = read_proc_snap();
                let d_call = delta_snap(s0, s1);
                println!(
                    "{{\"arm\":{:?},\"mode\":\"stream_reused\",\"threads\":{},\"chunk_bytes\":{},\
                     \"gz_bytes\":{},\"out_bytes\":{},\"call_ms\":{:.3},\"drop_ms\":0.000,\
                     \"drop_inc_ms\":{:.3},\"call_minflt\":{},\"call_utime_ticks\":{},\
                     \"call_stime_ticks\":{},\"rss_before_kib\":{},\"rss_after_call_kib\":{},\
                     \"hwm_after_call_kib\":{}}}",
                    arm_name,
                    threads,
                    chunk_bytes,
                    data_len,
                    n,
                    call_ms,
                    call_ms,
                    d_call.minflt,
                    d_call.utime_ticks,
                    d_call.stime_ticks,
                    s0.vm_rss_kib,
                    s1.vm_rss_kib,
                    s1.vm_hwm_kib,
                );
            } else {
                eprintln!("unknown mode: {mode}");
                std::process::exit(2);
            }
        }
        "cg" => {
            // cg <arm|none> <fresh|stream> <path> <threads> <chunk_bytes>
            let arm_name = &args[2];
            let mode = &args[3];
            let path = &args[4];
            let threads: usize = args[5].parse().unwrap();
            let chunk_bytes: usize = args[6].parse().unwrap();
            let raw = fs::read(path).expect("read corpus");
            let padded = pad_input(&raw);
            let data_len = raw.len();
            drop(raw);
            if arm_name == "none" {
                black_box(&padded);
                println!("none {}", data_len);
                return;
            }
            let arm = parse_arm(arm_name);
            if mode == "fresh" {
                let (out, n) =
                    run_fresh(arm, &padded, data_len, threads, chunk_bytes).expect("cg fresh");
                black_box(&out);
                println!("fresh {} {}", arm_name, n);
            } else {
                let mut pools = CandidatePools::default();
                let mut sink = std::io::sink();
                let n = run_stream(arm, &padded, data_len, threads, chunk_bytes, &mut sink, &mut pools)
                    .expect("cg stream");
                println!("stream {} {}", arm_name, n);
            }
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
