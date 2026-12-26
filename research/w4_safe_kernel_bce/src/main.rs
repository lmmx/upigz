#![forbid(unsafe_code)]
//! CLI driver for Wave 4 CP1 baseline & telemetry.

use std::env;
use std::fs;
use w4_safe_kernel_bce::ctrl;
use w4_safe_kernel_bce::stats;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: w4_safe_kernel_bce <telemetry|cg> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "telemetry" => {
            for path in &args[2..] {
                let data = fs::read(path).expect("read");
                let t = stats::collect_telemetry(&data).expect("telemetry");
                let m = t.total_matches.max(1) as f64;
                let dynb = t.blocks_dynamic.max(1) as f64;
                println!(
                    "FILE={} raw={} gz={} blk(s={},f={},d={}) lits={} matches={} avg_len={:.2} \
                     dist[1={:.2}%,2-7={:.2}%,8-15={:.2}%,16-31={:.2}%,32+={:.2}%] \
                     ge_len={:.2}% ge_r8={:.2}% ge_r16={:.2}% ge_r32={:.2}% \
                     len[<=8={:.2}%,9-16={:.2}%,17-32={:.2}%,>32={:.2}%] \
                     sub[lit={:.3}%,dist={:.3}%] dyn[pre/b={:.1},r16/b={:.1},r17/b={:.1},r18/b={:.1},l>11={:.1}%,d>8={:.1}%] \
                     avg_blk_raw={:.0} raw_per_lit={:.2} raw_per_sym={:.2}",
                    path.rsplit('/').next().unwrap_or(path),
                    t.raw_bytes,
                    t.gz_bytes,
                    t.blocks_stored,
                    t.blocks_fixed,
                    t.blocks_dynamic,
                    t.total_lits,
                    t.total_matches,
                    t.match_bytes as f64 / m,
                    100.0 * t.dist_1 as f64 / m,
                    100.0 * t.dist_2_7 as f64 / m,
                    100.0 * t.dist_8_15 as f64 / m,
                    100.0 * t.dist_16_31 as f64 / m,
                    100.0 * t.dist_32_plus as f64 / m,
                    100.0 * t.dist_ge_len as f64 / m,
                    100.0 * t.dist_ge_rounded8 as f64 / m,
                    100.0 * t.dist_ge_rounded16 as f64 / m,
                    100.0 * t.dist_ge_rounded32 as f64 / m,
                    100.0 * t.len_3_8 as f64 / m,
                    100.0 * t.len_9_16 as f64 / m,
                    100.0 * t.len_17_32 as f64 / m,
                    100.0 * t.len_33_plus as f64 / m,
                    100.0 * t.lit_subtable_hits as f64 / (t.total_lits + t.total_matches).max(1) as f64,
                    100.0 * t.dist_subtable_hits as f64 / m,
                    t.dyn_pre_syms as f64 / dynb,
                    t.dyn_rle16 as f64 / dynb,
                    t.dyn_rle17 as f64 / dynb,
                    t.dyn_rle18 as f64 / dynb,
                    100.0 * t.dyn_main_lit_max_gt11 as f64 / dynb,
                    100.0 * t.dyn_main_dist_max_gt8 as f64 / dynb,
                    t.raw_bytes as f64 / (t.blocks_stored + t.blocks_fixed + t.blocks_dynamic).max(1) as f64,
                    t.raw_bytes as f64 / t.total_lits.max(1) as f64,
                    t.raw_bytes as f64 / (t.total_lits + t.total_matches).max(1) as f64,
                );
            }
        }
        "cg" => {
            let mode = args[2].as_str();
            let path = &args[3];
            let data = fs::read(path).expect("read");
            let padded = ctrl::pad_input(&data);
            match mode {
                "none" => {
                    std::hint::black_box(&padded);
                }
                "fast_bce_ctrl" => {
                    let (out, crc) = ctrl::decode_fast_bce_ctrl_fresh(&padded, data.len()).expect("decode");
                    std::hint::black_box((out.len(), crc));
                }
                other => {
                    eprintln!("unknown mode: {other}");
                    std::process::exit(2);
                }
            }
        }
        other => {
            eprintln!("unknown cmd: {other}");
            std::process::exit(2);
        }
    }
}
