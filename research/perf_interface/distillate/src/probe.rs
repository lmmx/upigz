//! Local memory-hierarchy, allocation/munmap, and cross-core coherence micro-probes.
//!
//! Used both on the research VM (to parameterise local validation) and inside the
//! preregistered i9-10900K calibration protocol (`i9_calibration/run_i9_cal.sh`).

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

/// Measure nominal clock via a tight dependent integer add chain.
pub fn probe_ghz() -> f64 {
    let n: u64 = 50_000_000;
    let t0 = Instant::now();
    let mut x = 1u64;
    for _ in 0..n {
        x = black_box(x.wrapping_add(1));
    }
    let dt = t0.elapsed().as_secs_f64();
    black_box(x);
    (n as f64 / dt) / 1e9
}

/// Random pointer-chase load-to-use latency at `kib` KiB (64-byte stride, Sattolo single cycle).
pub fn probe_chase_ns(kib: usize, reps: usize) -> (f64, f64) {
    let lines = (kib * 1024 / 64).max(16);
    let mut perm: Vec<usize> = (0..lines).collect();
    let mut seed = 0x5150_C4A5_E001_0001u64 ^ (kib as u64);
    for i in (1..lines).rev() {
        let j = (xorshift64(&mut seed) as usize) % i;
        perm.swap(i, j);
    }
    // Store next byte-offset as u64 at the start of each 64-byte line
    let mut buf = vec![0u64; lines * 8];
    let mut cur = 0usize;
    for &nxt in &perm {
        if nxt == cur {
            continue;
        }
        buf[cur * 8] = nxt as u64;
        cur = nxt;
    }
    buf[cur * 8] = 0;

    let steps = (lines * 4).max(200_000).min(2_000_000);
    // Warmup
    let mut p = 0usize;
    for _ in 0..lines {
        p = buf[p * 8] as usize;
    }
    let mut samples = Vec::with_capacity(reps);
    for _ in 0..reps {
        let t0 = Instant::now();
        for _ in 0..steps {
            p = black_box(buf[p * 8] as usize);
        }
        let dt = t0.elapsed().as_nanos() as f64;
        samples.push(dt / steps as f64);
    }
    black_box(p);
    samples.sort_by(|a, b| a.total_cmp(b));
    (samples[0], samples[samples.len() / 2])
}

/// Measure 4 KiB anonymous first-touch (`alloc + zero-write`) and `drop` (`munmap`) ns/byte.
pub fn probe_alloc_drop(bytes: usize, threads: usize, rounds: usize) -> (f64, f64, f64) {
    let mut touch_ns = Vec::with_capacity(rounds);
    let mut drop_ns = Vec::with_capacity(rounds);
    let mut total_ns = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let t0 = Instant::now();
        let mut buf: Vec<u8> = vec![0u8; bytes];
        if threads <= 1 {
            let mut off = 0usize;
            while off < bytes {
                buf[off] = 1;
                off += 4096;
            }
        } else {
            let chunk = ((bytes / threads) + 4095) & !4095;
            let mut rem = &mut buf[..];
            let mut slices = Vec::with_capacity(threads);
            while !rem.is_empty() {
                let take = chunk.min(rem.len());
                let (h, t) = rem.split_at_mut(take);
                slices.push(h);
                rem = t;
            }
            std::thread::scope(|sc| {
                for s in slices {
                    sc.spawn(move || {
                        let mut off = 0usize;
                        while off < s.len() {
                            s[off] = 1;
                            off += 4096;
                        }
                    });
                }
            });
        }
        black_box(&buf);
        let t1 = Instant::now();
        drop(buf);
        let t2 = Instant::now();
        let b = bytes as f64;
        touch_ns.push((t1 - t0).as_nanos() as f64 / b);
        drop_ns.push((t2 - t1).as_nanos() as f64 / b);
        total_ns.push((t2 - t0).as_nanos() as f64 / b);
    }
    touch_ns.sort_by(|a, b| a.total_cmp(b));
    drop_ns.sort_by(|a, b| a.total_cmp(b));
    total_ns.sort_by(|a, b| a.total_cmp(b));
    let m = rounds / 2;
    (touch_ns[m], drop_ns[m], total_ns[m])
}

