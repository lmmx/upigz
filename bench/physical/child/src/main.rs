//! One timed process of the physical benchmark: one arm, one cell, one JSON line.
//!
//!   child oneshot ARM BACKING THREADS CHUNK_KIB FILE RAW_BYTES
//!   child stream  ARM WARM/TIMED THREADS CHUNK_KIB FILE RAW_BYTES
//!
//! `oneshot` times the first and only decode of the process into newly allocated output: the
//! allocation and the call (`api`), then the release of the output (`drop`), timed on its own.
//! `stream` times TIMED calls that reuse one scratch, after WARM untimed calls with it.
//! ARM is `cand`, `same` (the candidate again, for A/A) or `ctrl`. The names have one length, so
//! that no arm's stack starts elsewhere because of its arguments.
//!
//! The decoders' calls and their arguments are `upigz_qual`'s, the first screen's harness. Every
//! process hashes a whole output outside the timed regions: the one it timed (`oneshot`), or one
//! more call with the scratch it timed (`stream`). With `PHYSICAL_SHA256=1` (the untimed
//! exactness check before a run) it prints that output's SHA-256 too.

// The first screen's own files, unchanged: its page backings and getrusage, and its SHA-256
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../../../research/integration_candidate/src/bin/upigz_qual/sha256.rs"]
mod sha256;
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../../../research/integration_candidate/src/bin/upigz_qual/sys.rs"]
mod sys;

use std::io::{self, Write};
use std::time::Instant;
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m3a::finder;
use upigz_integration_candidate::m3a::pipeline::{self as m3a, M3aStreamScratch};
use upigz_integration_candidate::m3a::RewindSize;

/// mibz2's output hash (examples/ab.rs, `Hash`): four lanes of a multiply-rotate over 8-byte
/// words, the same however the bytes are cut into writes
struct Hash {
    h: [u64; 4],
    tail: [u8; 32],
    nt: usize,
    n: u64,
    sha: Option<sha256::Sha256>,
}

impl Hash {
    fn new() -> Self {
        let sha = std::env::var("PHYSICAL_SHA256").is_ok_and(|v| v == "1");
        Hash {
            h: [1, 2, 3, 4],
            tail: [0; 32],
            nt: 0,
            n: 0,
            sha: sha.then(sha256::Sha256::new),
        }
    }

