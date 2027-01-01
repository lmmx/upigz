//! Parallel fresh whole-output decoder (`Decoder::decode` for `threads >= 2` or explicit chunk size).
//!
//! Eliminates `v0.1.2`'s intermediate `cap` chunk output buffers (`st.outs`) and serial
//! `Output::write` copy/page-fault bottleneck while remaining `#![forbid(unsafe_code)]`:
//! - Allocates one truly fallible `calloc`-backed (`try_alloc_zeroed`) `Vec<u8>` sized from the
//!   RFC 1952 `ISIZE` hint (bounded by maximum DEFLATE expansion `1032x`, with zero userspace
//!   `memset(0)`).
//! - For single-chunk stretches (`s.len() == 2`), decodes in one pass directly into `out` via
//!   [`super::direct::decode_direct_stretch`], avoiding two-pass marker materialisation and thread
//!   spawn overhead while preserving member-local history (`member_base = o - carry.hist`).
//! - For multi-chunk stretches (`s.len() > 2`), commits each chunk's exact `out_len` in order,
//!   carves its disjoint `&'scope mut [u8]` slice monotonically via `split_at_mut`, and replays
//!   and hashes directly into the final `Vec<u8>` across all `threads` workers (including the
//!   calling thread, spawning `threads - 1` helpers) so 4 KiB first-touch page faults run in
//!   parallel with zero intermediate copy and zero writer backpressure.
//! - If `ISIZE` under-estimates total output (e.g. `> 4 GiB` or multi-member streams) or the
//!   initial hint allocation is declined, overflows spill safely into fallible per-chunk `Vec<u8>`
//!   buffers and stitch in order after the thread scope exits.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use super::direct::{decode_direct_stretch, try_alloc_zeroed};
use super::finder::{AtomicU64, Searches, NOT_SEARCHED, NO_BLOCK};
use super::header::Decoder as HeaderDecoder;
use super::lut::global_lut16_nib;
use super::replay::{replay, TokenStream, LIN_OUT_MARGIN, WINDOW};
use super::stream::{CommittedChunk, Pass1Scratch, Scratch};
use super::{
    members_with_searches, try_alloc_zeroed_box_u16, Carry, Err, Stats, OOM, SEVERAL_MEMBERS,
    WORKER_STACK,
};

const OOM_ERR: Err = OOM;

#[derive(Clone, Copy)]
enum Fatal {
    Invalid(Err),
    Oom,
}

impl Fatal {
    fn from_err(e: Err) -> Self {
        if e == OOM {
            Self::Oom
        } else {
            Self::Invalid(e)
        }
    }
}

enum Dest<'scope> {
    Direct(&'scope mut [u8]),
    Spill,
}

struct ReplayJob<'scope> {
    seq: u64,
    tok: TokenStream,
    window: Box<[u8; WINDOW]>,
    hist: usize,
    dest: Dest<'scope>,
}

struct Pending {
    start: u64,
    done: Option<Result<CommittedChunk, Err>>,
}

struct State<'a, 'scope> {
    starts: Vec<u64>,
    resolved_up_to: usize,
    all_found: bool,
    found_count: usize,
    next: usize,
    dispatched: bool,
    commits: VecDeque<Pending>,
    continuing: bool,
    seq: u64,
    carry: &'a mut Carry,
    replays: VecDeque<ReplayJob<'scope>>,
    crcs: BTreeMap<u64, (u32, usize)>,
    crc_done: u64,
    p1s: Vec<Pass1Scratch>,
    phis: Vec<Box<[u16; WINDOW]>>,
    toks: Vec<TokenStream>,
    windows: Vec<Box<[u8; WINDOW]>>,
    toks_in_flight: usize,
    /// Uncarved tail of the pre-allocated output `Vec<u8>`, split monotonically in commit order.
    rem: &'scope mut [u8],
    /// Total bytes placed directly into `out[o..o + direct_len]`.
    direct_len: usize,
    /// Set once `rem.len() < chunk_len`; subsequent chunks in this stretch spill in order.
    spilled: bool,
    spills: BTreeMap<u64, Vec<u8>>,
    ended: bool,
    fatal: Option<Fatal>,
    kept: usize,
    recoveries: usize,
}

