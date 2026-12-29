#![forbid(unsafe_code)]
//! CLI harness for fresh-output pay-once census, Cachegrind, `strace`, parity,
//! paired shuffled A/B, and isolated single-call measurements (strictly separating fresh vs streaming).

use std::env;
use std::fs;
use std::hint::black_box;
use std::io::Sink;
use std::time::Instant;

use upigz_fresh_pay_once::census::{fnv1a_64, run_w3_fresh_census};
use upigz_fresh_pay_once::pay_once::{decode_fresh_pay_once_stats, PayOnceStats};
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

fn run_fresh_any(
    arm_name: &str,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64, Option<PayOnceStats>), &'static str> {
    if arm_name == "pay_once_fresh" {
        let (out, st) = decode_fresh_pay_once_stats(padded, data_len, threads, chunk_bytes)?;
        let n = st.out_bytes;
        Ok((out, n, Some(st)))
    } else {
        let arm = parse_arm(arm_name);
        let (out, n) = run_fresh(arm, padded, data_len, threads, chunk_bytes)?;
        Ok((out, n, None))
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_fresh_pay_once <census|single|cg|paired|parity> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "census" => {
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
            let arm_name = &args[2];
            let mode = &args[3];
            let path = &args[4];
            let threads: usize = args[5].parse().unwrap();
            let chunk_bytes: usize = args[6].parse().unwrap();
            let raw = fs::read(path).expect("read corpus");
            let padded = pad_input(&raw);
            let data_len = raw.len();
            drop(raw);

            if mode == "fresh" {
                let s0 = read_proc_snap();
                let t0 = Instant::now();
                let (out, n, po_st) = run_fresh_any(arm_name, &padded, data_len, threads, chunk_bytes)
                    .expect("fresh decode");
                let call_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let s1 = read_proc_snap();
                let d_call = delta_snap(s0, s1);
                let hash = fnv1a_64(&out);
                let t_drop = Instant::now();
                drop(black_box(out));
                let drop_ms = t_drop.elapsed().as_secs_f64() * 1000.0;
                let s2 = read_proc_snap();
                let d_drop = delta_snap(s1, s2);
                let extra = if let Some(st) = po_st {
                    format!(
                        ",\"po_path\":{:?},\"po_members\":{},\"po_chunks_found\":{},\
                         \"po_chunks_kept\":{},\"po_fp_recoveries\":{},\"po_spills\":{},\
                         \"po_eff_cb\":{},\"po_cap\":{},\"po_front_direct_bytes\":{}",
                        st.path,
                        st.members,
                        st.chunks_found,
                        st.chunks_kept,
                        st.fp_recoveries,
                        st.spills,
                        st.eff_cb,
                        st.cap,
                        st.front_direct_bytes,
                    )
                } else {
                    String::new()
                };
                println!(
                    "{{\"arm\":{:?},\"mode\":\"fresh\",\"threads\":{},\"chunk_bytes\":{},\
                     \"gz_bytes\":{},\"out_bytes\":{},\"fnv\":{},\
                     \"call_ms\":{:.3},\"drop_ms\":{:.3},\"drop_inc_ms\":{:.3},\
                     \"call_minflt\":{},\"call_utime_ticks\":{},\"call_stime_ticks\":{},\
                     \"drop_stime_ticks\":{},\"call_vol_ctxsw\":{},\"call_nonvol_ctxsw\":{},\
                     \"rss_before_kib\":{},\"rss_after_call_kib\":{},\"hwm_after_call_kib\":{},\
                     \"rss_after_drop_kib\":{}{}}}",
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
                    extra,
                );
            } else if mode == "stream" {
                if arm_name == "pay_once_fresh" {
                    eprintln!("pay_once_fresh is fresh-output only; keep streaming strictly separate");
                    std::process::exit(2);
                }
                let arm = parse_arm(arm_name);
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
            if mode == "fresh" {
                let (out, n, _) =
                    run_fresh_any(arm_name, &padded, data_len, threads, chunk_bytes)
                        .expect("cg fresh");
                black_box(&out);
                println!("fresh {} {}", arm_name, n);
            } else {
                let arm = parse_arm(arm_name);
                let mut pools = CandidatePools::default();
                let mut sink = std::io::sink();
                let n = run_stream(arm, &padded, data_len, threads, chunk_bytes, &mut sink, &mut pools)
                    .expect("cg stream");
                println!("stream {} {}", arm_name, n);
            }
        }
        "paired" => {
            // paired <arm_a> <arm_b> <path> <threads> <chunk_bytes> <rounds> <seed>
            // Interleaved shuffled fresh-output calls with round 0 warmup dropped by caller.
            let arm_a = &args[2];
            let arm_b = &args[3];
            let path = &args[4];
            let threads: usize = args[5].parse().unwrap();
            let chunk_bytes: usize = args[6].parse().unwrap();
            let rounds: usize = args[7].parse().unwrap();
            let mut rng: u64 = args[8].parse().unwrap();

            let raw = fs::read(path).expect("read corpus");
            let padded = pad_input(&raw);
            let data_len = raw.len();
            drop(raw);

            let mut expected_fnv: Option<u64> = None;
            let mut expected_len: Option<u64> = None;

            for r in 0..=rounds {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let b_first = (rng & 1) == 1;
                let order = if b_first {
                    [(arm_b.as_str(), "b"), (arm_a.as_str(), "a")]
                } else {
                    [(arm_a.as_str(), "a"), (arm_b.as_str(), "b")]
                };
                let mut res_a = (0.0f64, 0.0f64, 0u64);
                let mut res_b = (0.0f64, 0.0f64, 0u64);
                for (arm_name, tag) in order {
                    let s0 = read_proc_snap();
                    let t0 = Instant::now();
                    let (out, n, _) =
                        run_fresh_any(arm_name, &padded, data_len, threads, chunk_bytes)
                            .expect("paired fresh decode");
                    let call_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    let s1 = read_proc_snap();
                    let flt = delta_snap(s0, s1).minflt;
                    if r == 0 {
                        let h = fnv1a_64(&out);
                        if let Some(eh) = expected_fnv {
                            assert_eq!(h, eh, "FNV mismatch in paired run for {arm_name}");
                            assert_eq!(n, expected_len.unwrap(), "len mismatch for {arm_name}");
                        } else {
                            expected_fnv = Some(h);
                            expected_len = Some(n);
                        }
                    }
                    let t_drop = Instant::now();
                    drop(black_box(out));
                    let drop_ms = t_drop.elapsed().as_secs_f64() * 1000.0;
                    if tag == "a" {
                        res_a = (call_ms, drop_ms, flt);
                    } else {
                        res_b = (call_ms, drop_ms, flt);
                    }
                }
                if r > 0 {
                    println!(
                        "{{\"round\":{},\"order\":{:?},\"a_arm\":{:?},\"b_arm\":{:?},\
                         \"a_call_ms\":{:.3},\"a_drop_ms\":{:.3},\"a_drop_inc_ms\":{:.3},\"a_minflt\":{},\
                         \"b_call_ms\":{:.3},\"b_drop_ms\":{:.3},\"b_drop_inc_ms\":{:.3},\"b_minflt\":{},\
                         \"out_bytes\":{}}}",
                        r,
                        if b_first { "BA" } else { "AB" },
                        arm_a,
                        arm_b,
                        res_a.0,
                        res_a.1,
                        res_a.0 + res_a.1,
                        res_a.2,
                        res_b.0,
                        res_b.1,
                        res_b.0 + res_b.1,
                        res_b.2,
                        expected_len.unwrap_or(0),
                    );
                }
            }
        }
        "parity" => {
            // parity <path> <threads_csv> <chunk_bytes>
            // Verifies exact byte-by-byte equality between `pay_once_fresh` and `w3_m3a_lin_composed`
            // (and `w5_candidate`) across every thread count.
            let path = &args[2];
            let threads_csv = &args[3];
            let chunk_bytes: usize = args[4].parse().unwrap();
            let raw = fs::read(path).expect("read corpus");
            let padded = pad_input(&raw);
            let data_len = raw.len();
            drop(raw);

            let (ref_out, ref_n) =
                run_fresh(Arm::W3M3aComposed, &padded, data_len, 4, 1024 * 1024)
                    .expect("reference decode failed");
            let ref_fnv = fnv1a_64(&ref_out);
            for t_str in threads_csv.split(',') {
                let t: usize = t_str.trim().parse().unwrap();
                let (out, st) = decode_fresh_pay_once_stats(&padded, data_len, t, chunk_bytes)
                    .unwrap_or_else(|e| panic!("pay_once_fresh failed on {path} t={t}: {e}"));
                assert_eq!(out.len() as u64, ref_n, "len mismatch on {path} t={t}");
                assert_eq!(out, ref_out, "byte mismatch on {path} t={t}");
                println!(
                    "{{\"path\":{:?},\"threads\":{},\"out_bytes\":{},\"fnv\":{},\"po_path\":{:?},\
                     \"members\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"spills\":{},\"status\":\"PASS\"}}",
                    path, t, ref_n, ref_fnv, st.path, st.members, st.chunks_kept, st.fp_recoveries, st.spills,
                );
            }
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