/// Ping-pong a single dirty 64-byte cache line across 2 threads to measure coherence handoff ns.
pub fn probe_coherence_pingpong(iters: usize) -> f64 {
    #[repr(align(64))]
    struct Line(AtomicUsize);
    let line = Arc::new(Line(AtomicUsize::new(0)));
    let l2 = Arc::clone(&line);
    let t0 = Instant::now();
    let h = std::thread::spawn(move || {
        for i in 0..iters {
            let want = i * 2 + 1;
            while l2.0.load(Ordering::Acquire) != want {
                std::hint::spin_loop();
            }
            l2.0.store(want + 1, Ordering::Release);
        }
    });
    for i in 0..iters {
        let send = i * 2 + 1;
        line.0.store(send, Ordering::Release);
        while line.0.load(Ordering::Acquire) != send + 1 {
            std::hint::spin_loop();
        }
    }
    h.join().unwrap();
    let dt_ns = t0.elapsed().as_nanos() as f64;
    // Two directional transfers per iteration
    dt_ns / (2.0 * iters as f64)
}

/// Background 8-lane L3 pointer-chase loader for loaded L3 latency curve measurements.
pub fn run_loader(kib: usize, duration_ms: u64) {
    let lines = (kib * 1024 / 64).max(64);
    let mut buf = vec![0u64; lines * 8];
    let mut seed = 0x10AD_1300_0001u64 ^ (kib as u64);
    let mut perm: Vec<usize> = (0..lines).collect();
    for i in (1..lines).rev() {
        let j = (xorshift64(&mut seed) as usize) % i;
        perm.swap(i, j);
    }
    let mut cur = 0usize;
    for &nxt in &perm {
        if nxt == cur {
            continue;
        }
        buf[cur * 8] = nxt as u64;
        cur = nxt;
    }
    buf[cur * 8] = 0;

    let stop = AtomicBool::new(false);
    let deadline = Instant::now() + std::time::Duration::from_millis(duration_ms);
    let mut idx = [0usize; 8];
    for (k, x) in idx.iter_mut().enumerate() {
        *x = (k * lines / 8) % lines;
    }
    let mut loads = 0u64;
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        for _ in 0..4096 {
            for lane in idx.iter_mut() {
                *lane = buf[*lane * 8] as usize;
            }
            loads += 8;
        }
    }
    let ns_per_load = (duration_ms as f64 * 1e6) / loads.max(1) as f64;
    println!("loader\tkib={kib}\tloads={loads}\tns_per_load={ns_per_load:.3}");
}

pub fn run_full_probe(sizes_kib: &[usize], reps: usize, alloc_mib: usize, threads_csv: &str) {
    let ghz = probe_ghz();
    println!("ghz\t{ghz:.4}");
    for &k in sizes_kib {
        let (mn, med) = probe_chase_ns(k, reps);
        println!("chase\tkib={k}\tmin_ns={mn:.3}\tmed_ns={med:.3}");
    }
    let coh = probe_coherence_pingpong(100_000);
    println!("coherence_pingpong\troundtrip_half_ns={coh:.3}");
    let bytes = alloc_mib * 1024 * 1024;
    for t_s in threads_csv.split(',') {
        let t: usize = t_s.trim().parse().unwrap_or(1);
        let (touch, drop_t, tot) = probe_alloc_drop(bytes, t, 5);
        println!("alloc_drop\tmib={alloc_mib}\tthreads={t}\ttouch_ns_b={touch:.4}\tdrop_ns_b={drop_t:.4}\ttotal_ns_b={tot:.4}");
    }
}
