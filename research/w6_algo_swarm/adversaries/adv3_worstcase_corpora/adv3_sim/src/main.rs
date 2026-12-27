#![forbid(unsafe_code)]

mod deflate;
mod diop;
mod palette;
mod sftok_dag;
mod tailphi;

use deflate::*;
use diop::*;
use palette::*;
use sftok_dag::*;
use std::fs;
use std::path::{Path, PathBuf};
use tailphi::*;

const CAL_ALLOWLIST: &[&str] = &[
    "cg_wd-16.json.gz",
    "cg_source-8.tar.gz",
    "cg_binary-8.tar.gz",
    "source-small.tar.gz",
    "cal_wd-2.json.gz",
];

fn load_allowed_gz(path: &Path) -> Vec<ParsedMember> {
    let fname = path.file_name().unwrap().to_str().unwrap();
    let is_synth = fname.starts_with("adv") && fname.ends_with(".gz");
    let is_cal = CAL_ALLOWLIST.contains(&fname);
    assert!(
        is_synth || is_cal,
        "ZERO-LEAKAGE VIOLATION: refused to open non-allowlisted file {}",
        path.display()
    );
    let data = fs::read(path).unwrap_or_else(|e| panic!("failed to read {}: {}", path.display(), e));
    parse_gzip_all_members(&data).unwrap_or_else(|e| panic!("parse failed on {}: {}", fname, e))
}

fn format_off(opt: Option<usize>) -> String {
    match opt {
        Some(v) => format!("{}K", v / 1024),
        None => "NEVER".to_string(),
    }
}

