//! Every scheduling switch gives the repaired M3a's own answer, bytes in order or the same refusal, and
//! ends. A decode that hangs fails after a minute.

use std::io::{self, Write};
use std::sync::mpsc;
use std::time::Duration;
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_m3a_tail::{decode_stream, pad_input, Kind, Probe, Repairs, Sched, Scratch};

/// The repaired M3a itself, from its own crate
fn fresh(
    p: &[u8],
    n: usize,
    t: usize,
    chunk: usize,
) -> Result<(Vec<u8>, upigz_m3a_repaired::Stats), &'static str> {
    upigz_m3a_repaired::decode_fresh(p, n, t, chunk, upigz_m3a_repaired::Repairs::default())
}

fn arms() -> impl Iterator<Item = Sched> {
    (0..8).map(|b| Sched {
        cap_workers: b & 1 > 0,
        targeted: b & 2 > 0,
        keep_len: b & 4 > 0,
    })
}

fn rng(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// Text with far and near repeats, so that blocks differ and chunks need their windows.
fn text(n: usize, s: &mut u64) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::with_capacity(n + 300);
    while v.len() < n {
        if v.len() > 64 && rng(s) % 3 > 0 {
            let len = 3 + (rng(s) % 200) as usize;
            let back = 1 + (rng(s) as usize) % v.len().min(32768);
            for _ in 0..len {
                v.push(v[v.len() - back]);
            }
        } else {
            for _ in 0..rng(s) % 40 {
                v.push(b'a' + (rng(s) % 23) as u8);
            }
        }
    }
    v.truncate(n);
    v
}

fn gz(raw: &[u8], level: u8) -> Vec<u8> {
    wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(raw, level),
        raw,
        &GzipOpts::default(),
    )
}

/// Runs f on its own thread and fails if it hasn't ended in a minute.
fn ends<T: Send + 'static>(what: String, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(Duration::from_secs(60))
        .unwrap_or_else(|e| panic!("{what}: {e}"))
}

fn stream(
    f: &[u8],
    t: usize,
    chunk: usize,
    cap: usize,
    s: Sched,
    sc: &mut Scratch,
) -> (Result<(), String>, Vec<u8>) {
    let mut out = Vec::new();
    let probe = Probe::default();
    let r = decode_stream(
        &pad_input(f),
        f.len(),
        t,
        chunk,
        cap,
        &mut out,
        sc,
        Repairs::default(),
        s,
        Some(&probe).filter(|_| t % 2 == 0),
    );
    (r.map(|_| ()).map_err(|e| e.to_string()), out)
}

#[test]
fn valid_files_in_order() {
    let mut s = 7;
    let mut most = 0;
    for round in 0..60 {
        let mut raw = Vec::new();
        let mut file = Vec::new();
        for _ in 0..1 + rng(&mut s) % 3 {
            let r = text(1 + (rng(&mut s) as usize) % 2_000_000, &mut s);
            file.extend(gz(&r, [0, 1, 6, 9][(rng(&mut s) % 4) as usize]));
            raw.extend(r);
        }
        let t = 1 + (rng(&mut s) as usize) % 12;
        let cap = 1 + (rng(&mut s) as usize) % (t + 3);
        let chunk = 1 << (10 + rng(&mut s) % 7);
        let p = pad_input(&file);
        let st = fresh(&p, file.len(), t, chunk).unwrap().1;
        most = most.max(st.chunks_kept);
        ends(
            format!("round {round}: t {t} cap {cap} chunk {chunk}"),
            move || {
                for a in arms() {
                    let mut sc = Scratch::default();
                    for _ in 0..2 {
                        let (r, out) = stream(&file, t, chunk, cap, a, &mut sc);
                        assert_eq!(r, Ok(()), "{a:?}");
                        assert!(out == raw, "{a:?}: wrong bytes");
                    }
                }
            },
        );
    }
    assert!(most > 24, "at most {most} chunks");
}

