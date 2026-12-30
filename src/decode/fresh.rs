//! Parallel fresh whole-output decoder (`Decoder::decode` for `threads >= 2` or explicit chunk size).
//!
//! Eliminates `v0.1.2`'s intermediate `cap` chunk output buffers (`st.outs`) and serial
//! `Output::write` copy/page-fault bottleneck while remaining `#![forbid(unsafe_code)]`:
//! - Allocates one `calloc`-backed (`try_alloc_zeroed`) `Vec<u8>` sized from the RFC 1952 `ISIZE`
//!   hint (bounded by maximum DEFLATE expansion `1032x`, with zero userspace `memset(0)`).
//! - For single-chunk stretches starting at a member boundary (`s.len() == 2 && carry.hist == 0`),
//!   decodes in one pass directly into `out` via [`super::direct::decode_direct_stretch`],
//!   avoiding two-pass marker materialisation and thread spawn overhead.
//! - For multi-chunk stretches (`s.len() > 2`), commits each chunk's exact `out_len` in order,
//!   carves its disjoint `&'scope mut [u8]` slice monotonically via `split_at_mut`, and replays
//!   and hashes directly into the final `Vec<u8>` across all `threads` workers (including the
//!   calling thread, spawning `threads - 1` helpers) so 4 KiB first-touch page faults run in
//!   parallel with zero intermediate copy and zero writer backpressure.
//! - If `ISIZE` under-estimates total output (e.g. `> 4 GiB` or multi-member streams), overflows
//!   spill safely into fallible per-chunk `Vec<u8>` buffers and stitch in order after the thread
//!   scope exits.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::{Condvar, Mutex};

use super::direct::{decode_direct_stretch, try_alloc_zeroed};
use super::replay::{replay, LIN_OUT_MARGIN, WINDOW};
use super::stream::{Scratch, Slot};
use super::{members, Carry, Err, Stats};

const OOM_ERR: Err = "out of memory";

enum Dest<'scope> {
    Direct(&'scope mut [u8]),
    Spill,
}

struct ReplayJob<'scope> {
    seq: u64,
    slot: Slot,
    window: Box<[u8; WINDOW]>,
    hist: usize,
    dest: Dest<'scope>,
}

struct Pending {
    start: u64,
    done: Option<Result<Slot, Err>>,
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
    slots: Vec<Slot>,
    windows: Vec<Box<[u8; WINDOW]>>,
    /// Uncarved tail of the pre-allocated output `Vec<u8>`, split monotonically in commit order.
    rem: &'scope mut [u8],
    /// Total bytes placed directly into `out[o..o + direct_len]`.
    direct_len: usize,
    /// Set once `rem.len() < chunk_len`; subsequent chunks in this stretch spill in order.
    spilled: bool,
    spills: BTreeMap<u64, Vec<u8>>,
    ended: bool,
    fatal: Option<Err>,
    kept: usize,
    recoveries: usize,
}

enum Work<'scope> {
    GoOn(Slot, u64),
    Replay(ReplayJob<'scope>),
    Start(u64, u64, Slot),
    Done,
}

