//! Matched strict `t`-thread `pipelined_t` control wrappers for
//! `w3_exact_ref`, `m1_lin_matched`, and `m0_branchless_matched` using
//! `upigz_integration_candidate` directly (zero code duplication).

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::{Condvar, Mutex};

use crc32fast::Hasher;
use upigz_integration_candidate::fast_bce::Decoder as BceDecoder;
use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m1::m1_lin::{
    Pass2Decoder as M1Pass2, WinState as M1WinState, BOT_MARKER,
};
use upigz_integration_candidate::m1::tokens::{
    RingLinear as M1RingLinear, TokenDecoder as M1TokenDec,
};
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize as W3RewindSize,
    RingLinear as W3RingLinear, TokenDecoder as W3TokenDecoder, TokenStream as W3TokenStream,
    WINDOW,
};
use upigz_integration_candidate::resolve_m0::resolve_m0_fastskip_8x;

use crate::highthread::fast_tables::Err;
use crate::highthread::pipeline::{par_for_strict, RunStats};

const CRC_STRIPE: usize = 65536;

pub trait CtrlArm: Send + Sync + 'static {
    type Slot: Send;
    type WinState: Send;
    type WinSnap: Send + Sync + Clone;
    type P2Dec: Send;

    fn new_slot() -> Self::Slot;
    fn new_win_state() -> Self::WinState;
    fn new_p2_dec() -> Self::P2Dec;
    fn p1_start(slot: &mut Self::Slot, padded: &[u8], start_bp: u64, stop_bp: u64) -> Result<(), Err>;
    fn p1_continue(slot: &mut Self::Slot, padded: &[u8], stop_bp: u64) -> Result<(), Err>;
    fn slot_meta(slot: &Self::Slot) -> (usize, u64, bool);
    fn finalize_and_advance(slot: &mut Self::Slot, ws: &mut Self::WinState) -> Self::WinSnap;
    fn pass2_crc(
        slot: &Self::Slot,
        p2: &mut Self::P2Dec,
        padded: &[u8],
        win: &Self::WinSnap,
        out: &mut [u8],
    ) -> Result<u32, Err>;
}

// ---------- W3 exact reference (`upigz_integration_candidate::m3a`) ----------
pub struct W3RefArm;
pub struct W3RefSlot {
    dec: W3TokenDecoder,
    tok: W3TokenStream,
    ring: W3RingLinear,
    phi: Box<[u16; WINDOW]>,
}
pub struct W3RefWin {
    prev: Box<[u8; WINDOW]>,
    next: Box<[u8; WINDOW]>,
    hist: usize,
}
#[derive(Clone)]
pub struct W3RefSnap {
    bytes: Box<[u8; WINDOW]>,
    hist: usize,
}

impl CtrlArm for W3RefArm {
    type Slot = W3RefSlot;
    type WinState = W3RefWin;
    type WinSnap = W3RefSnap;
    type P2Dec = ();

    fn new_slot() -> Self::Slot {
        W3RefSlot {
            dec: W3TokenDecoder::default(),
            tok: W3TokenStream::default(),
            ring: W3RingLinear::new(W3RewindSize::R192K),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
        }
    }
    fn new_win_state() -> Self::WinState {
        W3RefWin {
            prev: vec![0u8; WINDOW].try_into().unwrap(),
            next: vec![0u8; WINDOW].try_into().unwrap(),
            hist: 0,
        }
    }
    fn new_p2_dec() -> Self::P2Dec {}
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
        let snap = W3RefSnap {
            bytes: ws.prev.clone(),
            hist: ws.hist,
        };
        if !slot.tok.finished {
            ws.hist = resolve_phi_valid(
                &slot.phi,
                &ws.prev,
                ws.hist,
                slot.tok.out_len,
                &mut ws.next,
            );
            std::mem::swap(&mut ws.prev, &mut ws.next);
        }
        snap
    }
    fn pass2_crc(
        slot: &Self::Slot,
        _p2: &mut Self::P2Dec,
        _padded: &[u8],
        win: &Self::WinSnap,
        out: &mut [u8],
    ) -> Result<u32, Err> {
        replay_u8_fast_bce_direct_crc_stripe(&slot.tok, &win.bytes, win.hist, out)
    }
}

// ---------- M1-lin matched control ----------
pub struct M1LinArm;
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

impl Clone for M1WinSnap {
    fn clone(&self) -> Self {
        M1WinSnap(Box::new(M1WinState {
            slots: self.0.slots,
            bytes: self.0.bytes,
            has_bot: self.0.has_bot,
        }))
    }
}

