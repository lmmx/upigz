#![allow(dead_code)]

mod direct_model;
mod fresh_model;
mod model;
mod schedule;
mod storage_effects;
mod stream_model;
mod workloads;

use model::{analyze_published_0_1_0, ResourceReport, SLOT_FIXED_BYTES};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use upigz::{Decoder, Input};

fn print_report_summary(name: &str, pair: &str, r: &ResourceReport) {
    let u_mb = r.decoded_bytes as f64 / 1e6;
    let c_mb = r.compressed_bytes as f64 / 1e6;
    let ratio = r.decoded_bytes as f64 / r.compressed_bytes.max(1) as f64;
    let n_sym = r.literals + r.matches + r.blocks_dyn + r.blocks_fix;
    let syms_per_kb = n_sym as f64 / (r.decoded_bytes as f64 / 1024.0);
    let mean_mlen = if r.matches > 0 {
        r.match_bytes as f64 / r.matches as f64
    } else {
        0.0
    };
    let lit_frac = r.literals as f64 / r.decoded_bytes.max(1) as f64;
    let amp_log = r.stream_logical_traffic as f64 / r.useful_min_traffic.max(1) as f64;
    let amp_phys = r.stream_physical_traffic as f64 / r.useful_min_traffic.max(1) as f64;
    let amp_fresh = r.fresh_physical_traffic as f64 / r.useful_min_traffic.max(1) as f64;
    let ring_total = r.ring_reset_bytes_w
        + r.ring_lit_bytes_w
        + r.ring_match_logical_rw
        + r.ring_match_overshoot_rw
        + r.ring_rewind_rw
        + r.ring_finish_phi_rw;
    let out_zero_total = r.out_first_touch_zero + r.out_reused_zero_fill;
    let sch_stream = r.schedule_byte_bound(false);
    let sch_fresh = r.schedule_byte_bound(true);

    println!(
        "{name:20} | {pair:17} | t={:<2} | C={:5.2}M U={:5.2}M ({:4.2}x) | ch={:<2} fp={:<2} | sym/KB={:5.1} mlen={:4.1} lit={:4.1}% | amp(L/P/F)={:.2}/{:.2}/{:.2}x | ring={:5.1}M zeroR={:5.1}M | phiM={:4.1}% r={:5.0} zCh={:<2} | wEff(S/F)={:.2}/{:.2} maxCh={:.1}%",
        r.threads,
        c_mb,
        u_mb,
        ratio,
        r.chunks_kept,
        r.fp_recoveries,
        syms_per_kb,
        mean_mlen,
        lit_frac * 100.0,
        amp_log,
        amp_phys,
        amp_fresh,
        ring_total as f64 / 1e6,
        r.out_reused_zero_fill as f64 / 1e6,
        r.mean_phi_marker_frac * 100.0,
        r.mean_phi_distinct_origins,
        r.zero_marker_chunks,
        sch_stream.effective_parallelism,
        sch_fresh.effective_parallelism,
        sch_stream.max_chunk_share * 100.0,
    );
    let _ = out_zero_total;
}

