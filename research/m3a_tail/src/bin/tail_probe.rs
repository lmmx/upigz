//! Exploratory probe for the scheduling switches. Not a qualification: one process, any machine.
//!
//!   tail_probe counts FILE THREADS CHUNK_KIB CALLS          the probe's counts, for each arm
//!   tail_probe jobs   FILE THREADS CHUNK_KIB ARM            one warm call's jobs, as CSV
//!   tail_probe time   FILE THREADS CHUNK_KIB WARM ROUNDS    ms, CPU ms and faults, arms interleaved, as CSV
//!   tail_probe once   FILE THREADS CHUNK_KIB [probe]        this process's first decode, call and drop, as JSON
//!
//! Except in `once`, every arm's output is compared with the repaired M3a's own fresh output before anything else.

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../../integration_candidate/src/bin/upigz_qual/sys.rs"]
mod sys;

use std::io::{self, Write};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use upigz_m3a_tail::{decode_fresh, decode_stream, pad_input, Probe, Repairs, Sched, Scratch};

const ARMS: [(&str, Sched); 5] = [
    ("shipped", Sched::AS_SHIPPED),
    (
        "cap",
        Sched {
            cap_workers: true,
            targeted: false,
            keep_len: false,
        },
    ),
    (
        "wake",
        Sched {
            cap_workers: false,
            targeted: true,
            keep_len: false,
        },
    ),
    (
        "both",
        Sched {
            cap_workers: true,
            targeted: true,
            keep_len: false,
        },
    ),
    (
        "both+len",
        Sched {
            cap_workers: true,
            targeted: true,
            keep_len: true,
        },
    ),
];

/// Compares what it is given with the expected bytes, in order.
struct Expect<'a>(&'a [u8]);
impl Write for Expect<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let (head, tail) = self.0.split_at_checked(b.len()).expect("too much output");
        assert!(head == b, "output differs");
        self.0 = tail;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Count(u64);
