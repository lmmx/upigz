//! Wave 5 Non-Speculative Decoupled `2T` Functional Pipeline (`#![forbid(unsafe_code)]`).
//!
//! Upgrades W4 Peer 2 (`research/w4-decoupled-pipeline`):
//! - Bounded-spin safe atomic SPSC ring (`CachePadded<AtomicUsize>` head/tail + `spin_loop()`
//!   before `Condvar` park, per-slot uncontended `Mutex<Option<T>>`, zero `unsafe`).
//! - `L2` two-tier replay copy inside `ReplayWindow` and `replay_slab_into_vec`.
//! - 8-byte zero-pad on `TokenSlab.lits` (eliminates literal-depleted scalar-tail cliff).
//! - Supports both `16k` (128 KiB/slot, L2-resident) and `64k` (512 KiB/slot) slab sizes.
//! - Strict `data_len` bounds on headers, stored blocks, and trailers (never reads `IN_PAD`).
//! - NO `CRC-offload` (permanently STOPPED in W4).

use crate::lowthread::direct_1t::bomb_safe_prealloc_cap;
use crate::lowthread::tokens_only::{
    replay_slab_into_vec, Bits, Err, ReplayWindow, TokenSlab, TokensOnlyParser, DEFAULT_CMDS_CAP,
    DEFAULT_LITS_CAP,
};
use std::io::Write;
use std::sync::atomic::{fence, AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub const RING_SLOTS: usize = 4;
const RING_MASK: usize = RING_SLOTS - 1;
/// Bounded spin iterations before parking on `Condvar` (eliminates futex storms in steady state).
pub const SPIN_LIMIT: u32 = 4096;

/// 64-byte cache-line padding preventing false sharing between producer `tail` and consumer `head`.
#[repr(align(64))]
struct CachePadded<T>(T);

/// 100% safe (`#![forbid(unsafe_code)]`) bounded-spin atomic SPSC ring.
///
/// Dekker `SeqCst` fence protocol guarantees zero lost wakeups between spin-to-park transition
/// and the opposing thread's slot release/publish.
struct SafeSpscRing<T> {
    head: CachePadded<AtomicUsize>,
    tail: CachePadded<AtomicUsize>,
    closed: AtomicBool,
    prod_waiters: AtomicBool,
    cons_waiters: AtomicBool,
    park_mu: Mutex<()>,
    park_cv: Condvar,
    slots: [Mutex<Option<T>>; RING_SLOTS],
}

impl<T> SafeSpscRing<T> {
    fn new() -> Self {
        Self {
            head: CachePadded(AtomicUsize::new(0)),
            tail: CachePadded(AtomicUsize::new(0)),
            closed: AtomicBool::new(false),
            prod_waiters: AtomicBool::new(false),
            cons_waiters: AtomicBool::new(false),
            park_mu: Mutex::new(()),
            park_cv: Condvar::new(),
            slots: std::array::from_fn(|_| Mutex::new(None)),
        }
    }

    #[inline]
    fn push(&self, item: T) -> bool {
        let mut slot_item = Some(item);
        let t = self.tail.0.load(Ordering::Relaxed);
        loop {
            if self.closed.load(Ordering::Acquire) {
                return false;
            }
            let mut spins = 0u32;
            loop {
                let h = self.head.0.load(Ordering::Acquire);
                if t.wrapping_sub(h) < RING_SLOTS {
                    {
                        let mut g = self.slots[t & RING_MASK].lock().unwrap();
                        *g = slot_item.take();
                    }
                    self.tail.0.store(t.wrapping_add(1), Ordering::Release);
                    fence(Ordering::SeqCst);
                    if self.cons_waiters.load(Ordering::Relaxed) {
                        let _g = self.park_mu.lock().unwrap();
                        self.park_cv.notify_all();
                    }
                    return true;
                }
                if self.closed.load(Ordering::Acquire) {
                    return false;
                }
                if spins >= SPIN_LIMIT {
                    break;
                }
                spins += 1;
                std::hint::spin_loop();
            }

            let guard = self.park_mu.lock().unwrap();
            self.prod_waiters.store(true, Ordering::Relaxed);
            fence(Ordering::SeqCst);
            let h = self.head.0.load(Ordering::Acquire);
            if t.wrapping_sub(h) >= RING_SLOTS && !self.closed.load(Ordering::Acquire) {
                let _g = self.park_cv.wait(guard).unwrap();
            }
            self.prod_waiters.store(false, Ordering::Relaxed);
        }
    }

    #[inline]
    fn pop(&self) -> Option<T> {
        let h = self.head.0.load(Ordering::Relaxed);
        loop {
            let mut spins = 0u32;
            loop {
                let t = self.tail.0.load(Ordering::Acquire);
                if t != h {
                    let val = {
                        let mut g = self.slots[h & RING_MASK].lock().unwrap();
                        g.take()
                    };
                    self.head.0.store(h.wrapping_add(1), Ordering::Release);
                    fence(Ordering::SeqCst);
                    if self.prod_waiters.load(Ordering::Relaxed) {
                        let _g = self.park_mu.lock().unwrap();
                        self.park_cv.notify_all();
                    }
                    return val;
                }
                if self.closed.load(Ordering::Acquire) {
                    // Final recheck after observing `closed` (prevents losing tail item).
                    let t2 = self.tail.0.load(Ordering::Acquire);
                    if t2 != h {
                        continue;
                    }
                    return None;
                }
                if spins >= SPIN_LIMIT {
                    break;
                }
                spins += 1;
                std::hint::spin_loop();
            }

            let guard = self.park_mu.lock().unwrap();
            self.cons_waiters.store(true, Ordering::Relaxed);
            fence(Ordering::SeqCst);
            let t = self.tail.0.load(Ordering::Acquire);
            if t == h && !self.closed.load(Ordering::Acquire) {
                let _g = self.park_cv.wait(guard).unwrap();
            }
            self.cons_waiters.store(false, Ordering::Relaxed);
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        fence(Ordering::SeqCst);
        let _g = self.park_mu.lock().unwrap();
        self.park_cv.notify_all();
    }
}

#[derive(Clone, Debug, Default)]
pub struct DecoupledStats {
    pub members: usize,
    pub slabs: usize,
    pub out_bytes: u64,
    pub tok_bytes: u64,
    pub crc32_last: u32,
}

pub struct DecoupledScratch {
    pub parser: TokensOnlyParser,
    pub replay: ReplayWindow,
    pub slabs: Vec<TokenSlab>,
}

impl Default for DecoupledScratch {
    fn default() -> Self {
        Self::with_slab_size(DEFAULT_CMDS_CAP, DEFAULT_LITS_CAP)
    }
}

impl DecoupledScratch {
    pub fn with_slab_size(cmds_cap: usize, lits_cap: usize) -> Self {
        let mut slabs = Vec::with_capacity(RING_SLOTS + 2);
        for _ in 0..(RING_SLOTS + 2) {
            slabs.push(TokenSlab::new(lits_cap, cmds_cap));
        }
        Self {
            parser: TokensOnlyParser::default(),
            replay: ReplayWindow::new(65536),
            slabs,
        }
    }
}

#[inline(always)]
fn zero_pad_slab_lits(slab: &mut TokenSlab) {
    let end = slab.lits_len;
    let pad_end = end.saturating_add(8);
    if pad_end <= slab.lits.len() {
        slab.lits[end..pad_end].fill(0);
    }
}

fn check_padded(padded: &[u8], data_len: usize) -> Result<(), Err> {
    if data_len > padded.len() {
        return Err("data_len exceeds padded buffer");
    }
    if data_len == 0 {
        return Err("empty gzip input");
    }
    Ok(())
}

/// Shared strict RFC 1952 producer loop driving `TokensOnlyParser` into `TokenSlab`s.
/// Strictly bounds header, stored blocks, and trailer reads to `padded[..data_len]`.
fn produce_all_members<F>(
    parser: &mut TokensOnlyParser,
    padded: &[u8],
    data_len: usize,
    lits_cap: usize,
    mut cur: TokenSlab,
    mut emit: F,
) -> Result<(TokenSlab, usize, usize, u64), Err>
where
    F: FnMut(TokenSlab) -> Result<TokenSlab, Err>,
{
    use crate::lowthread::tokens_only::{BodyStop, LIT_ONLY_TAG, MAX_LIT_ONLY};
    let raw = &padded[..data_len];
    let mut pos = 0usize;
    let mut members = 0usize;
    let mut slabs_sent = 0usize;
    let mut tok_bytes = 0u64;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        members += 1;
        let mut b = Bits::new(padded, body);
        let mut total_out = 0usize;
        let mut slab_start_out = 0usize;

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                if p + 4 > data_len {
                    return Err("input overrun");
                }
                let h = raw.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > data_len {
                    return Err("input overrun");
                }
                let src = &raw[p + 4..p + 4 + len];
                if cur.lits_len > 0 || cur.cmds_len > 0 {
                    zero_pad_slab_lits(&mut cur);
                    tok_bytes += (cur.cmds_len * 4 + cur.lits_len) as u64;
                    slabs_sent += 1;
                    cur = emit(cur)?;
                    cur.clear();
                }
                if cur.lits.len() < len + 8 {
                    cur.lits.resize(len + 8, 0);
                }
                if len > 0 {
                    cur.lits[..len].copy_from_slice(src);
                }
                cur.lits_len = len;
                cur.out_len = len;
                cur.is_stored = true;
                total_out += len;
                slab_start_out = total_out;
                b = Bits::new(padded, p + 4 + len);
                if !last {
                    zero_pad_slab_lits(&mut cur);
                    tok_bytes += cur.lits_len as u64;
                    slabs_sent += 1;
                    cur = emit(cur)?;
                    cur.clear();
                }
            } else {
                parser.tables(&mut b, t)?;
                let mut lit_run = 0u32;
                loop {
                    let lc = lits_cap.min(cur.lits.len().saturating_sub(8));
                    match parser.body_tokens_only_slab(
                        &mut b,
                        &mut cur.lits[..lc],
                        &mut cur.cmds,
                        cur.lits_len,
                        cur.cmds_len,
                        lit_run,
                        total_out,
                    )? {
                        BodyStop::End {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            let mut rem = lr;
                            while rem > 0 {
                                let n = rem.min(MAX_LIT_ONLY);
                                if cp_end >= cur.cmds.len() {
                                    cur.cmds.push(LIT_ONLY_TAG | n);
                                } else {
                                    cur.cmds[cp_end] = LIT_ONLY_TAG | n;
                                }
                                cp_end += 1;
                                rem -= n;
                            }
                            cur.lits_len = lp;
                            cur.cmds_len = cp_end;
                            cur.out_len += out_len - slab_start_out;
                            total_out = out_len;
                            slab_start_out = out_len;
                            break;
                        }
                        BodyStop::SlabFull {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            let mut rem = lr;
                            while rem > 0 {
                                let n = rem.min(MAX_LIT_ONLY);
                                if cp_end >= cur.cmds.len() {
                                    cur.cmds.push(LIT_ONLY_TAG | n);
                                } else {
                                    cur.cmds[cp_end] = LIT_ONLY_TAG | n;
                                }
                                cp_end += 1;
                                rem -= n;
                            }
                            cur.lits_len = lp;
                            cur.cmds_len = cp_end;
                            cur.out_len += out_len - slab_start_out;
                            total_out = out_len;
                            slab_start_out = out_len;
                            zero_pad_slab_lits(&mut cur);
                            tok_bytes += (cur.cmds_len * 4 + cur.lits_len) as u64;
                            slabs_sent += 1;
                            cur = emit(cur)?;
                            cur.clear();
                            lit_run = 0;
                        }
                    }
                }
            }

            if last {
                b.align();
                let end_pos = b.byte_pos();
                if end_pos + 8 > data_len {
                    return Err("truncated gzip trailer");
                }
                let want_crc = u32::from_le_bytes(raw[end_pos..end_pos + 4].try_into().unwrap());
                let want_isize =
                    u32::from_le_bytes(raw[end_pos + 4..end_pos + 8].try_into().unwrap());
                cur.member_end = true;
                cur.expect_crc = want_crc;
                cur.expect_isize = want_isize;
                zero_pad_slab_lits(&mut cur);
                tok_bytes += (cur.cmds_len * 4 + cur.lits_len) as u64;
                slabs_sent += 1;
                cur = emit(cur)?;
                cur.clear();
                pos = end_pos + 8;
                break;
            } else if b.byte_pos() > data_len {
                return Err("input overrun");
            }
        }
    }
    Ok((cur, members, slabs_sent, tok_bytes))
}