fn main() {
    let base_dir = PathBuf::from(
        "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv3_worstcase_corpora",
    );
    let synth_dir = base_dir.join("synthetic");
    let cal_dir = PathBuf::from("/home/antigravity/upigz-perf-corpora");
    let dump_dir = base_dir.join("chunk_dumps");
    fs::create_dir_all(&dump_dir).unwrap();

    if std::env::args().any(|a| a == "--torture") {
        run_torture_suite(&synth_dir, &dump_dir);
        return;
    }

    // =========================================================================
    // SUITE 1: DENSE MULTILINGUAL UTF-8 JSON / WIKIPEDIA
    // =========================================================================
    println!("================================================================================");
    println!("SUITE 1: DENSE MULTILINGUAL UTF-8 JSON / WIKIPEDIA (0x80..0xFF POPULATED)");
    println!("================================================================================");
    for &(fname, chunk_kib) in &[
        ("adv1a_utf8_multilingual_json.gz", 512usize),
        ("adv1b_utf8_42free_maxdense.gz", 512usize),
        ("adv1d_utf8_drift_wiki.gz", 512usize),
        ("adv1d_utf8_drift_wiki.gz", 256usize),
        ("adv1e_utf8_drift_42free.gz", 512usize),
        ("adv1e_utf8_drift_42free.gz", 256usize),
        ("adv1f_utf8_drift_gradual.gz", 512usize),
    ] {
        let members = load_allowed_gz(&synth_dir.join(fname));
        let m = &members[0];
        println!("\n--- {} (chunk={}K, raw={:.2} MiB, blocks={}) ---", fname, chunk_kib, m.raw.len() as f64 / 1048576.0, m.block_starts.len());
        let decay = dom_decay_census(m, chunk_kib);
        println!("  DOM_DECAY (first 4 spec chunks):");
        for d in decay.iter().take(4) {
            let m64 = d.milestones.get(&64).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m128 = d.milestones.get(&128).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m256 = d.milestones.get(&256).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m512 = d.milestones.get(&512).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m1024 = d.milestones.get(&1024).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            println!(
                "    c#{} (raw={:.2}M): @64K={} @128K={} @256K={} @512K={} @1024K={} END={}/{} (m={:.1}%) | <=128@{} <=42@{} <=16@{} <=F-16@{} K=0@{}",
                d.chunk_idx, d.raw_len as f64 / 1048576.0, m64, m128, m256, m512, m1024,
                d.end_active_dom, d.end_u_free, d.end_marker_pct,
                format_off(d.first_le_128_off), format_off(d.first_le_42_off),
                format_off(d.first_le_16_off), format_off(d.first_le_free_m16_off),
                format_off(d.first_k0_off)
            );
        }
        println!("  Palette-Direct Policies (spec_chunks={}):", decay.len());
        println!("    {:<17} {:>7} {:>7} {:>7} {:>7} {:>7} {:>6} {:>12} {:>8} {:>9}",
            "Policy", "DirCov%", "Simd%", "Lut256%", "TokB/B", "SpecIr/B", "Hit", "Coll/Rm/Bail", "ProExit", "Exact");
        for &pol in &[
            PalettePolicy::Baseline6A,
            PalettePolicy::Inv1Pdac,
            PalettePolicy::Inv2Ibp,
            PalettePolicy::Inv3GhostU8,
            PalettePolicy::Hardened,
        ] {
            let st = simulate_palette_member(m, chunk_kib, pol);
            let lut_pct = 100.0 * st.pal_lut256_bytes as f64 / st.spec_bytes.max(1) as f64;
            println!(
                "    {:<17} {:>6.1}% {:>6.1}% {:>6.1}% {:>7.3} {:>8.2} {:>6} {:>3}/{:>3}/{:>4} {:>8} {:>9}",
                pol.name(),
                st.direct_coverage_pct(),
                st.simd_tier_pct(),
                lut_pct,
                st.tok_buf_bb(),
                st.spec_core_ir_per_byte(),
                st.probes_pal_hit + st.probes_k0_hit,
                st.collisions_total, st.coll_live_remap, st.coll_bailouts,
                st.proactive_blk_exits,
                if st.verified_exact { "OK" } else { "FAIL" }
            );
        }
        // Dump adv1b & adv1e 512K for Cachegrind TailPhi probing!
        let dp = if chunk_kib == 512 && (fname.starts_with("adv1b") || fname.starts_with("adv1e")) {
            Some(dump_dir.join(format!("{}_512k.bin", &fname[..5])))
        } else {
            None
        };
        let tp128 = simulate_tailphi_member(m, chunk_kib, 128 * 1024, 320, dp.as_deref());
        let tp256 = simulate_tailphi_member(m, chunk_kib, 256 * 1024, 320, None);
        println!(
            "  Adaptive TailPhi T=128K: k_tail_avg={:.1} max={} s3_ok={}/{} pre_bail={} mid_bail={} hops={} scan={:.1}% | T=256K: k_tail_avg={:.1} max={} s3_ok={}/{} pre_bail={} mid_bail={} hops={} scan={:.1}%",
            tp128.sum_k_tail as f64 / tp128.spec_chunks.max(1) as f64, tp128.max_k_tail,
            tp128.s3_success_chunks, tp128.spec_chunks, tp128.pre_gate_bailouts, tp128.mid_trace_bailouts,
            tp128.s3_hops, 100.0 * tp128.s3_cmds_scanned as f64 / tp128.total_cmds.max(1) as f64,
            tp256.sum_k_tail as f64 / tp256.spec_chunks.max(1) as f64, tp256.max_k_tail,
            tp256.s3_success_chunks, tp256.spec_chunks, tp256.pre_gate_bailouts, tp256.mid_trace_bailouts,
            tp256.s3_hops, 100.0 * tp256.s3_cmds_scanned as f64 / tp256.total_cmds.max(1) as f64
        );
    }

    // =========================================================================
    // SUITE 2: DENSE 256-BYTE NON-EXTINCT REPEATING BINARY
    // =========================================================================
    println!("\n================================================================================");
    println!("SUITE 2: DENSE 256-BYTE BINARY & NON-EXTINCT REPEATING BINARY (U_free=0)");
    println!("================================================================================");
    for &(fname, chunk_kib) in &[
        ("adv2a_bin256_nonextinct_k10.gz", 1024usize),
        ("adv2a_bin256_nonextinct_k10.gz", 512usize),
        ("adv2b_bin256_nonextinct_k512.gz", 1024usize),
        ("adv2b_bin256_nonextinct_k512.gz", 512usize),
        ("adv2c_bin256_extinct.gz", 1024usize),
        ("adv2c_bin256_extinct.gz", 512usize),
    ] {
        let members = load_allowed_gz(&synth_dir.join(fname));
        let m = &members[0];
        println!("\n--- {} (chunk={}K, raw={:.2} MiB) ---", fname, chunk_kib, m.raw.len() as f64 / 1048576.0);
        let decay = dom_decay_census(m, chunk_kib);
        for d in decay.iter().take(3) {
            let m128 = d.milestones.get(&128).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m256 = d.milestones.get(&256).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m512 = d.milestones.get(&512).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            println!("  DOM c#{} (raw={:.2}M): @128K={} @256K={} @512K={} END={}/{} (m={:.1}%) K=0@{}",
                d.chunk_idx, d.raw_len as f64 / 1048576.0, m128, m256, m512,
                d.end_active_dom, d.end_u_free, d.end_marker_pct, format_off(d.first_k0_off));
        }
        let base_st = simulate_palette_member(m, chunk_kib, PalettePolicy::Baseline6A);
        let base_ir = base_st.spec_core_ir_per_byte();
        println!("    {:<17} {:>7} {:>8} {:>9} {:>8} {:>8} {:>10}",
            "Policy", "DirCov%", "SpecIr/B", "DeltaVs6A", "FailPrb", "SkipGate", "Coll/Bail");
        for &pol in &[
            PalettePolicy::Baseline6A,
            PalettePolicy::Inv1Pdac,
            PalettePolicy::Inv2Ibp,
            PalettePolicy::Inv3GhostU8,
            PalettePolicy::Hardened,
        ] {
            let st = simulate_palette_member(m, chunk_kib, pol);
            let ir = st.spec_core_ir_per_byte();
            let d_pct = 100.0 * (ir - base_ir) / base_ir.max(1e-9);
            println!(
                "    {:<17} {:>6.1}% {:>8.3} {:>+8.2}% {:>8} {:>8} {:>4}/{:>5}",
                pol.name(), st.direct_coverage_pct(), ir, d_pct,
                st.probes_fail, st.probes_skipped_gate, st.collisions_total, st.coll_bailouts
            );
        }
        let dp = if chunk_kib == 1024 && (fname.starts_with("adv2a") || fname.starts_with("adv2b")) {
            Some(dump_dir.join(format!("{}_1024k.bin", &fname[..5])))
        } else {
            None
        };
        let tp128 = simulate_tailphi_member(m, chunk_kib, 128 * 1024, 320, dp.as_deref());
        let tp256 = simulate_tailphi_member(m, chunk_kib, 256 * 1024, 320, None);
        println!(
            "  TailPhi T=128K: k_tail_avg={:.1} max={} k0={} s3_ok={} pre_bail={} mid_bail={} hops={} scan={:.1}%",
            tp128.sum_k_tail as f64 / tp128.spec_chunks.max(1) as f64, tp128.max_k_tail,
            tp128.k0_tail_chunks, tp128.s3_success_chunks, tp128.pre_gate_bailouts, tp128.mid_trace_bailouts,
            tp128.s3_hops, 100.0 * tp128.s3_cmds_scanned as f64 / tp128.total_cmds.max(1) as f64
        );
        println!(
            "  TailPhi T=256K: k_tail_avg={:.1} max={} k0={} s3_ok={} pre_bail={} mid_bail={} hops={} scan={:.1}%",
            tp256.sum_k_tail as f64 / tp256.spec_chunks.max(1) as f64, tp256.max_k_tail,
            tp256.k0_tail_chunks, tp256.s3_success_chunks, tp256.pre_gate_bailouts, tp256.mid_trace_bailouts,
            tp256.s3_hops, 100.0 * tp256.s3_cmds_scanned as f64 / tp256.total_cmds.max(1) as f64
        );
    }

    // =========================================================================
    // SUITE 3: WILD RATIO-SKEW MIXED STORED + DYNAMIC (DIOP-IBP ATTACK!)
    // =========================================================================
    println!("\n================================================================================");
    println!("SUITE 3: WILD RATIO-SKEW MIXED STORED+DYNAMIC & ISIZE BOMBS (DIOP-IBP ATTACK)");
    println!("================================================================================");
    println!(
        "{:<30} {:>4} {:>3} {:>6} {:>6} {:>6} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>10} {:>8}",
        "Workload", "ChkK", "T", "InOut%", "Spill%", "SelfO%", "RawBr%", "VirgF%", "SpBrU%", "ColdR", "ColdS", "EvDRAM", "LitCorrupt", "FixCorr"
    );
    let skew_cases: Vec<(&str, usize, usize, Option<f64>, &str)> = vec![
        ("adv3a_skew_50L0_50L6.gz", 512, 4, None, "50L0+50L6 (512K,4T)"),
        ("adv3a_skew_50L0_50L6.gz", 256, 4, None, "50L0+50L6 (256K,4T)"),
        ("adv3a_skew_50L0_50L6.gz", 256, 8, None, "50L0+50L6 (256K,8T)"),
        ("adv3b_skew_50L6_50L0.gz", 512, 4, None, "50L6+50L0 (512K,4T)"),
        ("adv3b_skew_50L6_50L0.gz", 256, 4, None, "50L6+50L0 (256K,4T)"),
        ("adv3b_skew_50L6_50L0.gz", 256, 8, None, "50L6+50L0 (256K,8T)"),
        ("adv3c_skew_oscillating.gz", 512, 4, None, "Oscillate (512K,4T)"),
        ("adv3c_skew_oscillating.gz", 256, 4, None, "Oscillate (256K,4T)"),
        ("adv3c_skew_oscillating.gz", 256, 8, None, "Oscillate (256K,8T)"),
        ("adv3d_skew_large_56m.gz", 1024, 4, None, "Large56M (1024K,4T)"),
        ("adv3d_skew_large_56m.gz", 1024, 8, None, "Large56M (1024K,8T)"),
        ("adv3a_skew_50L0_50L6.gz", 512, 4, Some(0.05), "ISIZE-Wrap(>4G 0.05x)"),
        ("adv3a_skew_50L0_50L6.gz", 512, 4, Some(4.0), "ISIZE-Bomb(4.0x)"),
    ];
    for (fname, ck, t, u_mult, label) in skew_cases {
        let members = load_allowed_gz(&synth_dir.join(fname));
        let m = &members[0];
        let u_ov = u_mult.map(|f| (m.raw.len() as f64 * f) as usize);
        let d = simulate_diop_exact(m, ck, t, u_ov, 0.03);
        let r = d.total_raw as f64;
        println!(
            "{:<30} {:>4} {:>3} {:>5.1}% {:>5.1}% {:>5.1}% {:>6.1}% {:>6.1}% {:>6.1}% {:>7.3} {:>7.3} {:>7.2} {:>10} {:>8}",
            label, ck, t,
            100.0 * d.in_out_bytes as f64 / r,
            100.0 * d.spill_bytes as f64 / r,
            100.0 * d.self_overlap_bytes as f64 / r,
            100.0 * d.raw_bridge_bytes as f64 / r,
            100.0 * d.raw_bridge_virgin_fault_bytes as f64 / r,
            100.0 * d.sparse_bridge_union_bytes as f64 / r,
            d.cold_writes_raw_bridge_bb,
            d.cold_writes_sparse_bridge_bb,
            d.evicted_dram_rw_bb,
            d.literal_order_corrupted_bytes,
            d.fixed_order_corrupted_bytes
        );
    }
    // Also check calibration corpora for literal_order_corrupted_bytes!
    println!("  Calibration DIOP byte-exactness check (literal Step-4c order vs fixed order):");
    for &(fname, ck) in &[
        ("cg_wd-16.json.gz", 256usize),
        ("cg_wd-16.json.gz", 1024usize),
        ("cg_source-8.tar.gz", 256usize),
        ("cg_binary-8.tar.gz", 256usize),
        ("cg_binary-8.tar.gz", 1024usize),
    ] {
        let members = load_allowed_gz(&cal_dir.join(fname));
        let m = &members[0];
        let d = simulate_diop_exact(m, ck, 4, None, 0.03);
        println!(
            "    {:<20} {:>4}K 4T: spill={:.1}% rawBr={:.1}% spBrU={:.1}% signFlips={} | LIT_CORRUPTED={} B, FIXED_CORRUPTED={} B",
            fname, ck,
            100.0 * d.spill_bytes as f64 / d.total_raw as f64,
            100.0 * d.raw_bridge_bytes as f64 / d.total_raw as f64,
            100.0 * d.sparse_bridge_union_bytes as f64 / d.total_raw as f64,
            d.sign_flips_inside_partitions,
            d.literal_order_corrupted_bytes,
            d.fixed_order_corrupted_bytes
        );
    }

    // =========================================================================
    // SUITE 4: COLLISION STORM, FIXED BLOCKS, STORED COLLISIONS
    // =========================================================================
    println!("\n================================================================================");
    println!("SUITE 4: COLLISION STORMS, FIXED-BLOCK & DYNAMIC-BLOCK ALPHABET SHIFTS");
    println!("================================================================================");
    for &(fname, ck) in &[
        ("adv4a_ascii_to_bin256.gz", 512usize),
        ("adv4b_drift_coll_36k.gz", 256usize),
        ("adv4c_drift_coll_8k.gz", 256usize),
        ("adv4d_drift_all_fixed.gz", 256usize),
        ("adv4e_drift_dyn_fix.gz", 256usize),
        ("adv4f_drift_stored_coll.gz", 256usize),
    ] {
        let members = load_allowed_gz(&synth_dir.join(fname));
        let m = &members[0];
        println!("\n--- {} (chunk={}K, raw={:.2} MiB) ---", fname, ck, m.raw.len() as f64 / 1048576.0);
        let base_st = simulate_palette_member(m, ck, PalettePolicy::Baseline6A);
        let base_ir = base_st.spec_core_ir_per_byte();
        println!("    {:<17} {:>7} {:>8} {:>9} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6}",
            "Policy", "DirCov%", "SpecIr/B", "DeltaVs6A", "Hit", "Coll", "Rm32K", "Bail", "ReEnt", "ProEx", "Epoch");
        for &pol in &[
            PalettePolicy::Baseline6A,
            PalettePolicy::Inv1Pdac,
            PalettePolicy::Inv2Ibp,
            PalettePolicy::Inv3GhostU8,
            PalettePolicy::Hardened,
        ] {
            let st = simulate_palette_member(m, ck, pol);
            let ir = st.spec_core_ir_per_byte();
            let d_pct = 100.0 * (ir - base_ir) / base_ir.max(1e-9);
            println!(
                "    {:<17} {:>6.1}% {:>8.3} {:>+8.2}% {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6}",
                pol.name(), st.direct_coverage_pct(), ir, d_pct,
                st.probes_pal_hit + st.probes_k0_hit,
                st.collisions_total, st.coll_live_remap, st.coll_bailouts,
                st.reentries_after_bailout, st.proactive_blk_exits, st.epochs_total
            );
        }
    }

    // =========================================================================
    // SUITE 5: L1 vs L9 EXTREMES, SHORT CHUNKS, MULTI-MEMBER & CALIBRATION ANCHORS
    // =========================================================================
    println!("\n================================================================================");
    println!("SUITE 5: L1 vs L9 EXTREMES, MULTI-MEMBER & CALIBRATION ANCHORS");
    println!("================================================================================");
    let s5_cases: Vec<(PathBuf, &str, usize)> = vec![
        (synth_dir.join("adv5a_json_l1.gz"), "stat:json_l1", 256),
        (synth_dir.join("adv5b_json_l9.gz"), "stat:json_l9", 256),
        (synth_dir.join("adv5a_drift_json_l1.gz"), "drift:json_l1", 256),
        (synth_dir.join("adv5b_drift_json_l9.gz"), "drift:json_l9", 256),
        (synth_dir.join("adv5c_drift_utf8_l1.gz"), "drift:utf8_l1", 512),
        (synth_dir.join("adv5d_drift_utf8_l9.gz"), "drift:utf8_l9", 512),
        (cal_dir.join("source-small.tar.gz"), "cal:source-small", 64),
        (cal_dir.join("source-small.tar.gz"), "cal:source-small", 128),
        (cal_dir.join("cal_wd-2.json.gz"), "cal:cal_wd-2", 64),
        (cal_dir.join("cal_wd-2.json.gz"), "cal:cal_wd-2", 128),
        (cal_dir.join("cg_wd-16.json.gz"), "cal:cg_wd-16", 1024),
        (cal_dir.join("cg_source-8.tar.gz"), "cal:cg_source-8", 512),
        (cal_dir.join("cg_binary-8.tar.gz"), "cal:cg_binary-8", 1024),
    ];
    println!(
        "{:<18} {:>4} {:>6} {:>6} {:>7} {:>7} {:>7} {:>8} {:>8} {:>9} {:>10}",
        "Corpus", "ChkK", "AvgLen", "Cmds/K", "6ACov%", "PDhCov%", "Simd%", "6AIr/B", "PDhIr/B", "TP128Bail", "TP256Bail"
    );
    for (path, label, ck) in &s5_cases {
        let members = load_allowed_gz(path);
        let m = &members[0];
        let chunks = plan_chunks(m, *ck);
        let mut tot_m = 0usize;
        let mut tot_mb = 0usize;
        let mut tot_cmds = 0usize;
        let mut tot_raw = 0usize;
        for &(b0, b1, cb, _) in chunks.iter().skip(1) {
            let op = chunk_op_stats(m, b0, b1, cb);
            tot_m += op.matches;
            tot_mb += op.match_bytes;
            tot_cmds += op.cmds;
            tot_raw += op.raw_bytes;
        }
        let s6a = simulate_palette_member(m, *ck, PalettePolicy::Baseline6A);
        let spd = simulate_palette_member(m, *ck, PalettePolicy::Hardened);
        let dp = if *label == "drift:json_l1" || *label == "drift:json_l9" {
            Some(dump_dir.join(format!("{}_256k.bin", label.replace(':', "_"))))
        } else {
            None
        };
        let tp128 = simulate_tailphi_member(m, *ck, 128 * 1024, 320, dp.as_deref());
        let tp256 = simulate_tailphi_member(m, *ck, 256 * 1024, 320, None);
        println!(
            "{:<18} {:>4} {:>6.1} {:>6.1} {:>6.1}% {:>6.1}% {:>6.1}% {:>8.2} {:>8.2} {:>3}/{:<2}({:>2}m) {:>3}/{:<2}({:>2}m)",
            label, ck,
            tot_mb as f64 / tot_m.max(1) as f64,
            1024.0 * tot_cmds as f64 / tot_raw.max(1) as f64,
            s6a.direct_coverage_pct(),
            spd.direct_coverage_pct(),
            spd.simd_tier_pct(),
            s6a.spec_core_ir_per_byte(),
            spd.spec_core_ir_per_byte(),
            tp128.pre_gate_bailouts + tp128.mid_trace_bailouts, tp128.spec_chunks, tp128.mid_trace_bailouts,
            tp256.pre_gate_bailouts + tp256.mid_trace_bailouts, tp256.spec_chunks, tp256.mid_trace_bailouts
        );
    }

    // Multi-member verification
    let mm = load_allowed_gz(&synth_dir.join("adv5f_multimember_mixed.gz"));
    println!("\n  Multi-member test (adv5f_multimember_mixed.gz): {} members parsed & CRC-verified:", mm.len());
    for (mi, mem) in mm.iter().enumerate() {
        let spd = simulate_palette_member(mem, 256, PalettePolicy::Hardened);
        println!(
            "    Member #{}: raw={:.2} MiB, spec_chunks={}, PD-hardened cov={:.1}%, exact={}",
            mi, mem.raw.len() as f64 / 1048576.0, spd.spec_chunks, spd.direct_coverage_pct(), spd.verified_exact
        );
    }

    // =========================================================================
    // SUITE 6: UNIFIED ARCHITECTURE & DISCRETE-EVENT DAG STRESS TEST (4T & 8T)
    // =========================================================================
    println!("\n================================================================================");
    println!("SUITE 6: DISCRETE-EVENT DAG CRITICAL-PATH & COMPOSITION SYNTHESIS (4T & 8T)");
    println!("================================================================================");
    let dag_cases: Vec<(PathBuf, &str, usize)> = vec![
        (cal_dir.join("cg_wd-16.json.gz"), "cal:cg_wd-16", 256),
        (cal_dir.join("cg_wd-16.json.gz"), "cal:cg_wd-16", 512),
        (cal_dir.join("cg_source-8.tar.gz"), "cal:cg_source-8", 256),
        (cal_dir.join("cg_binary-8.tar.gz"), "cal:cg_binary-8", 512),
        (synth_dir.join("adv1b_utf8_42free_maxdense.gz"), "utf8_stat_42f", 256),
        (synth_dir.join("adv1e_utf8_drift_42free.gz"), "utf8_drft_42f", 256),
        (synth_dir.join("adv2a_bin256_nonextinct_k10.gz"), "bin256_k10", 512),
        (synth_dir.join("adv2b_bin256_nonextinct_k512.gz"), "bin256_k512", 512),
        (synth_dir.join("adv3a_skew_50L0_50L6.gz"), "skew_L0L6_13M", 256),
        (synth_dir.join("adv3d_skew_large_56m.gz"), "skew_56M_LLC", 1024),
        (synth_dir.join("adv4b_drift_coll_36k.gz"), "coll_storm_36k", 256),
        (synth_dir.join("adv4c_drift_coll_8k.gz"), "coll_storm_8k", 256),
        (synth_dir.join("adv4d_drift_all_fixed.gz"), "all_fixed_asc", 256),
        (synth_dir.join("adv5a_drift_json_l1.gz"), "drift_json_l1", 256),
        (synth_dir.join("adv5b_drift_json_l9.gz"), "drift_json_l9", 256),
    ];

    for &threads in &[4usize, 8usize] {
        println!("\n--- Discrete-Event DAG Comparison at t = {} threads ---", threads);
        println!(
            "{:<17} {:>4} {:>2} | {:>7} | {:>12} | {:>12} | {:>12} | {:>12}",
            "Workload", "ChkK", "N", "M3aIr/B", "PDh(Ir/Spd)", "SFTOK(Ir/Spd)", "Joint(Ir/Spd)", "SF-WaitUs"
        );
        for (path, label, ck) in &dag_cases {
            let members = load_allowed_gz(path);
            let m = &members[0];
            let costs = build_chunk_costs(m, *ck, PalettePolicy::Hardened);
            let n = costs.len();
            // 1. M3a baseline (DirectC0 + all BridgeM3a)
            let mut cls_m3a = vec![ChunkClass::BridgeM3a; n];
            cls_m3a[0] = ChunkClass::DirectC0;
            let r_m3a = simulate_dag_schedule(&costs, &cls_m3a, threads, None);

            // 2. PD-hardened (DirectC0 + all BridgePd — represents stream PD-hardened)
            let mut cls_pd = vec![ChunkClass::BridgePd; n];
            cls_pd[0] = ChunkClass::DirectC0;
            let r_pd = simulate_dag_schedule(&costs, &cls_pd, threads, Some(r_m3a.wall_us));

            // 3. SF-TOK pure (DirectC0 + f* RingFreeTok + (1-f*) BridgeM3a — F9-safe fresh!)
            let cls_sf = assign_sftok_classes(n, threads, false);
            let r_sf = simulate_dag_schedule(&costs, &cls_sf, threads, Some(r_m3a.wall_us));

            // 4. Joint (DirectC0 + f* RingFreeTok + (1-f*) BridgePd — stream unified!)
            let cls_jt = assign_sftok_classes(n, threads, true);
            let r_jt = simulate_dag_schedule(&costs, &cls_jt, threads, Some(r_m3a.wall_us));

            println!(
                "{:<17} {:>4} {:>2} | {:>7.2} | {:>5.2}/{:>5.2}x | {:>5.2}/{:>5.2}x | {:>5.2}/{:>5.2}x | {:>9.0}",
                label, ck, n,
                r_m3a.ir_per_byte,
                r_pd.ir_per_byte, r_pd.speedup_vs_m3a,
                r_sf.ir_per_byte, r_sf.speedup_vs_m3a,
                r_jt.ir_per_byte, r_jt.speedup_vs_m3a,
                r_sf.pass2_serial_wait_us
            );
        }
    }
}