impl Write for Count {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0 += b.len() as u64;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn cpu_ms(r: &sys::RUsage) -> f64 {
    (r.ru_utime.tv_sec + r.ru_stime.tv_sec) as f64 * 1e3
        + (r.ru_utime.tv_usec + r.ru_stime.tv_usec) as f64 / 1e3
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (mode, file) = (a[0].as_str(), &a[1]);
    let (t, chunk) = (
        a[2].parse::<usize>().unwrap(),
        a[3].parse::<usize>().unwrap() * 1024,
    );
    let gz = std::fs::read(file).unwrap();
    let padded = pad_input(&gz);
    let run = |s: Sched, scratch: &mut Scratch, sink: &mut dyn Write, p: Option<&Probe>| {
        let all = Repairs::default();
        decode_stream(&padded, gz.len(), t, chunk, t + 2, sink, scratch, all, s, p).unwrap()
    };
    if mode == "once" {
        let probe = a.get(4).map(|_| Probe::default());
        let b = sys::rusage_self();
        let t0 = Instant::now();
        let start = probe.as_ref().map_or(0, |p| p.now());
        let (out, st) = decode_fresh(
            &padded,
            gz.len(),
            t,
            chunk,
            Repairs::default(),
            probe.as_ref(),
        )
        .unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        let e = sys::rusage_self();
        let t0 = Instant::now();
        drop(out);
        let drop_ms = t0.elapsed().as_secs_f64() * 1e3;
        print!("{{\"ms\":{ms:.4},\"drop_ms\":{drop_ms:.4},\"cpu_ms\":{:.3},\"minflt\":{},\"chunks\":{}", cpu_ms(&e) - cpu_ms(&b), e.ru_minflt - b.ru_minflt, st.chunks_kept);
        if let Some(p) = &probe {
            let mut last = start;
            let mut parts = Vec::new();
            for (name, at) in p.phases.lock().unwrap().iter() {
                parts.push(format!("\"{name}\":{:.4}", (at - last) as f64 / 1e6));
                last = *at;
            }
            let jobs: Vec<String> = p
                .jobs
                .lock()
                .unwrap()
                .iter()
                .map(|e| {
                    format!(
                        "[\"{:?}\",{},{},{:.4},{:.4},{}]",
                        e.kind,
                        e.chunk,
                        e.worker,
                        e.start as f64 / 1e6,
                        e.end as f64 / 1e6,
                        e.cpu
                    )
                })
                .collect();
            print!(
                ",\"phases\":{{{}}},\"jobs\":[{}]",
                parts.join(","),
                jobs.join(",")
            );
        }
        println!("}}");
        return;
    }
    let want = upigz_m3a_repaired::decode_fresh(
        &padded,
        gz.len(),
        t,
        chunk,
        upigz_m3a_repaired::Repairs::default(),
    )
    .unwrap()
    .0;
    let mut pools: Vec<Scratch> = ARMS.iter().map(|_| Default::default()).collect();
    for ((_, s), pool) in ARMS.iter().zip(&mut pools) {
        let mut sink = Expect(&want);
        run(*s, pool, &mut sink, None);
        assert!(sink.0.is_empty(), "too little output");
    }
    match mode {
        "counts" => {
            let calls: u64 = a[4].parse().unwrap();
            println!("arm,threads,chunk_kib,chunks,broadcasts,sleepers_per_broadcast,single_wakes,waits,useless_wakes,useless_us,writer_useless,lock_wait_us,jobs");
            for ((name, s), pool) in ARMS.iter().zip(&mut pools) {
                let mut v = [0f64; 9];
                let mut chunks = 0;
                for _ in 0..calls {
                    let p = Probe::default();
                    chunks = run(*s, pool, &mut Count(0), Some(&p)).chunks_kept;
                    let g = |x: &std::sync::atomic::AtomicU64| x.load(Relaxed) as f64;
                    let add = [
                        g(&p.broadcasts),
                        g(&p.broadcast_sleepers),
                        g(&p.ones),
                        g(&p.sleeps),
                        g(&p.useless),
                        g(&p.useless_ns) / 1e3,
                        g(&p.writer_useless),
                        g(&p.lock_ns) / 1e3,
                        p.jobs.lock().unwrap().len() as f64,
                    ];
                    v.iter_mut()
                        .zip(add)
                        .for_each(|(v, x)| *v += x / calls as f64);
                }
                println!(
                    "{name},{t},{},{chunks},{:.1},{:.2},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1}",
                    chunk / 1024,
                    v[0],
                    v[1] / v[0].max(1e-9),
                    v[2],
                    v[3],
                    v[4],
                    v[5],
                    v[6],
                    v[7],
                    v[8]
                );
            }
        }
        "jobs" => {
            let i = ARMS
                .iter()
                .position(|x| x.0 == a[4])
                .expect("an arm's name");
            for _ in 0..4 {
                run(ARMS[i].1, &mut pools[i], &mut Count(0), None);
            }
            let p = Probe::default();
            run(ARMS[i].1, &mut pools[i], &mut Count(0), Some(&p));
            println!("kind,chunk,worker,start_us,end_us,cpu");
            for e in p.jobs.lock().unwrap().iter() {
                println!(
                    "{:?},{},{},{:.1},{:.1},{}",
                    e.kind,
                    e.chunk,
                    e.worker,
                    e.start as f64 / 1e3,
                    e.end as f64 / 1e3,
                    e.cpu
                );
            }
        }
        "time" => {
            let (warm, rounds): (usize, usize) = (a[4].parse().unwrap(), a[5].parse().unwrap());
            println!("round,arm,ms,cpu_ms,minflt");
            for r in 0..warm + rounds {
                for j in 0..ARMS.len() {
                    // Each arm takes each place equally often, forwards then backwards.
                    let n = ARMS.len();
                    let i = if r % 2 == 0 {
                        (r / 2 + j) % n
                    } else {
                        (r / 2 + n - j) % n
                    };
                    let mut sink = Count(0);
                    let b = sys::rusage_self();
                    let t0 = Instant::now();
                    run(ARMS[i].1, &mut pools[i], &mut sink, None);
                    let ms = t0.elapsed().as_secs_f64() * 1e3;
                    let e = sys::rusage_self();
                    assert_eq!(sink.0, want.len() as u64);
                    if r >= warm {
                        println!(
                            "{},{},{ms:.4},{:.3},{}",
                            r - warm,
                            ARMS[i].0,
                            cpu_ms(&e) - cpu_ms(&b),
                            e.ru_minflt - b.ru_minflt
                        );
                    }
                }
            }
        }
        _ => panic!("counts, jobs or time"),
    }
}
