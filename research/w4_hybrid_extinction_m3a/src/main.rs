#![forbid(unsafe_code)]
//! Wave 4 Peer 6 CLI harness (CP1 census).

use std::env;
use std::fs;
use w4_hybrid_extinction_m3a::census::{run_census, CensusStats};

fn print_json(all: &[CensusStats]) {
    println!("[");
    for (idx, s) in all.iter().enumerate() {
        let out_f = s.total_out.max(1) as f64;
        let ch_f = s.chunks_kept.max(1) as f64;
        println!("  {{");
        println!("    \"corpus\": \"{}\",", s.corpus);
        println!("    \"chunk_bytes\": {},", s.chunk_bytes);
        println!("    \"gz_bytes\": {},", s.gz_bytes);
        println!("    \"members\": {},", s.members);
        println!("    \"chunks_found\": {},", s.chunks_found);
        println!("    \"chunks_kept\": {},", s.chunks_kept);
        println!("    \"fp_recoveries\": {},", s.fp_recoveries);
        println!("    \"chunks_lt_32k\": {},", s.chunks_lt_32k);
        println!("    \"chunks_lt_64k\": {},", s.chunks_lt_64k);
        println!("    \"total_out\": {},", s.total_out);
        println!("    \"total_blocks\": {},", s.total_blocks);
        println!("    \"stored_blocks\": {},", s.stored_blocks);
        println!("    \"stored_bytes\": {},", s.stored_bytes);
        println!("    \"stored_ge32k_blocks\": {},", s.stored_ge32k_blocks);
        println!("    \"rw192_extinct_chunks\": {},", s.rw192_extinct_chunks);
        println!("    \"rw192_extinct_chunk_frac\": {:.6},", s.rw192_extinct_chunks as f64 / ch_f);
        println!("    \"rw192_tail_bytes\": {},", s.rw192_tail_bytes);
        println!("    \"rw192_tail_frac\": {:.6},", s.rw192_tail_bytes as f64 / out_f);
        println!("    \"rw192_tail_lits\": {},", s.rw192_tail_lits);
        println!("    \"rw192_tail_matches\": {},", s.rw192_tail_matches);
        println!("    \"rw192_tail_cmds\": {},", s.rw192_tail_cmds);
        println!("    \"rw192_tail_blocks\": {},", s.rw192_tail_blocks);
        println!("    \"rw192_checks_extinct\": {},", s.rw192_checks_extinct);
        println!("    \"rw192_checks_alive\": {},", s.rw192_checks_alive);
        println!("    \"rws192_extinct_chunks\": {},", s.rws192_extinct_chunks);
        println!("    \"rws192_tail_bytes\": {},", s.rws192_tail_bytes);
        println!("    \"rws192_tail_frac\": {:.6},", s.rws192_tail_bytes as f64 / out_f);
        println!("    \"rw160_extinct_chunks\": {},", s.rw160_extinct_chunks);
        println!("    \"rw160_tail_bytes\": {},", s.rw160_tail_bytes);
        println!("    \"rw160_tail_frac\": {:.6},", s.rw160_tail_bytes as f64 / out_f);
        println!("    \"rw160_checks_alive\": {},", s.rw160_checks_alive);
        println!("    \"blk_extinct_chunks\": {},", s.blk_extinct_chunks);
        println!("    \"blk_tail_bytes\": {},", s.blk_tail_bytes);
        println!("    \"blk_tail_frac\": {:.6},", s.blk_tail_bytes as f64 / out_f);
        println!("    \"blk_checks_alive\": {},", s.blk_checks_alive);
        println!("    \"oracle_extinct_chunks\": {},", s.oracle_extinct_chunks);
        println!("    \"oracle_tail_bytes\": {},", s.oracle_tail_bytes);
        println!("    \"oracle_tail_frac\": {:.6},", s.oracle_tail_bytes as f64 / out_f);
        println!("    \"total_lits\": {},", s.total_lits);
        println!("    \"total_matches\": {},", s.total_matches);
        println!("    \"total_cmds\": {},", s.total_cmds);
        println!("    \"lit_only_flushes\": {},", s.lit_only_flushes);
        println!("    \"lits_per_b\": {:.6},", s.total_lits as f64 / out_f);
        println!("    \"matches_per_b\": {:.6},", s.total_matches as f64 / out_f);
        println!("    \"cmds_per_b\": {:.6},", s.total_cmds as f64 / out_f);
        println!("    \"sym_per_b\": {:.6},", (s.total_lits + s.total_matches) as f64 / out_f);
        println!("    \"cmd_bytes_per_b\": {:.6},", (s.total_cmds * 4) as f64 / out_f);
        println!("    \"tok_bytes_per_b\": {:.6},", (s.total_lits + s.total_cmds * 4) as f64 / out_f);
        println!("    \"total_rewinds_192k\": {},", s.total_rewinds_192k);
        println!("    \"total_rewinds_160k\": {},", s.total_rewinds_160k);
        println!("    \"lit_run_gt8_frac\": {:.6},", s.lit_run_gt8_on_match as f64 / s.total_matches.max(1) as f64);
        println!("    \"lit_run_gt510_flushes\": {},", s.lit_run_gt510_flushes);
        let mf = s.total_matches.max(1) as f64;
        println!("    \"dist_le_128_frac\": {:.6},", s.dist_le_128 as f64 / mf);
        println!("    \"dist_le_512_frac\": {:.6},", s.dist_le_512 as f64 / mf);
        println!("    \"dist_le_1024_frac\": {:.6},", s.dist_le_1024 as f64 / mf);
        println!("    \"dist_le_2048_frac\": {:.6},", s.dist_le_2048 as f64 / mf);
        println!("    \"dist_le_4096_frac\": {:.6},", s.dist_le_4096 as f64 / mf);
        println!("    \"dist_le_8192_frac\": {:.6},", s.dist_le_8192 as f64 / mf);
        println!("    \"dist_le_16384_frac\": {:.6},", s.dist_le_16384 as f64 / mf);
        println!("    \"len_le_6_frac\": {:.6},", s.len_le_6 as f64 / mf);
        println!("    \"len_le_10_frac\": {:.6},", s.len_le_10 as f64 / mf);
        println!("    \"len_le_18_frac\": {:.6},", s.len_le_18 as f64 / mf);
        println!("    \"len_le_34_frac\": {:.6},", s.len_le_34 as f64 / mf);
        println!("    \"lit_run_eq_0_frac\": {:.6},", s.lit_run_eq_0 as f64 / mf);
        println!("    \"lit_run_le_1_frac\": {:.6},", s.lit_run_le_1 as f64 / mf);
        println!("    \"lit_run_le_3_frac\": {:.6},", s.lit_run_le_3 as f64 / mf);
        println!("    \"lit_run_le_7_frac\": {:.6},", s.lit_run_le_7 as f64 / mf);
        println!("    \"packings\": [");
        for (pi, p) in s.packings.iter().enumerate() {
            let cf = p.total_cmds.max(1) as f64;
            let fit_f = p.fits as f64 / cf;
            let trans_f = p.transitions as f64 / cf;
            let avg_bytes = 2.0 * fit_f + 4.0 * (1.0 - fit_f);
            let cmd_bb = avg_bytes * (s.total_cmds as f64) / out_f;
            println!(
                "      {{\"name\": \"{}\", \"fit_frac\": {:.6}, \"trans_frac\": {:.6}, \"avg_bytes_per_cmd\": {:.4}, \"cmd_bytes_per_b\": {:.6}}}{}",
                p.name, fit_f, trans_f, avg_bytes, cmd_bb,
                if pi + 1 < s.packings.len() { "," } else { "" }
            );
        }
        println!("    ]");
        println!("  }}{}", if idx + 1 < all.len() { "," } else { "" });
    }
    println!("]");
}