enum Work<'scope> {
    GoOn(CommittedChunk, u64),
    Replay(ReplayJob<'scope>),
    Find(usize),
    Start(u64, u64, TokenStream, Option<Box<[u16; WINDOW]>>),
    Done,
}

impl<'scope> State<'_, 'scope> {
    fn commit(&mut self, mut chunk: CommittedChunk) {
        if let Err(e) = chunk.tok.finalize_cmds() {
            self.phis.push(chunk.phi);
            self.toks.push(chunk.tok);
            self.toks_in_flight -= 1;
            self.fatal.get_or_insert(Fatal::from_err(e));
            return;
        }
        let len = chunk.tok.out_len;
        let spare = self.windows.pop();
        let (window, hist) = match self.carry.try_pass(&chunk.phi, &chunk.tok, spare) {
            Ok(v) => v,
            Err(e) => {
                self.phis.push(chunk.phi);
                self.toks.push(chunk.tok);
                self.toks_in_flight -= 1;
                self.fatal.get_or_insert(Fatal::from_err(e));
                return;
            }
        };
        // `phi` lifetime ends strictly at commit: return immediately to pool.
        self.phis.push(chunk.phi);
        let dest = if !self.spilled && self.rem.len() >= len {
            let rem = std::mem::take(&mut self.rem);
            let (dst, rest) = rem.split_at_mut(len);
            self.rem = rest;
            self.direct_len += len;
            Dest::Direct(dst)
        } else {
            self.spilled = true;
            Dest::Spill
        };
        self.replays.push_back(ReplayJob {
            seq: self.seq,
            tok: chunk.tok,
            window,
            hist,
            dest,
        });
        self.seq += 1;
        self.kept += 1;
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

    fn drain(&mut self) -> Option<(CommittedChunk, u64)> {
        let ready_n = self.starts.len().saturating_sub(1);
        while !self.continuing && self.commits.front().is_some_and(|c| c.done.is_some()) {
            let front = self.commits.pop_front()?;
            let chunk = match front.done? {
                Ok(chunk) => chunk,
                Err(e) => {
                    self.fatal.get_or_insert(Fatal::from_err(e));
                    return None;
                }
            };
            let end = chunk.tok.end_bitpos;
            if !chunk.tok.finished {
                while self.commits.front().is_some_and(|c| c.start < end) {
                    if let Some(Ok(disc)) = self.commits.pop_front()?.done {
                        self.phis.push(disc.phi);
                        self.toks.push(disc.tok);
                        self.toks_in_flight -= 1;
                    }
                    self.recoveries += 1;
                }
                while self.next < ready_n && self.starts[self.next] < end {
                    self.next += 1;
                    self.recoveries += 1;
                }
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
                    self.commit(chunk);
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
            self.dispatched = true;
            while let Some(later) = self.commits.pop_front() {
                if let Some(Ok(disc)) = later.done {
                    self.phis.push(disc.phi);
                    self.toks.push(disc.tok);
                    self.toks_in_flight -= 1;
                }
            }
            self.carry.at = end;
            self.carry.finished = chunk.tok.finished;
            self.commit(chunk);
            self.ended = true;
            if self.fatal.is_some() {
                return None;
            }
        }
        None
    }

    fn drain_crcs(&mut self) {
        while let Some((crc, len)) = self.crcs.remove(&self.crc_done) {
            self.carry.checksum(crc, len);
            self.crc_done += 1;
        }
    }

    fn finished(&self) -> bool {
        self.ended
            && self.replays.is_empty()
            && self.crc_done == self.seq
            && self.toks_in_flight == 0
    }
}

/// Ensures any unwinding worker wakes all peers so the decode never hangs.
struct Alarm<'a, 'b, 'c>(&'a Mutex<State<'b, 'c>>, &'a Condvar);

impl Alarm<'_, '_, '_> {
    fn disarm(self) {
        std::mem::forget(self);
    }
}

impl Drop for Alarm<'_, '_, '_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fatal
            .get_or_insert(Fatal::Invalid("a thread panicked"));
        self.1.notify_all();
    }
}

