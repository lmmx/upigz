//! One timed process of the repaired M3a's benchmark: one arm, one cell, one JSON line.
//!
//!   child oneshot ARM calloc_4k,CAND,CTRL  THREADS CHUNK_KIB FILE RAW_BYTES
//!   child stream  ARM WARM/TIMED,CAND,CTRL THREADS CHUNK_KIB FILE RAW_BYTES
//!
//! CAND and CTRL are `DECODER:THREADS:CHUNK_KIB`, DECODER being `m3a_repaired` or `w3_m3a_lin_composed`.
//! ARM is `cand`, `same` (the candidate again, for A/A) or `ctrl`, and picks one of the two. Every arm of a
//! cell gets both, so that all their arguments have one length and no arm's stack starts elsewhere.
//! THREADS and CHUNK_KIB are the runner's own fields for the cell, and nothing here reads them.
//!
//! `oneshot` times the first and only decode of the process: the call allocates its own output
//! (`api`), and the output's release is timed on its own (`drop`). `stream` times TIMED calls that
//! reuse one scratch, after WARM untimed calls with it. Every process hashes a whole output outside the
//! timed regions. With `PHYSICAL_SHA256=1` (the untimed exactness check before a run) it prints that
//! output's SHA-256, which decoder ran, and the repaired one's chunks and stretches.
//!
//! What times, hashes and counts is bench/physical/child's, unchanged (test_m3a.py compares them).

// The first screen's own files, unchanged: its getrusage, and its SHA-256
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
use upigz_integration_candidate::m3a as qualified;
use upigz_m3a_repaired as repaired;
use upigz_m3a_repaired::{pad_input, Repairs, Stats};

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

/// Which decoder ran, as JSON fields, and what the repaired one did.
fn census(d: Decoder, st: Stats) -> String {
    match d.arm {
        Arm::Qualified => ",\"path\":\"w3_m3a_lin_composed\"".into(),
        Arm::Repaired => format!(
            ",\"path\":\"m3a_repaired\",\"chunks_kept\":{},\"stretches\":{},\"fp_recoveries\":{}",
            st.chunks_kept, st.stretches, st.fp_recoveries
        ),
    }
}

#[derive(Clone, Copy)]
enum Arm {
    Repaired,
    Qualified,
}

/// What a decoder keeps from one streaming call to the next
#[derive(Default)]
struct Pools {
    repaired: repaired::Scratch,
    qualified: qualified::M3aStreamScratch,
}

#[derive(Clone, Copy)]
struct Decoder {
    arm: Arm,
    threads: usize,
    chunk: usize,
}

impl Decoder {
    fn parse(s: &str) -> Self {
        let v: Vec<&str> = s.split(':').collect();
        let [arm, threads, chunk] = v.as_slice() else {
            panic!("not DECODER:THREADS:CHUNK_KIB: {s}")
        };
        Decoder {
            arm: match *arm {
                "m3a_repaired" => Arm::Repaired,
                "w3_m3a_lin_composed" => Arm::Qualified,
                _ => panic!("unknown decoder {arm}"),
            },
            threads: threads.parse().expect("THREADS"),
            chunk: chunk.parse::<usize>().expect("CHUNK_KIB") * 1024,
        }
    }