fn cmd_census(args: &[String]) {
    let dir = args
        .first()
        .cloned()
        .or_else(|| env::var("UPIGZ_CORPORA").ok())
        .expect("corpora dir or UPIGZ_CORPORA required");
    let corpora = [
        ("wd-64", "wd-64.json.gz"),
        ("source-32", "source-32.tar.gz"),
        ("binary-32", "binary-32.tar.gz"),
        ("heldout-docs", "heldout-docs.tar.gz"),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz"),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz"),
        ("heldout-stored", "heldout-stored.gz"),
    ];
    let chunk_sizes = [64 * 1024usize, 256 * 1024usize, 1024 * 1024usize];
    let mut results = Vec::new();
    for (cname, fname) in corpora {
        let path = format!("{dir}/{fname}");
        let raw = fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        for &cb in &chunk_sizes {
            let st = run_census(cname, &raw, cb, 4)
                .unwrap_or_else(|e| panic!("census {cname} cb={cb}: {e}"));
            eprintln!(
                "DONE {:16} cb={:4}K chunks={:4} (fp={:2}) rw192={:5.1}% (ch {:5.1}%) rws192={:5.1}% rw160={:5.1}% blk={:5.1}% oracle={:5.1}% sym/B={:.3} cmd_B/B={:.3}",
                st.corpus,
                cb / 1024,
                st.chunks_kept,
                st.fp_recoveries,
                100.0 * st.rw192_tail_bytes as f64 / st.total_out.max(1) as f64,
                100.0 * st.rw192_extinct_chunks as f64 / st.chunks_kept.max(1) as f64,
                100.0 * st.rws192_tail_bytes as f64 / st.total_out.max(1) as f64,
                100.0 * st.rw160_tail_bytes as f64 / st.total_out.max(1) as f64,
                100.0 * st.blk_tail_bytes as f64 / st.total_out.max(1) as f64,
                100.0 * st.oracle_tail_bytes as f64 / st.total_out.max(1) as f64,
                (st.total_lits + st.total_matches) as f64 / st.total_out.max(1) as f64,
                (st.total_cmds * 4) as f64 / st.total_out.max(1) as f64,
            );
            results.push(st);
        }
    }
    print_json(&results);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("census") => cmd_census(&args[2..]),
        _ => {
            eprintln!("usage: w4_hybrid_extinction_m3a census [corpora_dir]");
            std::process::exit(2);
        }
    }
}