/// Decode `padded[..len]` (followed by [`super::PAD`] bytes) directly into a fresh `Vec<u8>`.
#[allow(clippy::too_many_arguments)]
pub fn decode_fresh(
    padded: &[u8],
    len: usize,
    threads: usize,
    chunk: usize,
    cap: usize,
    scratch: &mut Scratch,
    one_member: bool,
) -> Result<Vec<u8>, super::super::Error> {
    let (threads, cap) = (threads.max(1), cap.max(1));
    let mut out_opt: Option<Vec<u8>> = None;
    let mut o = 0usize;
    let mut oom_hit = false;
    let mut fallback_direct = false;
    let mut used_pipeline = false;

    let res = members_with_searches(padded, len, chunk, |searches, _chunk, carry, stats| {
        let out = if let Some(out) = out_opt.as_mut() {
            out
        } else {
            let raw = &padded[..len];
            let buf = if let Some(size) = raw.last_chunk() {
                let size = u32::from_le_bytes(*size) as usize;
                let most = len.saturating_mul(1032);
                let hint = size.min(most).saturating_add(LIN_OUT_MARGIN + 1);
                match try_alloc_zeroed(hint) {
                    Some(buf) => buf,
                    None => {
                        fallback_direct = true;
                        return Err(OOM_ERR);
                    }
                }
            } else {
                Vec::new()
            };
            out_opt.insert(buf)
        };

        let mut run_direct = |s0: u64, s1: u64| {
            // By induction, every prior stretch of this member has already materialized its
            // bytes into `out[..o]`, so `carry.hist <= member_bytes <= o` always holds.
            debug_assert!(o >= carry.hist);
            let member_base = o - carry.hist;
            match decode_direct_stretch(
                padded,
                len,
                s0,
                s1,
                member_base,
                out,
                &mut o,
                &mut scratch.direct,
                carry,
            ) {
                Ok(()) => {
                    stats.chunks_kept += 1;
                    Ok(())
                }
                Err(super::super::Error::Io(_)) => {
                    oom_hit = true;
                    Err(OOM_ERR)
                }
                Err(super::super::Error::Invalid(e)) => Err(e),
            }
        };

        if searches.interval_count() <= 1 {
            if one_member && stats.stretches == 1 {
                let starts = searches
                    .find_chunks(threads, true)?
                    .ok_or(SEVERAL_MEMBERS)?;
                stats.chunks_found += starts.len() - 1;
                return run_direct(starts[0], starts[1]);
            }
            stats.chunks_found += 1;
            return run_direct(searches.start_bit(), searches.stop_bit());
        }
        if one_member && stats.stretches == 1 {
            let starts = searches
                .find_chunks(threads, true)?
                .ok_or(SEVERAL_MEMBERS)?;
            stats.chunks_found += starts.len() - 1;
            if starts.len() == 2 {
                return run_direct(starts[0], starts[1]);
            }
            used_pipeline = true;
            return pipeline_fresh(
                padded,
                Some(starts),
                None,
                threads,
                cap,
                out,
                &mut o,
                scratch,
                carry,
                stats,
                &mut oom_hit,
            );
        }
        used_pipeline = true;
        pipeline_fresh(
            padded,
            None,
            Some(searches),
            threads,
            cap,
            out,
            &mut o,
            scratch,
            carry,
            stats,
            &mut oom_hit,
        )
    });

    if fallback_direct {
        // The OS declined the ISIZE-hinted buffer (e.g. tight RLIMIT_AS or forged ISIZE).
        // Fall back to single-pass `decode_direct_vec` which allocates zero worker slots/token
        // buffers and grows `out` in fallible 64 KiB stripes.
        scratch.clear_mt();
        return super::direct::decode_direct_vec(padded, len, scratch.direct_mut());
    }
    if !used_pipeline && res.is_ok() {
        scratch.clear_mt();
    }

    match res {
        Ok(_stats) => {
            let mut out = out_opt.unwrap_or_default();
            out.truncate(o);
            Ok(out)
        }
        Err(e) if oom_hit || e == OOM => Err(super::super::Error::Io(io::Error::from(
            io::ErrorKind::OutOfMemory,
        ))),
        Err(e) => Err(super::super::Error::Invalid(e)),
    }
}

