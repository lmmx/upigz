#![forbid(unsafe_code)]
//! CLI driver for Wave 4 Peer 5 (`w4_huffman_chain_breaker`).

use std::env;
use std::fs;
use std::path::PathBuf;
use w4_huffman_chain_breaker::census::{analyze_gzip, CensusStats};

const CORPORA: &[(&str, &str, &str)] = &[
    ("wd-64", "wd-64.json.gz", "calibration"),
    ("wd-256", "wd-256.json.gz", "calibration"),
    ("source-small", "source-small.tar.gz", "calibration"),
    ("source-32", "source-32.tar.gz", "calibration"),
    ("binary-32", "binary-32.tar.gz", "calibration"),
    ("heldout-wd-tail", "heldout-wd-tail.json.gz", "heldout"),
    ("heldout-docs", "heldout-docs.tar.gz", "heldout"),
    ("heldout-elf-l9", "heldout-elf-l9.tar.gz", "heldout"),
    ("heldout-logs-l1", "heldout-logs-l1.tar.gz", "heldout"),
    ("heldout-small-1m", "heldout-small-1m.tar.gz", "heldout"),
    ("heldout-multimember", "heldout-multimember.gz", "heldout"),
    ("heldout-stored", "heldout-stored.gz", "heldout"),
];

