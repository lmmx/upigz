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
use std::sync::{Condvar, Mutex};

use super::direct::{decode_direct_stretch, decode_direct_stretch_slice, try_alloc_zeroed};
use super::replay::{replay, TokenStream, LIN_OUT_MARGIN, WINDOW};
use super::stream::{CommittedChunk, Pass1Scratch, Scratch};
use super::{members, try_alloc_zeroed_box_u16, Carry, Err, Stats, OOM, WORKER_STACK};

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

    fn drain(&mut self, s: &[u64]) -> Option<(CommittedChunk, u64)> {
        let n = s.len() - 1;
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
                while self.next < n && s[self.next] < end {
                    self.next += 1;
                    self.recoveries += 1;
                }
                let next = self.commits.front().map_or(s[self.next], |c| c.start);
                let last = self.commits.is_empty() && self.next == n && end >= next;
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

    let res = members(
        padded,
        len,
        threads,
        chunk,
        one_member,
        |s, carry, stats| {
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

            if s.len() == 2 {
                // By induction, every prior stretch of this member has already materialized its
                // bytes into `out[..o]`, so `carry.hist <= member_bytes <= o` always holds.
                debug_assert!(o >= carry.hist);
                let member_base = o - carry.hist;
                match decode_direct_stretch(
                    padded,
                    len,
                    s[0],
                    s[1],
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
            } else if (2..=3).contains(&threads) {
                used_pipeline = true;
                pipeline_fresh_hybrid(
                    padded,
                    len,
                    s,
                    threads,
                    cap,
                    out,
                    &mut o,
                    scratch,
                    carry,
                    stats,
                    &mut oom_hit,
                )
            } else {
                used_pipeline = true;
                pipeline_fresh(
                    padded,
                    s,
                    threads,
                    cap,
                    out,
                    &mut o,
                    scratch,
                    carry,
                    stats,
                    &mut oom_hit,
                )
            }
        },
    );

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

/// Wave geometry `(direct_chunks, spec_chunks)` for low-worker Direct-Front hybrid in `fresh.rs`.
/// Because `fresh` slices are disjoint, Direct-Front wave `w + 1` overlaps Replay of wave `w`.
fn hybrid_fresh_wave(threads: usize) -> (usize, usize) {
    match threads {
        2 => (3, 2),
        _ => (2, 3),
    }
}

struct FreshHybridState<'scope> {
    next: usize,
    wave_spec_end: usize,
    dispatched: bool,
    commits: VecDeque<Pending>,
    continuing: bool,
    go_on_job: Option<(CommittedChunk, u64)>,
    replays: VecDeque<ReplayJob<'scope>>,
    crcs: BTreeMap<u64, (u32, usize)>,
    crc_done: u64,
    seq: u64,
    p1s: Vec<Pass1Scratch>,
    phis: Vec<Box<[u16; WINDOW]>>,
    toks: Vec<TokenStream>,
    windows: Vec<Box<[u8; WINDOW]>>,
    toks_in_flight: usize,
    spills: BTreeMap<u64, Vec<u8>>,
    all_done: bool,
    fatal: Option<Fatal>,
    kept: usize,
    recoveries: usize,
}

struct FreshHybridAlarm<'a, 'b>(&'a Mutex<FreshHybridState<'b>>, &'a Condvar);

impl FreshHybridAlarm<'_, '_> {
    fn disarm(self) {
        std::mem::forget(self);
    }
}

impl Drop for FreshHybridAlarm<'_, '_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fatal
            .get_or_insert(Fatal::Invalid("a thread panicked"));
        self.1.notify_all();
    }
}

