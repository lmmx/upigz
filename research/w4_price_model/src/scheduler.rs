//! Matched-scheduler & barrier ablation harness fixing the W2/W3 scheduler confound in `ca4c8a7`.
//!
//! In `ca4c8a7`:
//! - `m3a_lin_composed` stream spawned `t` worker threads PLUS used the calling thread as a
//!   dedicated writer thread (`t + 1` total threads) with async `Condvar` + `BTreeMap` overlap.
//! - `m1_lin_composed` stream ran whole-member Pass 1 (barrier) then batched Pass 2 (barrier)
//!   with strictly `t` threads.
//! - `m0_branchless_composed` stream ran batched Pass 1 (barrier) -> serial window -> batched
//!   Pass 2 (barrier) with strictly `t` threads.
//!
//! This module implements a single generic `SpecArm` pipeline parameterized by:
//! - `Barrier`: strict `t` active threads (calling thread IS worker #0), synchronous batch
//!   `cap = t + 2`: P1 barrier -> serial chain + window handoff -> P2 barrier -> ordered write.
//! - `PipelinedT`: strict `t` active threads (calling thread participates as worker #0 AND
//!   drains ready ordered writes), bounded async `Condvar` + `BTreeMap` overlap (`cap = t + 2`).
//! - `PipelinedTPlus1`: `t` spawned worker threads + 1 dedicated calling writer thread
//!   (`ca4c8a7` `m3a` topology), applied IDENTICALLY across `M3a`, `M1`, and `M0`!

use crc32fast::Hasher;
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use upigz_integration_candidate::fast_bce::Decoder as BceDecoder;
use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m1::m1_lin::{Pass2Decoder as M1Pass2, WinState as M1WinState, BOT_MARKER};
use upigz_integration_candidate::m1::tokens::{RingLinear as M1RingLinear, TokenDecoder as M1TokenDec};
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear as M3aRingLinear,
    TokenDecoder as M3aTokenDec, TokenStream, WINDOW,
};
use upigz_integration_candidate::resolve_m0::resolve_m0_fastskip_8x;

pub type Err = &'static str;
const CRC_STRIPE: usize = 65536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedMode {
    /// Strict `t` threads (calling thread is worker #0), synchronous batch barriers.
    Barrier,
    /// Strict `t` threads (calling thread steals work + drains writes), async Condvar overlap.
    PipelinedT,
    /// `t` spawned workers + 1 dedicated calling writer (`ca4c8a7` `m3a` topology).
    PipelinedTPlus1,
}

impl SchedMode {
    pub fn name(self) -> &'static str {
        match self {
            SchedMode::Barrier => "barrier",
            SchedMode::PipelinedT => "pipelined_t",
            SchedMode::PipelinedTPlus1 => "pipelined_t_plus_1",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SchedStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub out_bytes: u64,
    pub crc32_last: u32,
}

/// Strictly `t` active threads parallel-for (calling thread executes as worker #0!).
/// Spawns zero threads when `threads <= 1 || n <= 1`.
pub fn par_for_strict<F>(threads: usize, n: usize, f: F)
where
    F: Fn(usize) + Sync,
{
    if n == 0 {
        return;
    }
    let active = threads.max(1).min(n);
    if active <= 1 {
        for k in 0..n {
            f(k);
        }
        return;
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..(active - 1) {
            sc.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= n {
                    break;
                }
                f(k);
            });
        }
        // Calling thread participates as worker #0 (strict `t` active threads total!).
        loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= n {
                break;
            }
            f(k);
        }
    });
}

/// Shared interface across `m3a_lin_composed`, `m1_lin_composed`, and `m0_branchless_composed`.
pub trait SpecArm: 'static {
    const NAME: &'static str;
    type Slot: Send + Sync;
    type WinState: Send;
    type WinSnap: Send + Sync;
    type P2Dec: Send;

    fn new_slot() -> Self::Slot;
    fn new_win_state() -> Self::WinState;
    fn new_p2_dec() -> Self::P2Dec;
    fn reset_win_state(ws: &mut Self::WinState);

    fn p1_start(slot: &mut Self::Slot, padded: &[u8], start_bp: u64, stop_bp: u64) -> Result<(), Err>;
    fn p1_continue(slot: &mut Self::Slot, padded: &[u8], stop_bp: u64) -> Result<(), Err>;
    fn slot_meta(slot: &Self::Slot) -> (usize, u64, bool);
    fn finalize_and_advance(slot: &mut Self::Slot, ws: &mut Self::WinState) -> Self::WinSnap;
    fn pass2_crc(
        slot: &Self::Slot,
        p2: &mut Self::P2Dec,
        padded: &[u8],
        win: &Self::WinSnap,
        dst: &mut [u8],
    ) -> Result<u32, Err>;
}

// ---------- M3a-lin composed ----------
pub struct M3aArm;

pub struct M3aSlot {
    pub dec: M3aTokenDec,
    pub ring: M3aRingLinear,
    pub tok: TokenStream,
    pub phi: Box<[u16; WINDOW]>,
}

pub struct M3aWinState {
    pub prev: Box<[u8; WINDOW]>,
    pub next: Box<[u8; WINDOW]>,
    pub hist_len: usize,
}

pub struct M3aWinSnap {
    pub bytes: Box<[u8; WINDOW]>,
    pub hist_len: usize,
}

impl SpecArm for M3aArm {
    const NAME: &'static str = "m3a_lin_composed";
    type Slot = M3aSlot;
    type WinState = M3aWinState;
    type WinSnap = M3aWinSnap;
    type P2Dec = ();