/// A gzip file stored inside another: the finder takes the inner file's blocks for the outer's, so chunks
/// start falsely and the decoder has to go on past them.
#[test]
fn false_starts_are_gone_past() {
    let mut s = 21;
    let gone_on = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for round in 0..30 {
        let mut raw = text(300_000 + (rng(&mut s) as usize) % 300_000, &mut s);
        let inner = gz(&text(1_500_000, &mut s), 6);
        raw.extend(&inner);
        raw.extend(text(300_000, &mut s));
        // (the inner file doesn't compress, so the outer one stores it)
        let file = gz(&raw, if round % 2 == 0 { 6 } else { 1 });
        let t = 2 + (rng(&mut s) as usize) % 8;
        let chunk = 1 << (12 + rng(&mut s) % 4);
        let seen = gone_on.clone();
        ends(format!("round {round}: t {t} chunk {chunk}"), move || {
            for a in arms() {
                let (probe, mut out) = (Probe::default(), Vec::new());
                let r = decode_stream(
                    &pad_input(&file),
                    file.len(),
                    t,
                    chunk,
                    t + 2,
                    &mut out,
                    &mut Scratch::default(),
                    Repairs::default(),
                    a,
                    Some(&probe),
                );
                assert_eq!(r.err(), None, "{a:?}");
                assert!(out == raw, "{a:?}: wrong bytes");
                let n = probe
                    .jobs
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|j| j.kind == Kind::GoOn)
                    .count();
                if a.targeted {
                    seen.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
                }
            }
        });
    }
    let n = gone_on.load(std::sync::atomic::Ordering::Relaxed);
    assert!(n >= 10, "only {n} jobs went on past a false start");
}

#[test]
fn damaged_files_are_refused_alike() {
    let mut s = 99;
    for round in 0..150 {
        let raw = text(60_000 + (rng(&mut s) as usize) % 200_000, &mut s);
        let mut f = gz(&raw, 6);
        let at = 10 + (rng(&mut s) as usize) % (f.len() - 10);
        f[at] ^= 1 << (rng(&mut s) % 8);
        let t = 2 + (rng(&mut s) as usize) % 8;
        ends(format!("round {round}"), move || {
            let p = pad_input(&f);
            let fresh = fresh(&p, f.len(), t, 4096);
            for a in arms() {
                let (r, out) = stream(&f, t, 4096, t + 2, a, &mut Scratch::default());
                // (which of two faults is met first can depend on timing, so only the refusal is compared)
                assert_eq!(r.is_ok(), fresh.is_ok(), "{a:?}");
                assert!(
                    raw.starts_with(&out) || fresh.is_err() || fresh.as_ref().unwrap().0 == out,
                    "{a:?}"
                );
            }
        });
    }
}

#[test]
fn a_failing_sink_ends_the_call() {
    struct Fails(usize);
    impl Write for Fails {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0 = self.0.checked_sub(1).ok_or(io::ErrorKind::BrokenPipe)?;
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let raw = text(8_000_000, &mut 5);
    let f = gz(&raw, 6);
    let p = pad_input(&f);
    let chunks = fresh(&p, f.len(), 6, 8192).unwrap().1.chunks_kept;
    assert!(chunks > 6, "{chunks} chunks");
    ends("sink".into(), move || {
        for a in arms() {
            for k in 0..6 {
                let r = decode_stream(
                    &pad_input(&f),
                    f.len(),
                    6,
                    8192,
                    8,
                    Fails(k),
                    &mut Scratch::default(),
                    Repairs::default(),
                    a,
                    None,
                );
                assert_eq!(r.err(), Some("sink write failed"), "{a:?} {k}");
            }
        }
    });
}

#[test]
fn a_panicking_sink_ends_the_call() {
    struct Panics(usize);
    impl Write for Panics {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0 = self.0.checked_sub(1).expect("the sink's own panic");
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let f = gz(&text(8_000_000, &mut 5), 6);
    ends("panic".into(), move || {
        for a in arms() {
            for k in 0..4 {
                let call = || {
                    decode_stream(
                        &pad_input(&f),
                        f.len(),
                        6,
                        8192,
                        8,
                        Panics(k),
                        &mut Scratch::default(),
                        Repairs::default(),
                        a,
                        None,
                    )
                };
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)).is_err(),
                    "{a:?} {k}"
                );
            }
        }
    });
}
