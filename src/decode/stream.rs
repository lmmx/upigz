//! Streaming output: at most `cap` chunks in flight, windows handed on in order, writes in order on the
//! calling thread. A stretch of one chunk starts no threads.

use super::direct::DirectScratch;
use super::replay::{replay, TokenStream, WINDOW};
use super::tokens::{RingLinear, TokenDecoder};
use super::{members, Carry, Err, Stats, NO_THREAD};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::{Condvar, Mutex};

/// A chunk's pass-1 state
struct Slot {
    dec: TokenDecoder,
    ring: RingLinear,
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
}

impl Slot {
    fn new() -> Self {
        Self {
            dec: TokenDecoder::new(),
            ring: RingLinear::new(),
            tok: TokenStream::default(),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
        }
    }

    fn start(&mut self, padded: &[u8], from: u64, stop: u64) -> Result<(), Err> {
        self.dec.start(
            padded,
            from,
            stop,
            &mut self.tok,
            &mut self.ring,
            &mut self.phi,
        )
    }

    fn go_on(&mut self, padded: &[u8], stop: u64) -> Result<(), Err> {
        self.dec
            .go_on(padded, stop, &mut self.tok, &mut self.ring, &mut self.phi)
    }
}

/// Buffers that one call leaves for the next
#[derive(Default)]
pub struct Scratch {
    slots: Vec<Slot>,
    outs: Vec<Vec<u8>>,
    windows: Vec<Box<[u8; WINDOW]>>,
    direct: Option<DirectScratch>,
}

impl Scratch {
    pub(crate) fn direct_mut(&mut self) -> &mut Option<DirectScratch> {
        &mut self.direct
    }
}

struct Replay {
    seq: u64,
    slot: Slot,
    window: Box<[u8; WINDOW]>,
    hist: usize,
}

struct Ready {
    out: Vec<u8>,
    len: usize,
    crc: u32,
}

struct Pending {
    start: u64,
    /// None while a worker is in it
    done: Option<Result<Slot, Err>>,
}

struct State<'a> {
    next: usize,
    /// No further chunk is to be started
    dispatched: bool,
    commits: VecDeque<Pending>,
    /// A worker is decoding the front chunk further
    continuing: bool,
    seq: u64,
    carry: &'a mut Carry,
    replays: VecDeque<Replay>,
    ready: BTreeMap<u64, Ready>,
    written: u64,
    slots: Vec<Slot>,
    outs: Vec<Vec<u8>>,
    windows: Vec<Box<[u8; WINDOW]>>,
    /// The stretch's last chunk is known, and committed
    ended: bool,
    fatal: Option<Err>,
    kept: usize,
    recoveries: usize,
    /// Workers currently waiting on `work_cv`
    sleeping: usize,
    /// Writer thread currently waiting on `write_cv`
    writer_waiting: bool,
}

enum Work {
    GoOn(Slot, u64),
    Replay(Replay, Vec<u8>),
    Start(u64, u64, Slot),
    Done,
}