/// Multi-chunk direct-placement pipeline: carves disjoint `&mut [u8]` slices directly from
/// `&mut out[*o..]` so workers write and page-fault the final `Vec<u8>` in parallel with zero
/// intermediate `job.out` buffers, zero serial `Output::write` copy, and single-scope overlapped
/// boundary discovery.
#[allow(clippy::too_many_arguments)]
fn pipeline_fresh(
    padded: &[u8],
    starts_pre: Option<Vec<u64>>,
    searches: Option<&Searches<'_>>,
    threads: usize,
    cap: usize,
    out: &mut Vec<u8>,
    o: &mut usize,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
    oom_hit: &mut bool,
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
    let tok_cap = cap.max(1);
    let rem_slice = if *o <= out.len() {
        &mut out[*o..]
    } else {
        &mut [][..]
    };

    let (fatal, found_done, kept, recoveries, direct_len, spills, p1s, phis, toks, windows) = {
        let mut commits = VecDeque::new();
        commits.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
        let mut replays = VecDeque::new();
        replays.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
        let mut p1s = std::mem::take(&mut scratch.p1s);
        let mut phis = std::mem::take(&mut scratch.phis);
        let mut toks = std::mem::take(&mut scratch.toks);
        let mut windows = std::mem::take(&mut scratch.windows);
        p1s.truncate(threads);
        phis.truncate(tok_cap);
        toks.truncate(tok_cap);
        windows.truncate(tok_cap + 2);
        p1s.try_reserve(threads.saturating_sub(p1s.len()))
            .map_err(|_| OOM)?;
        phis.try_reserve((tok_cap + 1).saturating_sub(phis.len()))
            .map_err(|_| OOM)?;
        toks.try_reserve((tok_cap + 1).saturating_sub(toks.len()))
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
            crcs: BTreeMap::new(),
            crc_done: 0,
            p1s,
            phis,
            toks,
            windows,
            toks_in_flight: 0,
            rem: rem_slice,
            direct_len: 0,
            spilled: false,
            spills: BTreeMap::new(),
            ended: false,
            fatal: None,
            kept: 0,
            recoveries: 0,
        });
        let cv = Condvar::new();

        let take = |local_p1: &mut Option<Pass1Scratch>| -> Work<'_> {
            let mut st = shared.lock().unwrap();
            loop {
                if searches.is_some() && !st.all_found {
                    st.advance_starts(&found, stop_bit);
                }
                let further = if st.fatal.is_none() { st.drain() } else { None };
                if st.ended && searches.is_some() {
                    find_cursor.store(intervals, Ordering::Relaxed);
                }
                if st.fatal.is_some() {
                    if let Some(p1) = local_p1.take() {
                        st.p1s.push(p1);
                    }
                    cv.notify_all();
                    return Work::Done;
                }
                if let Some((chunk, stop)) = further {
                    if local_p1.is_none() {
                        *local_p1 = st.p1s.pop();
                    }
                    cv.notify_all();
                    return Work::GoOn(chunk, stop);
                }
                if let Some(job) = st.replays.pop_front() {
                    return Work::Replay(job);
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
                    Work::Find(k) => {
                        if let (Some(srch), Some(lut)) = (searches, lut) {
                            let v = srch.find_interval(lut, &mut hdec, k).unwrap_or(NO_BLOCK);
                            found[k].store(v, Ordering::Release);
                            let mut st = shared.lock().unwrap();
                            st.advance_starts(&found, stop_bit);
                        }
                    }
                    Work::GoOn(mut c, stop) => {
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
                                st.toks.push(c.tok);
                                st.toks_in_flight -= 1;
                                st.fatal.get_or_insert(Fatal::Invalid(
                                    "chunk chaining made no progress",
                                ));
                            }
                            Ok(()) => {
                                st.commits
                                    .front_mut()
                                    .expect("the chunk being continued")
                                    .done = Some(Ok(c));
                            }
                            Err(e) => {
                                st.phis.push(c.phi);
                                st.toks.push(c.tok);
                                st.toks_in_flight -= 1;
                                st.fatal.get_or_insert(Fatal::from_err(e));
                            }
                        }
                    }
                    Work::Replay(r) => {
                        let len = r.tok.out_len;
                        match r.dest {
                            Dest::Direct(dst) => {
                                let crc = replay(&r.tok, &r.window, r.hist, dst);
                                let mut st = shared.lock().unwrap();
                                st.toks.push(r.tok);
                                st.toks_in_flight -= 1;
                                st.windows.push(r.window);
                                match crc {
                                    Ok(crc) => {
                                        st.crcs.insert(r.seq, (crc, len));
                                        st.drain_crcs();
                                    }
                                    Err(e) => {
                                        st.fatal.get_or_insert(Fatal::from_err(e));
                                    }
                                }
                            }
                            Dest::Spill => match try_alloc_zeroed(len) {
                                None => {
                                    let mut st = shared.lock().unwrap();
                                    st.toks.push(r.tok);
                                    st.toks_in_flight -= 1;
                                    st.windows.push(r.window);
                                    st.fatal.get_or_insert(Fatal::Oom);
                                }
                                Some(mut buf) => {
                                    let crc = replay(&r.tok, &r.window, r.hist, &mut buf);
                                    let mut st = shared.lock().unwrap();
                                    st.toks.push(r.tok);
                                    st.toks_in_flight -= 1;
                                    st.windows.push(r.window);
                                    match crc {
                                        Ok(crc) => {
                                            st.spills.insert(r.seq, buf);
                                            st.crcs.insert(r.seq, (crc, len));
                                            st.drain_crcs();
                                        }
                                        Err(e) => {
                                            st.fatal.get_or_insert(Fatal::from_err(e));
                                        }
                                    }
                                }
                            },
                        }
                    }
                    Work::Start(start, stop, mut tok, phi_opt) => {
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
                            (Ok(mut phi), Ok(p1)) => {
                                match p1.start(padded, start, stop, &mut tok, &mut phi) {
                                    Ok(()) => Ok(CommittedChunk { tok, phi }),
                                    Err(e) => Err((e, tok, Some(phi))),
                                }
                            }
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
                                st.toks.push(tok);
                                st.toks_in_flight -= 1;
                                if e == OOM {
                                    st.fatal.get_or_insert(Fatal::Oom);
                                }
                            }
                            (None, Ok(done_chunk)) => {
                                st.phis.push(done_chunk.phi);
                                st.toks.push(done_chunk.tok);
                                st.toks_in_flight -= 1;
                            }
                            (None, Err((e, tok, phi))) => {
                                if let Some(phi) = phi {
                                    st.phis.push(phi);
                                }
                                st.toks.push(tok);
                                st.toks_in_flight -= 1;
                                if e == OOM {
                                    st.fatal.get_or_insert(Fatal::Oom);
                                }
                            }
                        }
                    }
                }
                cv.notify_all();
            }
        };

        // Calling thread participates as a worker (`threads - 1` helpers spawned), avoiding
        // both oversubscription and an idle writer thread. If the OS refuses helper threads,
        // the calling thread completes the stretch cleanly on its own.
        std::thread::scope(|sc| {
            let helpers = threads.min(tok_cap).min(intervals).saturating_sub(1);
            for _ in 0..helpers {
                if std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(sc, worker)
                    .is_err()
                {
                    break;
                }
            }
            worker();
        });

        let st = shared.into_inner().unwrap();
        (
            st.fatal,
            st.found_count,
            st.kept,
            st.recoveries,
            st.direct_len,
            st.spills,
            st.p1s,
            st.phis,
            st.toks,
            st.windows,
        )
    };

    let used_p1 = kept.min(threads);
    let used_tok = kept.min(tok_cap);
    let mut p1s = p1s;
    let mut phis = phis;
    let mut toks = toks;
    let mut windows = windows;
    p1s.truncate(used_p1);
    phis.truncate(used_p1);
    toks.truncate(used_tok);
    windows.truncate(used_tok + 1);
    scratch.p1s = p1s;
    scratch.phis = phis;
    scratch.toks = toks;
    scratch.windows = windows;
    if let Some(fatal) = fatal {
        return match fatal {
            Fatal::Oom => {
                *oom_hit = true;
                Err(OOM_ERR)
            }
            Fatal::Invalid(e) => Err(e),
        };
    }

    *o += direct_len;
    if !spills.is_empty() {
        out.truncate(*o);
        let Some(spill_total) = spills
            .values()
            .try_fold(0usize, |acc, v| acc.checked_add(v.len()))
        else {
            *oom_hit = true;
            return Err(OOM_ERR);
        };
        if out.try_reserve(spill_total).is_err() {
            *oom_hit = true;
            return Err(OOM_ERR);
        }
        for buf in spills.into_values() {
            out.extend_from_slice(&buf);
            *o += buf.len();
        }
    }

    stats.chunks_found += found_done;
    stats.chunks_kept += kept;
    stats.fp_recoveries += recoveries;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    fn member(raw: &[u8], level: u8) -> Vec<u8> {
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(compress_to_vec(raw, level));
        gz.extend(crc32fast::hash(raw).to_le_bytes());
        gz.extend((raw.len() as u32).to_le_bytes());
        gz
    }

    fn text(n: usize) -> Vec<u8> {
        let mut x = 7u32;
        let words = ["entity", "label", "\"value\":", "Q42", ", ", "{\n"];
        let mut out = Vec::with_capacity(n + 16);
        while out.len() < n {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            out.extend_from_slice(words[(x >> 24) as usize % words.len()].as_bytes());
            out.extend_from_slice((x & 0xfff).to_string().as_bytes());
        }
        out.truncate(n);
        out
    }

    #[test]
    fn parallel_fresh_spill_stitching_is_exact_when_isize_underestimates() {
        // Member 0 is 1.5 MiB (multi-chunk at 32 KiB chunks); Member 1 is 3 bytes so the
        // file's EOF ISIZE hint is 3 B, forcing Member 0's parallel stretch through `Dest::Spill`!
        let m0 = text(1_500_000);
        let m1 = b"end";
        let gz = [member(&m0, 6), member(m1, 6)].concat();
        let expected = [&m0[..], &m1[..]].concat();
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4, 8] {
            let got = decode_fresh(
                &padded,
                gz.len(),
                threads,
                32_768,
                threads + 2,
                &mut scratch,
                false,
            )
            .expect("spilled fresh decode");
            assert_eq!(got.len(), expected.len(), "t={threads}");
            assert_eq!(got, expected, "t={threads}");
        }
    }

    #[test]
    fn parallel_fresh_lead_small_member_plus_large_member_is_exact() {
        // 2-byte prefix member followed by a 1.5 MiB member: EOF ISIZE covers Member 1,
        // and `LIN_OUT_MARGIN + 1` headroom absorbs the 2-byte prefix with zero spill.
        let m0 = b"ok";
        let m1 = text(1_500_000);
        let gz = [member(m0, 6), member(&m1, 6)].concat();
        let expected = [&m0[..], &m1[..]].concat();
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [2, 4] {
            let got = decode_fresh(
                &padded,
                gz.len(),
                threads,
                32_768,
                threads + 2,
                &mut scratch,
                false,
            )
            .expect("lead2b fresh decode");
            assert_eq!(got, expected, "t={threads}");
        }
    }

    #[test]
    fn parallel_fresh_eight_concatenated_members_exact() {
        // 8 concatenated members of varying sizes where EOF ISIZE under-estimates total output
        // and earlier members mix single-chunk direct bypass and multi-chunk direct carve.
        let parts: Vec<Vec<u8>> = (0..8).map(|i| text(40_000 + i * 25_000)).collect();
        let gz: Vec<u8> = parts.iter().flat_map(|p| member(p, 6)).collect();
        let expected: Vec<u8> = parts.iter().flat_map(|p| p.iter().copied()).collect();
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4] {
            for chunk in [16_384, 1 << 20] {
                let got = decode_fresh(
                    &padded,
                    gz.len(),
                    threads,
                    chunk,
                    threads + 2,
                    &mut scratch,
                    false,
                )
                .expect("8-member fresh decode");
                assert_eq!(got, expected, "t={threads} chunk={chunk}");
            }
        }
    }

    #[test]
    fn try_alloc_zeroed_bogus_isize_does_not_abort() {
        assert_eq!(try_alloc_zeroed(0), Some(Vec::new()));
        assert!(try_alloc_zeroed((isize::MAX as usize) + 1).is_none());
        assert!(try_alloc_zeroed(usize::MAX).is_none());
        // Craft a valid small gzip member with forged u32::MAX ISIZE in trailer:
        // must fail cleanly with size mismatch instead of aborting on OOM.
        let mut gz = member(b"hello world", 6);
        let n = gz.len();
        gz[n - 4..n].copy_from_slice(&u32::MAX.to_le_bytes());
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4] {
            let res = decode_fresh(
                &padded,
                gz.len(),
                threads,
                32_768,
                threads + 2,
                &mut scratch,
                false,
            );
            assert!(
                matches!(res, Err(crate::Error::Invalid(_))),
                "t={threads}: expected Invalid, got {res:?}"
            );
        }
    }

    #[test]
    fn parallel_fresh_multi_stretch_continuation_preserves_history() {
        // Member 0 is short (~40 KiB compressed), priming Horizon's `last_member` so Member 1
        // (~300 KiB compressed, > 128 KiB UNSPLIT) decodes across multiple stretches whose
        // continuation stretches exercise `decode_direct_stretch` with `carry.hist > 0`.
        let m0 = text(120_000);
        let m1 = text(900_000);
        let gz = [member(&m0, 6), member(&m1, 6)].concat();
        let expected = [&m0[..], &m1[..]].concat();
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4] {
            for chunk in [32_768, 1 << 20] {
                let got = decode_fresh(
                    &padded,
                    gz.len(),
                    threads,
                    chunk,
                    threads + 2,
                    &mut scratch,
                    false,
                )
                .expect("multi-stretch fresh decode");
                assert_eq!(got, expected, "t={threads} chunk={chunk}");
            }
        }
    }

    #[test]
    fn parallel_fresh_multi_member_fault1_rejects_cross_member_distance() {
        // Member 0 outputs 64 KiB; Member 1 is a fixed-Huffman block whose very first symbol is
        // length=3 (code 257 -> 7 bits 0b0000001 reversed = 0b1000000) with distance=1 (5 bits 0).
        // That references byte -1 before Member 1's start (inside Member 0's output) and MUST fail.
        let m0 = text(65_536);
        let mut bad_m1 = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        // Bits LSB-first: BFINAL=1 (1b), BTYPE=01 fixed (2b: 1,0), sym 257 (7b: 0000001 MSB -> 1000000 LSB),
        // dist 0 -> distance 1 (5b: 00000), EOB sym 256 (7b: 0000000)
        // Total 22 bits:
        // bit0=1, bit1=1, bit2=0, bit3..9 = 0,0,0,0,0,0,1 -> 0b1000000_011 = 0x0203
        // bit10..14 = 00000, bit15..21 = 0000000 -> bytes [0x03, 0x02, 0x00]
        bad_m1.extend_from_slice(&[0x03, 0x02, 0x00]);
        bad_m1.extend_from_slice(&0u32.to_le_bytes()); // crc
        bad_m1.extend_from_slice(&3u32.to_le_bytes()); // isize
        let gz = [member(&m0, 6), bad_m1].concat();
        let padded = super::super::pad(&gz);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4] {
            for chunk in [16_384, 1 << 20] {
                let res = decode_fresh(
                    &padded,
                    gz.len(),
                    threads,
                    chunk,
                    threads + 2,
                    &mut scratch,
                    false,
                );
                assert!(
                    matches!(res, Err(crate::Error::Invalid(_))),
                    "FAULT-1 violated at t={threads} chunk={chunk}: {res:?}"
                );
            }
        }
    }

    #[test]
    fn fresh_scratch_recovers_after_corrupt_input_and_thread_counts() {
        let (done, waiting) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if waiting.recv_timeout(Duration::from_secs(60)) == Err(RecvTimeoutError::Timeout) {
                eprintln!("HANG: fresh decode didn't end");
                std::process::abort();
            }
        });
        let raw = text(800_000);
        let gz = member(&raw, 6);
        let mut bad = gz.clone();
        let mid = bad.len() / 2;
        bad[mid] ^= 0xff;
        let padded_ok = super::super::pad(&gz);
        let padded_bad = super::super::pad(&bad);
        let mut scratch = Scratch::default();
        for threads in [1, 2, 4, 10] {
            let r_bad = decode_fresh(
                &padded_bad,
                bad.len(),
                threads,
                16_384,
                threads + 2,
                &mut scratch,
                false,
            );
            assert!(r_bad.is_err(), "t={threads} accepted corrupt input");
            let r_ok = decode_fresh(
                &padded_ok,
                gz.len(),
                threads,
                16_384,
                threads + 2,
                &mut scratch,
                false,
            )
            .expect("t={threads} recovery failed");
            assert_eq!(r_ok, raw, "t={threads} mismatch after recovery");
        }
        drop(done);
    }
}