fn to_json(name: &str, pair: &str, r: &ResourceReport) -> String {
    let sch_s = r.schedule_byte_bound(false);
    let sch_f = r.schedule_byte_bound(true);
    let n_sym = r.literals + r.matches + r.blocks_dyn + r.blocks_fix;
    let ring_total = r.ring_reset_bytes_w
        + r.ring_lit_bytes_w
        + r.ring_match_logical_rw
        + r.ring_match_overshoot_rw
        + r.ring_rewind_rw
        + r.ring_finish_phi_rw;
    let chunks_json: Vec<String> = r
        .chunks
        .iter()
        .map(|c| {
            format!(
                "{{\"seq\":{},\"comp_bytes\":{},\"out_len\":{},\"blocks_dyn\":{},\"blocks_sto\":{},\"literals\":{},\"matches\":{},\"match_bytes\":{},\"cmds\":{},\"ring_rewinds\":{},\"ring_overshoot_rw\":{},\"phi_markers\":{},\"phi_rank\":{},\"out_first_zero\":{},\"out_reused_zero\":{},\"p2_overshoot_rw\":{}}}",
                c.seq, c.comp_bytes, c.out_len, c.blocks_dyn, c.blocks_sto, c.literals, c.matches,
                c.match_bytes, c.cmds_count, c.ring_rewinds, c.ring_match_overshoot_rw,
                c.phi_marker_count, c.phi_distinct_origins, c.out_first_touch_zero,
                c.out_reused_zero_fill, c.p2_match_overshoot_rw
            )
        })
        .collect();
    format!(
        "{{\"workload\":\"{name}\",\"pair\":\"{pair}\",\"threads\":{},\"chunk_size\":{},\"cap\":{},\"entered_pipeline\":{},\"compressed_bytes\":{},\"decoded_bytes\":{},\"members\":{},\"stretches\":{},\"intervals\":{},\"chunks_found\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"goon_continuations\":{},\"blocks_dyn\":{},\"blocks_fix\":{},\"blocks_sto\":{},\"stored_bytes\":{},\"literals\":{},\"matches\":{},\"match_bytes\":{},\"total_symbols\":{},\"cmds_count\":{},\"lits_bytes\":{},\"lit_sub_hits\":{},\"dist_sub_hits\":{},\"header_code_entries\":{},\"mat_d1\":{},\"mat_d2_7\":{},\"mat_d8_15\":{},\"mat_d16_31\":{},\"mat_d32p\":{},\"mat_overlap\":{},\"mat_len_3_8\":{},\"mat_len_9_16\":{},\"mat_len_17_32\":{},\"mat_len_33p\":{},\"header_close_scan_bytes\":{},\"another_member_scan_bytes\":{},\"lut_init_bytes\":{},\"finder_dyn_scan_bytes\":{},\"finder_stored_scan_bytes\":{},\"finder_lut_hits\":{},\"finder_precode_passes\":{},\"finder_header_ok_calls\":{},\"finder_wasted_table_builds\":{},\"ring_rewinds\":{},\"ring_reset_bytes_w\":{},\"ring_lit_bytes_w\":{},\"ring_match_logical_rw\":{},\"ring_match_overshoot_rw\":{},\"ring_rewind_rw\":{},\"ring_finish_phi_rw\":{},\"ring_total_rw\":{},\"token_stream_write_bytes\":{},\"token_stream_read_bytes\":{},\"mean_phi_marker_frac\":{:.6},\"mean_phi_distinct_origins\":{:.2},\"zero_marker_chunks\":{},\"chunk0_out_bytes\":{},\"carry_window_allocs\":{},\"carry_alloc_zero_bytes\":{},\"resolve_phi_reads\":{},\"resolve_phi_writes\":{},\"resolve_phi_gathers\":{},\"out_first_touch_zero\":{},\"out_reused_zero_fill\":{},\"p2_zone1_cmds\":{},\"p2_zone2_cmds\":{},\"p2_zone3_cmds\":{},\"p2_lit_wide_overshoot_w\":{},\"p2_match_logical_rw\":{},\"p2_match_overshoot_rw\":{},\"crc_read_bytes\":{},\"crc_stripes\":{},\"slots_allocated\":{},\"slot_fixed_bytes_total\":{},\"peak_token_stream_bytes\":{},\"peak_chunk_out_bytes\":{},\"stream_peak_live_bytes\":{},\"fresh_peak_live_bytes\":{},\"fresh_extra_memcpy_rw\":{},\"fresh_serial_faults_4k\":{},\"cli_input_read_bytes\":{},\"cli_input_faults_4k\":{},\"useful_min_traffic\":{},\"stream_logical_traffic\":{},\"stream_physical_traffic\":{},\"fresh_physical_traffic\":{},\"cli_physical_traffic\":{},\"sched_stream_w_eff\":{:.4},\"sched_stream_worker_busy\":{:.4},\"sched_stream_max_chunk_share\":{:.4},\"sched_fresh_w_eff\":{:.4},\"sched_fresh_worker_busy\":{:.4},\"sched_fresh_writer_busy\":{:.4},\"sched_fresh_stall_out\":{:.1},\"poisoned_replay_checked_chunks\":{},\"poisoned_replay_surplus_writes\":{},\"chunks\":[{}]}}",
        r.threads, r.chunk_size, r.cap, r.entered_pipeline,
        r.compressed_bytes, r.decoded_bytes, r.members, r.stretches, r.intervals,
        r.chunks_found, r.chunks_kept, r.fp_recoveries, r.goon_continuations,
        r.blocks_dyn, r.blocks_fix, r.blocks_sto, r.stored_bytes,
        r.literals, r.matches, r.match_bytes, n_sym, r.cmds_count, r.lits_bytes,
        r.lit_sub_hits, r.dist_sub_hits, r.header_code_entries,
        r.mat_d1, r.mat_d2_7, r.mat_d8_15, r.mat_d16_31, r.mat_d32p, r.mat_overlap,
        r.mat_len_3_8, r.mat_len_9_16, r.mat_len_17_32, r.mat_len_33p,
        r.header_close_scan_bytes, r.another_member_scan_bytes, r.lut_init_bytes,
        r.finder_dyn_scan_bytes, r.finder_stored_scan_bytes, r.finder_lut_hits,
        r.finder_precode_passes, r.finder_header_ok_calls, r.finder_wasted_table_builds,
        r.ring_rewinds, r.ring_reset_bytes_w, r.ring_lit_bytes_w, r.ring_match_logical_rw,
        r.ring_match_overshoot_rw, r.ring_rewind_rw, r.ring_finish_phi_rw, ring_total,
        r.token_stream_write_bytes, r.token_stream_read_bytes,
        r.mean_phi_marker_frac, r.mean_phi_distinct_origins, r.zero_marker_chunks,
        r.chunk0_out_bytes, r.carry_window_allocs, r.carry_alloc_zero_bytes,
        r.resolve_phi_reads, r.resolve_phi_writes, r.resolve_phi_gathers,
        r.out_first_touch_zero, r.out_reused_zero_fill,
        r.p2_zone1_cmds, r.p2_zone2_cmds, r.p2_zone3_cmds,
        r.p2_lit_wide_overshoot_w, r.p2_match_logical_rw, r.p2_match_overshoot_rw,
        r.crc_read_bytes, r.crc_stripes, r.slots_allocated, r.slot_fixed_bytes_total,
        r.peak_token_stream_bytes, r.peak_chunk_out_bytes,
        r.stream_peak_live_bytes, r.fresh_peak_live_bytes,
        r.fresh_extra_memcpy_rw, r.fresh_serial_faults_4k,
        r.cli_input_read_bytes, r.cli_input_faults_4k,
        r.useful_min_traffic, r.stream_logical_traffic, r.stream_physical_traffic,
        r.fresh_physical_traffic, r.cli_physical_traffic,
        sch_s.effective_parallelism, sch_s.worker_busy_frac, sch_s.max_chunk_share,
        sch_f.effective_parallelism, sch_f.worker_busy_frac, sch_f.writer_busy_frac,
        sch_f.stall_waiting_out_buf,
        r.poisoned_replay_checked_chunks, r.poisoned_replay_surplus_writes,
        chunks_json.join(",")
    )
}