/// Decoupled `2T` bounded-spin atomic SPSC decoder in `stream` mode.
pub fn decode_stream_spsc_sized<W: Write + Send>(
    padded: &[u8],
    data_len: usize,
    cmds_cap: usize,
    lits_cap: usize,
    writer: &mut W,
    scratch: &mut DecoupledScratch,
) -> Result<DecoupledStats, Err> {
    check_padded(padded, data_len)?;
    let full_tx = SafeSpscRing::<TokenSlab>::new();
    let free_tx = SafeSpscRing::<TokenSlab>::new();

    // Seed free ring with pre-allocated reusable slabs (zero per-slab allocs!).
    for _ in 0..RING_SLOTS {
        let mut s = scratch
            .slabs
            .pop()
            .unwrap_or_else(|| TokenSlab::new(lits_cap, cmds_cap));
        if s.cmds.len() < cmds_cap {
            s.cmds.resize(cmds_cap, 0);
        }
        if s.lits.len() < lits_cap + 8 {
            s.lits.resize(lits_cap + 8, 0);
        }
        s.clear();
        let _ = free_tx.push(s);
    }
    let init_cur = scratch
        .slabs
        .pop()
        .unwrap_or_else(|| TokenSlab::new(lits_cap, cmds_cap));

    let parser = &mut scratch.parser;
    let replay = &mut scratch.replay;
    replay.reset_member();

    let (prod_res, cons_res) = std::thread::scope(|sc| {
        let cons = sc.spawn(|| -> Result<(u64, u32, Vec<TokenSlab>), Err> {
            let mut total_out = 0u64;
            let mut last_crc = 0u32;
            let mut returned = Vec::with_capacity(RING_SLOTS + 1);
            while let Some(mut slab) = full_tx.pop() {
                if let Err(e) = replay.replay_slab_bce_crc_sink(&slab, writer) {
                    full_tx.close();
                    free_tx.close();
                    return Err(e);
                }
                if slab.member_end {
                    let (crc, mlen) = match replay.finish_member_sink(writer) {
                        Ok(x) => x,
                        Err(e) => {
                            full_tx.close();
                            free_tx.close();
                            return Err(e);
                        }
                    };
                    if crc != slab.expect_crc {
                        full_tx.close();
                        free_tx.close();
                        return Err("CRC-32 mismatch");
                    }
                    if mlen as u32 != slab.expect_isize {
                        full_tx.close();
                        free_tx.close();
                        return Err("ISIZE mismatch");
                    }
                    total_out += mlen as u64;
                    last_crc = crc;
                }
                slab.clear();
                let _ = free_tx.push(slab);
            }
            while let Some(s) = free_tx.pop() {
                returned.push(s);
            }
            Ok((total_out, last_crc, returned))
        });

        let prod = produce_all_members(parser, padded, data_len, lits_cap, init_cur, |slab| {
            if !full_tx.push(slab) {
                return Err("consumer stopped");
            }
            free_tx.pop().ok_or("consumer stopped")
        });
        full_tx.close();
        free_tx.close();
        let cons_out = cons.join().expect("decoupled consumer panic");
        (prod, cons_out)
    });

    let (total_out, last_crc, ret) = cons_res?;
    scratch.slabs.extend(ret);
    let (leftover, members, slabs, tok_bytes) = prod_res?;
    scratch.slabs.push(leftover);
    Ok(DecoupledStats {
        members,
        slabs,
        out_bytes: total_out,
        tok_bytes,
        crc32_last: last_crc,
    })
}

