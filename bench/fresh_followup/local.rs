// Compiled by local.py in a disposable copy of the research crate.
#[allow(dead_code)]
#[path = "../../integration_candidate/src/bin/upigz_qual/sys.rs"]
mod sys;

use std::time::Instant;
use upigz_integration_candidate::m3a as w3;
use upigz_m3a_repaired::{before, census, decode_fresh, pad_input, Repairs};

fn cpu(r: sys::RUsage) -> i64 {
    (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1_000_000 + r.ru_utime.tv_usec + r.ru_stime.tv_usec
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let (arm, file) = (args[1].as_str(), &args[2]);
    let t = args[3].parse().unwrap();
    let k = args[4].parse::<usize>().unwrap() * 1024;
    let gz = std::fs::read(file).unwrap();
    let n = gz.len();
    let padded = pad_input(&gz);
    drop(gz);
    let mut repairs = Repairs::NONE;
    match arm {
        "code" => repairs.strict_codes = true,
        "span" => repairs.member_horizon = true,
        "find" => repairs.stored_after = Some(65536),
        "none" | "m3a_" => (),
        "base" | "hint" => repairs = Repairs::default(),
        _ => panic!(),
    }
    let a = sys::rusage_self();
    let start = Instant::now();
    let (out, stats) = match arm {
        "m3a_" => {
            let (out, _) =
                w3::decode_fresh_padded_composed_stats(&padded, n, t, k, w3::RewindSize::R192K)
                    .unwrap();
            (out, Default::default())
        }
        "hint" => decode_fresh(&padded, n, t, k, repairs).unwrap(),
        _ => before(&padded, n, t, k, repairs).unwrap(),
    };
    let api = start.elapsed().as_secs_f64() * 1000.;
    let b = sys::rusage_self();
    if args.len() == 6 {
        assert!(out == std::fs::read(&args[5]).unwrap());
        eprintln!("{arm} {file} {t} {k} {stats:?}");
        if arm == "hint" && stats.members == 1 {
            census(&padded, n, k);
        }
    }
    let hash = crc32fast::hash(&out);
    let start = Instant::now();
    drop(out);
    let release = start.elapsed().as_secs_f64() * 1000.;
    let cpu = (cpu(b) - cpu(a)) as f64 / 1000.;
    let faults = b.ru_minflt - a.ru_minflt;
    // ru_maxrss includes the Python parent before exec.
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let rss = status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    println!("{api},{release},{cpu},{faults},{rss},{hash}");
}