fn cmd_analyze(cache_dir: &Path, json_out: Option<&Path>) {
    println!("=== Static Storage-Effect Witnesses (SLOT_FIXED_BYTES = {SLOT_FIXED_BYTES} B) ===");
    for w in storage_effects::run_all_static_witnesses() {
        println!(
            "  [{}] {}: {}",
            if w.passed { "PASS" } else { "FAIL" },
            w.name,
            w.detail
        );
        assert!(w.passed, "static witness failed: {}", w.name);
    }

    println!("\n=== Executable 0.1.0 Resource Model on Discriminating Workload Pairs ===");
    let specs = workloads::all_workloads();
    let mut json_rows = Vec::new();
    for spec in &specs {
        let gz_path = workloads::ensure_workload(cache_dir, spec);
        let gz = fs::read(&gz_path).expect("read gz");
        // Reference check against exact published upigz 0.1.0
        let inp = Input::from(gz.clone());
        let ref_out = Decoder::new()
            .threads(1)
            .decode(&inp)
            .expect("upigz 0.1.0 decode");
        for &threads in &[1usize, 4usize] {
            let verify_poison = threads == 1;
            let (report, model_out) = analyze_published_0_1_0(&gz, threads, None, verify_poison)
                .expect("resource model decode");
            assert_eq!(
                model_out.len(),
                ref_out.len(),
                "length mismatch on {} t={}",
                spec.name,
                threads
            );
            assert_eq!(
                crc32fast::hash(&model_out),
                crc32fast::hash(&ref_out),
                "CRC mismatch on {} t={}",
                spec.name,
                threads
            );
            assert!(
                model_out == ref_out,
                "byte mismatch on {} t={}",
                spec.name,
                threads
            );
            print_report_summary(spec.name, spec.pair, &report);
            json_rows.push(to_json(spec.name, spec.pair, &report));
        }
    }
    if let Some(p) = json_out {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).ok();
        }
        fs::write(p, format!("[\n{}\n]\n", json_rows.join(",\n"))).expect("write json");
        println!("\nWrote JSON resource receipt to {}", p.display());
    }
}

