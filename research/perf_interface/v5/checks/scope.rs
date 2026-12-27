//! Two phases of fixed work. Use the same getrusage wrapper as the unmodified W3 child.
#[allow(dead_code)]
#[rustfmt::skip]
mod sys;

use std::env;
use std::fs;
use std::hint::black_box;
use std::thread;
use std::time::{Duration, Instant};

fn usage() -> i64 {
    let r = sys::rusage_self();
    (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1_000_000 + r.ru_utime.tv_usec + r.ru_stime.tv_usec
}

fn work(n: u64) -> (u128, u64) {
    let begin = Instant::now();
    let mut x = 1_u64;
    for _ in 0..n {
        x = black_box(x.wrapping_mul(81));
    }
    (begin.elapsed().as_nanos(), x)
}

fn tasks() -> usize {
    fs::read_dir("/proc/self/task")
        .unwrap()
        .map(|e| e.unwrap())
        .count()
}

fn main() {
    let mut args = env::args().skip(1);
    let join = match args.next().as_deref() {
        Some("scope") => false,
        Some("join") => true,
        _ => panic!("scope or join"),
    };
    let workers: usize = args.next().unwrap().parse().unwrap();
    let n: u64 = args.next().unwrap().parse().unwrap();
    assert!(matches!(workers, 1 | 4) && matches!(n, 262144 | 1048576 | 4194304));
    let mut rows = [[(0_u128, 0_u64); 4]; 2];
    let before = usage();
    let start = Instant::now();
    for phase in &mut rows {
        thread::scope(|s| {
            let mut handles = Vec::with_capacity(workers);
            for lane in &mut phase[..workers] {
                handles.push(s.spawn(move || *lane = work(n / 2)));
            }
            // Dropping handles leaves completion to the scope, as in the W3 kernels.
            if join {
                for h in handles {
                    h.join().unwrap();
                }
            }
        });
    }
    let elapsed = start.elapsed().as_nanos();
    let immediate = usage() - before;
    let active = tasks();
    while tasks() != 1 {
        assert!(start.elapsed() < Duration::from_secs(2));
        thread::yield_now();
    }
    let after = usage() - before;
    let delay = start.elapsed().as_nanos() - elapsed;
    let total: u128 = rows.iter().flatten().map(|x| x.0).sum();
    let result = rows[0][0].1;
    for phase in &rows {
        assert!(phase[..workers]
            .iter()
            .all(|&(ns, x)| ns > 0 && x == result));
    }
    println!("{elapsed} {immediate} {active} {after} {delay} {total} {result}");
}
