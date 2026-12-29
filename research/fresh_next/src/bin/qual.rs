//! Fresh-next research measurement child. Input and hashing use #37's
//! harness. Report routing on every call, and separate API and drop CPU,
//! faults and wall. Only the preflight enables SHA-256.
// The first screen's own files, unchanged: its getrusage, and its SHA-256
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../../integration_candidate/src/bin/upigz_qual/sha256.rs"]
mod sha256;
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../../integration_candidate/src/bin/upigz_qual/sys.rs"]
mod sys;

use std::io::{self, Write};
use std::time::Instant;
use upigz_fresh_pay_once::pay_once::{decode_fresh_pay_once_stats, PayOnceStats};
use upigz_w5_candidate::{pad_input, run_fresh, Arm};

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

#[allow(dead_code)]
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Next,
    PayOnceFresh,
    W3M3a,
    W5Split2t,
    W5Direct1t,
}

impl Kind {
    fn parse(s: &str) -> Self {
        match s {
            "next" => Kind::Next,
            "pay_once_fresh" => Kind::PayOnceFresh,
            "w3_m3a_lin_composed" => Kind::W3M3a,
            "w5_split_direct_2t" => Kind::W5Split2t,
            "w5_direct_1t" => Kind::W5Direct1t,
            _ => panic!("unknown decoder {s}"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Next => "next",
            Kind::PayOnceFresh => "pay_once_fresh",
            Kind::W3M3a => "w3_m3a_lin_composed",
            Kind::W5Split2t => "w5_split_direct_2t",
            Kind::W5Direct1t => "w5_direct_1t",
        }
    }
}

#[derive(Clone, Copy)]
struct Decoder {
    kind: Kind,
    threads: usize,
    chunk: usize,
}

impl Decoder {
    fn parse(s: &str) -> Self {
        let v: Vec<&str> = s.split(':').collect();
        let [kind, threads, chunk] = v.as_slice() else {
            panic!("not DECODER:THREADS:CHUNK_KIB: {s}")
        };
        Decoder {
            kind: Kind::parse(kind),
            threads: threads.parse().expect("THREADS"),
            chunk: chunk.parse::<usize>().expect("CHUNK_KIB") * 1024,
        }
    }

    fn run(self, padded: &[u8], len: usize) -> (Vec<u8>, u64, Option<PayOnceStats>) {
        match self.kind {
            Kind::Next => {
                let (out, s) = fresh_next::pay_once::decode_fresh_pay_once_stats(
                    padded,
                    len,
                    self.threads,
                    self.chunk,
                )
                .unwrap();
                let n = s.out_bytes;
                let stats = PayOnceStats {
                    path: s.path,
                    members: s.members,
                    chunks_kept: s.chunks_kept,
                    fp_recoveries: s.fp_recoveries,
                    spills: s.spills,
                    eff_cb: s.eff_cb,
                    ..Default::default()
                };
                (out, n, Some(stats))
            }
            Kind::PayOnceFresh => {
                let (out, st) = decode_fresh_pay_once_stats(padded, len, self.threads, self.chunk)
                    .expect("pay_once_fresh decode");
                let n = st.out_bytes;
                (out, n, Some(st))
            }
            Kind::W3M3a => {
                let (out, n) = run_fresh(Arm::W3M3aComposed, padded, len, self.threads, self.chunk)
                    .expect("w3_m3a_lin_composed decode");
                (out, n, None)
            }
            Kind::W5Split2t => {
                let (out, n) =
                    run_fresh(Arm::W5SplitDirect2t, padded, len, self.threads, self.chunk)
                        .expect("w5_split_direct_2t decode");
                (out, n, None)
            }
            Kind::W5Direct1t => {
                let (out, n) = run_fresh(Arm::W5Direct1t, padded, len, self.threads, self.chunk)
                    .expect("w5_direct_1t decode");
                (out, n, None)
            }
        }
    }
}

fn census(d: Decoder, po: Option<&PayOnceStats>) -> String {
    match po {
        Some(st) => format!(
            ",\"path\":\"{}\",\"members\":{},\"chunks_kept\":{},\"fp_recoveries\":{},\"spills\":{},\"eff_cb\":{}",
            st.path, st.members, st.chunks_kept, st.fp_recoveries, st.spills, st.eff_cb
        ),
        None => format!(",\"path\":\"{}\"", d.kind.name()),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, mode, arm, how, _, _, file, raw] = a.as_slice() else {
        eprintln!("usage: child oneshot ARM calloc_4k,CAND,CTRL THREADS CHUNK_KIB FILE RAW_BYTES");
        std::process::exit(2);
    };
    if mode != "oneshot" {
        eprintln!("pay_once_fresh is fresh-output only; mode={mode} refused");
        std::process::exit(2);
    }
    let v: Vec<&str> = how.split(',').collect();
    let [how, cand, ctrl] = v.as_slice() else {
        panic!("not HOW,CAND,CTRL: {how}")
    };
    assert_eq!(*how, "calloc_4k", "only calloc_4k fresh output is allowed");
    // Parse both in every arm so argument handling stays symmetric.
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
    assert!(cand.kind == Kind::Next && ctrl.kind != Kind::Next);
    let before = sys::rusage_self();
    let t = Instant::now();
    let (out, n, po_st) = d.run(&padded, len);
    let api = ms(t);
    let u = used(&before, &sys::rusage_self());
    assert_eq!((n, out.len() as u64), (raw, raw), "wrong output length");
    hash.update(&out);
    let before_drop = sys::rusage_self();
    let t = Instant::now();
    drop(out);
    let drop_ms = ms(t);
    let release = used(&before_drop, &sys::rusage_self());
    let peak = peak_kb();
    let hash = hash.json();
    let extra = census(d, po_st.as_ref());
    let decoder = d.kind.name();
    println!(
        r#"{{"decoder":"{decoder}","threads_actual":{},"chunk_requested":{},"rss_kb":{peak},"read_ms":{read_ms},"warm_ms":[],"api_ms":[{api}],"cpu_ms":[{}],"minflt":[{}],"nivcsw":[{}],"drop_ms":{drop_ms},"drop_cpu_ms":{},"drop_minflt":{},{hash}{extra}}}"#,
        d.threads, d.chunk, u.0, u.1, u.2, release.0, release.1
    );
}
