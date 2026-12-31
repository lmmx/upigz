// Standalone API caller linked against either exact upigz 0.1.3 or the 0.1.4-v2 candidate.
// Measures CPU time (CLOCK_PROCESS_CPUTIME_ID across all threads) and wall time over identical
// intervals, distinguishing Input::open loading, Decoder construction, decode call, post-call
// retention (VmRSS before drop(decoder)), and teardown (drop(decoder)).
use std::io::{self, Write};
use std::time::Instant;
use upigz::{Decoder, Input};

extern "C" {
    fn upigz_proc_cpu_ns() -> u64;
    fn upigz_proc_minflt() -> u64;
}

fn proc_cpu_ns() -> u64 {
    unsafe { upigz_proc_cpu_ns() }
}

fn proc_minflt() -> u64 {
    unsafe { upigz_proc_minflt() }
}

fn read_vm_rss_kib() -> u64 {
    let Ok(s) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            if let Some(tok) = rest.split_whitespace().next() {
                if let Ok(v) = tok.parse::<u64>() {
                    return v;
                }
            }
        }
    }
    0
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let check = args[4] == "check";

    // Phase 1: Input loading (outside decode clock)
    let load_t0 = Instant::now();
    let load_cpu0 = proc_cpu_ns();
    let input = Input::open(&args[1]).unwrap();
    let load_ns = load_t0.elapsed().as_nanos() as u64;
    let load_cpu_ns = proc_cpu_ns().saturating_sub(load_cpu0);
    let rss_load_kib = if check { 0 } else { read_vm_rss_kib() };

    // Phase 2: Decoder construction (outside decode clock)
    let mut decoder = Decoder::new().threads(args[2].parse().unwrap());
    let mut stdout = io::stdout().lock();

    // Phase 3: Decode call (identical wall + CPU + minflt interval)
    let (n, call_ns, drop_ns, call_cpu_ns, call_minflt, rss_retained_kib) = match args[3].as_str() {
        "fresh" => {
            let start = Instant::now();
            let cpu0 = proc_cpu_ns();
            let flt0 = proc_minflt();
            let output = decoder.decode(&input).unwrap();
            let call_ns = start.elapsed().as_nanos() as u64;
            let call_cpu_ns = proc_cpu_ns().saturating_sub(cpu0);
            let call_minflt = proc_minflt().saturating_sub(flt0);
            let len = output.len() as u64;
            if check {
                stdout.write_all(&output).unwrap();
            }
            drop(output);
            let drop_ns = start.elapsed().as_nanos() as u64;
            let rss_retained_kib = if check { 0 } else { read_vm_rss_kib() };
            (len, call_ns, drop_ns, call_cpu_ns, call_minflt, rss_retained_kib)
        }
        "stream" => {
            let start = Instant::now();
            let cpu0 = proc_cpu_ns();
            let flt0 = proc_minflt();
            let n = decoder.decode_to(&input, &mut stdout).unwrap();
            let call_ns = start.elapsed().as_nanos() as u64;
            let call_cpu_ns = proc_cpu_ns().saturating_sub(cpu0);
            let call_minflt = proc_minflt().saturating_sub(flt0);
            let rss_retained_kib = if check { 0 } else { read_vm_rss_kib() };
            (n, call_ns, call_ns, call_cpu_ns, call_minflt, rss_retained_kib)
        }
        _ => panic!("unknown contract"),
    };
    stdout.flush().unwrap();

    // Phase 4: Decoder teardown (drop retained scratch pools)
    let td_t0 = Instant::now();
    let td_cpu0 = proc_cpu_ns();
    drop(decoder);
    let teardown_ns = td_t0.elapsed().as_nanos() as u64;
    let teardown_cpu_ns = proc_cpu_ns().saturating_sub(td_cpu0);
    let rss_after_drop_kib = if check { 0 } else { read_vm_rss_kib() };
    std::hint::black_box(input.len());

    if !check {
        eprintln!(
            "{} {} {} {} {} {} {} {} {} {} {} {}",
            n,
            call_ns,
            drop_ns,
            call_cpu_ns,
            call_minflt,
            load_ns,
            load_cpu_ns,
            rss_load_kib,
            rss_retained_kib,
            rss_after_drop_kib,
            teardown_ns,
            teardown_cpu_ns
        );
    }
}