/// The static witnesses as a receipt: `evidence/storage_effects.json`, which CI regenerates and
/// compares (.github/workflows/test.yml) and the site's Performance model page reads.
fn cmd_witnesses(json_out: Option<&Path>) {
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let rows: Vec<String> = storage_effects::run_all_static_witnesses()
        .iter()
        .map(|w| {
            format!(
                "  {{\n    \"name\": {},\n    \"passed\": {},\n    \"detail\": {}\n  }}",
                quote(w.name),
                w.passed,
                quote(&w.detail)
            )
        })
        .collect();
    let json = format!("[\n{}\n]\n", rows.join(",\n"));
    match json_out {
        Some(p) => fs::write(p, json).expect("write witnesses"),
        None => print!("{json}"),
    }
}

fn cmd_run_010(gz_path: &Path, threads: usize, contract: &str) {
    let gz = fs::read(gz_path).expect("read gz");
    let inp = Input::from(gz);
    let mut dec = Decoder::new().threads(threads);
    let t0 = Instant::now();
    let n = match contract {
        "stream" => dec.decode_to(&inp, io::sink()).expect("decode_to"),
        "fresh" => {
            let v = dec.decode(&inp).expect("decode");
            std::hint::black_box(v.len() as u64)
        }
        _ => panic!("unknown contract {contract}"),
    };
    let ns = t0.elapsed().as_nanos();
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{n} {ns}").ok();
}

fn cmd_analyze_direct(cache_dir: &Path, json_out: Option<&Path>) {
    println!("=== Static Storage-Effect Witnesses ===");
    for w in storage_effects::run_all_static_witnesses() {
        println!(
            "  [{}] {}: {}",
            if w.passed { "PASS" } else { "FAIL" },
            w.name,
            w.detail
        );
        assert!(w.passed, "static witness failed: {}", w.name);
    }

    println!("\n=== Damaged-Input Prefix Leak Witnesses ===");
    for (wname, pol, leaked, err) in direct_model::run_damaged_leak_witnesses() {
        println!("  {wname:30} | {pol:32} | leaked={leaked:6} B | err={err}");
    }

    println!("\n=== Executable 0.1.1 Direct-Streaming Resource Model ===");
    let workloads = direct_model::ensure_direct_workloads(cache_dir);
    let mut rows = Vec::new();
    for (name, path) in &workloads {
        let gz = fs::read(path).expect("read direct workload gz");
        let inp = Input::from(gz.clone());
        let ref_out = Decoder::new()
            .threads(1)
            .decode(&inp)
            .expect("published 0.1.1 decode");
        let ref_crc = crc32fast::hash(&ref_out);
        let ref_len = ref_out.len();
        drop(ref_out);

        for &pol in direct_model::DirectPolicy::all() {
            let (rep, out) = direct_model::run_direct_model(name, &gz, pol, true)
                .expect("direct resource model decode");
            assert_eq!(out.len(), ref_len, "len mismatch on {name} {}", pol.name());
            assert_eq!(
                crc32fast::hash(&out),
                ref_crc,
                "crc mismatch on {name} {}",
                pol.name()
            );
            println!(
                "{:24} | {:31} | writes={:7} med={:7}B <4k={:7} | first={:7}B maxBuf={:7}B | rew={:7} ({:7.1}M) | crcCalls={:7} (<64={:6})",
                rep.workload,
                rep.policy,
                rep.sink_writes,
                rep.sink_bytes_median,
                rep.small_writes_lt_4k,
                rep.first_write_bytes,
                rep.max_buffered_bytes,
                rep.rewind_calls,
                rep.rewind_bytes_rw as f64 / 1e6,
                rep.crc_update_calls,
                rep.crc_small_calls_lt_64,
            );
            rows.push(rep.to_json());
        }
        // Comparator: published 0.1.1 explicit-chunk 1 MiB streaming path (`--chunk-kib 1024`)
        let cmp =
            direct_model::measure_decoder_sink_calls(name, "p5_stream_1m_chunk", &gz, 1, 1 << 20);
        assert_eq!(cmp.decoded_bytes as usize, ref_len);
        println!(
            "{:24} | {:31} | writes={:7} med={:7}B <4k={:7} | first={:7}B maxBuf={:7}B | (explicit 1 MiB chunk comparator)",
            cmp.workload,
            cmp.policy,
            cmp.sink_writes,
            cmp.sink_bytes_median,
            cmp.small_writes_lt_4k,
            cmp.first_write_bytes,
            cmp.max_buffered_bytes,
        );
        rows.push(cmp.to_json());
    }
    if let Some(p) = json_out {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).ok();
        }
        fs::write(p, format!("[\n{}\n]\n", rows.join(",\n"))).expect("write direct model json");
        println!("\nWrote JSON direct resource receipt to {}", p.display());
    }
}