impl<'scope> State<'_, 'scope> {
    fn commit(&mut self, mut slot: Slot) {
        slot.tok.finalize_cmds();
        let len = slot.tok.out_len;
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
        let spare = self.windows.pop();
        let (window, hist) = self.carry.pass(&slot.phi, &slot.tok, spare);
        self.replays.push_back(ReplayJob {
            seq: self.seq,
            slot,
            window,
            hist,
            dest,
        });
        self.seq += 1;
        self.kept += 1;
    }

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

    fn drain_crcs(&mut self) {
        while let Some((crc, len)) = self.crcs.remove(&self.crc_done) {
            self.carry.checksum(crc, len);
            self.crc_done += 1;
        }
    }

    fn finished(&self, cap: usize) -> bool {
        self.ended
            && self.replays.is_empty()
            && self.crc_done == self.seq
            && self.slots.len() == cap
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
        self.0.lock().unwrap_or_else(|e| e.into_inner()).fatal = Some("a thread panicked");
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

    let res = members(
        padded,
        len,
        threads,
        chunk,
        one_member,
        |s, carry, stats| {
            let out = out_opt.get_or_insert_with(|| {
                let raw = &padded[..len];
                if let Some(size) = raw.last_chunk() {
                    let size = u32::from_le_bytes(*size) as usize;
                    let most = len.saturating_mul(1032);
                    let hint = size.min(most).saturating_add(LIN_OUT_MARGIN + 1);
                    try_alloc_zeroed(hint, len).unwrap_or_default()
                } else {
                    Vec::new()
                }
            });

            if s.len() == 2 {
                let member_base = o.saturating_sub(carry.hist);
                if carry.hist == 0 || o >= carry.hist {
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
                } else {
                    alone_fresh(padded, s, out, &mut o, scratch, carry, stats, &mut oom_hit)
                }
            } else {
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

    match res {
        Ok(_stats) => {
            let mut out = out_opt.unwrap_or_default();
            out.truncate(o);
            Ok(out)
        }
        Err(_) if oom_hit => Err(super::super::Error::Io(io::Error::from(
            io::ErrorKind::OutOfMemory,
        ))),
        Err(e) => Err(super::super::Error::Invalid(e)),
    }
}

/// Single-chunk continuation stretch when `carry.hist > 0` and `out` does not cover the window.
#[allow(clippy::too_many_arguments)]
fn alone_fresh(
    padded: &[u8],
    s: &[u64],
    out: &mut Vec<u8>,
    o: &mut usize,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
    oom_hit: &mut bool,
) -> Result<(), Err> {
    if scratch.slots.is_empty() {
        scratch.slots.push(Slot::new());
    }
    let slot = &mut scratch.slots[0];
    slot.start(padded, s[0], s[1])?;
    slot.tok.finalize_cmds();
    let len = slot.tok.out_len;
    let end_o = o.checked_add(len).ok_or_else(|| {
        *oom_hit = true;
        OOM_ERR
    })?;
    if out.len() < end_o {
        if out.capacity() < end_o && out.try_reserve(end_o - out.len()).is_err() {
            *oom_hit = true;
            return Err(OOM_ERR);
        }
        out.resize(end_o, 0);
    }
    let spare = scratch.windows.pop();
    let (window, hist) = carry.pass(&slot.phi, &slot.tok, spare);
    let crc = replay(&slot.tok, &window, hist, &mut out[*o..end_o]);
    scratch.windows.push(window);
    let crc = crc?;
    carry.checksum(crc, len);
    carry.at = slot.tok.end_bitpos;
    carry.finished = slot.tok.finished;
    *o = end_o;
    stats.chunks_kept += 1;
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
    scratch.slots.resize_with(cap, Slot::new);
    let n = s.len() - 1;
    let rem_slice = if *o <= out.len() {
        &mut out[*o..]
    } else {
        &mut [][..]
    };

    let (fatal, kept, recoveries, direct_len, spills, slots, windows) = {
        let shared = Mutex::new(State {
            next: 0,
            dispatched: false,
            commits: VecDeque::with_capacity(cap),
            continuing: false,
            seq: 0,
            carry,
            replays: VecDeque::with_capacity(cap),
            crcs: BTreeMap::new(),
            crc_done: 0,
            slots: std::mem::take(&mut scratch.slots),
            windows: std::mem::take(&mut scratch.windows),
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

        let take = || -> Work<'_> {
            let mut st = shared.lock().unwrap();
            loop {
                let further = if st.fatal.is_none() {
                    st.drain(s)
                } else {
                    None
                };
                if st.fatal.is_some() {
                    cv.notify_all();
                    return Work::Done;
                }
                if let Some((slot, stop)) = further {
                    cv.notify_all();
                    return Work::GoOn(slot, stop);
                }
                if let Some(job) = st.replays.pop_front() {
                    return Work::Replay(job);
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
                        return Work::Start(s[k], s[k + 1], slot);
                    }
                }
                if st.finished(cap) {
                    cv.notify_all();
                    return Work::Done;
                }
                st = cv.wait(st).unwrap();
            }
        };

        let worker = || {
            let alarm = Alarm(&shared, &cv);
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
                                st.fatal = Some("chunk chaining made no progress");
                            }
                            Ok(()) => {
                                st.commits
                                    .front_mut()
                                    .expect("the chunk being continued")
                                    .done = Some(Ok(slot));
                            }
                            Err(e) => {
                                st.slots.push(slot);
                                st.fatal = Some(e);
                            }
                        }
                    }
                    Work::Replay(r) => {
                        let len = r.slot.tok.out_len;
                        match r.dest {
                            Dest::Direct(dst) => {
                                let crc = replay(&r.slot.tok, &r.window, r.hist, dst);
                                let mut st = shared.lock().unwrap();
                                st.slots.push(r.slot);
                                st.windows.push(r.window);
                                match crc {
                                    Ok(crc) => {
                                        st.crcs.insert(r.seq, (crc, len));
                                        st.drain_crcs();
                                    }
                                    Err(e) => st.fatal = Some(e),
                                }
                            }
                            Dest::Spill => {
                                let mut buf = Vec::new();
                                let alloc_ok = buf.try_reserve_exact(len).is_ok();
                                if !alloc_ok {
                                    let mut st = shared.lock().unwrap();
                                    st.slots.push(r.slot);
                                    st.windows.push(r.window);
                                    st.fatal = Some(OOM_ERR);
                                } else {
                                    buf.resize(len, 0);
                                    let crc = replay(&r.slot.tok, &r.window, r.hist, &mut buf);
                                    let mut st = shared.lock().unwrap();
                                    st.slots.push(r.slot);
                                    st.windows.push(r.window);
                                    match crc {
                                        Ok(crc) => {
                                            st.spills.insert(r.seq, buf);
                                            st.crcs.insert(r.seq, (crc, len));
                                            st.drain_crcs();
                                        }
                                        Err(e) => st.fatal = Some(e),
                                    }
                                }
                            }
                        }
                    }
                    Work::Start(start, stop, mut slot) => {
                        let r = slot.start(padded, start, stop);
                        let mut st = shared.lock().unwrap();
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
                cv.notify_all();
            }
        };

        // Calling thread participates as a worker (`threads - 1` helpers spawned), avoiding
        // both oversubscription and an idle writer thread. If the OS refuses helper threads,
        // the calling thread completes the stretch cleanly on its own.
        std::thread::scope(|sc| {
            let helpers = threads.min(cap).saturating_sub(1);
            for _ in 0..helpers {
                if std::thread::Builder::new()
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
            st.slots,
            st.windows,
        )
    };

    scratch.slots = slots;
    scratch.windows = windows;
    if let Some(e) = fatal {
        if e == OOM_ERR {
            *oom_hit = true;
        }
        return Err(e);
    }

    *o += direct_len;
    if !spills.is_empty() {
        out.truncate(*o);
        let spill_total: usize = spills.values().map(Vec::len).sum();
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
        assert!(try_alloc_zeroed(usize::MAX / 2, 64).is_none());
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
