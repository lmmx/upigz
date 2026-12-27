//! `upigz_distillate`: CFAR execution distillate recorder, streaming Lackey converter, and micro-probes.

mod branch_trace;
mod core_branch_probe;
mod decoder;
mod lackey;
mod log;
mod probe;

use decoder::{ArmKind, ImplKind};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("record") => {
            let mut impl_k = ImplKind::W3;
            let mut arm_k = ArmKind::M3aComposed;
            let mut is_fresh = false;
            let mut threads = 1usize;
            let mut chunk_bytes = 1024 * 1024usize;
            let mut input_path: Option<String> = None;
            let mut out_path: Option<String> = None;
            let mut dag_path: Option<String> = None;
            let mut meta_out: Option<String> = None;
            let mut max_recs = 0usize;
            let mut i = 2;
            while i < args.len() {
                let v = |k: usize| args.get(k).cloned().unwrap_or_else(|| panic!("missing value for {}", args[k - 1]));
                match args[i].as_str() {
                    "--impl" => { impl_k = ImplKind::parse(&v(i + 1)).unwrap(); i += 1; }
                    "--arm" => { arm_k = ArmKind::parse(&v(i + 1)).unwrap(); i += 1; }
                    "--mode" => { is_fresh = v(i + 1) == "fresh"; i += 1; }
                    "--threads" => { threads = v(i + 1).parse().unwrap(); i += 1; }
                    "--chunk-bytes" => { chunk_bytes = v(i + 1).parse().unwrap(); i += 1; }
                    "--input" => { input_path = Some(v(i + 1)); i += 1; }
                    "--out" => { out_path = Some(v(i + 1)); i += 1; }
                    "--dag-out" => { dag_path = Some(v(i + 1)); i += 1; }
                    "--meta-out" => { meta_out = Some(v(i + 1)); i += 1; }
                    "--max-recs" => { max_recs = v(i + 1).parse().unwrap(); i += 1; }
                    x => panic!("unknown arg: {x}"),
                }
                i += 1;
            }
            let inp = input_path.expect("--input PATH required");
            let gz = std::fs::read(&inp).unwrap_or_else(|e| panic!("read {inp}: {e}"));
            let res = decoder::record(
                &gz,
                impl_k,
                arm_k,
                is_fresh,
                threads,
                chunk_bytes,
                out_path.as_deref().map(Path::new),
                dag_path.as_deref().map(Path::new),
                max_recs,
            )
            .unwrap_or_else(|e| {
                eprintln!("DISTILL_ERROR: {e}");
                std::process::exit(1);
            });
            let json = decoder::format_summary_json(&res);
            if let Some(mp) = meta_out {
                std::fs::write(&mp, &json).unwrap();
            } else {
                print!("{json}");
            }
        }
        Some("lackey") => {
            let mut in_path: Option<String> = None;
            let mut out_path: Option<String> = None;
            let mut markers: Option<String> = None;
            let mut note = String::new();
            let mut i = 2;
            while i < args.len() {
                let v = |k: usize| args.get(k).cloned().unwrap_or_else(|| panic!("missing value for {}", args[k - 1]));
                match args[i].as_str() {
                    "--in" => { in_path = Some(v(i + 1)); i += 1; }
                    "--out" => { out_path = Some(v(i + 1)); i += 1; }
                    "--markers" => { markers = Some(v(i + 1)); i += 1; }
                    "--note" => { note = v(i + 1); i += 1; }
                    x => panic!("unknown arg: {x}"),
                }
                i += 1;
            }
            let op = out_path.expect("--out PATH required");
            let summary = if let Some(ip) = in_path {
                let f = std::fs::File::open(&ip).unwrap();
                lackey::convert_stream(f, Path::new(&op), markers.as_deref().map(Path::new), &note).unwrap()
            } else {
                let stdin = std::io::stdin();
                let locked = stdin.lock();
                lackey::convert_stream(locked, Path::new(&op), markers.as_deref().map(Path::new), &note).unwrap()
            };
            let si: Vec<String> = summary.stage_insns.iter().map(|(s, n)| format!("\"{s}\":{n}")).collect();
            let sr: Vec<String> = summary.stage_recs.iter().map(|(s, n)| format!("\"{s}\":{n}")).collect();
            println!(
                "{{\"records\":{},\"total_insns\":{},\"stage_insns\":{{{}}},\"stage_recs\":{{{}}}}}",
                summary.records,
                summary.total_insns,
                si.join(","),
                sr.join(",")
            );
        }
        Some("probe") => {
            let sizes: Vec<usize> = args
                .get(2)
                .map(|s| s.split(',').map(|x| x.parse().unwrap()).collect())
                .unwrap_or_else(|| vec![16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 16384, 65536]);
            let reps: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5);
            let alloc_mib: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(32);
            let threads_csv = args.get(5).map(|s| s.as_str()).unwrap_or("1,2,4");
            probe::run_full_probe(&sizes, reps, alloc_mib, threads_csv);
        }
        Some("load") => {
            let kib: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1536);
            let ms: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3000);
            probe::run_loader(kib, ms);
        }
        Some("branch-sim") => {
            let mut binary: Option<String> = None;
            let mut sym: Option<String> = None;
            let mut pie_base: Option<u64> = None;
            let mut i = 2;
            while i < args.len() {
                let v = |k: usize| args.get(k).cloned().unwrap_or_else(|| panic!("missing value for {}", args[k - 1]));
                match args[i].as_str() {
                    "--binary" => { binary = Some(v(i + 1)); i += 1; }
                    "--sym" => { sym = Some(v(i + 1)); i += 1; }
                    "--pie-base" => {
                        let s = v(i + 1);
                        pie_base = Some(u64::from_str_radix(s.trim().trim_start_matches("0x"), 16).expect("hex --pie-base"));
                        i += 1;
                    }
                    x => panic!("unknown branch-sim arg: {x}"),
                }
                i += 1;
            }
            let bin = binary.expect("--binary PATH required");
            branch_trace::run_branch_sim_stdin(Path::new(&bin), sym.as_deref(), pie_base);
        }
        Some("core-branch-probe") => {
            let mut out: Option<String> = None;
            let mut only: Option<String> = None;
            let mut iters: Option<u64> = None;
            let mut i = 2;
            while i < args.len() {
                let v = |k: usize| args.get(k).cloned().unwrap_or_else(|| panic!("missing value for {}", args[k - 1]));
                match args[i].as_str() {
                    "--out" => { out = Some(v(i + 1)); i += 1; }
                    "--only" => { only = Some(v(i + 1)); i += 1; }
                    "--iters" => { iters = Some(v(i + 1).parse().unwrap()); i += 1; }
                    x if out.is_none() && !x.starts_with("--") => out = Some(x.to_string()),
                    x => panic!("unknown core-branch-probe arg: {x}"),
                }
                i += 1;
            }
            core_branch_probe::run_core_branch_probe(out.as_deref().map(Path::new), only.as_deref(), iters);
        }
        _ => {
            eprintln!("usage: upigz_distillate record|lackey|probe|load|branch-sim|core-branch-probe ...");
            std::process::exit(2);
        }
    }
}