fn cmd_run_fresh(gz_path: &Path, threads: usize, contract: &str, chunk_kib: usize) {
    let gz = fs::read(gz_path).expect("read gz");
    let inp = Input::from(gz);
    let mut dec = Decoder::new().threads(threads);
    if chunk_kib > 0 {
        dec = dec.chunk_size(chunk_kib << 10);
    }
    let t0 = Instant::now();
    let (n, call_ns, drop_inc_ns, crc) = match contract {
        "stream" => {
            let n = dec.decode_to(&inp, io::sink()).expect("decode_to");
            let dt = t0.elapsed().as_nanos();
            (n, dt, dt, 0u32)
        }
        "fresh" => {
            let v = dec.decode(&inp).expect("decode");
            let call_ns = t0.elapsed().as_nanos();
            let n = v.len() as u64;
            // Compute CRC only if UPIGZ_CHECK_CRC=1 (never pollute timing!)
            let crc = if std::env::var_os("UPIGZ_CHECK_CRC").is_some() {
                crc32fast::hash(&v)
            } else {
                std::hint::black_box(v.first().copied().unwrap_or(0) as u32)
            };
            let t_drop0 = Instant::now();
            drop(v);
            let drop_ns = t_drop0.elapsed().as_nanos();
            (n, call_ns, call_ns + drop_ns, crc)
        }
        _ => panic!("unknown contract {contract}"),
    };
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{n} {call_ns} {drop_inc_ns} {crc:08x}").ok();
}

