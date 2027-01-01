//! Streaming output: bounded split-lifetime pools, calling-thread L2-hot striped head replay,
//! windows handed on in order, and writes in order on the calling thread. A stretch of one chunk
//! decodes directly on this thread with zero worker pools.

use super::direct::{decode_direct_stretch_to, try_alloc_zeroed, DirectScratch};
use super::finder::{AtomicU64, Searches, NOT_SEARCHED, NO_BLOCK};
use super::header::Decoder as HeaderDecoder;
use super::lut::global_lut16_nib;
use super::replay::{replay, replay_to_sink, TokenStream, REPLAY_BUF_LEN, WINDOW};
use super::tokens::{RingLinear, TokenDecoder};
use super::{
    members_with_searches, try_alloc_zeroed_box_u16, Carry, Err, Stats, OOM, SEVERAL_MEMBERS,
    WORKER_STACK,
};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

/// Pass-1 working state (`TokenDecoder` 10.7 KiB + `RingLinear` 192 KiB): live ONLY while a worker
/// executes `Start` or `GoOn`, never pinned to queued `commits` or `replays`.
pub(super) struct Pass1Scratch {
    dec: TokenDecoder,
    ring: RingLinear,
}

impl Pass1Scratch {
    pub(super) fn try_new() -> Result<Self, Err> {
        Ok(Self {
            dec: TokenDecoder::try_new()?,
            ring: RingLinear::try_new()?,
        })
    }

    pub(super) fn start(
        &mut self,
        padded: &[u8],
        from: u64,
        stop: u64,
        tok: &mut TokenStream,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        self.dec.start(padded, from, stop, tok, &mut self.ring, phi)
    }

    pub(super) fn go_on(
        &mut self,
        padded: &[u8],
        stop: u64,
        tok: &mut TokenStream,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        // Reload the 32 KiB symbolic history from `phi` (verified by storage-effects Witness 9),
        // decoupling `RingLinear` lifetime from queued `commits`.
        self.ring.reload_from_phi(phi, tok.out_len);
        self.dec.go_on(padded, stop, tok, &mut self.ring, phi)
    }
}

/// Completed Pass-1 output waiting in `commits` for ordered window handoff.
pub(super) struct CommittedChunk {
    pub(super) tok: TokenStream,
    pub(super) phi: Box<[u16; WINDOW]>,
}

/// Buffers that one call leaves for the next, split by storage-effects lifetime class.
#[derive(Default)]
pub struct Scratch {
    pub(super) p1s: Vec<Pass1Scratch>,
    pub(super) phis: Vec<Box<[u16; WINDOW]>>,
    pub(super) toks: Vec<TokenStream>,
    outs: Vec<Vec<u8>>,
    pub(super) windows: Vec<Box<[u8; WINDOW]>>,
    /// Single 161 KiB L2-resident linear-rewind buffer for calling-thread `HeadReplay`.
    head_buf: Vec<u8>,
    pub(super) direct: Option<DirectScratch>,
}

impl Scratch {
    pub(crate) fn direct_mut(&mut self) -> &mut Option<DirectScratch> {
        &mut self.direct
    }

    /// Release multi-thread pools when a reused `Decoder` switches to a 1-thread or single-chunk
    /// direct decode so `large -> small` calls do not pin prior peak capacities indefinitely.
    pub(crate) fn clear_mt(&mut self) {
        if !self.p1s.is_empty() {
            self.p1s = Vec::new();
        }
        if !self.phis.is_empty() {
            self.phis = Vec::new();
        }
        if !self.toks.is_empty() {
            self.toks = Vec::new();
        }
        if !self.outs.is_empty() {
            self.outs = Vec::new();
        }
        if !self.windows.is_empty() {
            self.windows = Vec::new();
        }
        if !self.head_buf.is_empty() {
            self.head_buf = Vec::new();
        }
    }
}

struct Replay {
    seq: u64,
    tok: TokenStream,
    window: Box<[u8; WINDOW]>,
    hist: usize,
}

struct Ready {
    seq: u64,
    out: Vec<u8>,
    len: usize,
    crc: u32,
}

struct Pending {
    start: u64,
    /// None while a worker is in it
    done: Option<Result<CommittedChunk, Err>>,
}

struct State<'a> {
    starts: Vec<u64>,
    resolved_up_to: usize,
    all_found: bool,
    found_count: usize,
    next: usize,
    /// No further chunk is to be started
    dispatched: bool,
    commits: VecDeque<Pending>,
    /// A worker is decoding the front chunk further
    continuing: bool,
    seq: u64,
    carry: &'a mut Carry,
    replays: VecDeque<Replay>,
    /// Fixed-size ring indexed by `(seq as usize) % ready.len()`, length `out_cap + 1`.
    /// Because workers only take `r.seq` in `[written, written + out_cap]` and `written` never
    /// overtakes an unwritten `r.seq`, every live worker chunk has a unique slot with zero heap
    /// allocations during decode.
    ready: Vec<Option<Ready>>,
    written: u64,
    p1s: Vec<Pass1Scratch>,
    phis: Vec<Box<[u16; WINDOW]>>,
    toks: Vec<TokenStream>,
    outs: Vec<Vec<u8>>,
    windows: Vec<Box<[u8; WINDOW]>>,
    toks_in_flight: usize,
    outs_in_flight: usize,
    /// The stretch's last chunk is known, and committed
    ended: bool,
    fatal: Option<Err>,
    kept: usize,
    recoveries: usize,
    max_tok_used: usize,
    max_out_used: usize,
}

enum Work {
    GoOn(CommittedChunk, u64),
    Replay(Replay, Vec<u8>),
    Find(usize),
    Start(u64, u64, TokenStream, Option<Box<[u16; WINDOW]>>),
    Done,
}

enum CallerTask {
    Write(Ready),
    HeadReplay(Replay),
    GoOn(CommittedChunk, u64),
    Replay(Replay, Vec<u8>),
    Find(usize),
    Start(u64, u64, TokenStream, Option<Box<[u16; WINDOW]>>),
    Done,
}