    fn new_slot() -> Self::Slot {
        M3aSlot {
            dec: M3aTokenDec::default(),
            ring: M3aRingLinear::new(RewindSize::R192K),
            tok: TokenStream::default(),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
        }
    }

    fn new_win_state() -> Self::WinState {
        M3aWinState {
            prev: vec![0u8; WINDOW].try_into().unwrap(),
            next: vec![0u8; WINDOW].try_into().unwrap(),
            hist_len: 0,
        }
    }

    fn new_p2_dec() -> Self::P2Dec {}

    fn reset_win_state(ws: &mut Self::WinState) {
        ws.hist_len = 0;
    }

    fn p1_start(slot: &mut Self::Slot, padded: &[u8], start_bp: u64, stop_bp: u64) -> Result<(), Err> {
        slot.dec.run_tokens_fused_lin_start_bce(
            padded,
            start_bp,
            stop_bp,
            &mut slot.tok,
            &mut slot.ring,
            &mut slot.phi,
        )
    }

    fn p1_continue(slot: &mut Self::Slot, padded: &[u8], stop_bp: u64) -> Result<(), Err> {
        slot.dec.run_tokens_fused_lin_continue_bce(
            padded,
            stop_bp,
            &mut slot.tok,
            &mut slot.ring,
            &mut slot.phi,
        )
    }

    fn slot_meta(slot: &Self::Slot) -> (usize, u64, bool) {
        (slot.tok.out_len, slot.tok.end_bitpos, slot.tok.finished)
    }

    fn finalize_and_advance(slot: &mut Self::Slot, ws: &mut Self::WinState) -> Self::WinSnap {
        slot.tok.finalize_cmds();
        let snap = M3aWinSnap {
            bytes: ws.prev.clone(),
            hist_len: ws.hist_len,
        };
        if !slot.tok.finished {
            let new_hist = resolve_phi_valid(
                &slot.phi,
                &ws.prev,
                ws.hist_len,
                slot.tok.out_len,
                &mut ws.next,
            );
            std::mem::swap(&mut ws.prev, &mut ws.next);
            ws.hist_len = new_hist;
        }
        snap
    }

    fn pass2_crc(
        slot: &Self::Slot,
        _p2: &mut Self::P2Dec,
        _padded: &[u8],
        win: &Self::WinSnap,
        dst: &mut [u8],
    ) -> Result<u32, Err> {
        replay_u8_fast_bce_direct_crc_stripe(&slot.tok, &win.bytes, win.hist_len, dst)
    }
}

// ---------- M1-lin composed ----------
pub struct M1Arm;

pub struct M1Slot {
    dec: M1TokenDec,
    ring: M1RingLinear,
    phi: Box<[u16; WINDOW]>,
    start_bp: u64,
    end_bp: u64,
    out_len: usize,
    finished: bool,
}

pub struct M1WinWrap {
    cur: Box<M1WinState>,
    next: Box<M1WinState>,
}

pub struct M1WinSnap(Box<M1WinState>);

impl SpecArm for M1Arm {
    const NAME: &'static str = "m1_lin_composed";
    type Slot = M1Slot;
    type WinState = M1WinWrap;
    type WinSnap = M1WinSnap;
    type P2Dec = M1Pass2;

    fn new_slot() -> Self::Slot {
        M1Slot {
            dec: M1TokenDec::default(),
            ring: M1RingLinear::default(),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
            start_bp: 0,
            end_bp: 0,
            out_len: 0,
            finished: false,
        }
    }

    fn new_win_state() -> Self::WinState {
        M1WinWrap {
            cur: Box::new(M1WinState::default()),
            next: Box::new(M1WinState::default()),
        }
    }

    fn new_p2_dec() -> Self::P2Dec {
        M1Pass2::default()
    }

    fn reset_win_state(ws: &mut Self::WinState) {
        ws.cur.reset_empty();
    }

    fn p1_start(slot: &mut Self::Slot, padded: &[u8], start_bp: u64, stop_bp: u64) -> Result<(), Err> {
        slot.start_bp = start_bp;
        let o = slot.dec.run_linring(padded, start_bp, stop_bp, &mut slot.ring, &mut slot.phi)?;
        slot.end_bp = o.end_bitpos;
        slot.out_len = o.out_len;
        slot.finished = o.finished;
        Ok(())
    }

    fn p1_continue(slot: &mut Self::Slot, padded: &[u8], stop_bp: u64) -> Result<(), Err> {
        let o = slot
            .dec
            .run_linring(padded, slot.start_bp, stop_bp, &mut slot.ring, &mut slot.phi)?;
        slot.end_bp = o.end_bitpos;
        slot.out_len = o.out_len;
        slot.finished = o.finished;
        Ok(())
    }

    fn slot_meta(slot: &Self::Slot) -> (usize, u64, bool) {
        (slot.out_len, slot.end_bp, slot.finished)
    }

    fn finalize_and_advance(slot: &mut Self::Slot, ws: &mut Self::WinState) -> Self::WinSnap {
        let snap = M1WinSnap(Box::new(M1WinState {
            slots: ws.cur.slots,
            bytes: ws.cur.bytes,
            has_bot: ws.cur.has_bot,
        }));
        if !slot.finished {
            ws.cur.resolve_into(&slot.phi, &mut ws.next);
            std::mem::swap(&mut ws.cur, &mut ws.next);
        }
        snap
    }