fn cmd_probe_stream(gz_path: &Path, threads: usize, contract: &str, chunk_kib: usize) {
    let pre = stream_model::read_proc_status_kib();
    let gz = fs::read(gz_path).expect("read gz");
    let inp = Input::from(gz);
    let post_in = stream_model::read_proc_status_kib();
    let mut dec = Decoder::new().threads(threads);
    if chunk_kib > 0 {
        dec = dec.chunk_size(chunk_kib << 10);
    }
    let check_crc = std::env::var_os("UPIGZ_CHECK_CRC").is_some();
    let t0 = Instant::now();
    let (n, call_ns, drop_inc_ns, crc) = match contract {
        "stream" => {
            if check_crc {
                struct CrcSink(crc32fast::Hasher);
                impl Write for CrcSink {
                    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                        self.0.update(buf);
                        Ok(buf.len())
                    }
                    fn flush(&mut self) -> io::Result<()> {
                        Ok(())
                    }
                }
                let mut sink = CrcSink(crc32fast::Hasher::new());
                let n = dec.decode_to(&inp, &mut sink).expect("decode_to");
                let dt = t0.elapsed().as_nanos();
                (n, dt, dt, sink.0.finalize())
            } else {
                let n = dec.decode_to(&inp, io::sink()).expect("decode_to");
                let dt = t0.elapsed().as_nanos();
                (n, dt, dt, 0u32)
            }
        }
        "fresh" => {
            let v = dec.decode(&inp).expect("decode");
            let call_ns = t0.elapsed().as_nanos();
            let n = v.len() as u64;
            let crc = if check_crc {
                crc32fast::hash(&v)
            } else {
                std::hint::black_box(v.first().copied().unwrap_or(0) as u32)
            };
            let t_drop0 = Instant::now();
            drop(v);
            let drop_ns = t_drop0.elapsed().as_nanos();
            (n, call_ns, call_ns + drop_ns, crc)
        }
        _ => panic!("unknown contract {contract}"),
    };
    let post_dec = stream_model::read_proc_status_kib();
    drop(dec);
    let post_drop = stream_model::read_proc_status_kib();
    std::hint::black_box(inp.len());
    let g = |m: &std::collections::BTreeMap<String, u64>, k: &str| m.get(k).copied().unwrap_or(0);
    let mut stderr = io::stderr().lock();
    writeln!(
        stderr,
        "{{\"decoded_bytes\":{n},\"call_ns\":{call_ns},\"drop_inc_ns\":{drop_inc_ns},\"crc\":\"{crc:08x}\",\"pre_rss_kib\":{},\"post_in_rss_kib\":{},\"post_dec_hwm_kib\":{},\"post_dec_rss_kib\":{},\"post_dec_anon_kib\":{},\"post_dec_file_kib\":{},\"post_dec_vmsize_kib\":{},\"post_dec_vmstk_kib\":{},\"post_drop_rss_kib\":{}}}",
        g(&pre, "VmRSS"),
        g(&post_in, "VmRSS"),
        g(&post_dec, "VmHWM"),
        g(&post_dec, "VmRSS"),
        g(&post_dec, "RssAnon"),
        g(&post_dec, "RssFile"),
        g(&post_dec, "VmSize"),
        g(&post_dec, "VmStk"),
        g(&post_drop, "VmRSS"),
    )
    .ok();
}