fn stats_to_json(s: &CensusStats, split: &str) -> String {
    let mut parts = Vec::new();
    parts.push(format!("\"corpus\":\"{}\"", s.corpus));
    parts.push(format!("\"split\":\"{}\"", split));
    parts.push(format!("\"gz_bytes\":{}", s.gz_bytes));
    parts.push(format!("\"raw_bytes\":{}", s.raw_bytes));
    parts.push(format!("\"members\":{}", s.members));
    parts.push(format!("\"blocks_total\":{}", s.blocks_total));
    parts.push(format!("\"blocks_stored\":{}", s.blocks_stored));
    parts.push(format!("\"blocks_fixed\":{}", s.blocks_fixed));
    parts.push(format!("\"blocks_dynamic\":{}", s.blocks_dynamic));
    parts.push(format!("\"total_lits\":{}", s.total_lits));
    parts.push(format!("\"total_matches\":{}", s.total_matches));
    parts.push(format!("\"total_match_bytes\":{}", s.total_match_bytes));
    parts.push(format!("\"total_lit_sub_hits\":{}", s.total_lit_sub_hits));
    parts.push(format!("\"total_dist_sub_hits\":{}", s.total_dist_sub_hits));
    parts.push(format!("\"total_lit_bits\":{}", s.total_lit_bits));
    parts.push(format!("\"total_len_bits\":{}", s.total_len_bits));
    parts.push(format!("\"total_len_extra_bits\":{}", s.total_len_extra_bits));
    parts.push(format!("\"total_dist_bits\":{}", s.total_dist_bits));
    parts.push(format!("\"total_dist_extra_bits\":{}", s.total_dist_extra_bits));
    parts.push(format!("\"lit_run_hist\":{:?}", s.lit_run_hist));
    parts.push(format!("\"lit_runs_count\":{}", s.lit_runs_count));
    parts.push(format!("\"adj_lit_lit\":{}", s.adj_lit_lit));
    parts.push(format!("\"adj_lit_len\":{}", s.adj_lit_len));
    parts.push(format!("\"adj_len_lit\":{}", s.adj_len_lit));
    parts.push(format!("\"adj_len_len\":{}", s.adj_len_len));
    parts.push(format!("\"sum_count_1_5\":{}", s.sum_count_1_5));
    parts.push(format!("\"sum_count_1_6\":{}", s.sum_count_1_6));
    parts.push(format!("\"blocks_c15_ge_1\":{}", s.blocks_c15_ge_1));
    parts.push(format!("\"blocks_c15_ge_2\":{}", s.blocks_c15_ge_2));
    parts.push(format!("\"blocks_c15_ge_4\":{}", s.blocks_c15_ge_4));
    parts.push(format!("\"blocks_c15_ge_8\":{}", s.blocks_c15_ge_8));
    parts.push(format!("\"blocks_c15_ge_16\":{}", s.blocks_c15_ge_16));
    parts.push(format!("\"sum_short_lit_count_11\":{}", s.sum_short_lit_count_11));
    parts.push(format!("\"sum_short_lit_count_12\":{}", s.sum_short_lit_count_12));
    parts.push(format!("\"pairs_ll_static_11\":{}", s.pairs_ll_static_11));
    parts.push(format!("\"pairs_ll_writes_11\":{}", s.pairs_ll_writes_11));
    parts.push(format!("\"pairs_ll_static_12\":{}", s.pairs_ll_static_12));
    parts.push(format!("\"pairs_ll_writes_12\":{}", s.pairs_ll_writes_12));
    parts.push(format!("\"dyn_lit_lookups_11\":{}", s.dyn_lit_lookups_11));
    parts.push(format!("\"dyn_lit_2hit_11\":{}", s.dyn_lit_2hit_11));
    parts.push(format!("\"dyn_lit_lookups_12\":{}", s.dyn_lit_lookups_12));
    parts.push(format!("\"dyn_lit_2hit_12\":{}", s.dyn_lit_2hit_12));
    parts.push(format!("\"dyn_lit_2hit_11_k2\":{}", s.dyn_lit_2hit_11_k2));
    parts.push(format!("\"dyn_lit_2hit_11_k4\":{}", s.dyn_lit_2hit_11_k4));
    parts.push(format!("\"dyn_lit_2hit_11_k8\":{}", s.dyn_lit_2hit_11_k8));
    parts.push(format!("\"pairs_ll_writes_11_k2\":{}", s.pairs_ll_writes_11_k2));
    parts.push(format!("\"pairs_ll_writes_11_k4\":{}", s.pairs_ll_writes_11_k4));
    parts.push(format!("\"pairs_ll_writes_11_k8\":{}", s.pairs_ll_writes_11_k8));
    parts.push(format!("\"pairs_ll_static_11_k2\":{}", s.pairs_ll_static_11_k2));
    parts.push(format!("\"pairs_ll_static_11_k4\":{}", s.pairs_ll_static_11_k4));
    parts.push(format!("\"pairs_ll_static_11_k8\":{}", s.pairs_ll_static_11_k8));
    parts.push(format!("\"pairs_lm_static_11\":{}", s.pairs_lm_static_11));
    parts.push(format!("\"pairs_lm_writes_11\":{}", s.pairs_lm_writes_11));
    parts.push(format!("\"pairs_lm_static_12\":{}", s.pairs_lm_static_12));
    parts.push(format!("\"pairs_lm_writes_12\":{}", s.pairs_lm_writes_12));
    parts.push(format!("\"dyn_lm_2hit_11\":{}", s.dyn_lm_2hit_11));
    parts.push(format!("\"dyn_lm_2hit_12\":{}", s.dyn_lm_2hit_12));
    parts.push(format!("\"dyn_combined_lookups_11\":{}", s.dyn_combined_lookups_11));
    parts.push(format!("\"dyn_combined_lookups_12\":{}", s.dyn_combined_lookups_12));
    parts.push(format!("\"sim_refills_base\":{}", s.sim_refills_base));
    parts.push(format!("\"sim_refills_5b_single\":{}", s.sim_refills_5b_single));
    parts.push(format!("\"sim_match_cond_refills_base\":{}", s.sim_match_cond_refills_base));
    parts.push(format!("\"sim_dist_exc_refills\":{}", s.sim_dist_exc_refills));
    parts.push(format!("\"sim_lit_sub_hits_fast\":{}", s.sim_lit_sub_hits_fast));
    parts.push(format!("\"sim_dist_sub_hits_fast\":{}", s.sim_dist_sub_hits_fast));
    parts.push(format!("\"sim_lit_fast_3step_full\":{}", s.sim_lit_fast_3step_full));
    parts.push(format!("\"sim_lit_fast_2step_exit\":{}", s.sim_lit_fast_2step_exit));
    parts.push(format!("\"sim_lit_fast_1step_exit\":{}", s.sim_lit_fast_1step_exit));
    parts.push(format!("\"sim_lit_fast_0step_exit\":{}", s.sim_lit_fast_0step_exit));
    parts.push(format!("\"sim_5a_3step_full\":{}", s.sim_5a_3step_full));
    parts.push(format!("\"sim_5a_2step_exit\":{}", s.sim_5a_2step_exit));
    parts.push(format!("\"sim_5a_1step_exit\":{}", s.sim_5a_1step_exit));
    parts.push(format!("\"sim_5a_0step_exit\":{}", s.sim_5a_0step_exit));
    parts.push(format!("\"sim_5a_refills\":{}", s.sim_5a_refills));
    parts.push(format!("\"sim_5a_lit_sub_hits\":{}", s.sim_5a_lit_sub_hits));
    parts.push(format!("\"sum_lit_syms_nonzero\":{}", s.sum_lit_syms_nonzero));
    parts.push(format!("\"sum_dist_syms_nonzero\":{}", s.sum_dist_syms_nonzero));
    parts.push(format!("\"sum_precode_syms_nonzero\":{}", s.sum_precode_syms_nonzero));
    parts.push(format!("\"sum_lit_max_len\":{}", s.sum_lit_max_len));
    parts.push(format!("\"sum_lit_min_len\":{}", s.sum_lit_min_len));
    parts.push(format!("\"sum_lit_sub_entries\":{}", s.sum_lit_sub_entries));
    parts.push(format!("\"sum_dist_sub_entries\":{}", s.sum_dist_sub_entries));
    parts.push(format!("\"sum_lit_doubling_bytes_2048\":{}", s.sum_lit_doubling_bytes_2048));
    parts.push(format!("\"sum_lit_doubling_bytes_4096\":{}", s.sum_lit_doubling_bytes_4096));
    format!("{{{}}}", parts.join(","))
}