    fn block(&mut self, b: &[u8]) {
        for (h, w) in self.h.iter_mut().zip(b.chunks_exact(8)) {
            let w = u64::from_le_bytes(w.try_into().unwrap());
            *h = (*h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(31);
        }
    }

    fn update(&mut self, mut b: &[u8]) {
        if let Some(s) = &mut self.sha {
            s.update(b);
        }
        self.n += b.len() as u64;
        if self.nt > 0 {
            let k = (32 - self.nt).min(b.len());
            self.tail[self.nt..self.nt + k].copy_from_slice(&b[..k]);
            self.nt += k;
            b = &b[k..];
            if self.nt < 32 {
                return;
            }
            let t = self.tail;
            self.block(&t);
            self.nt = 0;
        }
        let mut c = b.chunks_exact(32);
        for x in &mut c {
            self.block(x);
        }
        let r = c.remainder();
        self.tail[..r.len()].copy_from_slice(r);
        self.nt = r.len();
    }

    /// The hash and, if asked for, the SHA-256, as JSON fields
    fn json(self) -> String {
        let mut x = self.n;
        for (i, h) in self.h.iter().enumerate() {
            x = (x ^ h.rotate_left(i as u32 * 16)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        }
        for &b in &self.tail[..self.nt] {
            x = (x ^ b as u64).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        }
        let sha = self.sha.map_or(String::new(), |s| {
            format!(",\"sha256\":\"{}\"", s.finalize_hex())
        });
        format!("\"hash\":\"{x:016x}\",\"out_bytes\":{}{sha}", self.n)
    }
}

impl Write for Hash {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The first screen's timed sink: it counts, and touches nothing
struct Count(u64);

impl Write for Count {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum Backing {
    Heap(Vec<u8>),
    Map(sys::MmapRegion),
}

impl Backing {
    fn alloc(mode: &str, len: usize) -> Self {
        match mode {
            "calloc_4k" => Backing::Heap(vec![0u8; len]),
            "madv_hugepage" => {
                Backing::Map(sys::MmapRegion::alloc_madv_hugepage(len).expect("madvise"))
            }
            _ => panic!("unknown backing {mode}"),
        }
    }
    fn bytes(&mut self) -> &mut [u8] {
        match self {
            Backing::Heap(v) => v,
            Backing::Map(m) => m.as_mut_slice(),
        }
    }
}

#[derive(Clone, Copy)]
struct Cell<'a> {
    cand: bool,
    padded: &'a [u8],
    len: usize,
    threads: usize,
    chunk: usize,
}

impl Cell<'_> {
    fn oneshot(self, dst: &mut [u8]) -> u64 {
        let Cell {
            padded,
            len,
            threads,
            chunk,
            ..
        } = self;
        if self.cand {
            m3a::decode_fresh_into_padded_composed_stats(
                padded,
                len,
                threads,
                chunk,
                RewindSize::R192K,
                dst,
            )
            .expect("candidate, one shot")
            .out_bytes as u64
        } else {
            let mode = ResolveMode::BranchlessComposed;
            m0_e2e::decode_fresh_into_padded(padded, len, threads, chunk, mode, dst)
                .expect("control, one shot")
                .out_bytes
        }
    }

    fn stream(self, sink: &mut impl Write, scratch: &mut Scratch) {
        let Cell {
            padded,
            len,
            threads,
            chunk,
            ..
        } = self;
        let cap = threads + 2;
        if self.cand {
            let (r, s) = (RewindSize::R192K, &mut scratch.cand);
            m3a::decode_stream_padded_composed_with_scratch(
                padded, len, threads, chunk, cap, r, sink, s,
            )
            .expect("candidate, streaming");
        } else {
            let (mode, s) = (ResolveMode::BranchlessComposed, &mut scratch.ctrl);
            m0_e2e::decode_stream_padded(padded, len, threads, chunk, cap, mode, sink, s)
                .expect("control, streaming");
        }
    }
}

#[derive(Default)]
struct Scratch {
    cand: M3aStreamScratch,
    ctrl: M0StreamScratch,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// CPU time, minor faults and involuntary context switches between two readings
fn used(a: &sys::RUsage, b: &sys::RUsage) -> (f64, i64, i64) {
    let t = |r: &sys::RUsage| {
        (r.ru_utime.tv_sec + r.ru_stime.tv_sec) as f64 * 1e3
            + (r.ru_utime.tv_usec + r.ru_stime.tv_usec) as f64 / 1e3
    };
    (
        t(b) - t(a),
        b.ru_minflt - a.ru_minflt,
        b.ru_nivcsw - a.ru_nivcsw,
    )
}

fn list<T>(v: &[T], f: impl Fn(&T) -> String) -> String {
    format!("[{}]", v.iter().map(f).collect::<Vec<_>>().join(","))
}

/// This process's peak memory, in KB. (getrusage's peak starts at the parent's, the runner's.)
fn peak_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let v = s.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    v.and_then(|v| v.trim().trim_end_matches(" kB").parse().ok())
        .expect("VmHWM")
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, mode, arm, how, threads, chunk, file, raw] = a.as_slice() else {
        eprintln!(
            "usage: child oneshot|stream ARM BACKING|WARM/TIMED THREADS CHUNK_KIB FILE RAW_BYTES"
        );
        std::process::exit(2);
    };
    let cand = match arm.as_str() {
        "cand" | "same" => true,
        "ctrl" => false,
        _ => panic!("unknown arm {arm}"),
    };
    let raw: u64 = raw.parse().expect("RAW_BYTES");
    let t = Instant::now();
    let gz = std::fs::read(file).expect("the input file");
    let padded = finder::pad_input(&gz);
    let len = gz.len();
    drop(gz);
    let cell = Cell {
        cand,
        padded: &padded,
        len,
        threads: threads.parse().expect("THREADS"),
        chunk: chunk.parse::<usize>().expect("CHUNK_KIB") * 1024,
    };
    let read_ms = ms(t);
    let mut hash = Hash::new();
    let mut warm = Vec::new();
    let mut calls = Vec::new();
    let mut drop_ms = 0.0;
    match mode.as_str() {
        "oneshot" => {
            let before = sys::rusage_self();
            let t = Instant::now();
            let mut out = Backing::alloc(how, raw as usize);
            let n = cell.oneshot(out.bytes());
            let api = ms(t);
            calls.push((api, used(&before, &sys::rusage_self())));
            assert_eq!(n, raw, "wrong output length");
            hash.update(out.bytes());
            let t = Instant::now();
            drop(out);
            drop_ms = ms(t);
        }
        "stream" => {
            let (w, m) = how.split_once('/').expect("WARM/TIMED");
            let (w, m): (usize, usize) = (w.parse().expect("WARM"), m.parse().expect("TIMED"));
            let mut scratch = Scratch::default();
            for i in 0..w + m {
                let mut sink = Count(0);
                let before = sys::rusage_self();
                let t = Instant::now();
                cell.stream(&mut sink, &mut scratch);
                let api = ms(t);
                let u = used(&before, &sys::rusage_self());
                assert_eq!(sink.0, raw, "wrong output length");
                if i < w {
                    warm.push(api);
                } else {
                    calls.push((api, u));
                }
            }
            cell.stream(&mut hash, &mut scratch);
        }
        _ => panic!("unknown mode {mode}"),
    }
    let hash = hash.json();
    println!(
        "{{\"rss_kb\":{},\"read_ms\":{read_ms:.4},\"warm_ms\":{},\"api_ms\":{},\"cpu_ms\":{},\"minflt\":{},\"nivcsw\":{},\"drop_ms\":{drop_ms:.4},{hash}}}",
        peak_kb(),
        list(&warm, |x| format!("{x:.4}")),
        list(&calls, |x| format!("{:.4}", x.0)),
        list(&calls, |x| format!("{:.3}", x.1 .0)),
        list(&calls, |x| x.1 .1.to_string()),
        list(&calls, |x| x.1 .2.to_string()),
    );
}
