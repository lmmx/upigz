#![forbid(unsafe_code)]
//! CLI harness for Wave 5 cross-cutting defect reproducers, verification, and Cachegrind runs.

use std::env;
use std::fs;
use std::path::PathBuf;
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::{
    decode_fresh_padded_composed_stats, decode_stream_padded_composed_with_scratch,
    M3aStreamScratch, RewindSize,
};
use upigz_w5_repairs::probes::{
    baseline_finder_stats, census_tables, lookup_match_probe, run_baseline_match_probe,
    MATCH_PROBES,
};

fn corpus_path(name: &str) -> PathBuf {
    let dir = env::var("UPIGZ_CORPORA").expect("set UPIGZ_CORPORA");
    PathBuf::from(dir).join(name)
}

fn usage() -> ! {
    eprintln!(
        "usage: upigz_w5_repairs <subcmd> ...\n\
         subcmds:\n\
           probe-base <probe_name> <none|direct|p1|p2>\n\
           cg-base <file> <fresh|stream|none> <chunk_bytes>\n\
           finder-base <file> <chunk_bytes>\n\
           census <file>..."
    );
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        usage();
    }
    match args[1].as_str() {
        "probe-base" => {
            if args.len() != 4 {
                usage();
            }
            let spec = lookup_match_probe(&args[2]).unwrap_or_else(|| {
                eprintln!(
                    "unknown probe '{}'; valid: {:?}",
                    args[2],
                    MATCH_PROBES.iter().map(|p| p.name).collect::<Vec<_>>()
                );
                std::process::exit(2);
            });
            let (n, crc) = run_baseline_match_probe(spec, &args[3]).expect("probe failed");
            println!("PROBE {} phase={} out={} crc={:08x}", spec.name, args[3], n, crc);
        }
        "cg-base" => {
            if args.len() != 5 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let mode = args[3].as_str();
            let chunk_bytes: usize = args[4].parse().expect("chunk_bytes");
            let padded = pad_input(&data);
            if mode == "none" {
                println!("CG_BASE file={} mode=none bytes={}", args[2], padded.len());
                return;
            }
            if mode == "fresh" {
                let (out, st) = decode_fresh_padded_composed_stats(
                    &padded,
                    data.len(),
                    1,
                    chunk_bytes,
                    RewindSize::R192K,
                )
                .expect("decode fresh");
                println!(
                    "CG_BASE file={} mode=fresh chunk={} out={} members={} chunks={} fp_ret={} crc={:08x}",
                    args[2], chunk_bytes, out.len(), st.members, st.chunks_found, st.fp_recoveries, st.crc32_last
                );
            } else if mode == "stream" {
                let mut sink = Vec::new();
                let mut sc = M3aStreamScratch::default();
                let st = decode_stream_padded_composed_with_scratch(
                    &padded,
                    data.len(),
                    1,
                    chunk_bytes,
                    3,
                    RewindSize::R192K,
                    &mut sink,
                    &mut sc,
                )
                .expect("decode stream");
                println!(
                    "CG_BASE file={} mode=stream chunk={} out={} members={} chunks={} fp_ret={} crc={:08x}",
                    args[2], chunk_bytes, st.out_bytes, st.members, st.chunks_found, st.fp_recoveries, st.crc32_last
                );
            } else {
                usage();
            }
        }
        "finder-base" => {
            if args.len() != 4 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
            let (_m, total, starts) = baseline_finder_stats(&data, chunk_bytes);
            println!(
                "FINDER_BASE file={} chunk={} gz_bytes={} starts={} first5={:?}",
                args[2],
                chunk_bytes,
                data.len(),
                total,
                &starts[..starts.len().min(5)]
            );
        }
        "census" => {
            if args.len() < 3 {
                usage();
            }
            for f in &args[2..] {
                let data = fs::read(corpus_path(f)).expect("read corpus");
                let c = census_tables(&data).expect("census");
                println!(
                    "CENSUS {} dyn={} lit_max>11={} lit_min>11={} lit_inc={} lit_fb={} dist_max>8={} dist_min>8={} dist_inc={} dist_empty={} dist_fb={}",
                    f,
                    c.dyn_blocks,
                    c.lit_max_gt_11,
                    c.lit_min_gt_11,
                    c.lit_incomplete,
                    c.build_opt_fallback_lit,
                    c.dist_max_gt_8,
                    c.dist_min_gt_8,
                    c.dist_incomplete,
                    c.dist_empty,
                    c.build_opt_fallback_dist
                );
            }
        }
        _ => usage(),
    }
}