fn cmd_probe_reuse(gz_a: &Path, threads_a: usize, gz_b: &Path, threads_b: usize) {
    struct CrcSink(crc32fast::Hasher);
    impl Write for CrcSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let check_crc = std::env::var_os("UPIGZ_CHECK_CRC").is_some();
    let inp_a = Input::open(gz_a).expect("Input::open A");
    let inp_b = Input::open(gz_b).expect("Input::open B");
    let post_in = stream_model::read_proc_status_kib();
    let mut dec = Decoder::new().threads(threads_a);

    let t0 = Instant::now();
    let (na, crc_a) = if check_crc {
        let mut sink = CrcSink(crc32fast::Hasher::new());
        let n = dec.decode_to(&inp_a, &mut sink).expect("decode_to A");
        (n, sink.0.finalize())
    } else {
        (dec.decode_to(&inp_a, io::sink()).expect("decode_to A"), 0)
    };
    let ns_a = t0.elapsed().as_nanos();
    let post_a = stream_model::read_proc_status_kib();

    dec = dec.threads(threads_b);
    let t1 = Instant::now();
    let (nb, crc_b) = if check_crc {
        let mut sink = CrcSink(crc32fast::Hasher::new());
        let n = dec.decode_to(&inp_b, &mut sink).expect("decode_to B");
        (n, sink.0.finalize())
    } else {
        (dec.decode_to(&inp_b, io::sink()).expect("decode_to B"), 0)
    };
    let ns_b = t1.elapsed().as_nanos();
    let post_b = stream_model::read_proc_status_kib();

    drop(dec);
    let post_drop = stream_model::read_proc_status_kib();
    std::hint::black_box((inp_a.len(), inp_b.len()));
    let g = |m: &std::collections::BTreeMap<String, u64>, k: &str| m.get(k).copied().unwrap_or(0);
    let mut stderr = io::stderr().lock();
    writeln!(
        stderr,
        "{{\"bytes_a\":{na},\"ns_a\":{ns_a},\"crc_a\":\"{crc_a:08x}\",\"bytes_b\":{nb},\"ns_b\":{ns_b},\"crc_b\":\"{crc_b:08x}\",\"post_in_rss_kib\":{},\"post_a_rss_kib\":{},\"post_a_hwm_kib\":{},\"post_b_rss_kib\":{},\"post_b_hwm_kib\":{},\"post_drop_rss_kib\":{}}}",
        g(&post_in, "VmRSS"),
        g(&post_a, "VmRSS"),
        g(&post_a, "VmHWM"),
        g(&post_b, "VmRSS"),
        g(&post_b, "VmHWM"),
        g(&post_drop, "VmRSS"),
    )
    .ok();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("analyze") => {
            let cache_dir = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target/workloads"));
            let json_out = args.get(3).map(PathBuf::from);
            cmd_analyze(&cache_dir, json_out.as_deref());
        }
        Some("analyze-direct") => {
            let cache_dir = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target/workloads-direct"));
            let json_out = args.get(3).map(PathBuf::from);
            cmd_analyze_direct(&cache_dir, json_out.as_deref());
        }
        Some("analyze-fresh") => {
            let cache_dir = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target/workloads"));
            let json_out = args.get(3).map(PathBuf::from);
            fresh_model::cmd_analyze_fresh(&cache_dir, json_out.as_deref());
        }
        Some("witnesses") => cmd_witnesses(args.get(2).map(PathBuf::from).as_deref()),
        Some("analyze-stream") => {
            let cache_dir = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target/workloads"));
            let json_out = args.get(3).map(PathBuf::from);
            stream_model::cmd_analyze_stream(&cache_dir, json_out.as_deref());
        }
        Some("microbench") => {
            let size_mib: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(64);
            let rounds: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(7);
            fresh_model::cmd_microbench(size_mib, rounds);
        }
        Some("run-010") => {
            let gz_path = PathBuf::from(args.get(2).expect("gz path"));
            let threads: usize = args.get(3).expect("threads").parse().expect("usize");
            let contract = args.get(4).map(String::as_str).unwrap_or("stream");
            cmd_run_010(&gz_path, threads, contract);
        }
        Some("run-fresh") => {
            let gz_path = PathBuf::from(args.get(2).expect("gz path"));
            let threads: usize = args.get(3).expect("threads").parse().expect("usize");
            let contract = args.get(4).map(String::as_str).unwrap_or("fresh");
            let chunk_kib: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);
            cmd_run_fresh(&gz_path, threads, contract, chunk_kib);
        }
        Some("probe-stream") => {
            let gz_path = PathBuf::from(args.get(2).expect("gz path"));
            let threads: usize = args.get(3).expect("threads").parse().expect("usize");
            let contract = args.get(4).map(String::as_str).unwrap_or("stream");
            let chunk_kib: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);
            cmd_probe_stream(&gz_path, threads, contract, chunk_kib);
        }
        Some("probe-reuse") => {
            let gz_a = PathBuf::from(args.get(2).expect("gz_a"));
            let threads_a: usize = args.get(3).expect("threads_a").parse().expect("usize");
            let gz_b = PathBuf::from(args.get(4).expect("gz_b"));
            let threads_b: usize = args.get(5).expect("threads_b").parse().expect("usize");
            cmd_probe_reuse(&gz_a, threads_a, &gz_b, threads_b);
        }
        _ => {
            eprintln!("Usage:");
            eprintln!("  upigz-resource-model analyze [CACHE_DIR] [JSON_OUT]");
            eprintln!("  upigz-resource-model analyze-direct [CACHE_DIR] [JSON_OUT]");
            eprintln!("  upigz-resource-model analyze-fresh [CACHE_DIR] [JSON_OUT]");
            eprintln!("  upigz-resource-model witnesses [JSON_OUT]");
            eprintln!("  upigz-resource-model analyze-stream [CACHE_DIR] [JSON_OUT]");
            eprintln!("  upigz-resource-model microbench [SIZE_MIB] [ROUNDS]");
            eprintln!("  upigz-resource-model run-010 GZ_PATH THREADS stream|fresh");
            eprintln!("  upigz-resource-model run-fresh GZ_PATH THREADS stream|fresh [CHUNK_KIB]");
            eprintln!("  upigz-resource-model probe-stream GZ_PATH THREADS stream|fresh [CHUNK_KIB]");
            eprintln!("  upigz-resource-model probe-reuse GZ_A TA GZ_B TB");
            std::process::exit(2);
        }
    }
}