fn cmd_census(args: &[String]) -> Result<(), String> {
    let corpora_dir = PathBuf::from(
        env::var("UPIGZ_CORPORA").unwrap_or_else(|_| ".".to_string()),
    );
    let out_path = args.first().map(PathBuf::from);
    let mut rows = Vec::new();
    println!(
        "{:<20} {:>6} {:>9} {:>6} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7}",
        "corpus", "blks", "avg_B", "lits%", "mLen", "c15", "2l11%", "w11/b", "lm11%", "lk_sav%"
    );
    for &(name, file, split) in CORPORA {
        let path = corpora_dir.join(file);
        let data = fs::read(&path).map_err(|e| format!("read {}: {}", path.display(), e))?;
        let st = analyze_gzip(name, &data).map_err(|e| format!("{name}: {e}"))?;
        let hblks = (st.blocks_fixed + st.blocks_dynamic).max(1) as f64;
        let syms = (st.total_lits + st.total_matches).max(1) as f64;
        let avg_b = st.raw_bytes as f64 / st.blocks_total.max(1) as f64;
        let lit_pct = 100.0 * st.total_lits as f64 / st.raw_bytes.max(1) as f64;
        let mlen = st.total_match_bytes as f64 / st.total_matches.max(1) as f64;
        let c15 = st.sum_count_1_5 as f64 / hblks;
        let hit2_pct = 100.0 * st.dyn_lit_2hit_11 as f64 / st.dyn_lit_lookups_11.max(1) as f64;
        let w11_b = st.pairs_ll_writes_11 as f64 / hblks;
        let lm_pct = 100.0 * st.dyn_lm_2hit_11 as f64 / st.total_matches.max(1) as f64;
        let lk_sav = 100.0 * st.dyn_lit_2hit_11 as f64 / syms;
        println!(
            "{:<20} {:>6} {:>9.0} {:>5.1}% {:>6.2} {:>6.2} {:>5.1}% {:>7.1} {:>6.1}% {:>6.2}%",
            name, st.blocks_total, avg_b, lit_pct, mlen, c15, hit2_pct, w11_b, lm_pct, lk_sav
        );
        rows.push(stats_to_json(&st, split));
    }
    if let Some(p) = out_path {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!("[\n{}\n]\n", rows.join(",\n"));
        fs::write(&p, body).map_err(|e| format!("write {}: {e}", p.display()))?;
        eprintln!("wrote census JSON to {}", p.display());
    }
    Ok(())
}

fn cmd_run(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: run <arm: none|fast_bce_crc_1t> <gz_path> [iters]".into());
    }
    let arm = args[0].as_str();
    let gz_path = PathBuf::from(&args[1]);
    let iters: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let data = fs::read(&gz_path).map_err(|e| format!("read {}: {e}", gz_path.display()))?;
    let padded = upigz_integration_candidate::m3a::finder::pad_input(&data);
    let mut out = vec![0u8; (data.len() * 10).max(20 * 1024 * 1024) + 1024];
    let mut total = 0usize;
    let mut crc = 0u32;
    for _ in 0..iters {
        match arm {
            "none" => {
                total = std::hint::black_box(padded.len());
                crc = std::hint::black_box(0);
            }
            "fast_bce_crc_1t" => {
                let (n, c) = w4_huffman_chain_breaker::baseline::decode_fast_bce_crc_prealloc_1t(
                    &padded,
                    data.len(),
                    &mut out,
                )
                .map_err(|e| e.to_string())?;
                total = std::hint::black_box(n);
                crc = std::hint::black_box(c);
            }
            _ => return Err(format!("unknown arm: {arm}")),
        }
    }
    println!("arm={arm} bytes={total} crc={crc:08x}");
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let res = match args.first().map(|s| s.as_str()) {
        Some("census") => cmd_census(&args[1..]),
        Some("run") => cmd_run(&args[1..]),
        _ => {
            eprintln!("usage: w4_huffman_chain_breaker <census|run> ...");
            std::process::exit(2);
        }
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