impl State<'_> {
    fn commit(&mut self, mut slot: Slot) {
        slot.tok.finalize_cmds();
        let spare = self.windows.pop();
        let (window, hist) = self.carry.pass(&slot.phi, &slot.tok, spare);
        self.replays.push_back(Replay {
            seq: self.seq,
            slot,
            window,
            hist,
        });
        self.seq += 1;
        self.kept += 1;
    }

    /// Commit the chunks at the front that are decoded and end where the next one starts. One that
    /// doesn't has to be decoded further, up to the bit returned with it.
    fn drain(&mut self, s: &[u64]) -> Option<(Slot, u64)> {
        let n = s.len() - 1;
        while !self.continuing && self.commits.front().is_some_and(|c| c.done.is_some()) {
            let front = self.commits.pop_front()?;
            let slot = match front.done? {
                Ok(slot) => slot,
                Err(e) => {
                    self.fatal = Some(e);
                    return None;
                }
            };
            let end = slot.tok.end_bitpos;
            if !slot.tok.finished {
                // The starts before its end were false
                while self.commits.front().is_some_and(|c| c.start < end) {
                    if let Some(Ok(slot)) = self.commits.pop_front()?.done {
                        self.slots.push(slot);
                    }
                    self.recoveries += 1;
                }
                while self.next < n && s[self.next] < end {
                    self.next += 1;
                    self.recoveries += 1;
                }
                let next = self.commits.front().map_or(s[self.next], |c| c.start);
                let last = self.commits.is_empty() && self.next == n && end >= next;
                if end == next && !last {
                    self.commit(slot);
                    continue;
                }
                if !last {
                    self.commits.push_front(Pending {
                        start: front.start,
                        done: None,
                    });
                    self.continuing = true;
                    return Some((slot, next));
                }
            }
            // The member ends here, or the stretch does
            self.dispatched = true;
            while let Some(later) = self.commits.pop_front() {
                if let Some(Ok(slot)) = later.done {
                    self.slots.push(slot);
                }
            }
            self.carry.at = end;
            self.carry.finished = slot.tok.finished;
            self.commit(slot);
            self.ended = true;
        }
        None
    }

    fn finished(&self, cap: usize) -> bool {
        self.ended
            && self.replays.is_empty()
            && self.written == self.seq
            && self.slots.len() == cap
            && self.outs.len() == cap
    }

    /// Number of currently runnable replay and pass-1 jobs available to sleeping workers.
    fn runnable_workers(&self, n: usize, cap: usize) -> usize {
        let replays = self.replays.front().map_or(0, |r| {
            let limit = self.written.saturating_add(cap as u64);
            (limit.saturating_sub(r.seq) as usize)
                .min(self.replays.len())
                .min(self.outs.len())
        });
        let starts = if !self.dispatched && self.next < n {
            (n - self.next).min(self.slots.len())
        } else {
            0
        };
        replays + starts
    }
}

/// Ends the decode if its thread unwinds, so that no other thread waits for it for ever. A thread that
/// ends well disarms its own. (`thread::panicking` wouldn't do: it is also true of a decode called while
/// its thread unwinds.)
struct Alarm<'a, 'b>(&'a Mutex<State<'b>>, &'a Condvar, &'a Condvar);

impl Alarm<'_, '_> {
    fn disarm(self) {
        std::mem::forget(self);
    }
}

impl Drop for Alarm<'_, '_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).fatal = Some("a thread panicked");
        self.1.notify_all();
        self.2.notify_one();
    }
}

/// Decode `padded[..len]` (followed by [`super::PAD`] bytes) to `sink`, with at most `cap` chunks in flight.
/// With `one_member`, a file that seems to have several is refused before anything is written.
#[allow(clippy::too_many_arguments)]
pub fn decode_stream(
    padded: &[u8],
    len: usize,
    threads: usize,
    chunk: usize,
    cap: usize,
    mut sink: impl Write,
    scratch: &mut Scratch,
    one_member: bool,
) -> Result<Stats, Err> {
    let (threads, cap) = (threads.max(1), cap.max(1));
    members(
        padded,
        len,
        threads,
        chunk,
        one_member,
        |s, carry, stats| {
            if s.len() == 2 {
                alone(padded, s, &mut sink, scratch, carry, stats)
            } else {
                pipeline(padded, s, threads, cap, &mut sink, scratch, carry, stats)
            }
        },
    )
}