    fn pass2_crc(
        slot: &Self::Slot,
        p2: &mut Self::P2Dec,
        padded: &[u8],
        win: &Self::WinSnap,
        dst: &mut [u8],
    ) -> Result<u32, Err> {
        let (written, end_bp, crc) =
            p2.decode_known_window_stripe(padded, slot.start_bp, slot.end_bp, &win.0, dst, true)?;
        if written != slot.out_len || end_bp != slot.end_bp {
            return Err("m1 pass 2 length mismatch");
        }
        Ok(crc)
    }
}

// ---------- M0 branchless composed ----------
pub struct M0Arm;

pub struct M0Slot {
    dec: BceDecoder,
    sym: Vec<u16>,
    out_len: usize,
    end_bp: u64,
    finished: bool,
}

pub struct M0WinState {
    cur_bytes: Box<[u8; WINDOW]>,
    cur_slots: Box<[u16; WINDOW]>,
    next_bytes: Box<[u8; WINDOW]>,
    next_slots: Box<[u16; WINDOW]>,
    has_bot: bool,
}

pub struct M0WinSnap {
    bytes: Box<[u8; WINDOW]>,
    slots: Option<Box<[u16; WINDOW]>>,
    has_bot: bool,
}

fn seed_m0_markers(buf: &mut Vec<u16>) {
    buf.clear();
    buf.reserve(WINDOW);
    for i in 0..WINDOW {
        buf.push(256u16 + i as u16);
    }
}

impl SpecArm for M0Arm {
    const NAME: &'static str = "m0_branchless_composed";
    type Slot = M0Slot;
    type WinState = M0WinState;
    type WinSnap = M0WinSnap;
    type P2Dec = ();

    fn new_slot() -> Self::Slot {
        M0Slot {
            dec: BceDecoder::default(),
            sym: Vec::new(),
            out_len: 0,
            end_bp: 0,
            finished: false,
        }
    }

    fn new_win_state() -> Self::WinState {
        M0WinState {
            cur_bytes: vec![0u8; WINDOW].try_into().unwrap(),
            cur_slots: vec![BOT_MARKER; WINDOW].try_into().unwrap(),
            next_bytes: vec![0u8; WINDOW].try_into().unwrap(),
            next_slots: vec![BOT_MARKER; WINDOW].try_into().unwrap(),
            has_bot: true,
        }
    }

    fn new_p2_dec() -> Self::P2Dec {}

    fn reset_win_state(ws: &mut Self::WinState) {
        ws.cur_slots.fill(BOT_MARKER);
        ws.has_bot = true;
    }

    fn p1_start(slot: &mut Self::Slot, padded: &[u8], start_bp: u64, stop_bp: u64) -> Result<(), Err> {
        seed_m0_markers(&mut slot.sym);
        let o = slot.dec.run::<u16>(padded, start_bp, &mut slot.sym, WINDOW, stop_bp)?;
        slot.out_len = o.o - WINDOW;
        slot.end_bp = o.end_bitpos;
        slot.finished = o.finished;
        Ok(())
    }

    fn p1_continue(slot: &mut Self::Slot, padded: &[u8], stop_bp: u64) -> Result<(), Err> {
        let o = slot.dec.run::<u16>(
            padded,
            slot.end_bp,
            &mut slot.sym,
            WINDOW + slot.out_len,
            stop_bp,
        )?;
        slot.out_len = o.o - WINDOW;
        slot.end_bp = o.end_bitpos;
        slot.finished = o.finished;
        Ok(())
    }

    fn slot_meta(slot: &Self::Slot) -> (usize, u64, bool) {
        (slot.out_len, slot.end_bp, slot.finished)
    }

    fn finalize_and_advance(slot: &mut Self::Slot, ws: &mut Self::WinState) -> Self::WinSnap {
        let snap = M0WinSnap {
            bytes: ws.cur_bytes.clone(),
            slots: if ws.has_bot {
                Some(ws.cur_slots.clone())
            } else {
                None
            },
            has_bot: ws.has_bot,
        };
        if !slot.finished {
            let start = WINDOW + slot.out_len - WINDOW;
            let phi: &[u16; WINDOW] = slot.sym[start..start + WINDOW].try_into().unwrap();
            let next_bot = if !ws.has_bot {
                for (d, &v) in ws.next_bytes.iter_mut().zip(phi.iter()) {
                    *d = if v < 256 {
                        v as u8
                    } else {
                        ws.cur_bytes[(v - 256) as usize]
                    };
                }
                false
            } else {
                let mut any_bot = false;
                for j in 0..WINDOW {
                    let v = phi[j];
                    let r = if v < 256 {
                        v
                    } else {
                        let idx = (v - 256) as usize;
                        if idx < WINDOW {
                            ws.cur_slots[idx]
                        } else {
                            BOT_MARKER
                        }
                    };
                    ws.next_slots[j] = r;
                    if r == BOT_MARKER {
                        any_bot = true;
                    } else {
                        ws.next_bytes[j] = r as u8;
                    }
                }
                any_bot
            };
            std::mem::swap(&mut ws.cur_bytes, &mut ws.next_bytes);
            std::mem::swap(&mut ws.cur_slots, &mut ws.next_slots);
            ws.has_bot = next_bot;
        }
        snap
    }