fn run_torture_suite(synth_dir: &Path, dump_dir: &Path) {
    println!("================================================================================");
    println!("FAST-COLLAPSING TORTURE SUITE (UTF-8 42-FREE, COLLISION STORMS, FIXED, L1/L9)");
    println!("================================================================================");
    let final_only = std::env::args().any(|a| a == "--final");
    let cases_torture: &[(&str, usize)] = &[
        ("adv1g_utf8_collapse_42free.gz", 512),
        ("adv1g_utf8_collapse_42free.gz", 256),
        ("adv4g_storm_36k.gz", 256),
        ("adv4h_storm_8k.gz", 256),
        ("adv4i_fixed_collapse.gz", 256),
        ("adv4j_dyn_fix_collapse.gz", 256),
        ("adv4k_stored_coll_collapse.gz", 256),
        ("adv4l_ascii_then_bin_collapse.gz", 512),
        ("adv5g_collapse_l1.gz", 256),
        ("adv5h_collapse_l9.gz", 256),
    ];
    let cases_final: &[(&str, usize)] = &[
        ("adv1h_utf8_42free_compact.gz", 1024),
        ("adv1h_utf8_42free_compact.gz", 512),
        ("adv1i_utf8_42free_l1.gz", 1024),
        ("adv4m_engage_then_bin256.gz", 1024),
        ("adv4n_fixed_compact.gz", 512),
        ("adv4o_compact_storm_36k.gz", 256),
    ];
    let cases = if final_only { cases_final } else { cases_torture };

    for &(fname, ck) in cases {
        let members = load_allowed_gz(&synth_dir.join(fname));
        let m = &members[0];
        println!("\n--- {} (chunk={}K, raw={:.2} MiB, blks={}) ---", fname, ck, m.raw.len() as f64 / 1048576.0, m.block_starts.len());
        let decay = dom_decay_census(m, ck);
        for d in decay.iter().take(3) {
            let m64 = d.milestones.get(&64).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m128 = d.milestones.get(&128).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m256 = d.milestones.get(&256).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            let m512 = d.milestones.get(&512).map(|x| format!("{}/{}", x.0, x.1)).unwrap_or("-".into());
            println!(
                "  DOM c#{} ({:.2}M): @64K={} @128K={} @256K={} @512K={} END={}/{} (m={:.1}%) | <=128@{} <=42@{} <=16@{} K=0@{}",
                d.chunk_idx, d.raw_len as f64 / 1048576.0, m64, m128, m256, m512,
                d.end_active_dom, d.end_u_free, d.end_marker_pct,
                format_off(d.first_le_128_off), format_off(d.first_le_42_off),
                format_off(d.first_le_16_off), format_off(d.first_k0_off)
            );
        }
        let base_st = simulate_palette_member(m, ck, PalettePolicy::Baseline6A);
        let base_ir = base_st.spec_core_ir_per_byte();
        println!("    {:<17} {:>7} {:>6} {:>7} {:>8} {:>9} {:>4} {:>4} {:>4} {:>4} {:>4} {:>5} {:>5}",
            "Policy", "DirCov%", "Simd%", "TokB/B", "SpecIr/B", "Delta6A", "Hit", "Coll", "Rm32", "Bail", "ReEn", "ProEx", "Epch");
        for &pol in &[
            PalettePolicy::Baseline6A,
            PalettePolicy::Inv1Pdac,
            PalettePolicy::Inv2Ibp,
            PalettePolicy::Inv3GhostU8,
            PalettePolicy::Hardened,
        ] {
            let st = simulate_palette_member(m, ck, pol);
            let ir = st.spec_core_ir_per_byte();
            let dpct = 100.0 * (ir - base_ir) / base_ir.max(1e-9);
            println!(
                "    {:<17} {:>6.1}% {:>5.1}% {:>7.3} {:>8.3} {:>+8.2}% {:>4} {:>4} {:>4} {:>4} {:>4} {:>5} {:>5}",
                pol.name(), st.direct_coverage_pct(), st.simd_tier_pct(), st.tok_buf_bb(),
                ir, dpct,
                st.probes_pal_hit + st.probes_k0_hit,
                st.collisions_total, st.coll_live_remap, st.coll_bailouts,
                st.reentries_after_bailout, st.proactive_blk_exits, st.epochs_total
            );
        }
        let dp = if fname == "adv1g_utf8_collapse_42free.gz" && ck == 512 {
            Some(dump_dir.join("adv1g_42f_512k.bin"))
        } else if fname == "adv5g_collapse_l1.gz" || fname == "adv5h_collapse_l9.gz" {
            Some(dump_dir.join(format!("{}_256k.bin", &fname[..5])))
        } else {
            None
        };
        let tp128 = simulate_tailphi_member(m, ck, 128 * 1024, 320, dp.as_deref());
        let tp256 = simulate_tailphi_member(m, ck, 256 * 1024, 320, None);
        println!(
            "  TailPhi T=128K: k_avg={:.1} max={} s3_ok={}/{} pre={} mid={} hops={} scan={:.1}% | T=256K: k_avg={:.1} max={} s3_ok={}/{} pre={} mid={} hops={} scan={:.1}%",
            tp128.sum_k_tail as f64 / tp128.spec_chunks.max(1) as f64, tp128.max_k_tail,
            tp128.s3_success_chunks, tp128.spec_chunks, tp128.pre_gate_bailouts, tp128.mid_trace_bailouts,
            tp128.s3_hops, 100.0 * tp128.s3_cmds_scanned as f64 / tp128.total_cmds.max(1) as f64,
            tp256.sum_k_tail as f64 / tp256.spec_chunks.max(1) as f64, tp256.max_k_tail,
            tp256.s3_success_chunks, tp256.spec_chunks, tp256.pre_gate_bailouts, tp256.mid_trace_bailouts,
            tp256.s3_hops, 100.0 * tp256.s3_cmds_scanned as f64 / tp256.total_cmds.max(1) as f64
        );
    }

    // DAG comparison on torture workloads at t = 4 and t = 8!
    println!("\n--- Torture DAG Comparison (t = 4 and t = 8) ---");
    for &threads in &[4usize, 8usize] {
        println!("\n  t = {} threads:", threads);
        println!(
            "  {:<24} {:>4} {:>2} | {:>7} | {:>12} | {:>12} | {:>12}",
            "Workload", "ChkK", "N", "M3aIr/B", "PDh(Ir/Spd)", "SFTOK(Ir/Spd)", "Joint(Ir/Spd)"
        );
        for &(fname, ck) in &[
            ("adv1g_utf8_collapse_42free.gz", 512usize),
            ("adv4g_storm_36k.gz", 256usize),
            ("adv4h_storm_8k.gz", 256usize),
            ("adv4i_fixed_collapse.gz", 256usize),
            ("adv4j_dyn_fix_collapse.gz", 256usize),
            ("adv4l_ascii_then_bin_collapse.gz", 512usize),
            ("adv5g_collapse_l1.gz", 256usize),
            ("adv5h_collapse_l9.gz", 256usize),
        ] {
            let members = load_allowed_gz(&synth_dir.join(fname));
            let m = &members[0];
            let costs = build_chunk_costs(m, ck, PalettePolicy::Hardened);
            let n = costs.len();
            let mut cls_m3a = vec![ChunkClass::BridgeM3a; n];
            cls_m3a[0] = ChunkClass::DirectC0;
            let r_m3a = simulate_dag_schedule(&costs, &cls_m3a, threads, None);
            let mut cls_pd = vec![ChunkClass::BridgePd; n];
            cls_pd[0] = ChunkClass::DirectC0;
            let r_pd = simulate_dag_schedule(&costs, &cls_pd, threads, Some(r_m3a.wall_us));
            let cls_sf = assign_sftok_classes(n, threads, false);
            let r_sf = simulate_dag_schedule(&costs, &cls_sf, threads, Some(r_m3a.wall_us));
            let cls_jt = assign_sftok_classes(n, threads, true);
            let r_jt = simulate_dag_schedule(&costs, &cls_jt, threads, Some(r_m3a.wall_us));
            println!(
                "  {:<24} {:>4} {:>2} | {:>7.2} | {:>5.2}/{:>5.2}x | {:>5.2}/{:>5.2}x | {:>5.2}/{:>5.2}x",
                &fname[..fname.len().min(24)], ck, n,
                r_m3a.ir_per_byte,
                r_pd.ir_per_byte, r_pd.speedup_vs_m3a,
                r_sf.ir_per_byte, r_sf.speedup_vs_m3a,
                r_jt.ir_per_byte, r_jt.speedup_vs_m3a
            );
        }
    }
}

