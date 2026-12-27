//! Rust scoped thread, signal/broadcast, and heap lifetime controls, independent of all decoders.
#![forbid(unsafe_code)]
use std::hint::black_box;
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::Instant;

fn worker_cpu() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn faults() -> u64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap();
    s.rsplit_once(") ")
        .unwrap()
        .1
        .split_whitespace()
        .nth(7)
        .unwrap()
        .parse()
        .unwrap()
}

fn launch(t: usize, rep: usize) {
    let a = Instant::now();
    let launches = thread::scope(|s| {
        let mut created = vec![];
        let mut workers = vec![];
        for _ in 0..t {
            let worker = s.spawn(|| {
                let before = a.elapsed().as_nanos();
                // Stay alive until the creator has had a chance to create the next worker.
                let mut x = black_box(391u64);
                for _ in 0..60000 {
                    x = black_box(x.wrapping_mul(41).wrapping_add(7));
                }
                black_box(x);
                (before, a.elapsed().as_nanos())
            });
            created.push(a.elapsed().as_nanos());
            workers.push(worker);
        }
        let ready: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        (created, ready)
    });
    let end = a.elapsed().as_nanos();
    let (created, ready) = launches;
    let done = ready.iter().map(|p| p.1).max().unwrap();
    print!("launch {rep} {t} {end} {}", end - done);
    for (&x, (b, e)) in created.iter().zip(ready) {
        print!(" {x} {b} {e}");
    }
    println!();
}

#[derive(Default)]
struct State {
    ready: usize,
    stop: bool,
    work: bool,
}
fn wake(t: usize, all: bool, rep: usize) {
    let lock = Mutex::new(State::default());
    let cv = Condvar::new();
    let ack = Condvar::new();
    const JOBS: usize = 400;
    let (wall, cpu, returns) = thread::scope(|s| {
        let mut handles = vec![];
        for _ in 0..t {
            handles.push(s.spawn(|| {
                let mut g = lock.lock().unwrap();
                g.ready += 1;
                ack.notify_one();
                let mut returns = 0;
                let first = worker_cpu();
                loop {
                    while !g.stop && !g.work {
                        g = cv.wait(g).unwrap();
                        returns += 1;
                    }
                    if g.stop {
                        break;
                    }
                    g.work = false;
                    ack.notify_one();
                }
                drop(g);
                (worker_cpu().saturating_sub(first), returns)
            }));
        }
        let mut g = lock.lock().unwrap();
        while g.ready < t {
            g = ack.wait(g).unwrap();
        }
        let first = worker_cpu();
        let a = Instant::now();
        for _ in 0..JOBS {
            g.work = true;
            if all {
                cv.notify_all();
            } else {
                cv.notify_one();
            }
            while g.work {
                g = ack.wait(g).unwrap();
            }
        }
        let wall = a.elapsed().as_nanos();
        let mut cpu = worker_cpu().saturating_sub(first);
        g.stop = true;
        drop(g);
        cv.notify_all();
        let mut returns = 0;
        for h in handles {
            let (n, r) = h.join().unwrap();
            cpu += n;
            returns += r;
        }
        (wall, cpu, returns)
    });
    println!(
        "wake {rep} {t} {} {JOBS} {wall} {cpu} {returns}",
        all as usize
    );
}

// Touch the exact length of each vector, expanding it by powers of two. Hold both lanes
// to release, as happens when the parent retains every chunk until replay is complete.
fn heap(mode: &str, count: usize, units: usize, rep: usize) {
    const WIN: usize = 32768;
    let mut tokens: Vec<(Vec<u8>, Vec<u32>)> = Vec::with_capacity(count);
    let mut words: Vec<Vec<u16>> = Vec::with_capacity(count);
    let f0 = faults();
    let a = Instant::now();
    let mut bytes = 0;
    for i in 0..count {
        if mode == "word" {
            let mut v = vec![1u16; WIN];
            while v.len() < units + WIN {
                v.resize(
                    (v.len() * 2).max(WIN + 1048576 + 128),
                    black_box((i + 1) as u16),
                );
            }
            bytes += v.len() * 2;
            words.push(v);
        } else {
            let mut v = Vec::new();
            let mut q = Vec::new();
            let mut n = 4096usize;
            loop {
                v.resize(n.min(units), black_box(5u8));
                q.resize(n.min(units) / 2, black_box(117u32));
                if n >= units {
                    break;
                }
                n *= 2;
            }
            bytes += v.len() + q.len() * 4;
            tokens.push((v, q));
        }
    }
    let alloc = a.elapsed().as_nanos();
    let f = faults() - f0;
    black_box((&tokens, &words));
    let b = Instant::now();
    drop(tokens);
    drop(words);
    let release = b.elapsed().as_nanos();
    println!("heap {rep} {mode} {count} {units} {bytes} {f} {alloc} {release}");
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args[1] == "heap" {
        heap(
            &args[2],
            args[3].parse().unwrap(),
            args[4].parse().unwrap(),
            args[5].parse().unwrap(),
        );
    } else {
        for rep in 0..args[1].parse::<usize>().unwrap() {
            for &t in &[1usize, 2, 3, 4, 6, 10, 20] {
                for _ in 0..5 {
                    launch(t, rep);
                }
                wake(t, rep % 2 == 0, rep);
                wake(t, rep % 2 == 1, rep);
            }
        }
    }
}