    fn pass2_crc(
        slot: &Self::Slot,
        _p2: &mut Self::P2Dec,
        _padded: &[u8],
        win: &Self::WinSnap,
        dst: &mut [u8],
    ) -> Result<u32, Err> {
        let sym = &slot.sym[WINDOW..WINDOW + slot.out_len];
        let mut hasher = Hasher::new();
        let mut off = 0usize;
        while off < sym.len() {
            let len = (sym.len() - off).min(CRC_STRIPE);
            let s_sl = &sym[off..off + len];
            let d_sl = &mut dst[off..off + len];
            if win.has_bot {
                let slots = win.slots.as_ref().ok_or("missing win slots")?;
                for (d, &v) in d_sl.iter_mut().zip(s_sl.iter()) {
                    if v < 256 {
                        *d = v as u8;
                    } else {
                        let idx = (v - 256) as usize;
                        if idx >= WINDOW {
                            return Err("marker out of range");
                        }
                        let r = slots[idx];
                        if r == BOT_MARKER {
                            return Err("distance past start of history");
                        }
                        *d = r as u8;
                    }
                }
            } else {
                resolve_m0_fastskip_8x(s_sl, &win.bytes, d_sl);
            }
            hasher.update(d_sl);
            off += len;
        }
        Ok(hasher.finalize())
    }
}

/// Reusable scratch pool shared identically across `M3a`, `M1`, and `M0`.
pub struct ArmScratch<A: SpecArm> {
    slots: Vec<A::Slot>,
    p2_decs: Vec<A::P2Dec>,
    out_bufs: Vec<Vec<u8>>,
}

impl<A: SpecArm> Default for ArmScratch<A> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            p2_decs: Vec::new(),
            out_bufs: Vec::new(),
        }
    }
}

impl<A: SpecArm> ArmScratch<A> {
    fn ensure(&mut self, cap: usize) {
        while self.slots.len() < cap {
            self.slots.push(A::new_slot());
        }
        while self.p2_decs.len() < cap {
            self.p2_decs.push(A::new_p2_dec());
        }
        while self.out_bufs.len() < cap {
            self.out_bufs.push(Vec::new());
        }
    }
}

// ---------- Strict Barrier-Staged Streaming Scheduler ----------
pub fn decode_stream_barrier<A: SpecArm>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    mut sink: impl Write,
    scratch: &mut ArmScratch<A>,
) -> Result<SchedStats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let batch_cap = cap.max(1);
    scratch.ensure(batch_cap);

    let mut stats = SchedStats::default();
    let mut win_state = A::new_win_state();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let body_end_bit = (body_end as u64) * 8;
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        A::reset_win_state(&mut win_state);
        let mut combined = Hasher::new();
        let mut first_chunk = true;
        let mut total_member_len = 0u64;
        let mut last_end_bp = 0u64;
        let mut finished_member = false;

        let mut k = 0usize;
        while k < n && !finished_member {
            let b_len = (n - k).min(batch_cap);
            let mut p1_res: Vec<Result<(), Err>> = vec![Ok(()); b_len];
            // Pass 1 barrier (strict `t` active threads)
            {
                let slot_m: Vec<Mutex<&mut A::Slot>> =
                    scratch.slots[..b_len].iter_mut().map(Mutex::new).collect();
                let res_m: Vec<Mutex<&mut Result<(), Err>>> =
                    p1_res.iter_mut().map(Mutex::new).collect();
                par_for_strict(threads, b_len, |i| {
                    let mut sl = slot_m[i].lock().unwrap();
                    let r = A::p1_start(&mut sl, padded, s[k + i], s[k + i + 1]);
                    **res_m[i].lock().unwrap() = r;
                });
            }

            // Serial chaining, exact FP recovery, and WindowMap handoff
            let mut active: Vec<(usize, usize, A::WinSnap)> = Vec::with_capacity(b_len);
            let mut next_batch_k = k + b_len;
            let mut i = 0usize;
            while i < b_len {
                p1_res[i]?;
                let (mut out_len, mut end_bp, mut fin) = A::slot_meta(&scratch.slots[i]);
                let mut next_k = k + i + 1;
                while !fin && next_k < n && end_bp != s[next_k] {
                    stats.fp_recoveries += 1;
                    let stop = s[next_k + 1];
                    if end_bp >= stop {
                        next_k += 1;
                        continue;
                    }
                    let prev_bp = end_bp;
                    A::p1_continue(&mut scratch.slots[i], padded, stop)?;
                    let meta = A::slot_meta(&scratch.slots[i]);
                    if !meta.2 && meta.1 <= prev_bp {
                        return Err("chunk chaining made no progress");
                    }
                    out_len = meta.0;
                    end_bp = meta.1;
                    fin = meta.2;
                    next_k += 1;
                }
                if !fin && next_k == n {
                    if end_bp > body_end_bit {
                        return Err("chunk overran body");
                    }
                    A::p1_continue(&mut scratch.slots[i], padded, body_end_bit)?;
                    let meta = A::slot_meta(&scratch.slots[i]);
                    out_len = meta.0;
                    end_bp = meta.1;
                    fin = meta.2;
                }
                let snap = A::finalize_and_advance(&mut scratch.slots[i], &mut win_state);
                if scratch.out_bufs[i].len() < out_len {
                    scratch.out_bufs[i].resize(out_len, 0);
                }
                active.push((i, out_len, snap));
                stats.chunks_kept += 1;
                last_end_bp = end_bp;
                if fin {
                    finished_member = true;
                    break;
                }
                if next_k < k + b_len {
                    i = next_k - k;
                } else {
                    next_batch_k = next_k;
                    break;
                }
            }
            if !finished_member {
                k = next_batch_k;
            }

            // Pass 2 barrier (strict `t` active threads)
            let a_len = active.len();
            let mut crcs = vec![0u32; a_len];
            {
                let slots_ref = &scratch.slots;
                let out_m: Vec<Mutex<&mut Vec<u8>>> =
                    scratch.out_bufs[..batch_cap].iter_mut().map(Mutex::new).collect();
                let p2_m: Vec<Mutex<&mut A::P2Dec>> =
                    scratch.p2_decs[..batch_cap].iter_mut().map(Mutex::new).collect();
                let crc_m: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
                let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
                par_for_strict(threads, a_len, |ai| {
                    let (bi, out_len, ref snap) = active[ai];
                    let mut ob = out_m[bi].lock().unwrap();
                    let mut p2 = p2_m[bi].lock().unwrap();
                    match A::pass2_crc(&slots_ref[bi], &mut p2, padded, snap, &mut ob[..out_len]) {
                        Ok(crc) => **crc_m[ai].lock().unwrap() = crc,
                        Err(e) => *err.lock().unwrap() = Err(e),
                    }
                });
                err.into_inner().unwrap()?;
            }

            // Serial ordered write + CRC combine
            for ai in 0..a_len {
                let (bi, out_len, _) = active[ai];
                sink.write_all(&scratch.out_bufs[bi][..out_len])
                    .map_err(|_| "write failed")?;
                let rhs = Hasher::new_with_initial_len(crcs[ai], out_len as u64);
                if first_chunk {
                    combined = rhs;
                    first_chunk = false;
                } else {
                    combined.combine(&rhs);
                }
                total_member_len += out_len as u64;
            }
        }

        if !finished_member {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        let trailer_at = (last_end_bp / 8) as usize;
        if trailer_at < body || trailer_at > body_end {
            return Err("truncated gzip trailer");
        }
        let got_crc = combined.finalize();
        pos = verify_trailer(raw, trailer_at, got_crc, total_member_len as u32)?;
        stats.crc32_last = got_crc;
        stats.out_bytes += total_member_len;
    }

    Ok(stats)
}