#[inline]
fn return_tok(pool: &mut Vec<TokenStream>, tok: TokenStream, tok_cap: usize, chunk: usize) {
    let used = tok
        .lits
        .len()
        .saturating_add(tok.cmds.len().saturating_mul(4));
    let limit = used
        .saturating_mul(4)
        .max(chunk.saturating_mul(12))
        .max(4 << 20);
    if pool.len() < tok_cap && tok.capacity_bytes() <= limit {
        pool.push(tok);
    }
}

#[inline]
fn return_out(pool: &mut Vec<Vec<u8>>, out: Vec<u8>, len: usize, out_cap: usize, chunk: usize) {
    let limit = len
        .saturating_mul(4)
        .max(chunk.saturating_mul(16))
        .max(8 << 20);
    if pool.len() < out_cap && out.capacity() <= limit {
        pool.push(out);
    }
}

/// Best-fit output buffer selection over the small `outs` pool (`<= out_cap`, typically 2..6):
/// chooses the smallest pooled buffer with `capacity() >= need`, or else the smallest buffer to
/// drop-and-replace, preventing heterogeneous chunks from ratcheting every buffer up to the global
/// maximum while minimizing `mmap`/page-fault churn.
#[inline]
fn take_out(pool: &mut Vec<Vec<u8>>, need: usize) -> Vec<u8> {
    if pool.is_empty() {
        return Vec::new();
    }
    let mut best_fit: Option<(usize, usize)> = None;
    let mut smallest = (0usize, pool[0].capacity());
    for (i, b) in pool.iter().enumerate() {
        let c = b.capacity();
        if c >= need
            && match best_fit {
                None => true,
                Some((_, bc)) => c < bc,
            }
        {
            best_fit = Some((i, c));
        }
        if c < smallest.1 {
            smallest = (i, c);
        }
    }
    let idx = match best_fit {
        Some((i, _)) => i,
        None => smallest.0,
    };
    pool.swap_remove(idx)
}

impl State<'_> {
    fn commit(&mut self, mut chunk: CommittedChunk, tok_cap: usize, chunk_bytes: usize) {
        if let Err(e) = chunk.tok.finalize_cmds() {
            self.phis.push(chunk.phi);
            return_tok(&mut self.toks, chunk.tok, tok_cap, chunk_bytes);
            self.toks_in_flight -= 1;
            self.fatal.get_or_insert(e);
            return;
        }
        let spare = self.windows.pop();
        match self.carry.try_pass(&chunk.phi, &chunk.tok, spare) {
            Ok((window, hist)) => {
                // `phi` lifetime ends strictly here (storage-effects Witness 10): recycle immediately!
                self.phis.push(chunk.phi);
                let tok_used = chunk
                    .tok
                    .lits
                    .len()
                    .saturating_add(chunk.tok.cmds.len().saturating_mul(4));
                self.max_tok_used = self.max_tok_used.max(tok_used);
                self.max_out_used = self.max_out_used.max(chunk.tok.out_len);
                self.replays.push_back(Replay {
                    seq: self.seq,
                    tok: chunk.tok,
                    window,
                    hist,
                });
                self.seq += 1;
                self.kept += 1;
            }
            Err(e) => {
                self.phis.push(chunk.phi);
                return_tok(&mut self.toks, chunk.tok, tok_cap, chunk_bytes);
                self.toks_in_flight -= 1;
                self.fatal.get_or_insert(e);
            }
        }
    }

    fn advance_starts(&mut self, found: &[AtomicU64], stop: u64) {
        while self.resolved_up_to < found.len() {
            let v = found[self.resolved_up_to].load(Ordering::Acquire);
            if v == NOT_SEARCHED {
                break;
            }
            if v != NO_BLOCK {
                self.starts.push(v);
                self.found_count += 1;
            }
            self.resolved_up_to += 1;
        }
        if !self.all_found && self.resolved_up_to == found.len() {
            self.starts.push(stop);
            self.all_found = true;
        }
    }

    /// Commit the chunks at the front that are decoded and end where the next one starts. One that
    /// doesn't has to be decoded further, up to the bit returned with it.
    fn drain(&mut self, tok_cap: usize, chunk_bytes: usize) -> Option<(CommittedChunk, u64)> {
        let ready_n = self.starts.len().saturating_sub(1);
        while !self.continuing && self.commits.front().is_some_and(|c| c.done.is_some()) {
            let front = self.commits.pop_front()?;
            let chunk = match front.done? {
                Ok(chunk) => chunk,
                Err(e) => {
                    self.fatal.get_or_insert(e);
                    return None;
                }
            };
            let end = chunk.tok.end_bitpos;
            if !chunk.tok.finished {
                // The starts before its end were false
                while self.commits.front().is_some_and(|c| c.start < end) {
                    if let Some(Ok(disc)) = self.commits.pop_front()?.done {
                        self.phis.push(disc.phi);
                        return_tok(&mut self.toks, disc.tok, tok_cap, chunk_bytes);
                        self.toks_in_flight -= 1;
                    }
                    self.recoveries += 1;
                }
                while self.next < ready_n && self.starts[self.next] < end {
                    self.next += 1;
                    self.recoveries += 1;
                }
                // Wait for the next boundary search to resolve before continuing or ending.
                if self.commits.is_empty() && self.next == ready_n && !self.all_found {
                    self.commits.push_front(Pending {
                        start: front.start,
                        done: Some(Ok(chunk)),
                    });
                    return None;
                }
                let next = self
                    .commits
                    .front()
                    .map_or(self.starts[self.next], |c| c.start);
                let last = self.all_found
                    && self.commits.is_empty()
                    && self.next == ready_n
                    && end >= next;
                if end == next && !last {
                    self.commit(chunk, tok_cap, chunk_bytes);
                    if self.fatal.is_some() {
                        return None;
                    }
                    continue;
                }
                if !last {
                    self.commits.push_front(Pending {
                        start: front.start,
                        done: None,
                    });
                    self.continuing = true;
                    return Some((chunk, next));
                }
            }
            // The member ends here, or the stretch does
            self.dispatched = true;
            while let Some(later) = self.commits.pop_front() {
                if let Some(Ok(disc)) = later.done {
                    self.phis.push(disc.phi);
                    return_tok(&mut self.toks, disc.tok, tok_cap, chunk_bytes);
                    self.toks_in_flight -= 1;
                }
            }
            self.carry.at = end;
            self.carry.finished = chunk.tok.finished;
            self.commit(chunk, tok_cap, chunk_bytes);
            self.ended = true;
            if self.fatal.is_some() {
                return None;
            }
        }
        None
    }

    fn finished(&self) -> bool {
        self.ended
            && self.replays.is_empty()
            && self.written == self.seq
            && self.toks_in_flight == 0
            && self.outs_in_flight == 0
    }
}