/// A stretch of one chunk, on this thread
fn alone(
    padded: &[u8],
    s: &[u64],
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    if scratch.slots.is_empty() {
        scratch.slots.push(Slot::new());
    }
    if scratch.outs.is_empty() {
        scratch.outs.push(Vec::new());
    }
    let (slot, out) = (&mut scratch.slots[0], &mut scratch.outs[0]);
    slot.start(padded, s[0], s[1])?;
    slot.tok.finalize_cmds();
    let len = slot.tok.out_len;
    if out.len() < len {
        out.resize(len, 0);
    }
    let spare = scratch.windows.pop();
    let (window, hist) = carry.pass(&slot.phi, &slot.tok, spare);
    let crc = replay(&slot.tok, &window, hist, &mut out[..len]);
    scratch.windows.push(window);
    let crc = crc?;
    sink.write_all(&out[..len])
        .map_err(|_| "sink write failed")?;
    carry.checksum(crc, len);
    carry.at = slot.tok.end_bitpos;
    carry.finished = slot.tok.finished;
    stats.chunks_kept += 1;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn pipeline(
    padded: &[u8],
    s: &[u64],
    threads: usize,
    cap: usize,
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    // (exactly `cap` of each: the pipeline knows it is done when all are back)
    scratch.slots.resize_with(cap, Slot::new);
    scratch.outs.resize_with(cap, Vec::new);
    let n = s.len() - 1;
    let shared = Mutex::new(State {
        next: 0,
        dispatched: false,
        commits: VecDeque::with_capacity(cap),
        continuing: false,
        seq: 0,
        carry,
        replays: VecDeque::with_capacity(cap),
        ready: BTreeMap::new(),
        written: 0,
        slots: std::mem::take(&mut scratch.slots),
        outs: std::mem::take(&mut scratch.outs),
        windows: std::mem::take(&mut scratch.windows),
        ended: false,
        fatal: None,
        kept: 0,
        recoveries: 0,
        sleeping: 0,
        writer_waiting: false,
    });
    let work_cv = Condvar::new();
    let write_cv = Condvar::new();
    // What a worker does next. Replay comes before pass 1, so that the tokens' memory is reused soon
    let take = || {
        let mut st = shared.lock().unwrap();
        loop {
            let further = if st.fatal.is_none() {
                st.drain(s)
            } else {
                None
            };
            if st.fatal.is_some() {
                let wake_writer = st.writer_waiting;
                drop(st);
                work_cv.notify_all();
                if wake_writer {
                    write_cv.notify_one();
                }
                return Work::Done;
            }
            if let Some((slot, stop)) = further {
                let wake = st.runnable_workers(n, cap).min(st.sleeping);
                drop(st);
                for _ in 0..wake {
                    work_cv.notify_one();
                }
                return Work::GoOn(slot, stop);
            }
            if st
                .replays
                .front()
                .is_some_and(|r| r.seq < st.written + cap as u64)
            {
                if let Some(out) = st.outs.pop() {
                    let replay = st.replays.pop_front().unwrap();
                    let wake = st.runnable_workers(n, cap).min(st.sleeping);
                    drop(st);
                    for _ in 0..wake {
                        work_cv.notify_one();
                    }
                    return Work::Replay(replay, out);
                }
            }
            if !st.dispatched && st.next < n {
                if let Some(slot) = st.slots.pop() {
                    let k = st.next;
                    st.next += 1;
                    st.dispatched = st.next == n;
                    st.commits.push_back(Pending {
                        start: s[k],
                        done: None,
                    });
                    let wake = st.runnable_workers(n, cap).min(st.sleeping);
                    drop(st);
                    for _ in 0..wake {
                        work_cv.notify_one();
                    }
                    return Work::Start(s[k], s[k + 1], slot);
                }
            }
            if st.finished(cap) {
                let wake_writer = st.writer_waiting;
                drop(st);
                work_cv.notify_all();
                if wake_writer {
                    write_cv.notify_one();
                }
                return Work::Done;
            }
            st.sleeping += 1;
            st = work_cv.wait(st).unwrap();
            st.sleeping -= 1;
        }
    };
    let worker = || {
        let alarm = Alarm(&shared, &work_cv, &write_cv);
        loop {
            match take() {
                Work::Done => {
                    alarm.disarm();
                    break;
                }
                Work::GoOn(mut slot, stop) => {
                    let before = slot.tok.end_bitpos;
                    let r = slot.go_on(padded, stop);
                    let mut st = shared.lock().unwrap();
                    st.continuing = false;
                    match r {
                        Ok(()) if !slot.tok.finished && slot.tok.end_bitpos <= before => {
                            st.fatal = Some("chunk chaining made no progress")
                        }
                        Ok(()) => {
                            st.commits
                                .front_mut()
                                .expect("the chunk being continued")
                                .done = Some(Ok(slot))
                        }
                        Err(e) => st.fatal = Some(e),
                    }
                }
                Work::Replay(r, mut out) => {
                    let len = r.slot.tok.out_len;
                    if out.len() < len {
                        out.resize(len, 0);
                    }
                    let crc = replay(&r.slot.tok, &r.window, r.hist, &mut out[..len]);
                    let mut st = shared.lock().unwrap();
                    st.slots.push(r.slot);
                    st.windows.push(r.window);
                    let wake_writer = match crc {
                        Ok(crc) => {
                            let seq = r.seq;
                            st.ready.insert(seq, Ready { out, len, crc });
                            st.writer_waiting && seq == st.written
                        }
                        Err(e) => {
                            st.fatal = Some(e);
                            st.writer_waiting
                        }
                    };
                    drop(st);
                    if wake_writer {
                        write_cv.notify_one();
                    }
                }
                Work::Start(start, stop, mut slot) => {
                    #[cfg(test)]
                    tests::fault(padded.as_ptr() as usize);
                    let r = slot.start(padded, start, stop);
                    let mut st = shared.lock().unwrap();
                    // (it is no longer there if an earlier chunk ran past it, or ended the member)
                    match (
                        st.commits
                            .iter_mut()
                            .find(|c| c.start == start && c.done.is_none()),
                        r,
                    ) {
                        (Some(c), Ok(())) => c.done = Some(Ok(slot)),
                        (Some(c), Err(e)) => {
                            c.done = Some(Err(e));
                            st.slots.push(slot);
                        }
                        (None, _) => st.slots.push(slot),
                    }
                }
            }
        }
    };
    std::thread::scope(|sc| {
        let alarm = Alarm(&shared, &work_cv, &write_cv);
        // The system may refuse a thread. The ones that started are enough, if there is one.
        let started = (0..threads.min(cap))
            .take_while(|_| std::thread::Builder::new().spawn_scoped(sc, worker).is_ok())
            .count();
        if started == 0 {
            shared.lock().unwrap().fatal = Some(NO_THREAD);
        }
        // This thread writes, so that the sink needn't be `Send`
        loop {
            let mut st = shared.lock().unwrap();
            let job = loop {
                if st.fatal.is_some() || st.finished(cap) {
                    alarm.disarm();
                    drop(st);
                    work_cv.notify_all();
                    return;
                }
                let seq = st.written;
                if let Some(job) = st.ready.remove(&seq) {
                    break job;
                }
                st.writer_waiting = true;
                st = write_cv.wait(st).unwrap();
                st.writer_waiting = false;
            };
            drop(st);
            let wrote = sink.write_all(&job.out[..job.len]);
            // Keep `job.out.len()` across recycled chunks: `replay()` writes every byte in
            // `0..len` before reading it or hashing it, and aborts without calling `sink` on
            // error, so `out.resize(len, 0)` only needs to zero newly grown high-water bytes.
            let mut st = shared.lock().unwrap();
            if wrote.is_err() {
                st.fatal = Some("sink write failed");
                drop(st);
                work_cv.notify_all();
            } else {
                st.carry.checksum(job.crc, job.len);
                st.written += 1;
                st.outs.push(job.out);
                let done = st.finished(cap);
                let wake = if done {
                    0
                } else {
                    st.runnable_workers(n, cap).min(st.sleeping)
                };
                drop(st);
                if done {
                    work_cv.notify_all();
                } else {
                    for _ in 0..wake {
                        work_cv.notify_one();
                    }
                }
            }
        }
    });
    let st = shared.into_inner().unwrap();
    if let Some(e) = st.fatal {
        return Err(e);
    }
    stats.chunks_kept += st.kept;
    stats.fp_recoveries += st.recoveries;
    scratch.slots = st.slots;
    scratch.outs = st.outs;
    scratch.windows = st.windows;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    static FAULT_PTR: AtomicUsize = AtomicUsize::new(0);

    /// Panics in the first worker to take a chunk for the armed input buffer
    pub(super) fn fault(ptr: usize) {
        assert!(
            ptr == 0
                || FAULT_PTR
                    .compare_exchange(ptr, 0, Ordering::Relaxed, Ordering::Relaxed)
                    .is_err(),
            "a worker's fault, on purpose"
        );
    }

    #[test]
    fn a_worker_that_panics_ends_the_decode() {
        let (done, waiting) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if waiting.recv_timeout(Duration::from_secs(60)) == Err(RecvTimeoutError::Timeout) {
                eprintln!("HANG: the decode didn't end");
                std::process::abort();
            }
        });
        let mut x = 1u32;
        let raw: Vec<u8> = (0..600_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                b'a' + (x >> 28) as u8
            })
            .collect();
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(miniz_oxide::deflate::compress_to_vec(&raw, 6));
        gz.extend(crc32fast::hash(&raw).to_le_bytes());
        gz.extend((raw.len() as u32).to_le_bytes());
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4, 10] {
            let mut run = || {
                let mut out = Vec::new();
                decode_stream(
                    &padded,
                    gz.len(),
                    threads,
                    16_384,
                    threads + 2,
                    &mut out,
                    &mut scratch,
                    false,
                )
                .map(|_| out)
            };
            FAULT_PTR.store(padded.as_ptr() as usize, Ordering::Relaxed);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&mut run));
            assert!(!matches!(r, Ok(Ok(_))), "{threads} threads");
            assert_eq!(FAULT_PTR.load(Ordering::Relaxed), 0, "no worker ran");
            assert!(
                run() == Ok(raw.clone()),
                "{threads} threads, after the fault"
            );
        }
        drop(done);
    }

    #[test]
    fn targeted_condvar_wakeups_under_backpressure_and_errors() {
        let (done, waiting) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if waiting.recv_timeout(Duration::from_secs(60)) == Err(RecvTimeoutError::Timeout) {
                eprintln!("HANG: pipeline stalled under targeted condvar wakeups");
                std::process::abort();
            }
        });
        let mut x = 7u32;
        let raw: Vec<u8> = (0..800_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                b'a' + (x >> 28) as u8
            })
            .collect();
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(miniz_oxide::deflate::compress_to_vec(&raw, 6));
        gz.extend(crc32fast::hash(&raw).to_le_bytes());
        gz.extend((raw.len() as u32).to_le_bytes());
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();

        struct SlowWriter {
            buf: Vec<u8>,
            writes: usize,
            fail_at: Option<usize>,
        }
        impl Write for SlowWriter {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.writes += 1;
                if self.fail_at == Some(self.writes) {
                    return Err(std::io::Error::other("injected sink failure"));
                }
                std::thread::yield_now();
                self.buf.extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        // Backpressure across thread counts including 20T with small cap
        for (threads, cap) in [(2, 4), (4, 6), (10, 4), (20, 6), (20, 22)] {
            let mut sink = SlowWriter {
                buf: Vec::new(),
                writes: 0,
                fail_at: None,
            };
            decode_stream(
                &padded,
                gz.len(),
                threads,
                16_384,
                cap,
                &mut sink,
                &mut scratch,
                false,
            )
            .expect("slow writer decode must succeed");
            assert_eq!(sink.buf, raw, "threads={threads} cap={cap}");
        }

        // Writer failure mid-backpressure must wake all workers cleanly and leave Scratch reusable
        let mut failing = SlowWriter {
            buf: Vec::new(),
            writes: 0,
            fail_at: Some(3),
        };
        assert!(decode_stream(
            &padded,
            gz.len(),
            20,
            16_384,
            6,
            &mut failing,
            &mut scratch,
            false,
        )
        .is_err());

        // Mid-stream corruption under 20T must wake writer and workers cleanly
        let mut bad = gz.clone();
        let mid = bad.len() / 2;
        bad[mid] ^= 0xff;
        let bad_padded = super::super::pad(&bad);
        let mut sink = Vec::new();
        assert!(decode_stream(
            &bad_padded,
            bad.len(),
            20,
            16_384,
            6,
            &mut sink,
            &mut scratch,
            false,
        )
        .is_err());

        // Scratch remains healthy for subsequent valid decode
        let mut recovered = Vec::new();
        decode_stream(
            &padded,
            gz.len(),
            20,
            16_384,
            22,
            &mut recovered,
            &mut scratch,
            false,
        )
        .expect("recovered decode after errors");
        assert_eq!(recovered, raw);
        drop(done);
    }
}