// ---------- Matched Async Pipelined Streaming Scheduler ----------
struct PipeCommit<A: SpecArm> {
    start_bp: u64,
    done: Option<Result<A::Slot, Err>>,
}

struct PipeP2Job<A: SpecArm> {
    seq: u64,
    slot: A::Slot,
    out_len: usize,
    win: A::WinSnap,
}

struct PipeWriteJob {
    out_buf: Vec<u8>,
    len: usize,
    crc: u32,
}

struct PipeState<A: SpecArm> {
    next_p1_idx: usize,
    member_done_dispatch: bool,
    commit_queue: VecDeque<PipeCommit<A>>,
    continuing_front: bool,
    next_seq: u64,
    win_state: A::WinState,
    p2_queue: VecDeque<PipeP2Job<A>>,
    write_map: BTreeMap<u64, PipeWriteJob>,
    next_write_seq: u64,
    writing: bool,
    free_slots: Vec<A::Slot>,
    free_p2: Vec<A::P2Dec>,
    free_out: Vec<Vec<u8>>,
    member_crc: Hasher,
    member_out_bytes: u64,
    member_end_bitpos: Option<u64>,
    member_finished: bool,
    fatal: Option<Err>,
    chunks_kept: usize,
    fp_recoveries: usize,
}

enum PipeWork<A: SpecArm> {
    Write(PipeWriteJob),
    ContinueFront(A::Slot, u64),
    Pass2(PipeP2Job<A>, A::P2Dec, Vec<u8>),
    StartP1(u64, u64, A::Slot),
    Done,
}

fn pipe_drain_commits<A: SpecArm>(st: &mut PipeState<A>, s: &[u64], n: usize) -> Option<(A::Slot, u64)> {
    while let Some(front) = st.commit_queue.front() {
        if st.continuing_front || front.done.is_none() {
            break;
        }
        let mut entry = st.commit_queue.pop_front().unwrap();
        let mut slot = match entry.done.take().unwrap() {
            Ok(sl) => sl,
            Err(e) => {
                st.fatal = Some(e);
                return None;
            }
        };
        let (out_len, end_bp, fin) = A::slot_meta(&slot);
        if fin {
            st.member_done_dispatch = true;
            st.member_end_bitpos = Some(end_bp);
            while let Some(mut later) = st.commit_queue.pop_front() {
                if let Some(Ok(sl)) = later.done.take() {
                    st.free_slots.push(sl);
                }
            }
            let win = A::finalize_and_advance(&mut slot, &mut st.win_state);
            let seq = st.next_seq;
            st.next_seq += 1;
            st.chunks_kept += 1;
            st.p2_queue.push_back(PipeP2Job {
                seq,
                slot,
                out_len,
                win,
            });
            st.member_finished = true;
            break;
        }

        // Cancel speculative entries strictly before end_bp.
        while let Some(next_q) = st.commit_queue.front() {
            if next_q.start_bp < end_bp {
                let mut skipped = st.commit_queue.pop_front().unwrap();
                if let Some(Ok(sl)) = skipped.done.take() {
                    st.free_slots.push(sl);
                }
                st.fp_recoveries += 1;
            } else {
                break;
            }
        }
        while st.next_p1_idx < n && s[st.next_p1_idx] < end_bp {
            st.next_p1_idx += 1;
            st.fp_recoveries += 1;
        }
        let next_bp = if let Some(next_q) = st.commit_queue.front() {
            next_q.start_bp
        } else if st.next_p1_idx < n {
            s[st.next_p1_idx]
        } else {
            u64::MAX
        };
        if end_bp == next_bp {
            let win = A::finalize_and_advance(&mut slot, &mut st.win_state);
            let seq = st.next_seq;
            st.next_seq += 1;
            st.chunks_kept += 1;
            st.p2_queue.push_back(PipeP2Job {
                seq,
                slot,
                out_len,
                win,
            });
        } else {
            entry.done = None;
            st.commit_queue.push_front(entry);
            st.continuing_front = true;
            return Some((slot, next_bp));
        }
    }
    None
}