    fn fresh(self, padded: &[u8], len: usize) -> Result<(Vec<u8>, Stats), &'static str> {
        let (t, k) = (self.threads, self.chunk);
        match self.arm {
            Arm::Repaired => repaired::decode_fresh(padded, len, t, k, Repairs::default()),
            Arm::Qualified => {
                let ring = qualified::RewindSize::R192K;
                let (out, _) =
                    qualified::decode_fresh_padded_composed_stats(padded, len, t, k, ring)?;
                Ok((out, Stats::default()))
            }
        }
    }

    /// In at most `threads + 2` chunks at a time, as M3a was qualified
    fn stream(
        self,
        padded: &[u8],
        len: usize,
        sink: &mut impl Write,
        p: &mut Pools,
    ) -> Result<Stats, &'static str> {
        let (t, k, cap) = (self.threads, self.chunk, self.threads + 2);
        match self.arm {
            Arm::Repaired => {
                let all = Repairs::default();
                repaired::decode_stream(padded, len, t, k, cap, sink, &mut p.repaired, all)
            }
            Arm::Qualified => {
                let ring = qualified::RewindSize::R192K;
                let ws = &mut p.qualified;
                qualified::decode_stream_padded_composed_with_scratch(
                    padded, len, t, k, cap, ring, sink, ws,
                )?;
                Ok(Stats::default())
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, mode, arm, how, _, _, file, raw] = a.as_slice() else {
        eprintln!("usage: child oneshot|stream ARM HOW,CAND,CTRL THREADS CHUNK_KIB FILE RAW_BYTES");
        std::process::exit(2);
    };
    let v: Vec<&str> = how.split(',').collect();
    let [how, cand, ctrl] = v.as_slice() else {
        panic!("not HOW,CAND,CTRL: {how}")
    };
    // (both are parsed in every arm)
    let (cand, ctrl) = (Decoder::parse(cand), Decoder::parse(ctrl));
    let d = match arm.as_str() {
        "cand" | "same" => cand,
        "ctrl" => ctrl,
        _ => panic!("unknown arm {arm}"),
    };
    let raw: u64 = raw.parse().expect("RAW_BYTES");
    let t = Instant::now();
    let gz = std::fs::read(file).expect("the input file");
    let padded = pad_input(&gz);
    let len = gz.len();
    drop(gz);
    let read_ms = ms(t);
    let mut hash = Hash::new();
    let checking = hash.sha.is_some();
    let mut warm = Vec::new();
    let mut calls = Vec::new();
    let mut drop_ms = 0.0;
    let did;
    match mode.as_str() {
        "oneshot" => {
            assert_eq!(*how, "calloc_4k", "the decoders allocate their own output");
            let before = sys::rusage_self();
            let t = Instant::now();
            let (out, st) = d.fresh(&padded, len).expect("decode, one shot");
            let api = ms(t);
            calls.push((api, used(&before, &sys::rusage_self())));
            assert_eq!(out.len() as u64, raw, "wrong output length");
            did = st;
            hash.update(&out);
            let t = Instant::now();
            drop(out);
            drop_ms = ms(t);
        }
        "stream" => {
            let (w, m) = how.split_once('/').expect("WARM/TIMED");
            let (w, m): (usize, usize) = (w.parse().expect("WARM"), m.parse().expect("TIMED"));
            let mut pools = Pools::default();
            for i in 0..w + m {
                let mut sink = Count(0);
                let before = sys::rusage_self();
                let t = Instant::now();
                d.stream(&padded, len, &mut sink, &mut pools)
                    .expect("decode, streaming");
                let api = ms(t);
                let u = used(&before, &sys::rusage_self());
                assert_eq!(sink.0, raw, "wrong output length");
                if i < w {
                    warm.push(api);
                } else {
                    calls.push((api, u));
                }
            }
            did = d
                .stream(&padded, len, &mut hash, &mut pools)
                .expect("decode, hashed");
        }
        _ => panic!("unknown mode {mode}"),
    }
    let peak = peak_kb();
    let hash = hash.json();
    let census = if checking {
        census(d, did)
    } else {
        String::new()
    };
    println!(
        "{{\"rss_kb\":{peak},\"read_ms\":{read_ms:.4},\"warm_ms\":{},\"api_ms\":{},\"cpu_ms\":{},\"minflt\":{},\"nivcsw\":{},\"drop_ms\":{drop_ms:.4},{hash}{census}}}",
        list(&warm, |x| format!("{x:.4}")),
        list(&calls, |x| format!("{:.4}", x.0)),
        list(&calls, |x| format!("{:.3}", x.1 .0)),
        list(&calls, |x| x.1 .1.to_string()),
        list(&calls, |x| x.1 .2.to_string()),
    );
}