/// Low-worker bounded Direct-Front Wave Hybrid for whole-output decoding (`threads in 2..=6`).
///
/// Calling thread decodes leading `m` chunks of each wave directly into `out` via
/// [`decode_direct_stretch_slice`] (zero `TokenStream`, zero `RingLinear`, zero intermediate copy),
/// while `threads - 1` helper workers run speculative Pass 1 on the wave's trailing `q` chunks AND
/// replay previously committed speculative chunks directly into disjoint `out` slices in parallel.
#[allow(clippy::too_many_arguments)]
fn pipeline_fresh_hybrid(
    padded: &[u8],
    len: usize,
    s: &[u64],
    threads: usize,
    cap: usize,
    out: &mut Vec<u8>,
    o: &mut usize,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
    oom_hit: &mut bool,
) -> Result<(), Err> {
    let n = s.len() - 1;
    let (wave_m, wave_q) = hybrid_fresh_wave(threads);
    let mut rem_slice = if *o <= out.len() {
        &mut out[*o..]
    } else {
        &mut [][..]
    };

    if n <= wave_m {
        let mut spill = Vec::new();
        let written = decode_direct_stretch_slice(
            padded,
            len,
            s[0],
            s[n],
            rem_slice,
            &mut spill,
            &mut scratch.direct,
            carry,
        )
        .inspect_err(|e| {
            if *e == OOM {
                *oom_hit = true;
            }
        })?;
        *o += written;
        if !spill.is_empty() {
            out.truncate(*o);
            if out.try_reserve(spill.len()).is_err() {
                *oom_hit = true;
                return Err(OOM_ERR);
            }
            out.extend_from_slice(&spill);
            *o += spill.len();
        }
        stats.chunks_kept += 1;
        return Ok(());
    }

    let helpers = threads - 1;
    let tok_cap = cap.max(wave_q + helpers);
    let (
        fatal,
        kept,
        recoveries,
        direct_len,
        spills,
        crcs,
        mut crc_done,
        seq_total,
        p1s,
        phis,
        toks,
        windows,
    ) = {
        let mut commits = VecDeque::new();
        commits.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
        let mut replays = VecDeque::new();
        replays.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
        let mut p1s = std::mem::take(&mut scratch.p1s);
        let mut phis = std::mem::take(&mut scratch.phis);
        let mut toks = std::mem::take(&mut scratch.toks);
        let mut windows = std::mem::take(&mut scratch.windows);
        p1s.truncate(helpers);
        phis.truncate(tok_cap);
        toks.truncate(tok_cap);
        windows.truncate(tok_cap + 2);
        p1s.try_reserve(helpers.saturating_sub(p1s.len()))
            .map_err(|_| OOM)?;
        phis.try_reserve((tok_cap + 1).saturating_sub(phis.len()))
            .map_err(|_| OOM)?;
        toks.try_reserve((tok_cap + 1).saturating_sub(toks.len()))
            .map_err(|_| OOM)?;
        windows
            .try_reserve((tok_cap + 2).saturating_sub(windows.len()))
            .map_err(|_| OOM)?;

        let first_m = 1usize;
        let first_q = (threads - 1).clamp(1, wave_q);
        let init_d_end = if n >= 2 { first_m.min(n - 1) } else { n };
        let init_spec_end = (init_d_end + first_q).min(n);

        let shared = Mutex::new(FreshHybridState {
            next: init_d_end,
            wave_spec_end: init_spec_end,
            dispatched: init_d_end >= init_spec_end,
            commits,
            continuing: false,
            go_on_job: None,
            replays,
            crcs: BTreeMap::new(),
            crc_done: 0,
            seq: 0,
            p1s,
            phis,
            toks,
            windows,
            toks_in_flight: 0,
            spills: BTreeMap::new(),
            all_done: false,
            fatal: None,
            kept: 0,
            recoveries: 0,
        });
        let cv = Condvar::new();

        let take = |local_p1: &mut Option<Pass1Scratch>| -> Work<'_> {
            let mut st = shared.lock().unwrap();
            loop {
                if st.fatal.is_some() {
                    if let Some(p1) = local_p1.take() {
                        st.p1s.push(p1);
                    }
                    cv.notify_all();
                    return Work::Done;
                }
                if !st.all_done {
                    if let Some((chunk, stop)) = st.go_on_job.take() {
                        if local_p1.is_none() {
                            *local_p1 = st.p1s.pop();
                        }
                        cv.notify_all();
                        return Work::GoOn(chunk, stop);
                    }
                }
                if !st.all_done
                    && !st.dispatched
                    && st.next < st.wave_spec_end
                    && st.toks_in_flight < tok_cap
                    && st.commits.len() < tok_cap
                {
                    let k = st.next;
                    st.next += 1;
                    st.dispatched = st.next >= st.wave_spec_end;
                    let tok = st.toks.pop().unwrap_or_default();
                    let phi = st.phis.pop();
                    if local_p1.is_none() {
                        *local_p1 = st.p1s.pop();
                    }
                    st.toks_in_flight += 1;
                    st.commits.push_back(Pending {
                        start: s[k],
                        done: None,
                    });
                    return Work::Start(s[k], s[k + 1], tok, phi);
                }
                if let Some(job) = st.replays.pop_front() {
                    return Work::Replay(job);
                }
                if st.all_done && st.replays.is_empty() && st.toks_in_flight == 0 {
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
            let alarm = FreshHybridAlarm(&shared, &cv);
            let mut local_p1: Option<Pass1Scratch> = None;
            loop {
                match take(&mut local_p1) {
                    Work::Done => {
                        alarm.disarm();
                        break;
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
                                if !st.all_done {
                                    if let Some(front) = st.commits.front_mut() {
                                        front.done = Some(Ok(c));
                                    } else {
                                        st.phis.push(c.phi);
                                        st.toks.push(c.tok);
                                        st.toks_in_flight -= 1;
                                    }
                                } else {
                                    st.phis.push(c.phi);
                                    st.toks.push(c.tok);
                                    st.toks_in_flight -= 1;
                                }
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
                        let len_out = r.tok.out_len;
                        match r.dest {
                            Dest::Direct(dst) => {
                                let crc = replay(&r.tok, &r.window, r.hist, dst);
                                let mut st = shared.lock().unwrap();
                                st.toks.push(r.tok);
                                st.toks_in_flight -= 1;
                                st.windows.push(r.window);
                                match crc {
                                    Ok(crc) => {
                                        st.crcs.insert(r.seq, (crc, len_out));
                                    }
                                    Err(e) => {
                                        st.fatal.get_or_insert(Fatal::from_err(e));
                                    }
                                }
                            }
                            Dest::Spill => match try_alloc_zeroed(len_out) {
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
                                            st.crcs.insert(r.seq, (crc, len_out));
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
                        let pending = if st.all_done {
                            None
                        } else {
                            st.commits
                                .iter_mut()
                                .find(|c| c.start == start && c.done.is_none())
                        };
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

        let mut direct_len = 0usize;
        let mut spilled = false;
        let mut direct_kept = 0usize;
        let saved_crc = std::mem::take(&mut carry.crc);
        let saved_bytes = std::mem::replace(&mut carry.out_bytes, 0);

        let drain_ready_crcs = |st: &mut FreshHybridState<'_>,
                                crc_acc: &mut crc32fast::Hasher,
                                bytes_acc: &mut u64| {
            while let Some((c, l)) = st.crcs.remove(&st.crc_done) {
                crc_acc.combine(&crc32fast::Hasher::new_with_initial_len(c, l as u64));
                *bytes_acc += l as u64;
                st.crc_done += 1;
            }
        };
        let mut crc_acc = saved_crc;
        let mut bytes_acc = saved_bytes;

        std::thread::scope(|sc| {
            let alarm = FreshHybridAlarm(&shared, &cv);
            for _ in 0..helpers {
                if std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(sc, worker)
                    .is_err()
                {
                    break;
                }
            }

            let mut wave_start_idx = 0usize;
            let mut first_wave = true;

            'waves: loop {
                let rem_chunks = n - wave_start_idx;
                let (m, q) = if first_wave {
                    (first_m, first_q)
                } else {
                    (wave_m, wave_q)
                };
                let eff_m = if rem_chunks >= 2 && m >= rem_chunks {
                    (rem_chunks / 2).max(1)
                } else {
                    m
                };
                let d_end = (wave_start_idx + eff_m).min(n);
                let spec_end = (d_end + q).min(n);
                if d_end >= n || s[d_end] >= s[n] {
                    let mut spill = Vec::new();
                    let res = if !spilled {
                        let rem = std::mem::take(&mut rem_slice);
                        decode_direct_stretch_slice(
                            padded,
                            len,
                            carry.at,
                            s[n],
                            rem,
                            &mut spill,
                            &mut scratch.direct,
                            carry,
                        )
                    } else {
                        let empty = &mut [][..];
                        decode_direct_stretch_slice(
                            padded,
                            len,
                            carry.at,
                            s[n],
                            empty,
                            &mut spill,
                            &mut scratch.direct,
                            carry,
                        )
                    };
                    let d_crc = std::mem::take(&mut carry.crc).finalize();
                    let d_bytes = std::mem::replace(&mut carry.out_bytes, 0) as usize;
                    let mut st = shared.lock().unwrap();
                    match res {
                        Ok(written) => {
                            direct_len += written;
                            if !spill.is_empty() {
                                spilled = true;
                                let seq = st.seq;
                                st.spills.insert(seq, spill);
                            }
                            let seq = st.seq;
                            st.seq += 1;
                            direct_kept += 1;
                            st.crcs.insert(seq, (d_crc, d_bytes));
                            drain_ready_crcs(&mut st, &mut crc_acc, &mut bytes_acc);
                        }
                        Err(e) => {
                            st.fatal.get_or_insert(Fatal::from_err(e));
                        }
                    }
                    while let Some(c) = st.commits.pop_front() {
                        if let Some(Ok(disc)) = c.done {
                            st.phis.push(disc.phi);
                            st.toks.push(disc.tok);
                            st.toks_in_flight -= 1;
                        }
                    }
                    st.go_on_job = None;
                    st.dispatched = true;
                    st.all_done = true;
                    cv.notify_all();
                    alarm.disarm();
                    break 'waves;
                }

                if !first_wave {
                    let mut st = shared.lock().unwrap();
                    if st.fatal.is_some() {
                        st.all_done = true;
                        cv.notify_all();
                        alarm.disarm();
                        break 'waves;
                    }
                    st.next = d_end;
                    st.wave_spec_end = spec_end;
                    st.dispatched = d_end >= spec_end;
                    cv.notify_all();
                }
                first_wave = false;

                let mut target_bp = s[d_end];
                loop {
                    let mut spill = Vec::new();
                    let res = if !spilled {
                        let rem = std::mem::take(&mut rem_slice);
                        let r = decode_direct_stretch_slice(
                            padded,
                            len,
                            carry.at,
                            target_bp,
                            rem,
                            &mut spill,
                            &mut scratch.direct,
                            carry,
                        );
                        match r {
                            Ok(written) => {
                                let (_, rest) = rem.split_at_mut(written);
                                rem_slice = rest;
                                direct_len += written;
                                if !spill.is_empty() {
                                    spilled = true;
                                }
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    } else {
                        let empty = &mut [][..];
                        decode_direct_stretch_slice(
                            padded,
                            len,
                            carry.at,
                            target_bp,
                            empty,
                            &mut spill,
                            &mut scratch.direct,
                            carry,
                        )
                        .map(|_| ())
                    };
                    let d_crc = std::mem::take(&mut carry.crc).finalize();
                    let d_bytes = std::mem::replace(&mut carry.out_bytes, 0) as usize;
                    let mut st = shared.lock().unwrap();
                    if let Err(e) = res {
                        st.fatal.get_or_insert(Fatal::from_err(e));
                        st.all_done = true;
                        cv.notify_all();
                        alarm.disarm();
                        break 'waves;
                    }
                    let seq = st.seq;
                    st.seq += 1;
                    direct_kept += 1;
                    if !spill.is_empty() {
                        st.spills.insert(seq, spill);
                    }
                    st.crcs.insert(seq, (d_crc, d_bytes));
                    drain_ready_crcs(&mut st, &mut crc_acc, &mut bytes_acc);

                    if carry.finished {
                        while let Some(c) = st.commits.pop_front() {
                            if let Some(Ok(disc)) = c.done {
                                st.phis.push(disc.phi);
                                st.toks.push(disc.tok);
                                st.toks_in_flight -= 1;
                            }
                        }
                        st.all_done = true;
                        cv.notify_all();
                        alarm.disarm();
                        break 'waves;
                    }
                    while st.commits.front().is_some_and(|c| c.start < carry.at) {
                        if let Some(Ok(disc)) = st.commits.pop_front().and_then(|c| c.done) {
                            st.phis.push(disc.phi);
                            st.toks.push(disc.tok);
                            st.toks_in_flight -= 1;
                        }
                        st.recoveries += 1;
                    }
                    while st.next < n && s[st.next] < carry.at {
                        st.next += 1;
                        st.recoveries += 1;
                    }
                    if st.next >= st.wave_spec_end {
                        st.dispatched = true;
                    }
                    if st.commits.is_empty() && st.next >= n && carry.at >= s[n] {
                        st.all_done = true;
                        cv.notify_all();
                        alarm.disarm();
                        break 'waves;
                    }
                    let next_bp = st
                        .commits
                        .front()
                        .map_or_else(|| s[st.next.min(n)], |c| c.start);
                    if carry.at < next_bp {
                        target_bp = next_bp;
                        continue;
                    }
                    if st.commits.is_empty() && st.dispatched {
                        wave_start_idx = st.next;
                        continue 'waves;
                    }
                    break;
                }

                // Commit this wave's speculative chunks (carving disjoint slices from `rem_slice`)
                // and immediately advance to the next wave WITHOUT waiting for Replay!
                let mut wave_ended = false;
                let mut next_wave_idx = spec_end;
                let mut st = shared.lock().unwrap();
                loop {
                    if st.fatal.is_some() {
                        st.all_done = true;
                        cv.notify_all();
                        alarm.disarm();
                        break 'waves;
                    }
                    while !wave_ended
                        && !st.continuing
                        && st.commits.front().is_some_and(|c| c.done.is_some())
                    {
                        let front = st.commits.pop_front().unwrap();
                        let mut c = match front.done.unwrap() {
                            Ok(c) => c,
                            Err(e) => {
                                st.fatal.get_or_insert(Fatal::from_err(e));
                                break;
                            }
                        };
                        let end = c.tok.end_bitpos;
                        if !c.tok.finished {
                            while st.commits.front().is_some_and(|x| x.start < end) {
                                if let Some(Ok(disc)) = st.commits.pop_front().and_then(|x| x.done)
                                {
                                    st.phis.push(disc.phi);
                                    st.toks.push(disc.tok);
                                    st.toks_in_flight -= 1;
                                }
                                st.recoveries += 1;
                            }
                            while st.next < n && s[st.next] < end {
                                st.next += 1;
                                st.recoveries += 1;
                            }
                            if st.next >= st.wave_spec_end {
                                st.dispatched = true;
                            }
                            let next_bp = st.commits.front().map_or(s[st.next], |x| x.start);
                            let last = st.commits.is_empty() && st.next == n && end >= next_bp;
                            if !last && end != next_bp {
                                st.commits.push_front(Pending {
                                    start: front.start,
                                    done: None,
                                });
                                st.continuing = true;
                                st.go_on_job = Some((c, next_bp));
                                cv.notify_all();
                                break;
                            }
                            if last {
                                carry.at = end;
                                carry.finished = false;
                                wave_ended = true;
                                next_wave_idx = n;
                            }
                        } else {
                            st.dispatched = true;
                            while let Some(later) = st.commits.pop_front() {
                                if let Some(Ok(disc)) = later.done {
                                    st.phis.push(disc.phi);
                                    st.toks.push(disc.tok);
                                    st.toks_in_flight -= 1;
                                }
                            }
                            carry.at = end;
                            carry.finished = true;
                            wave_ended = true;
                            next_wave_idx = n;
                        }
                        if let Err(e) = c.tok.finalize_cmds() {
                            st.phis.push(c.phi);
                            st.toks.push(c.tok);
                            st.toks_in_flight -= 1;
                            st.fatal.get_or_insert(Fatal::from_err(e));
                            break;
                        }
                        let chunk_len = c.tok.out_len;
                        let spare = st.windows.pop();
                        match carry.try_pass(&c.phi, &c.tok, spare) {
                            Ok((window, hist)) => {
                                st.phis.push(c.phi);
                                let dest = if !spilled && rem_slice.len() >= chunk_len {
                                    let rem = std::mem::take(&mut rem_slice);
                                    let (dst, rest) = rem.split_at_mut(chunk_len);
                                    rem_slice = rest;
                                    direct_len += chunk_len;
                                    Dest::Direct(dst)
                                } else {
                                    spilled = true;
                                    Dest::Spill
                                };
                                let seq = st.seq;
                                st.seq += 1;
                                st.kept += 1;
                                st.replays.push_back(ReplayJob {
                                    seq,
                                    tok: c.tok,
                                    window,
                                    hist,
                                    dest,
                                });
                                cv.notify_all();
                                if st.commits.is_empty() && st.dispatched && !wave_ended {
                                    carry.at = end;
                                    carry.finished = false;
                                    wave_ended = true;
                                    next_wave_idx = st.next;
                                }
                            }
                            Err(e) => {
                                st.phis.push(c.phi);
                                st.toks.push(c.tok);
                                st.toks_in_flight -= 1;
                                st.fatal.get_or_insert(Fatal::from_err(e));
                                break;
                            }
                        }
                    }
                    if st.fatal.is_some() {
                        st.all_done = true;
                        cv.notify_all();
                        alarm.disarm();
                        break 'waves;
                    }
                    drain_ready_crcs(&mut st, &mut crc_acc, &mut bytes_acc);
                    if wave_ended && !st.continuing {
                        break;
                    }
                    st = cv.wait(st).unwrap();
                }
                if carry.finished || next_wave_idx >= n {
                    while let Some(c) = st.commits.pop_front() {
                        if let Some(Ok(disc)) = c.done {
                            st.phis.push(disc.phi);
                            st.toks.push(disc.tok);
                            st.toks_in_flight -= 1;
                        }
                    }
                    st.go_on_job = None;
                    st.dispatched = true;
                    st.all_done = true;
                    cv.notify_all();
                    alarm.disarm();
                    break 'waves;
                }
                wave_start_idx = next_wave_idx;
            }
            // Wait for helper workers to finish all pending replays before scope closes.
        });

        carry.crc = crc_acc;
        carry.out_bytes = bytes_acc;
        let st = shared.into_inner().unwrap();
        (
            st.fatal,
            st.kept + direct_kept,
            st.recoveries,
            direct_len,
            st.spills,
            st.crcs,
            st.crc_done,
            st.seq,
            st.p1s,
            st.phis,
            st.toks,
            st.windows,
        )
    };

    let used_p1 = kept.min(helpers);
    let used_tok = kept.min(tok_cap).min(cap);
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

    let mut crcs = crcs;
    while let Some((c, l)) = crcs.remove(&crc_done) {
        carry.checksum(c, l);
        crc_done += 1;
    }
    debug_assert_eq!(crc_done, seq_total);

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

    stats.chunks_kept += kept;
    stats.fp_recoveries += recoveries;
    Ok(())
}

/// Multi-chunk direct-placement pipeline: carves disjoint `&mut [u8]` slices directly from
/// `&mut out[*o..]` so workers write and page-fault the final `Vec<u8>` in parallel with zero
/// intermediate `job.out` buffers and zero serial `Output::write` copy.
#[allow(clippy::too_many_arguments)]
fn pipeline_fresh(
    padded: &[u8],
    s: &[u64],
    threads: usize,
    cap: usize,
    out: &mut Vec<u8>,
    o: &mut usize,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
    oom_hit: &mut bool,
) -> Result<(), Err> {
    let n = s.len() - 1;
    let tok_cap = cap.max(1);
    let rem_slice = if *o <= out.len() {
        &mut out[*o..]
    } else {
        &mut [][..]
    };

    let (fatal, kept, recoveries, direct_len, spills, p1s, phis, toks, windows) = {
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
        let shared = Mutex::new(State {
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
                let further = if st.fatal.is_none() {
                    st.drain(s)
                } else {
                    None
                };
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
                if !st.dispatched
                    && st.next < n
                    && st.toks_in_flight < tok_cap
                    && st.commits.len() < tok_cap
                {
                    let k = st.next;
                    st.next += 1;
                    st.dispatched = st.next == n;
                    let tok = st.toks.pop().unwrap_or_default();
                    let phi = st.phis.pop();
                    if local_p1.is_none() {
                        *local_p1 = st.p1s.pop();
                    }
                    st.toks_in_flight += 1;
                    st.commits.push_back(Pending {
                        start: s[k],
                        done: None,
                    });
                    return Work::Start(s[k], s[k + 1], tok, phi);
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
            loop {
                match take(&mut local_p1) {
                    Work::Done => {
                        alarm.disarm();
                        break;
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
            let helpers = threads.min(tok_cap).min(n).saturating_sub(1);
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