fn pipe_all_done<A: SpecArm>(st: &PipeState<A>, cap: usize) -> bool {
    st.member_finished
        && st.commit_queue.is_empty()
        && st.p2_queue.is_empty()
        && st.write_map.is_empty()
        && !st.writing
        && st.next_write_seq == st.next_seq
        && st.free_slots.len() == cap
        && st.free_out.len() == cap
}

fn run_pipe_item<A: SpecArm>(
    item: PipeWork<A>,
    padded: &[u8],
    shared: &Mutex<PipeState<A>>,
    cv: &Condvar,
) -> bool {
    match item {
        PipeWork::Done => return false,
        PipeWork::Write(_) => unreachable!("Write handled on calling thread"),
        PipeWork::ContinueFront(mut slot, stop_bp) => {
            let prev_bp = A::slot_meta(&slot).1;
            let r = A::p1_continue(&mut slot, padded, stop_bp);
            let mut st = shared.lock().unwrap();
            st.continuing_front = false;
            match r {
                Ok(()) => {
                    let meta = A::slot_meta(&slot);
                    if !meta.2 && meta.1 <= prev_bp {
                        st.fatal = Some("chunk chaining made no progress");
                        st.free_slots.push(slot);
                    } else if let Some(front) = st.commit_queue.front_mut() {
                        front.done = Some(Ok(slot));
                    } else {
                        st.free_slots.push(slot);
                    }
                }
                Err(e) => {
                    st.fatal = Some(e);
                    st.free_slots.push(slot);
                }
            }
            cv.notify_all();
        }
        PipeWork::Pass2(pjob, mut p2_dec, mut out_buf) => {
            if out_buf.len() < pjob.out_len {
                out_buf.resize(pjob.out_len, 0);
            }
            let r = A::pass2_crc(&pjob.slot, &mut p2_dec, padded, &pjob.win, &mut out_buf[..pjob.out_len]);
            let mut st = shared.lock().unwrap();
            st.free_slots.push(pjob.slot);
            st.free_p2.push(p2_dec);
            match r {
                Ok(crc) => {
                    st.write_map.insert(
                        pjob.seq,
                        PipeWriteJob {
                            out_buf,
                            len: pjob.out_len,
                            crc,
                        },
                    );
                }
                Err(e) => {
                    st.fatal = Some(e);
                    out_buf.clear();
                    st.free_out.push(out_buf);
                }
            }
            cv.notify_all();
        }
        PipeWork::StartP1(start_bp, stop_bp, mut slot) => {
            let r = A::p1_start(&mut slot, padded, start_bp, stop_bp);
            let mut st = shared.lock().unwrap();
            if let Some(entry) = st
                .commit_queue
                .iter_mut()
                .find(|e| e.start_bp == start_bp && e.done.is_none())
            {
                match r {
                    Ok(()) => entry.done = Some(Ok(slot)),
                    Err(e) => {
                        entry.done = Some(Err(e));
                        st.free_slots.push(slot);
                    }
                }
            } else {
                st.free_slots.push(slot);
            }
            cv.notify_all();
        }
    }
    true
}