/// Ends the decode if its thread unwinds, so that no other thread waits for it for ever. A thread that
/// ends well disarms its own. (`thread::panicking` wouldn't do: it is also true of a decode called while
/// its thread unwinds.)
struct Alarm<'a, 'b>(&'a Mutex<State<'b>>, &'a Condvar);

impl Alarm<'_, '_> {
    fn disarm(self) {
        std::mem::forget(self);
    }
}

impl Drop for Alarm<'_, '_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fatal
            .get_or_insert("a thread panicked");
        self.1.notify_all();
    }
}

/// Decode `padded[..len]` (followed by [`super::PAD`] bytes) to `sink`, with bounded split-lifetime
/// pools, exact-`threads` caller-as-worker participation, overlapped boundary discovery, and
/// calling-thread striped head replay. With `one_member`, a file that seems to have several is
/// refused before anything is written.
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
    let mut used_pipeline = false;
    let res = members_with_searches(padded, len, chunk, |searches, chunk, carry, stats| {
        if searches.interval_count() <= 1 {
            if one_member && stats.stretches == 1 {
                let starts = searches
                    .find_chunks(threads, true)?
                    .ok_or(SEVERAL_MEMBERS)?;
                stats.chunks_found += starts.len() - 1;
                return alone(padded, len, &starts, &mut sink, scratch, carry, stats);
            }
            stats.chunks_found += 1;
            let s = [searches.start_bit(), searches.stop_bit()];
            return alone(padded, len, &s, &mut sink, scratch, carry, stats);
        }
        if one_member && stats.stretches == 1 {
            let starts = searches
                .find_chunks(threads, true)?
                .ok_or(SEVERAL_MEMBERS)?;
            stats.chunks_found += starts.len() - 1;
            if starts.len() == 2 {
                return alone(padded, len, &starts, &mut sink, scratch, carry, stats);
            }
            used_pipeline = true;
            return pipeline(
                padded,
                Some(starts),
                None,
                threads,
                chunk,
                cap,
                &mut sink,
                scratch,
                carry,
                stats,
            );
        }
        used_pipeline = true;
        pipeline(
            padded,
            None,
            Some(searches),
            threads,
            chunk,
            cap,
            &mut sink,
            scratch,
            carry,
            stats,
        )
    });
    if !used_pipeline && res.is_ok() {
        scratch.clear_mt();
    }
    res
}

