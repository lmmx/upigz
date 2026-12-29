//! One fresh call per process. Reuse the pinned Linux resource reader unchanged.
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../integration_candidate/src/bin/upigz_qual/sys.rs"]
mod sys;
use std::{hint::black_box, time::Instant};
use upigz_fresh_pay_once::pay_once::decode_fresh_pay_once_stats as original;
use upigz_w5_candidate::{pad_input, run_fresh, Arm};

fn cpu(x: &sys::RUsage) -> i64 {
    (x.ru_utime.tv_sec + x.ru_stime.tv_sec) * 1000000 + x.ru_utime.tv_usec + x.ru_stime.tv_usec
}

fn main() {
    let a: Vec<_> = std::env::args().collect();
    let [_, file, arm, reference, size] = a.as_slice() else {
        panic!("FILE ARM:T:KIB REFERENCE|- SIZE")
    };
    let mut fields = arm.split(':');
    let kind = fields.next().unwrap();
    let t: usize = fields.next().unwrap().parse().unwrap();
    let cb: usize = fields.next().unwrap().parse::<usize>().unwrap() * 1024;
    assert!(fields.next().is_none());
    let n: usize = size.parse().unwrap();
    let gz = std::fs::read(file).unwrap();
    let len = gz.len();
    let padded = pad_input(&gz);
    drop(gz);
    let mut path = kind;
    let (mut front, mut chunks, mut eff, mut spills, mut members, mut fp) = (0, 0, 0, 0, 0, 0);
    let mut telemetry = (0, 0, 0, 0);
    let before = sys::rusage_self();
    let start = Instant::now();
    let out = match kind {
        "alloc" | "pages" | "fill" => {
            let mut v = vec![0u8; n];
            if kind == "pages" {
                for i in (0..n).step_by(4096) {
                    v[i] = 1;
                }
            }
            if kind == "fill" {
                black_box(&mut v).fill(1);
            }
            v
        }
        "offset" => {
            let (out, s) =
                fresh_next::pay_once::decode_fresh_pay_once_stats(&padded, len, t, cb).unwrap();
            (path, front, chunks, eff, spills, members, fp) = (
                s.path,
                s.front_direct_bytes,
                s.chunks_kept,
                s.eff_cb,
                s.spills,
                s.members,
                s.fp_recoveries,
            );
            telemetry = (s.slots, s.token_reserved, s.token_payload, s.largest);
            assert_eq!(s.out_bytes, n as u64);
            out
        }
        "po" => {
            let (out, s) = original(&padded, len, t, cb).unwrap();
            (path, front, chunks, eff, spills, members, fp) = (
                s.path,
                s.front_direct_bytes,
                s.chunks_kept,
                s.eff_cb,
                s.spills,
                s.members,
                s.fp_recoveries,
            );
            assert_eq!(s.out_bytes, n as u64);
            out
        }
        _ => {
            let k = match kind {
                "w3_m3a_lin_composed" => Arm::W3M3aComposed,
                "w5_split_direct_2t" => Arm::W5SplitDirect2t,
                "w5_direct_1t" => Arm::W5Direct1t,
                _ => panic!("decoder"),
            };
            let (out, count) = run_fresh(k, &padded, len, t, cb).unwrap();
            assert_eq!(count, n as u64);
            out
        }
    };
    black_box(&out);
    let api = start.elapsed().as_nanos();
    let mid = sys::rusage_self();
    assert_eq!(out.len(), n);
    let parity = reference != "-";
    if parity {
        assert!(std::fs::read(reference).unwrap() == out);
    }
    let release = Instant::now();
    drop(out);
    let drop_ns = release.elapsed().as_nanos();
    let end = sys::rusage_self();
    let peak = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|s| s.strip_prefix("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    println!(
        r#"{{"arm":"{arm}","n":{n},"path":"{path}","front":{front},"chunks":{chunks},"eff":{eff},"spills":{spills},"members":{members},"fp":{fp},"parity":{parity},"api_ns":{api},"drop_ns":{drop_ns},"slots":{},"reserved":{},"payload":{},"largest":{},"api_us_cpu":{},"life_us_cpu":{},"api_fault":{},"life_fault":{},"major":{},"peak_kib":{peak}}}"#,
        telemetry.0,
        telemetry.1,
        telemetry.2,
        telemetry.3,
        cpu(&mid) - cpu(&before),
        cpu(&end) - cpu(&before),
        mid.ru_minflt - before.ru_minflt,
        end.ru_minflt - before.ru_minflt,
        end.ru_majflt - before.ru_majflt
    );
}