pub fn decode_stream_pipelined<A: SpecArm, const EXTRA_WRITER: bool>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    mut sink: impl Write,
    scratch: &mut ArmScratch<A>,
) -> Result<SchedStats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let cap = cap.max(1);
    scratch.ensure(cap);

    let mut free_slots = std::mem::take(&mut scratch.slots);
    let mut free_p2 = std::mem::take(&mut scratch.p2_decs);
    let mut free_out = std::mem::take(&mut scratch.out_bufs);
    // Keep exact `cap` items inside `PipeState` so termination check `len() == cap` holds.
    let mut extra_slots = free_slots.split_off(cap);
    let mut extra_p2 = free_p2.split_off(cap);
    let mut extra_out = free_out.split_off(cap);

    let mut stats = SchedStats::default();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        let shared = Mutex::new(PipeState::<A> {
            next_p1_idx: 0,
            member_done_dispatch: false,
            commit_queue: VecDeque::with_capacity(cap),
            continuing_front: false,
            next_seq: 0,
            win_state: A::new_win_state(),
            p2_queue: VecDeque::with_capacity(cap),
            write_map: BTreeMap::new(),
            next_write_seq: 0,
            writing: false,
            free_slots: std::mem::take(&mut free_slots),
            free_p2: std::mem::take(&mut free_p2),
            free_out: std::mem::take(&mut free_out),
            member_crc: Hasher::new(),
            member_out_bytes: 0,
            member_end_bitpos: None,
            member_finished: false,
            fatal: None,
            chunks_kept: 0,
            fp_recoveries: 0,
        });
        let cv = Condvar::new();

        let spawned_workers = if EXTRA_WRITER {
            threads.min(cap)
        } else {
            threads.min(cap).saturating_sub(1)
        };

        std::thread::scope(|sc| {
            for _ in 0..spawned_workers {
                sc.spawn(|| loop {
                    let item = {
                        let mut st = shared.lock().unwrap();
                        loop {
                            if st.fatal.is_some() {
                                break PipeWork::Done;
                            }
                            if let Some((slot, stop_bp)) = pipe_drain_commits(&mut st, &s, n) {
                                cv.notify_all();
                                break PipeWork::ContinueFront(slot, stop_bp);
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break PipeWork::Done;
                            }
                            if let Some(front_r) = st.p2_queue.front() {
                                if front_r.seq < st.next_write_seq + cap as u64
                                    && !st.free_out.is_empty()
                                    && !st.free_p2.is_empty()
                                {
                                    let pjob = st.p2_queue.pop_front().unwrap();
                                    let p2 = st.free_p2.pop().unwrap();
                                    let ob = st.free_out.pop().unwrap();
                                    break PipeWork::Pass2(pjob, p2, ob);
                                }
                            }
                            if !st.member_done_dispatch && st.next_p1_idx < n {
                                if let Some(slot) = st.free_slots.pop() {
                                    let idx = st.next_p1_idx;
                                    st.next_p1_idx += 1;
                                    let start_bp = s[idx];
                                    let stop_bp = s[idx + 1];
                                    if st.next_p1_idx >= n {
                                        st.member_done_dispatch = true;
                                    }
                                    st.commit_queue.push_back(PipeCommit { start_bp, done: None });
                                    break PipeWork::StartP1(start_bp, stop_bp, slot);
                                }
                            }
                            if pipe_all_done(&st, cap) {
                                break PipeWork::Done;
                            }
                            st = cv.wait(st).unwrap();
                        }
                    };
                    if !run_pipe_item(item, padded, &shared, &cv) {
                        break;
                    }
                });
            }

            // Calling thread: either dedicated writer (`EXTRA_WRITER == true`) or
            // full worker + ordered writer (`EXTRA_WRITER == false`, strict `t` threads!).
            loop {
                let item = {
                    let mut st = shared.lock().unwrap();
                    loop {
                        if st.fatal.is_some() {
                            break PipeWork::Done;
                        }
                        let wseq = st.next_write_seq;
                        if let Some(wjob) = st.write_map.remove(&wseq) {
                            st.writing = true;
                            break PipeWork::Write(wjob);
                        }
                        if !EXTRA_WRITER {
                            if let Some((slot, stop_bp)) = pipe_drain_commits(&mut st, &s, n) {
                                cv.notify_all();
                                break PipeWork::ContinueFront(slot, stop_bp);
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break PipeWork::Done;
                            }
                            if let Some(front_r) = st.p2_queue.front() {
                                if front_r.seq < st.next_write_seq + cap as u64
                                    && !st.free_out.is_empty()
                                    && !st.free_p2.is_empty()
                                {
                                    let pjob = st.p2_queue.pop_front().unwrap();
                                    let p2 = st.free_p2.pop().unwrap();
                                    let ob = st.free_out.pop().unwrap();
                                    break PipeWork::Pass2(pjob, p2, ob);
                                }
                            }
                            if !st.member_done_dispatch && st.next_p1_idx < n {
                                if let Some(slot) = st.free_slots.pop() {
                                    let idx = st.next_p1_idx;
                                    st.next_p1_idx += 1;
                                    let start_bp = s[idx];
                                    let stop_bp = s[idx + 1];
                                    if st.next_p1_idx >= n {
                                        st.member_done_dispatch = true;
                                    }
                                    st.commit_queue.push_back(PipeCommit { start_bp, done: None });
                                    break PipeWork::StartP1(start_bp, stop_bp, slot);
                                }
                            }
                        }
                        if pipe_all_done(&st, cap) {
                            break PipeWork::Done;
                        }
                        st = cv.wait(st).unwrap();
                    }
                };
                match item {
                    PipeWork::Write(mut job) => {
                        let write_res = sink.write_all(&job.out_buf[..job.len]);
                        let mut st = shared.lock().unwrap();
                        st.writing = false;
                        if write_res.is_err() {
                            st.fatal = Some("sink write failed");
                            job.out_buf.clear();
                            st.free_out.push(job.out_buf);
                            cv.notify_all();
                            break;
                        }
                        let ch = Hasher::new_with_initial_len(job.crc, job.len as u64);
                        st.member_crc.combine(&ch);
                        st.member_out_bytes += job.len as u64;
                        st.next_write_seq += 1;
                        job.out_buf.clear();
                        st.free_out.push(job.out_buf);
                        cv.notify_all();
                    }
                    other => {
                        if !run_pipe_item(other, padded, &shared, &cv) {
                            break;
                        }
                    }
                }
            }
        });

        let st = shared.into_inner().unwrap();
        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bp = st.member_end_bitpos.ok_or("unexpected EOF")?;
        let got_crc = st.member_crc.finalize();
        let end_byte = (end_bp / 8) as usize;
        pos = verify_trailer(raw, end_byte, got_crc, st.member_out_bytes as u32)?;
        stats.chunks_kept += st.chunks_kept;
        stats.fp_recoveries += st.fp_recoveries;
        stats.out_bytes += st.member_out_bytes;
        stats.crc32_last = got_crc;

        free_slots = st.free_slots;
        free_p2 = st.free_p2;
        free_out = st.free_out;
    }

    free_slots.append(&mut extra_slots);
    free_p2.append(&mut extra_p2);
    free_out.append(&mut extra_out);
    scratch.slots = free_slots;
    scratch.p2_decs = free_p2;
    scratch.out_bufs = free_out;
    Ok(stats)
}