/// A stretch of one chunk: decoded directly on this thread in one pass using `DirectScratch`'s
/// 160 KiB L2-resident linear-rewind buffer (zero `Pass1Scratch`, `phi`, `TokenStream`, or `out`).
fn alone(
    padded: &[u8],
    len: usize,
    s: &[u64],
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    decode_direct_stretch_to(padded, len, s[0], s[1], sink, &mut scratch.direct, carry)?;
    stats.chunks_kept += 1;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn pipeline(
    padded: &[u8],
    starts_pre: Option<Vec<u64>>,
    searches: Option<&Searches<'_>>,
    threads: usize,
    chunk: usize,
    cap: usize,
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    let (intervals, stop_bit, starts, resolved_up_to, all_found, found_count, found, find_start) =
        match (starts_pre, searches) {
            (Some(s), _) => {
                let n = s.len().saturating_sub(1);
                (
                    n,
                    *s.last().unwrap_or(&u64::MAX),
                    s,
                    0,
                    true,
                    0,
                    Vec::new(),
                    0,
                )
            }
            (None, Some(srch)) => {
                let iv = srch.interval_count();
                let mut f: Vec<AtomicU64> = Vec::new();
                f.try_reserve_exact(iv).map_err(|_| OOM)?;
                f.push(AtomicU64::new(srch.start_bit()));
                for _ in 1..iv {
                    f.push(AtomicU64::new(NOT_SEARCHED));
                }
                let mut s = Vec::new();
                s.try_reserve_exact(iv + 1).map_err(|_| OOM)?;
                s.push(srch.start_bit());
                (iv, srch.stop_bit(), s, 1, false, 1, f, 1)
            }
            (None, None) => unreachable!(),
        };

    // Decoupled pool bounds (storage-effects Witnesses 11 & 13):
    // - `tok_cap`: decoupled Pass-1 token lookahead (`5` at 4T, `14` at 10T, `24` at 20T) absorbs
    //   heterogeneous chunk variance without pinning `Pass1Scratch`, `phi`, or full `out` buffers.
    // - `out_cap`: at most `ceil(threads / 2)` capped at 6 (`2` at 4T, `5` at 10T, `6` at 20T),
    //   cutting peak output buffers by 58-73% vs 0.1.3 while avoiding 10T backpressure.
    let tok_cap = (threads + (threads * 2 / 5).clamp(1, 4))
        .min(cap.saturating_add(2))
        .max(1);
    let out_cap = threads
        .div_ceil(2)
        .clamp(1, 6)
        .min(cap)
        .min(intervals.saturating_sub(1).max(1))
        .max(1);
    let ring_cap = out_cap + 1;

    // Pre-allocate all control queues and the calling thread's 161 KiB striped replay buffer
    // fallibly before spawning workers so no internal control structure can abort under tight
    // `RLIMIT_AS`.
    let mut head_buf = std::mem::take(&mut scratch.head_buf);
    if head_buf.len() < REPLAY_BUF_LEN {
        drop(head_buf);
        head_buf = try_alloc_zeroed(REPLAY_BUF_LEN).ok_or(OOM)?;
    }
    let mut commits = VecDeque::new();
    commits.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
    let mut replays = VecDeque::new();
    replays.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
    let mut ready: Vec<Option<Ready>> = Vec::new();
    ready.try_reserve_exact(ring_cap).map_err(|_| OOM)?;
    ready.resize_with(ring_cap, || None);

    let mut p1s = std::mem::take(&mut scratch.p1s);
    let mut phis = std::mem::take(&mut scratch.phis);
    let mut toks = std::mem::take(&mut scratch.toks);
    let mut outs = std::mem::take(&mut scratch.outs);
    let mut windows = std::mem::take(&mut scratch.windows);
    p1s.truncate(threads);
    phis.truncate(tok_cap);
    toks.truncate(tok_cap);
    outs.truncate(out_cap);
    windows.truncate(tok_cap + 2);
    p1s.try_reserve(threads.saturating_sub(p1s.len()))
        .map_err(|_| OOM)?;
    phis.try_reserve((tok_cap + 1).saturating_sub(phis.len()))
        .map_err(|_| OOM)?;
    toks.try_reserve((tok_cap + 1).saturating_sub(toks.len()))
        .map_err(|_| OOM)?;
    outs.try_reserve((out_cap + 1).saturating_sub(outs.len()))
        .map_err(|_| OOM)?;
    windows
        .try_reserve((tok_cap + 2).saturating_sub(windows.len()))
        .map_err(|_| OOM)?;

    let find_cursor = AtomicUsize::new(if searches.is_some() {
        find_start
    } else {
        intervals
    });
    let lut = searches.map(|_| global_lut16_nib());

    let shared = Mutex::new(State {
        starts,
        resolved_up_to,
        all_found,
        found_count,
        next: 0,
        dispatched: false,
        commits,
        continuing: false,
        seq: 0,
        carry,
        replays,
        ready,
        written: 0,
        p1s,
        phis,
        toks,
        outs,
        windows,
        toks_in_flight: 0,
        outs_in_flight: 0,
        ended: false,
        fatal: None,
        kept: 0,
        recoveries: 0,
        max_tok_used: 0,
        max_out_used: 0,
    });
    let cv = Condvar::new();
    let total_workers = threads.min(tok_cap).min(intervals);
    let helpers = total_workers.saturating_sub(1);

    // Helper functions for executing Find / GoOn / Replay / Start identically on helpers and caller.
    let run_find = |k: usize, hdec: &mut HeaderDecoder| {
        if let (Some(srch), Some(lut)) = (searches, lut) {
            let v = srch.find_interval(lut, hdec, k).unwrap_or(NO_BLOCK);
            found[k].store(v, Ordering::Release);
            let mut st = shared.lock().unwrap();
            st.advance_starts(&found, stop_bit);
            cv.notify_all();
        }
    };

    let run_go_on = |mut c: CommittedChunk, stop: u64, local_p1: &mut Option<Pass1Scratch>| {
        let p1_res = if let Some(p1) = local_p1.as_mut() {
            Ok(p1)
        } else {
            Pass1Scratch::try_new().map(|p1| local_p1.insert(p1))
        };
        let before = c.tok.end_bitpos;
        let r = match p1_res {
            Ok(p1) => p1.go_on(padded, stop, &mut c.tok, &mut c.phi),
            Err(e) => Err(e),
        };
        let mut st = shared.lock().unwrap();
        st.continuing = false;
        match r {
            Ok(()) if !c.tok.finished && c.tok.end_bitpos <= before => {
                st.phis.push(c.phi);
                return_tok(&mut st.toks, c.tok, tok_cap, chunk);
                st.toks_in_flight -= 1;
                st.fatal.get_or_insert("chunk chaining made no progress");
            }
            Ok(()) => {
                st.commits
                    .front_mut()
                    .expect("the chunk being continued")
                    .done = Some(Ok(c));
            }
            Err(e) => {
                st.phis.push(c.phi);
                return_tok(&mut st.toks, c.tok, tok_cap, chunk);
                st.toks_in_flight -= 1;
                st.fatal.get_or_insert(e);
            }
        }
        cv.notify_all();
    };

    let run_replay = |r: Replay, mut out: Vec<u8>| {
        let len = r.tok.out_len;
        let prepared = if out.len() >= len {
            Ok(())
        } else if out.capacity() >= len {
            out.resize(len, 0);
            Ok(())
        } else {
            // Drop old undersized buffer BEFORE allocating new one so peak RSS never doubles,
            // and avoid copying stale bytes. `+25%` demand-zero virtual headroom adds zero RSS
            // for untouched tail pages while cutting reallocs on heterogeneous streams (e.g. Silesia).
            out = Vec::new();
            let alloc_len = len.saturating_add(len >> 2).max(len);
            match try_alloc_zeroed(alloc_len) {
                Some(buf) => {
                    out = buf;
                    Ok(())
                }
                None => Err(OOM),
            }
        };
        let crc = match prepared {
            Ok(()) => replay(&r.tok, &r.window, r.hist, &mut out[..len]),
            Err(e) => Err(e),
        };
        let mut st = shared.lock().unwrap();
        return_tok(&mut st.toks, r.tok, tok_cap, chunk);
        st.toks_in_flight -= 1;
        st.windows.push(r.window);
        match crc {
            Ok(crc) => {
                let slot = (r.seq as usize) % ring_cap;
                debug_assert!(st.ready[slot].is_none());
                st.ready[slot] = Some(Ready {
                    seq: r.seq,
                    out,
                    len,
                    crc,
                });
            }
            Err(e) => {
                st.outs_in_flight -= 1;
                return_out(&mut st.outs, out, len, out_cap, chunk);
                st.fatal.get_or_insert(e);
            }
        }
        cv.notify_all();
    };

    let run_start = |start: u64,
                     stop: u64,
                     mut tok: TokenStream,
                     phi_opt: Option<Box<[u16; WINDOW]>>,
                     local_p1: &mut Option<Pass1Scratch>| {
        #[cfg(test)]
        tests::fault(padded.as_ptr() as usize);
        let phi_res = match phi_opt {
            Some(p) => Ok(p),
            None => try_alloc_zeroed_box_u16::<WINDOW>(),
        };
        let p1_res = if let Some(p1) = local_p1.as_mut() {
            Ok(p1)
        } else {
            Pass1Scratch::try_new().map(|p1| local_p1.insert(p1))
        };
        let res = match (phi_res, p1_res) {
            (Ok(mut phi), Ok(p1)) => match p1.start(padded, start, stop, &mut tok, &mut phi) {
                Ok(()) => Ok(CommittedChunk { tok, phi }),
                Err(e) => Err((e, tok, Some(phi))),
            },
            (Err(e), _) => Err((e, tok, None)),
            (Ok(phi), Err(e)) => Err((e, tok, Some(phi))),
        };
        let mut st = shared.lock().unwrap();
        let pending = st
            .commits
            .iter_mut()
            .find(|c| c.start == start && c.done.is_none());
        match (pending, res) {
            (Some(c), Ok(done_chunk)) => c.done = Some(Ok(done_chunk)),
            (Some(c), Err((e, tok, phi))) => {
                if e != OOM {
                    c.done = Some(Err(e));
                }
                if let Some(phi) = phi {
                    st.phis.push(phi);
                }
                return_tok(&mut st.toks, tok, tok_cap, chunk);
                st.toks_in_flight -= 1;
                if e == OOM {
                    st.fatal.get_or_insert(OOM);
                }
            }
            (None, Ok(done_chunk)) => {
                st.phis.push(done_chunk.phi);
                return_tok(&mut st.toks, done_chunk.tok, tok_cap, chunk);
                st.toks_in_flight -= 1;
            }
            (None, Err((e, tok, phi))) => {
                if let Some(phi) = phi {
                    st.phis.push(phi);
                }
                return_tok(&mut st.toks, tok, tok_cap, chunk);
                st.toks_in_flight -= 1;
                if e == OOM {
                    st.fatal.get_or_insert(OOM);
                }
            }
        }
        cv.notify_all();
    };

    let take = |local_p1: &mut Option<Pass1Scratch>| {
        let mut st = shared.lock().unwrap();
        loop {
            if searches.is_some() && !st.all_found {
                st.advance_starts(&found, stop_bit);
            }
            let seq_before = st.seq;
            let further = if st.fatal.is_none() {
                st.drain(tok_cap, chunk)
            } else {
                None
            };
            if st.ended && searches.is_some() {
                find_cursor.store(intervals, Ordering::Relaxed);
            }
            if st.seq > seq_before {
                cv.notify_all();
            }
            if st.fatal.is_some() {
                if let Some(p1) = local_p1.take() {
                    st.p1s.push(p1);
                }
                cv.notify_all();
                return Work::Done;
            }
            if let Some((chunk_state, stop)) = further {
                if local_p1.is_none() {
                    *local_p1 = st.p1s.pop();
                }
                cv.notify_all();
                return Work::GoOn(chunk_state, stop);
            }
            if st.outs_in_flight < out_cap {
                let max_seq = st.written + out_cap as u64;
                if st.replays.front().is_some_and(|r| r.seq <= max_seq) {
                    let job = st.replays.pop_front().unwrap();
                    let out = take_out(&mut st.outs, job.tok.out_len);
                    st.outs_in_flight += 1;
                    return Work::Replay(job, out);
                }
            }
            let ready_n = st.starts.len().saturating_sub(1);
            if !st.dispatched && searches.is_some() && !st.all_found {
                let cur = find_cursor.load(Ordering::Relaxed);
                if cur < intervals && ready_n < st.next + tok_cap + 2 {
                    let k = find_cursor.fetch_add(1, Ordering::Relaxed);
                    if k < intervals {
                        return Work::Find(k);
                    }
                }
            }
            if !st.dispatched
                && st.next < ready_n
                && st.toks_in_flight < tok_cap
                && st.commits.len() < tok_cap
            {
                let k = st.next;
                st.next += 1;
                if st.all_found && st.next == ready_n {
                    st.dispatched = true;
                }
                let tok = st.toks.pop().unwrap_or_default();
                let phi = st.phis.pop();
                if local_p1.is_none() {
                    *local_p1 = st.p1s.pop();
                }
                st.toks_in_flight += 1;
                let s0 = st.starts[k];
                let s1 = st.starts[k + 1];
                st.commits.push_back(Pending {
                    start: s0,
                    done: None,
                });
                return Work::Start(s0, s1, tok, phi);
            }
            if !st.ended && searches.is_some() && !st.all_found {
                let cur = find_cursor.load(Ordering::Relaxed);
                if cur < intervals {
                    let k = find_cursor.fetch_add(1, Ordering::Relaxed);
                    if k < intervals {
                        return Work::Find(k);
                    }
                }
            }
            if st.finished() {
                if let Some(p1) = local_p1.take() {
                    st.p1s.push(p1);
                }
                cv.notify_all();
                return Work::Done;
            }
            st = cv.wait(st).unwrap();
        }
    };

    let worker = || {
        let alarm = Alarm(&shared, &cv);
        let mut local_p1: Option<Pass1Scratch> = None;
        let mut hdec = HeaderDecoder;
        loop {
            match take(&mut local_p1) {
                Work::Done => {
                    alarm.disarm();
                    break;
                }
                Work::Find(k) => run_find(k, &mut hdec),
                Work::GoOn(c, stop) => run_go_on(c, stop, &mut local_p1),
                Work::Replay(r, out) => run_replay(r, out),
                Work::Start(start, stop, tok, phi_opt) => {
                    run_start(start, stop, tok, phi_opt, &mut local_p1)
                }
            }
        }
    };

    std::thread::scope(|sc| {
        let alarm = Alarm(&shared, &cv);
        let mut started_helpers = 0usize;
        for _ in 0..helpers {
            if std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(sc, worker)
                .is_ok()
            {
                started_helpers += 1;
            } else {
                break;
            }
        }
        // Calling thread participates as one of the `threads` total runnable threads (eliminating
        // `threads + 1` oversubscription at `threads == logical_cpus`), prioritizing ordered output
        // and head replay so `out_cap` never stalls while still helping with Find/Start when idle.
        let mut local_p1: Option<Pass1Scratch> = None;
        let mut hdec = HeaderDecoder;
        loop {
            let task = {
                let mut st = shared.lock().unwrap();
                loop {
                    if searches.is_some() && !st.all_found {
                        st.advance_starts(&found, stop_bit);
                    }
                    let seq_before = st.seq;
                    let further = if st.fatal.is_none() {
                        st.drain(tok_cap, chunk)
                    } else {
                        None
                    };
                    if st.ended && searches.is_some() {
                        find_cursor.store(intervals, Ordering::Relaxed);
                    }
                    if st.seq > seq_before {
                        cv.notify_all();
                    }
                    if st.fatal.is_some() || st.finished() {
                        if let Some(p1) = local_p1.take() {
                            st.p1s.push(p1);
                        }
                        cv.notify_all();
                        break CallerTask::Done;
                    }
                    if let Some((c, stop)) = further {
                        if local_p1.is_none() {
                            local_p1 = st.p1s.pop();
                        }
                        break CallerTask::GoOn(c, stop);
                    }
                    let seq = st.written;
                    let slot = (seq as usize) % ring_cap;
                    if st.ready[slot].as_ref().is_some_and(|r| r.seq == seq) {
                        let job = st.ready[slot].take().unwrap();
                        break CallerTask::Write(job);
                    }
                    if st.replays.front().is_some_and(|r| r.seq == seq) {
                        let r = st.replays.pop_front().unwrap();
                        break CallerTask::HeadReplay(r);
                    }
                    if st.outs_in_flight < out_cap {
                        let max_seq = st.written + out_cap as u64;
                        if st.replays.front().is_some_and(|r| r.seq <= max_seq) {
                            let job = st.replays.pop_front().unwrap();
                            let out = take_out(&mut st.outs, job.tok.out_len);
                            st.outs_in_flight += 1;
                            break CallerTask::Replay(job, out);
                        }
                    }
                    let ready_n = st.starts.len().saturating_sub(1);
                    if !st.dispatched && searches.is_some() && !st.all_found {
                        let cur = find_cursor.load(Ordering::Relaxed);
                        if cur < intervals && (ready_n <= st.next + 1 || started_helpers == 0) {
                            let k = find_cursor.fetch_add(1, Ordering::Relaxed);
                            if k < intervals {
                                break CallerTask::Find(k);
                            }
                        }
                    }
                    if !st.dispatched
                        && st.next < ready_n
                        && st.toks_in_flight < tok_cap
                        && st.commits.len() < tok_cap
                        && (started_helpers == 0 || st.outs_in_flight < out_cap)
                    {
                        let k = st.next;
                        st.next += 1;
                        if st.all_found && st.next == ready_n {
                            st.dispatched = true;
                        }
                        let tok = st.toks.pop().unwrap_or_default();
                        let phi = st.phis.pop();
                        if local_p1.is_none() {
                            local_p1 = st.p1s.pop();
                        }
                        st.toks_in_flight += 1;
                        let s0 = st.starts[k];
                        let s1 = st.starts[k + 1];
                        st.commits.push_back(Pending {
                            start: s0,
                            done: None,
                        });
                        break CallerTask::Start(s0, s1, tok, phi);
                    }
                    st = cv.wait(st).unwrap();
                }
            };
            match task {
                CallerTask::Done => {
                    alarm.disarm();
                    return;
                }
                CallerTask::Write(job) => {
                    let wrote = sink.write_all(&job.out[..job.len]);
                    let mut st = shared.lock().unwrap();
                    st.outs_in_flight -= 1;
                    return_out(&mut st.outs, job.out, job.len, out_cap, chunk);
                    if wrote.is_err() {
                        st.fatal.get_or_insert("sink write failed");
                    } else {
                        st.carry.checksum(job.crc, job.len);
                        st.written += 1;
                    }
                    cv.notify_all();
                }
                CallerTask::HeadReplay(r) => {
                    let len = r.tok.out_len;
                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);
                    let mut st = shared.lock().unwrap();
                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);
                    st.toks_in_flight -= 1;
                    st.windows.push(r.window);
                    match crc {
                        Ok(crc) => {
                            st.carry.checksum(crc, len);
                            st.written += 1;
                        }
                        Err(e) => {
                            st.fatal.get_or_insert(e);
                        }
                    }
                    cv.notify_all();
                }
                CallerTask::GoOn(c, stop) => run_go_on(c, stop, &mut local_p1),
                CallerTask::Replay(r, out) => run_replay(r, out),
                CallerTask::Find(k) => run_find(k, &mut hdec),
                CallerTask::Start(start, stop, tok, phi_opt) => {
                    run_start(start, stop, tok, phi_opt, &mut local_p1)
                }
            }
        }
    });

    let mut st = shared.into_inner().unwrap();
    // Preserve warm pooled buffers for repeated calls while trimming count and oversized capacities
    // to this call's actual working set so `large -> small` reuse sheds prior peak memory.
    let used_p1 = st.kept.min(threads);
    let used_tok = st.kept.min(tok_cap);
    let used_out = st.kept.min(out_cap);
    let max_tok_keep = st
        .max_tok_used
        .saturating_mul(2)
        .max(chunk.saturating_mul(6))
        .max(2 << 20);
    let max_out_keep = st
        .max_out_used
        .saturating_mul(2)
        .max(chunk.saturating_mul(8))
        .max(4 << 20);
    st.p1s.truncate(used_p1);
    st.phis.truncate(used_p1);
    st.windows.truncate(used_tok + 1);
    st.toks.retain(|t| t.capacity_bytes() <= max_tok_keep);
    st.toks.truncate(used_tok);
    st.outs.retain(|o| o.capacity() <= max_out_keep);
    st.outs.truncate(used_out);
    scratch.p1s = st.p1s;
    scratch.phis = st.phis;
    scratch.toks = st.toks;
    scratch.outs = st.outs;
    scratch.windows = st.windows;
    scratch.head_buf = head_buf;
    if let Some(e) = st.fatal {
        return Err(e);
    }
    stats.chunks_found += st.found_count;
    stats.chunks_kept += st.kept;
    stats.fp_recoveries += st.recoveries;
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

    fn make_gz(raw: &[u8]) -> Vec<u8> {
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(miniz_oxide::deflate::compress_to_vec(raw, 6));
        gz.extend(crc32fast::hash(raw).to_le_bytes());
        gz.extend((raw.len() as u32).to_le_bytes());
        gz
    }

    #[test]
    fn replay_to_sink_matches_replay_across_history_and_stripes() {
        // Multi-stripe data (> 320 KiB) with mixed literals, short/long matches, and RLE runs.
        let mut raw = Vec::with_capacity(380_000);
        for i in 0..380_000usize {
            if (i / 1024) % 7 == 0 {
                raw.push(b'Z'); // dist == 1 RLE
            } else {
                raw.push(((i * 31 + (i >> 7) * 17) & 0x7f) as u8);
            }
        }
        let gz = make_gz(&raw);
        let padded = super::super::pad(&gz);
        let mut p1 = Pass1Scratch::try_new().unwrap();
        let mut tok = TokenStream::default();
        let mut phi = super::super::try_alloc_zeroed_box_u16::<WINDOW>().unwrap();
        p1.start(&padded, 10 * 8, u64::MAX, &mut tok, &mut phi)
            .unwrap();
        tok.finalize_cmds().unwrap();

        let mut win = super::super::try_alloc_zeroed_box_u8::<WINDOW>().unwrap();
        for (i, b) in win.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37);
        }
        let mut head_buf = vec![0u8; REPLAY_BUF_LEN];
        for hist in [0usize, 4096, WINDOW] {
            let mut ref_out = vec![0u8; tok.out_len];
            let ref_crc = replay(&tok, &win, hist, &mut ref_out).unwrap();
            let mut sink_out = Vec::new();
            let sink_crc = replay_to_sink(&tok, &win, hist, &mut head_buf, &mut sink_out).unwrap();
            assert_eq!(sink_crc, ref_crc, "crc mismatch at hist={hist}");
            assert_eq!(sink_out, ref_out, "bytes mismatch at hist={hist}");
        }

        // Empty token stream
        let empty = TokenStream::default();
        let mut sink_out = Vec::new();
        assert_eq!(
            replay_to_sink(&empty, &win, 0, &mut head_buf, &mut sink_out),
            Ok(0)
        );
        assert!(sink_out.is_empty());

        // BOT check: match distance 10 when hist_len == 4 must fail BEFORE writing anything to sink.
        let bad_tok = TokenStream {
            lits: vec![b'A', b'B'],
            cmds: vec![(2 << 23) | (10 - 1)],
            out_len: 5,
            end_bitpos: 0,
            finished: true,
            blocks: 1,
            pending_lit_run: 0,
        };
        let mut bot_sink = Vec::new();
        assert_eq!(
            replay_to_sink(&bad_tok, &win, 4, &mut head_buf, &mut bot_sink),
            Err("distance too far back")
        );
        assert!(bot_sink.is_empty());

        // Sink write error propagates cleanly.
        struct FailWriter;
        impl Write for FailWriter {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "broken",
                ))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert_eq!(
            replay_to_sink(&tok, &win, 0, &mut head_buf, &mut FailWriter),
            Err("sink write failed")
        );
    }

    #[test]
    fn pass1_reload_from_phi_preserves_multi_continuation_parity() {
        let mut x = 7u32;
        let raw: Vec<u8> = (0..400_000)
            .map(|i| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if i % 5 == 0 {
                    b'a' + (x >> 29) as u8
                } else {
                    b'a' + ((i / 13) % 8) as u8
                }
            })
            .collect();
        let gz = make_gz(&raw);
        let padded = super::super::pad(&gz);
        let body_bits = 10u64 * 8;
        let end_bits = (gz.len() - 8) as u64 * 8;

        // Start on worker A, then continue across 4 slices using brand-new Pass1Scratch instances
        // (simulating worker migration where RingLinear is reloaded strictly from `phi`).
        let mut tok = TokenStream::default();
        let mut phi = super::super::try_alloc_zeroed_box_u16::<WINDOW>().unwrap();
        let step = (end_bits - body_bits) / 5;
        let mut p1_start = Pass1Scratch::try_new().unwrap();
        p1_start
            .start(&padded, body_bits, body_bits + step, &mut tok, &mut phi)
            .unwrap();
        let mut stop = body_bits + step;
        while !tok.finished {
            stop = if stop >= end_bits {
                u64::MAX
            } else {
                stop + step
            };
            let mut p1_next = Pass1Scratch::try_new().unwrap();
            p1_next.go_on(&padded, stop, &mut tok, &mut phi).unwrap();
        }
        tok.finalize_cmds().unwrap();
        let win = super::super::try_alloc_zeroed_box_u8::<WINDOW>().unwrap();
        let mut out = vec![0u8; tok.out_len];
        let crc = replay(&tok, &win, 0, &mut out).unwrap();
        assert_eq!(out, raw);
        assert_eq!(crc, crc32fast::hash(&raw));
    }

    #[test]
    fn decoupled_pool_ring_and_head_replay_exact_across_thread_counts() {
        let mut x = 42u32;
        let raw: Vec<u8> = (0..1_200_000)
            .map(|i| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if (i / 4096) % 3 == 0 {
                    b'A' + (x >> 30) as u8
                } else {
                    (x >> 24) as u8
                }
            })
            .collect();
        let gz = make_gz(&raw);
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        // Also test shrinking thread count (20 -> 4 -> 2) to verify pool truncation.
        for threads in [1, 2, 4, 10, 20, 4, 2] {
            let mut out = Vec::new();
            let stats = decode_stream(
                &padded,
                gz.len(),
                threads,
                16_384,
                threads + 2,
                &mut out,
                &mut scratch,
                false,
            )
            .unwrap();
            assert_eq!(out, raw, "mismatch at threads={threads}");
            assert_eq!(stats.out_bytes, raw.len() as u64);
            let expected_out_cap = threads.div_ceil(2).clamp(1, 6).min(threads + 2);
            let expected_tok_cap = (threads + (threads * 2 / 5).clamp(1, 4)).min(threads + 4);
            assert!(
                scratch.outs.len() <= expected_out_cap,
                "outs pool exceeded bound at threads={threads}: {} > {expected_out_cap}",
                scratch.outs.len()
            );
            assert!(
                scratch.toks.len() <= expected_tok_cap,
                "toks pool exceeded bound at threads={threads}: {} > {expected_tok_cap}",
                scratch.toks.len()
            );
            assert!(
                scratch.p1s.len() <= threads,
                "p1s pool exceeded threads={threads}: {}",
                scratch.p1s.len()
            );
        }
    }

    #[test]
    fn stream_alone_multi_member_enforces_member_local_history() {
        let m1 = vec![b'X'; 40_000];
        let m2 = vec![b'Y'; 12_000];
        let mut good = make_gz(&m1);
        good.extend(make_gz(&m2));
        let padded = super::super::pad(&good);
        let mut scratch = Scratch::default();
        let mut out = Vec::new();
        decode_stream(
            &padded,
            good.len(),
            4,
            1 << 20,
            6,
            &mut out,
            &mut scratch,
            false,
        )
        .unwrap();
        let mut expected = m1.clone();
        expected.extend_from_slice(&m2);
        assert_eq!(out, expected);

        // Second member with fixed-Huffman block containing a match of distance 1 at byte 0
        // (valid only if cross-member history leaked — must be rejected).
        let mut bad = make_gz(&m1);
        // Fixed Huffman block (BFINAL=1, BTYPE=01):
        // literal 'A' (code 01100001 -> len 8), then length 3 (sym 257, 7 bits 0000001),
        // dist 2 (dist code 1, 5 bits 00001) reaches past 1-byte member output into member 1!
        let mut bits = 0u64;
        let mut nbits = 0u32;
        let mut push = |val: u64, n: u32| {
            bits |= val << nbits;
            nbits += n;
        };
        push(1, 1); // BFINAL
        push(1, 2); // BTYPE = fixed
                    // Fixed code for literal 'A' (65): 0x30 + 65 = 113 (0b01110001), reversed 8 bits = 0b10001110
        push(0b1000_1110, 8);
        // Sym 257 (len 3): 7-bit code 0b0000001 reversed = 0b1000000
        push(0b100_0000, 7);
        // Dist code 1 (dist 2): 5-bit code 0b00001 reversed = 0b10000
        push(0b1_0000, 5);
        // EOB (sym 256): 7-bit 0b0000000
        push(0, 7);
        let nbytes = nbits.div_ceil(8) as usize;
        bad.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
        bad.extend_from_slice(&bits.to_le_bytes()[..nbytes]);
        bad.extend_from_slice(&[0u8; 8]); // dummy trailer
        let padded_bad = super::super::pad(&bad);
        let mut bad_out = Vec::new();
        let err = decode_stream(
            &padded_bad,
            bad.len(),
            4,
            1 << 20,
            6,
            &mut bad_out,
            &mut scratch,
            false,
        );
        assert!(err.is_err(), "cross-member back-reference must fail");
    }

    #[test]
    fn best_fit_take_out_prefers_smallest_sufficient_buffer() {
        let mut pool = vec![
            Vec::with_capacity(4096),
            Vec::with_capacity(32_768),
            Vec::with_capacity(16_384),
        ];
        // Need 10 KiB -> must pick 16 KiB (not 32 KiB, not 4 KiB).
        let picked = take_out(&mut pool, 10_000);
        assert_eq!(picked.capacity(), 16_384);
        // Need 64 KiB (none fits) -> must pick smallest (4 KiB) to drop-and-replace.
        let picked2 = take_out(&mut pool, 65_536);
        assert_eq!(picked2.capacity(), 4096);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool[0].capacity(), 32_768);
    }

    #[test]
    fn reused_decoder_large_to_small_trims_retained_pools() {
        let mut x = 19u32;
        let big: Vec<u8> = (0..1_200_000)
            .map(|i| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((x >> 24) as u8).wrapping_add((i & 7) as u8)
            })
            .collect();
        let small: Vec<u8> = b"hello small gzip member".repeat(200);
        let make_gz = |raw: &[u8]| {
            let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
            gz.extend(miniz_oxide::deflate::compress_to_vec(raw, 6));
            gz.extend(crc32fast::hash(raw).to_le_bytes());
            gz.extend((raw.len() as u32).to_le_bytes());
            gz
        };
        let big_gz = make_gz(&big);
        let small_gz = make_gz(&small);
        let big_pad = super::super::pad(&big_gz);
        let small_pad = super::super::pad(&small_gz);

        let mut scratch = Scratch::default();
        let mut out = Vec::new();
        decode_stream(
            &big_pad,
            big_gz.len(),
            8,
            32 * 1024,
            10,
            &mut out,
            &mut scratch,
            false,
        )
        .unwrap();
        assert_eq!(out, big);
        assert!(
            !scratch.p1s.is_empty() && !scratch.toks.is_empty(),
            "multi-chunk decode populates reusable pools"
        );

        // Large -> small single-chunk on the same Scratch must release MT pools cleanly.
        out.clear();
        decode_stream(
            &small_pad,
            small_gz.len(),
            8,
            1 << 20,
            10,
            &mut out,
            &mut scratch,
            false,
        )
        .unwrap();
        assert_eq!(out, small);
        assert!(scratch.p1s.is_empty());
        assert!(scratch.phis.is_empty());
        assert!(scratch.toks.is_empty());
        assert!(scratch.outs.is_empty());
        assert!(scratch.windows.is_empty());
        assert!(scratch.head_buf.is_empty());
    }
}