/// Decoupled `2T` bounded-spin atomic SPSC decoder in `fresh` mode (returns full `Vec<u8>`).
pub fn decode_fresh_spsc_sized(
    padded: &[u8],
    data_len: usize,
    cmds_cap: usize,
    lits_cap: usize,
) -> Result<(Vec<u8>, DecoupledStats), Err> {
    check_padded(padded, data_len)?;
    let raw = &padded[..data_len];
    let cap = bomb_safe_prealloc_cap(raw, data_len.saturating_sub(8));
    let mut out = Vec::with_capacity(cap + 322);

    let full_tx = SafeSpscRing::<TokenSlab>::new();
    let free_tx = SafeSpscRing::<TokenSlab>::new();
    for _ in 0..RING_SLOTS {
        let _ = free_tx.push(TokenSlab::new(lits_cap, cmds_cap));
    }
    let init_cur = TokenSlab::new(lits_cap, cmds_cap);

    let mut parser = TokensOnlyParser::default();
    let (prod_res, cons_res) = std::thread::scope(|sc| {
        let out_ref = &mut out;
        let cons = sc.spawn(|| -> Result<u32, Err> {
            let mut member_start = 0usize;
            let mut hashed = 0usize;
            let mut hasher = crc32fast::Hasher::new();
            let mut last_crc = 0u32;
            while let Some(mut slab) = full_tx.pop() {
                if let Err(e) =
                    replay_slab_into_vec(&slab, out_ref, member_start, &mut hasher, &mut hashed)
                {
                    full_tx.close();
                    free_tx.close();
                    return Err(e);
                }
                if slab.member_end {
                    if hashed < out_ref.len() {
                        hasher.update(&out_ref[hashed..]);
                    }
                    let crc = std::mem::take(&mut hasher).finalize();
                    let mlen = out_ref.len() - member_start;
                    if crc != slab.expect_crc {
                        full_tx.close();
                        free_tx.close();
                        return Err("CRC-32 mismatch");
                    }
                    if mlen as u32 != slab.expect_isize {
                        full_tx.close();
                        free_tx.close();
                        return Err("ISIZE mismatch");
                    }
                    last_crc = crc;
                    member_start = out_ref.len();
                    hashed = member_start;
                }
                slab.clear();
                let _ = free_tx.push(slab);
            }
            Ok(last_crc)
        });

        let prod = produce_all_members(&mut parser, padded, data_len, lits_cap, init_cur, |slab| {
            if !full_tx.push(slab) {
                return Err("consumer stopped");
            }
            free_tx.pop().ok_or("consumer stopped")
        });
        full_tx.close();
        free_tx.close();
        let cons_out = cons.join().expect("decoupled fresh consumer panic");
        (prod, cons_out)
    });

    let last_crc = cons_res?;
    let (_, members, slabs, tok_bytes) = prod_res?;
    let out_bytes = out.len() as u64;
    Ok((
        out,
        DecoupledStats {
            members,
            slabs,
            out_bytes,
            tok_bytes,
            crc32_last: last_crc,
        },
    ))
}

/// Convenience wrappers for `16k` (128 KiB L2-resident) and `64k` (512 KiB) slab configs.
pub const CMDS_16K: usize = 16384;
pub const LITS_16K: usize = 65536;
pub const CMDS_64K: usize = 65536;
pub const LITS_64K: usize = 262144;

/// Strictly check `verify_trailer` helper usage (re-exporting RFC 1952 parity check).
#[allow(dead_code)]
fn _check_trailer_api(raw: &[u8], pos: usize, crc: u32, isize_val: u32) -> Result<usize, Err> {
    verify_trailer(raw, pos, crc, isize_val)
}