/// Dispatch streaming decode across any matched scheduler mode.
pub fn decode_stream_matched<A: SpecArm>(
    mode: SchedMode,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    sink: impl Write,
    scratch: &mut ArmScratch<A>,
) -> Result<SchedStats, Err> {
    match mode {
        SchedMode::Barrier => {
            decode_stream_barrier::<A>(padded, data_len, threads, chunk_bytes, cap, sink, scratch)
        }
        SchedMode::PipelinedT => {
            decode_stream_pipelined::<A, false>(padded, data_len, threads, chunk_bytes, cap, sink, scratch)
        }
        SchedMode::PipelinedTPlus1 => {
            decode_stream_pipelined::<A, true>(padded, data_len, threads, chunk_bytes, cap, sink, scratch)
        }
    }
}

/// Matched fresh-output whole-member decode (strict `t` threads via `par_for_strict`).
pub fn decode_fresh_matched<A: SpecArm>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, SchedStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let mut output = Vec::new();
    let mut stats = SchedStats::default();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let body_end_bit = (body_end as u64) * 8;
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        // Pass 1 across all chunks (strict `t` active threads)
        let mut results: Vec<Option<Result<A::Slot, Err>>> = (0..n).map(|_| None).collect();
        {
            let res_m: Vec<Mutex<&mut Option<Result<A::Slot, Err>>>> =
                results.iter_mut().map(Mutex::new).collect();
            par_for_strict(threads, n, |k| {
                let mut sl = A::new_slot();
                let r = A::p1_start(&mut sl, padded, s[k], s[k + 1]).map(|()| sl);
                **res_m[k].lock().unwrap() = Some(r);
            });
        }

        // Exact chaining & WindowMap handoff
        let mut win_state = A::new_win_state();
        let mut kept: Vec<(A::Slot, usize, A::WinSnap)> = Vec::with_capacity(n);
        let mut total_member_len = 0usize;
        let mut last_end_bp = 0u64;
        let mut k = 0usize;
        while k < n {
            let mut sl = results[k].take().unwrap()?;
            let (mut out_len, mut end_bp, mut fin) = A::slot_meta(&sl);
            let mut j = k + 1;
            while !fin && j < n && end_bp != s[j] {
                stats.fp_recoveries += 1;
                let stop = s[j + 1];
                if end_bp >= stop {
                    j += 1;
                    continue;
                }
                let prev_bp = end_bp;
                A::p1_continue(&mut sl, padded, stop)?;
                let meta = A::slot_meta(&sl);
                if !meta.2 && meta.1 <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
                out_len = meta.0;
                end_bp = meta.1;
                fin = meta.2;
                j += 1;
            }
            if !fin && j == n {
                if end_bp > body_end_bit {
                    return Err("chunk overran body");
                }
                A::p1_continue(&mut sl, padded, body_end_bit)?;
                let meta = A::slot_meta(&sl);
                out_len = meta.0;
                end_bp = meta.1;
                fin = meta.2;
            }
            let snap = A::finalize_and_advance(&mut sl, &mut win_state);
            total_member_len = total_member_len.checked_add(out_len).ok_or("output overflow")?;
            last_end_bp = end_bp;
            kept.push((sl, out_len, snap));
            stats.chunks_kept += 1;
            if fin {
                break;
            }
            k = j;
        }
        if !kept.last().map(|(sl, _, _)| A::slot_meta(sl).2).unwrap_or(false) {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        let trailer_at = (last_end_bp / 8) as usize;
        if trailer_at < body || trailer_at > body_end {
            return Err("truncated gzip trailer");
        }

        // Single exact contiguous allocation for this member
        let base_off = output.len();
        if total_member_len > 0 {
            output.resize(base_off + total_member_len, 0);
        }

        // Pass 2 disjoint-slice parallel write + stripe-fused CRC (strict `t` active threads)
        let kn = kept.len();
        let mut crcs = vec![0u32; kn];
        {
            let mut slices: Vec<&mut [u8]> = Vec::with_capacity(kn);
            let mut rest = &mut output[base_off..];
            for &(_, out_len, _) in &kept {
                let (dst, tail) = rest.split_at_mut(out_len);
                slices.push(dst);
                rest = tail;
            }
            let slice_m: Vec<Mutex<&mut [u8]>> = slices.into_iter().map(Mutex::new).collect();
            let crc_m: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
            par_for_strict(threads, kn, |i| {
                let mut dst = slice_m[i].lock().unwrap();
                let mut p2 = A::new_p2_dec();
                match A::pass2_crc(&kept[i].0, &mut p2, padded, &kept[i].2, &mut dst) {
                    Ok(crc) => **crc_m[i].lock().unwrap() = crc,
                    Err(e) => *err.lock().unwrap() = Err(e),
                }
            });
            err.into_inner().unwrap()?;
        }

        let mut combined = Hasher::new();
        for i in 0..kn {
            let rhs = Hasher::new_with_initial_len(crcs[i], kept[i].1 as u64);
            if i == 0 {
                combined = rhs;
            } else {
                combined.combine(&rhs);
            }
        }
        let got_crc = combined.finalize();
        pos = verify_trailer(raw, trailer_at, got_crc, total_member_len as u32)?;
        stats.crc32_last = got_crc;
        stats.out_bytes += total_member_len as u64;
    }

    Ok((output, stats))
}