impl CtrlArm for M1LinArm {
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
    fn p1_start(slot: &mut Self::Slot, padded: &[u8], start_bp: u64, stop_bp: u64) -> Result<(), Err> {
        slot.start_bp = start_bp;
        let o = slot
            .dec
            .run_linring(padded, start_bp, stop_bp, &mut slot.ring, &mut slot.phi)?;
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

// ---------- M0 branchless composed matched control ----------
pub struct M0BranchlessArm;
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
#[derive(Clone)]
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

impl CtrlArm for M0BranchlessArm {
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

struct CtrlCommit<A: CtrlArm> {
    start_bp: u64,
    done: Option<Result<A::Slot, Err>>,
}
struct CtrlP2<A: CtrlArm> {
    seq: u64,
    slot: A::Slot,
    out_len: usize,
    win: A::WinSnap,
}
struct CtrlWrite {
    out_buf: Vec<u8>,
    len: usize,
    crc: u32,
}
struct CtrlState<A: CtrlArm> {
    next_p1_idx: usize,
    member_done_dispatch: bool,
    commit_queue: VecDeque<CtrlCommit<A>>,
    continuing_front: bool,
    next_seq: u64,
    win_state: A::WinState,
    p2_queue: VecDeque<CtrlP2<A>>,
    write_map: BTreeMap<u64, CtrlWrite>,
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
enum CtrlWork<A: CtrlArm> {
    Write(CtrlWrite),
    ContinueFront(A::Slot, u64),
    Pass2(CtrlP2<A>, A::P2Dec, Vec<u8>),
    StartP1(u64, u64, A::Slot),
    Done,
}

fn ctrl_drain<A: CtrlArm>(st: &mut CtrlState<A>, s: &[u64], n: usize) -> Option<(A::Slot, u64)> {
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
            st.p2_queue.push_back(CtrlP2 { seq, slot, out_len, win });
            st.member_finished = true;
            break;
        }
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
            st.p2_queue.push_back(CtrlP2 { seq, slot, out_len, win });
        } else {
            entry.done = None;
            st.commit_queue.push_front(entry);
            st.continuing_front = true;
            return Some((slot, next_bp));
        }
    }
    None
}

fn ctrl_all_done<A: CtrlArm>(st: &CtrlState<A>, cap: usize) -> bool {
    st.member_finished
        && st.commit_queue.is_empty()
        && st.p2_queue.is_empty()
        && st.write_map.is_empty()
        && !st.writing
        && st.next_write_seq == st.next_seq
        && st.free_slots.len() == cap
        && st.free_out.len() == cap
}

fn ctrl_exec<A: CtrlArm>(
    item: CtrlWork<A>,
    padded: &[u8],
    shared: &Mutex<CtrlState<A>>,
    cv: &Condvar,
) -> bool {
    match item {
        CtrlWork::Done => return false,
        CtrlWork::Write(_) => unreachable!(),
        CtrlWork::ContinueFront(mut slot, stop_bp) => {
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
        CtrlWork::Pass2(pjob, mut p2_dec, mut out_buf) => {
            if out_buf.len() < pjob.out_len {
                out_buf.resize(pjob.out_len, 0);
            }
            let r = A::pass2_crc(&pjob.slot, &mut p2_dec, padded, &pjob.win, &mut out_buf[..pjob.out_len]);
            let mut st = shared.lock().unwrap();
            st.free_slots.push(pjob.slot);
            st.free_p2.push(p2_dec);
            match r {
                Ok(crc) => {
                    st.write_map.insert(pjob.seq, CtrlWrite { out_buf, len: pjob.out_len, crc });
                }
                Err(e) => {
                    st.fatal = Some(e);
                    out_buf.clear();
                    st.free_out.push(out_buf);
                }
            }
            cv.notify_all();
        }
        CtrlWork::StartP1(start_bp, stop_bp, mut slot) => {
            let r = A::p1_start(&mut slot, padded, start_bp, stop_bp);
            let mut st = shared.lock().unwrap();
            if let Some(e) = st
                .commit_queue
                .iter_mut()
                .find(|x| x.start_bp == start_bp && x.done.is_none())
            {
                match r {
                    Ok(()) => e.done = Some(Ok(slot)),
                    Err(err) => {
                        e.done = Some(Err(err));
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

pub fn decode_ctrl_stream_pipelined<A: CtrlArm>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    mut sink: impl Write,
) -> Result<RunStats, Err> {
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
    let mut stats = RunStats { cap, ..RunStats::default() };
    let mut free_slots: Vec<A::Slot> = (0..cap).map(|_| A::new_slot()).collect();
    let mut free_p2: Vec<A::P2Dec> = (0..cap).map(|_| A::new_p2_dec()).collect();
    let mut free_out: Vec<Vec<u8>> = (0..cap).map(|_| Vec::new()).collect();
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

        let shared = Mutex::new(CtrlState::<A> {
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
        let spawned = threads.min(cap).saturating_sub(1);
        std::thread::scope(|sc| {
            for _ in 0..spawned {
                sc.spawn(|| loop {
                    let item = {
                        let mut st = shared.lock().unwrap();
                        loop {
                            if st.fatal.is_some() {
                                break CtrlWork::Done;
                            }
                            let q_before = (st.next_seq, st.member_finished, st.fatal.is_some());
                            if let Some((slot, stop_bp)) = ctrl_drain(&mut st, &s, n) {
                                cv.notify_all();
                                break CtrlWork::ContinueFront(slot, stop_bp);
                            }
                            if q_before != (st.next_seq, st.member_finished, st.fatal.is_some()) {
                                cv.notify_all();
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break CtrlWork::Done;
                            }
                            if let Some(front_p2) = st.p2_queue.front() {
                                if front_p2.seq < st.next_write_seq + cap as u64 {
                                    if let (Some(p2), Some(ob)) = (st.free_p2.pop(), st.free_out.pop()) {
                                        let job = st.p2_queue.pop_front().unwrap();
                                        break CtrlWork::Pass2(job, p2, ob);
                                    }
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
                                    st.commit_queue.push_back(CtrlCommit { start_bp, done: None });
                                    break CtrlWork::StartP1(start_bp, stop_bp, slot);
                                }
                            }
                            if ctrl_all_done(&st, cap) {
                                break CtrlWork::Done;
                            }
                            st = cv.wait(st).unwrap();
                        }
                    };
                    if !ctrl_exec(item, padded, &shared, &cv) {
                        break;
                    }
                });
            }
            loop {
                let item = {
                    let mut st = shared.lock().unwrap();
                    loop {
                        if st.fatal.is_some() {
                            break CtrlWork::Done;
                        }
                        let q_before = (st.next_seq, st.member_finished, st.fatal.is_some());
                        if let Some((slot, stop_bp)) = ctrl_drain(&mut st, &s, n) {
                            cv.notify_all();
                            break CtrlWork::ContinueFront(slot, stop_bp);
                        }
                        if q_before != (st.next_seq, st.member_finished, st.fatal.is_some()) {
                            cv.notify_all();
                        }
                        if st.fatal.is_some() {
                            cv.notify_all();
                            break CtrlWork::Done;
                        }
                        if !st.writing {
                            let seq = st.next_write_seq;
                            if let Some(job) = st.write_map.remove(&seq) {
                                st.writing = true;
                                break CtrlWork::Write(job);
                            }
                        }
                        if let Some(front_p2) = st.p2_queue.front() {
                            if front_p2.seq < st.next_write_seq + cap as u64 {
                                if let (Some(p2), Some(ob)) = (st.free_p2.pop(), st.free_out.pop()) {
                                    let job = st.p2_queue.pop_front().unwrap();
                                    break CtrlWork::Pass2(job, p2, ob);
                                }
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
                                st.commit_queue.push_back(CtrlCommit { start_bp, done: None });
                                break CtrlWork::StartP1(start_bp, stop_bp, slot);
                            }
                        }
                        if ctrl_all_done(&st, cap) {
                            break CtrlWork::Done;
                        }
                        st = cv.wait(st).unwrap();
                    }
                };
                match item {
                    CtrlWork::Done => break,
                    CtrlWork::Write(mut job) => {
                        let wres = if job.len > 0 {
                            sink.write_all(&job.out_buf[..job.len])
                        } else {
                            Ok(())
                        };
                        let mut st = shared.lock().unwrap();
                        st.writing = false;
                        if wres.is_err() {
                            st.fatal = Some("sink write failed");
                        } else {
                            let rhs = Hasher::new_with_initial_len(job.crc, job.len as u64);
                            st.member_crc.combine(&rhs);
                            st.member_out_bytes += job.len as u64;
                            st.next_write_seq += 1;
                        }
                        job.out_buf.clear();
                        st.free_out.push(job.out_buf);
                        cv.notify_all();
                    }
                    other => {
                        if !ctrl_exec(other, padded, &shared, &cv) {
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
        let end_byte = (end_bp / 8) as usize;
        if end_byte < body || end_byte > body_end {
            return Err("truncated gzip trailer");
        }
        let got_crc = st.member_crc.finalize();
        pos = verify_trailer(raw, end_byte, got_crc, st.member_out_bytes as u32)?;
        stats.out_bytes += st.member_out_bytes;
        stats.chunks_kept += st.chunks_kept;
        stats.fp_recoveries += st.fp_recoveries;
        stats.crc32_last = got_crc;
        free_slots = st.free_slots;
        free_p2 = st.free_p2;
        free_out = st.free_out;
    }
    Ok(stats)
}

pub fn decode_ctrl_fresh<A: CtrlArm>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let mut stats = RunStats::default();
    let mut out = Vec::with_capacity(data_len.saturating_mul(3));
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
        let mut slots: Vec<A::Slot> = (0..n).map(|_| A::new_slot()).collect();
        let mut results: Vec<Result<(), Err>> = vec![Ok(()); n];
        {
            let sm: Vec<Mutex<&mut A::Slot>> = slots.iter_mut().map(Mutex::new).collect();
            let rm: Vec<Mutex<&mut Result<(), Err>>> =
                results.iter_mut().map(Mutex::new).collect();
            par_for_strict(threads, n, |i| {
                let mut sl = sm[i].lock().unwrap();
                **rm[i].lock().unwrap() = A::p1_start(&mut sl, padded, s[i], s[i + 1]);
            });
        }
        let mut active: Vec<usize> = Vec::new();
        let mut i = 0usize;
        let mut last_end = 0u64;
        let mut fin_m = false;
        while i < n {
            results[i]?;
            let (_, mut end_bp, mut fin) = A::slot_meta(&slots[i]);
            let mut next_idx = i + 1;
            while !fin {
                while next_idx < n && s[next_idx] < end_bp {
                    next_idx += 1;
                    stats.fp_recoveries += 1;
                }
                let stop_bp = if next_idx < n { s[next_idx] } else { u64::MAX };
                if end_bp == stop_bp {
                    break;
                }
                let prev_bp = end_bp;
                A::p1_continue(&mut slots[i], padded, stop_bp)?;
                let meta = A::slot_meta(&slots[i]);
                end_bp = meta.1;
                fin = meta.2;
                if !fin && end_bp <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            active.push(i);
            if fin {
                last_end = end_bp;
                fin_m = true;
                break;
            }
            i = next_idx;
        }
        if !fin_m {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        let mut ws = A::new_win_state();
        let mut snaps = Vec::with_capacity(active.len());
        let mut total_len = 0usize;
        for &idx in &active {
            snaps.push(A::finalize_and_advance(&mut slots[idx], &mut ws));
            total_len += A::slot_meta(&slots[idx]).0;
            stats.chunks_kept += 1;
        }
        let base = out.len();
        out.resize(base + total_len, 0);
        let mut rem = &mut out[base..base + total_len];
        let mut slices = Vec::with_capacity(active.len());
        for &idx in &active {
            let (h, t) = rem.split_at_mut(A::slot_meta(&slots[idx]).0);
            slices.push(h);
            rem = t;
        }
        let mut crcs = vec![0u32; active.len()];
        {
            let sm: Vec<Mutex<&mut A::Slot>> = slots.iter_mut().map(Mutex::new).collect();
            let om: Vec<Mutex<&mut [u8]>> = slices.into_iter().map(Mutex::new).collect();
            let cm: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
            par_for_strict(threads, active.len(), |ai| {
                let idx = active[ai];
                let sl = sm[idx].lock().unwrap();
                let mut dst = om[ai].lock().unwrap();
                let mut p2 = A::new_p2_dec();
                match A::pass2_crc(&sl, &mut p2, padded, &snaps[ai], &mut dst) {
                    Ok(c) => **cm[ai].lock().unwrap() = c,
                    Err(e) => *err.lock().unwrap() = Err(e),
                }
            });
            err.into_inner().unwrap()?;
        }
        let mut mcrc = Hasher::new();
        for (ai, &idx) in active.iter().enumerate() {
            let rhs = Hasher::new_with_initial_len(crcs[ai], A::slot_meta(&slots[idx]).0 as u64);
            mcrc.combine(&rhs);
        }
        let end_byte = (last_end / 8) as usize;
        if end_byte < body || end_byte > body_end {
            return Err("truncated gzip trailer");
        }
        let got_crc = mcrc.finalize();
        pos = verify_trailer(raw, end_byte, got_crc, total_len as u32)?;
        stats.out_bytes += total_len as u64;
        stats.crc32_last = got_crc;
    }
    Ok((out, stats))
}
