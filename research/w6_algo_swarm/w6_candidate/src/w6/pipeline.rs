//! Wave 6 Unified Dual-IR Parallel Pipelines (`#![forbid(unsafe_code)]`):
//! - `decode_stream_w6`: Strict `t`-thread `pipelined_t` streaming decoder combining:
//!   - Chunk 0: `DirectC0` (`clean_slice` L4 `192 KiB` streaming ring -> `Write`, zero heap `tail_buf`).
//!   - `BridgePhi` chunks: Hardened `Palette-Direct` (`192 KiB` L2 `RingLinear` -> `PALETTE-SLAB`
//!     immutable recycled `512 KiB` slabs + `clean_slice` + `PAL_COLL = 1<<12` + strictly
//!     single-pass `16 KiB` L1-hot `arb_cmp{4,8,16}` / `lut256` Pass-2 resolution + zero `memset`).
//!   - `RingFreeTok` chunks (`SF-TOK`): 11-register ring-free L1-slab token constructor
//!     (zero `RingLinear`, zero `phi`, compact `0.22–0.61 B/B` tokens).
//! - `decode_fresh_w6`: Zero-`F9` contiguous `Vec<u8>` decoder combining:
//!   - Chunk 0: `DirectC0-in-out` directly into bomb-safe `calloc`-allocated `out[member_base..]`.
//!   - Speculative chunks: `SF-TOK` (`RingFreeTok` at `k = t, 2t, ...` + `N - 1` + `k = 1` when `N == 3`,
//!     keeping all `t` cores 100% saturated in Pass-2 waves with zero `tail_buf` double-write!).

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use crate::base::direct_1t::{
    decode_fresh_direct, decode_fresh_prealloc_stats, decode_stream_direct,
    decode_stream_l4_ring_stats, L4_RING_192K,
};
use crate::base::repaired_finder::{
    find_chunks_repaired, find_chunks_repaired_after, FinderConfig,
};
use crate::base::repaired_gzip::{
    parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded,
};
use crate::base::{pad_input, Err};
use crate::w6::decoder::{
    continue_direct_c0_fresh, replay_tokens_crc, resolve_phi_checked, run_chunk_bridge_fresh,
    run_chunk_bridge_palette, run_chunk_ringfree, run_direct_c0_fresh, run_direct_c0_stream,
    ChunkSegment, DirectC0Result, W6Slot, L4_RING_CAP,
};
use crate::w6::palette::{
    resolve_slab_inplace_crc, resolve_slab_to_dst_slice_crc, resolve_slab_to_sink_crc, SlabPool,
    LIN_OUT_MARGIN, STRIPE_16K, WINDOW,
};
use crate::w6::tables::W6Tables;

/// Threshold matching W5 `W5_BYPASS_B2_BYTES` (`1 MiB` for `t == 2`).
pub const BYPASS_2T_BYTES: usize = 1024 * 1024;
/// Hard bomb-safe cap for upfront `ISIZE` preallocation (`512 MiB`).
pub const PREALLOC_MAX_BYTES: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W6Mode {
    /// Unified W6 Candidate:
    /// - `stream`: `DirectC0` + Hardened `Palette-Direct` (`BridgePhi`) + `SF-TOK` (`RingFreeTok`)
    /// - `fresh`:  `DirectC0-in-out` + `SF-TOK` (zero `F9` double-write!)
    Unified,
    /// Ablation: Hardened `Palette-Direct` on ALL speculative chunks (`stream` only; `N-1` also Palette).
    PaletteOnly,
    /// Ablation: Pure `SF-TOK` (`RingFreeTok` + `192K` `BridgePhi`, no `Palette-Direct`).
    SfTokOnly,
}

#[derive(Default, Clone, Debug)]
pub struct W6Stats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub direct_c0_chunks: usize,
    pub ringfree_chunks: usize,
    pub palette_chunks: usize,
    pub concrete_chunks: usize,
    pub palette_bytes: u64,
    pub concrete_bytes: u64,
    pub tok_bytes: u64,
    pub collisions: u32,
    pub bailouts: u32,
    pub remaps: u32,
    pub out_bytes: u64,
    pub crc32_last: u32,
}

#[inline(always)]
fn combine_crc(a_crc: u32, a_len: usize, b_crc: u32, b_len: usize) -> u32 {
    if b_len == 0 {
        return a_crc;
    }
    if a_len == 0 {
        return b_crc;
    }
    let mut h = crc32fast::Hasher::new_with_initial_len(a_crc, a_len as u64);
    let rhs = crc32fast::Hasher::new_with_initial_len(b_crc, b_len as u64);
    h.combine(&rhs);
    h.finalize()
}

#[inline(always)]
fn chunk_stop_bp(
    starts: &[u64],
    idx: usize,
    provisional_body_end: usize,
    bounded_by_candidate: bool,
) -> u64 {
    let n = starts.len() - 1;
    if idx + 1 < n {
        starts[idx + 1]
    } else if bounded_by_candidate {
        (provisional_body_end as u64) * 8
    } else {
        u64::MAX
    }
}

/// Finite-`N` `SF-TOK` `RingFreeTok` assignment policy (incorporating Adv 1, Adv 2, Adv 3 guards):
/// - `idx == 0`: never (`DirectC0`).
/// - Last chunk `idx == n_chunks - 1` when `!bounded_by_candidate`: ALWAYS `RingFreeTok` in `fresh`
///   and `SfTokOnly`, and in `Unified` `stream`!
/// - Interior chunks (`1 <= idx < n_chunks - 1`) in `fresh` / `SfTokOnly`:
///   - Disabled for `t > 10` (Adv 2 SMT guard).
///   - For `n_chunks == 3` and `t >= 3`: `idx == 1` is `RingFreeTok` (Pass 1 dominates, saves -34% on Chunk 1!).
///   - For `n_chunks >= 4` and `2 <= t <= 10`: place `RingFreeTok` at exact wave boundaries
///     `idx % t == 0` (keeping all `t` cores 100% saturated in every Pass-2 wave!) while leaving
///     the final `t.saturating_sub(2)` interior chunks before `n_chunks - 1` as `BridgePhi`
///     (drain-tail guard).
/// - Interior chunks in `Unified` `stream`:
///   - `BridgePhi` chunks already run Hardened `Palette-Direct` (`-27..35%` on text/source AND
///     `K == 0` on binary!), while `idx == n_chunks - 1` (`!bounded_by_candidate`) and every
///     `t`-th interior chunk (for `n_chunks > t + 2` and `3 <= t <= 10`) run `RingFreeTok`
///     so dense `U_free == 0` non-extinct binary/UTF-8 workloads ALSO get guaranteed `-24..34%` savings!
#[inline]
pub fn is_ringfree_chunk(
    idx: usize,
    n_chunks: usize,
    threads: usize,
    bounded_by_candidate: bool,
    mode: W6Mode,
    is_fresh: bool,
) -> bool {
    if idx == 0 || mode == W6Mode::PaletteOnly {
        return false;
    }
    if idx + 1 == n_chunks && !bounded_by_candidate {
        return true;
    }
    if threads > 10 {
        return false;
    }
    if mode == W6Mode::SfTokOnly {
        if n_chunks == 3 && threads >= 3 && idx == 1 {
            return true;
        }
        let drain_start = n_chunks.saturating_sub(1 + threads.saturating_sub(2));
        if idx < drain_start && threads >= 2 && (idx % threads == 0) {
            return true;
        }
        false
    } else {
        // Unified (`stream` & `fresh`): `BridgePhi` runs Hardened `Palette-Direct` (`-25%` on
        // text/source/extinct-binary), while `idx == n_chunks - 1` (`!bounded_by_candidate`) and
        // wave boundaries `idx % t == 0` (when `n_chunks > t + 2 && 3 <= t <= 10`) run `RingFreeTok`
        // (zero Pass-2 idle cores, protects dense non-extinct binary/UTF-8).
        let _ = is_fresh;
        if n_chunks <= threads + 2 {
            return false;
        }
        let drain_start = n_chunks.saturating_sub(1 + threads.saturating_sub(2));
        idx < drain_start && threads >= 3 && (idx % threads == 0)
    }
}

/// Update rolling concrete `32 KiB` window `(win, hist_len)` after emitting a concrete slice `out`.
#[inline]
fn advance_window(win: &mut [u8; WINDOW], hist_len: usize, out: &[u8]) -> usize {
    let n = out.len();
    if n == 0 {
        return hist_len;
    }
    if n >= WINDOW {
        win.copy_from_slice(&out[n - WINDOW..]);
        WINDOW
    } else {
        let new_hist = (hist_len + n).min(WINDOW);
        let keep = new_hist - n;
        if keep > 0 {
            win.copy_within(WINDOW - keep..WINDOW, WINDOW - new_hist);
        }
        win[WINDOW - n..WINDOW].copy_from_slice(out);
        new_hist
    }
}

// =========================================================================
// Reusable Streaming Scratch (ZERO `memset` on pool recycle!)
// =========================================================================

pub struct W6StreamScratch {
    free_slots: Vec<W6Slot>,
    free_out_bufs: Vec<Vec<u8>>,
    slab_pool: SlabPool,
    c0_ring: Vec<u8>,
    c0_tables: W6Tables,
}

impl Default for W6StreamScratch {
    fn default() -> Self {
        Self {
            free_slots: Vec::new(),
            free_out_bufs: Vec::new(),
            slab_pool: SlabPool::default(),
            c0_ring: vec![0u8; L4_RING_CAP],
            c0_tables: W6Tables::default(),
        }
    }
}

/// Acquire a reusable `out_buf` of at least `need` bytes WITHOUT zero-filling recycled capacity!
/// Only OS `calloc` on cold creation or growth (eliminates W5's 18.0M Ir / 73.7% DLmw `memset`).
#[inline]
fn ensure_out_buf_no_memset(buf: &mut Vec<u8>, need: usize) {
    if buf.len() < need {
        if buf.is_empty() {
            // Cold creation: route directly through OS `calloc`!
            *buf = vec![0u8; need];
        } else {
            let next = (buf.len() * 2).max(need);
            buf.resize(next, 0);
        }
    }
}

// =========================================================================
// STREAMING PARALLEL PIPELINE (`decode_stream_w6`)
// =========================================================================

struct StreamPendingCommit {
    start_bp: u64,
    stop_bp: u64,
    done: Option<Result<W6Slot, Err>>,
}

struct StreamReplayJob {
    seq: u64,
    slot: W6Slot,
    prev_win: Box<[u8; WINDOW]>,
    hist_len: usize,
    is_ringfree_handoff: bool,
    /// When `true`, defer `k <= 8` palette resolution straight into `Write` `16 KiB` L1 sink!
    defer_k8_to_sink: bool,
}

struct StreamWriteJob {
    /// Ordered resolved or deferred segments ready for sequential `Write`.
    items: Vec<WriteSegment>,
    slot: W6Slot,
    /// Concrete `prev_win` + `hist_len` needed only if any `WriteSegment::DeferredSlab` exists.
    prev_win: Box<[u8; WINDOW]>,
    hist_len: usize,
    chunk_len: usize,
    /// Precomputed CRC-32 if all segments were already resolved in parallel on worker.
    precomputed_crc: Option<u32>,
}

enum WriteSegment {
    ResolvedBuf { buf: Vec<u8>, len: usize },
    ResolvedSlab(crate::w6::palette::PaletteSlab),
    DeferredSlab(crate::w6::palette::PaletteSlab),
}

struct StreamShared {
    starts: Vec<u64>,
    provisional_body_end: usize,
    bounded_by_candidate: bool,
    next_header_candidate: Option<usize>,
    chunks_found: usize,
    extending_plan: bool,
    next_p1_idx: usize,
    member_done_dispatch: bool,
    commit_queue: VecDeque<StreamPendingCommit>,
    continuing_front: bool,
    /// `true` when `prev_win` / `cur_hist` is ready for the front of `commit_queue`.
    /// Set to `false` while a `RingFreeTok` chunk is replaying to produce `W_{k+1}`.
    cur_win_ready: bool,
    next_seq: u64,
    prev_win: Box<[u8; WINDOW]>,
    cur_hist: usize,
    replay_queue: VecDeque<StreamReplayJob>,
    write_map: BTreeMap<u64, StreamWriteJob>,
    next_write_seq: u64,
    writing: bool,
    free_slots: Vec<W6Slot>,
    free_out_bufs: Vec<Vec<u8>>,
    slab_pool: SlabPool,
    member_crc: crc32fast::Hasher,
    member_out_bytes: u64,
    member_end_bitpos: Option<u64>,
    member_finished: bool,
    fatal: Option<Err>,
    // Stats
    chunks_kept: usize,
    fp_recoveries: usize,
    ringfree_chunks: usize,
    palette_chunks: usize,
    concrete_chunks: usize,
    palette_bytes: u64,
    concrete_bytes: u64,
    tok_bytes: u64,
    collisions: u32,
    bailouts: u32,
    remaps: u32,
}

enum StreamPipeItem {
    Write(StreamWriteJob),
    ContinueFront(W6Slot, u64),
    ExtendPlan(usize, usize),
    Replay(StreamReplayJob),
    StartP1(u64, u64, bool, W6Slot),
    Done,
}

enum StreamDrainAction {
    None,
    ContinueFront(W6Slot, u64),
    ExtendPlan(usize, usize),
}

pub fn decode_stream_w6<W: Write + Send>(
    data: &[u8],
    chunk_bytes: usize,
    threads: usize,
    mode: W6Mode,
    writer: &mut W,
) -> Result<W6Stats, Err> {
    let mut scratch = W6StreamScratch::default();
    decode_stream_w6_with_scratch(data, chunk_bytes, threads, mode, &mut scratch, writer)
}

pub fn decode_stream_w6_with_scratch<W: Write + Send>(
    data: &[u8],
    chunk_bytes: usize,
    threads: usize,
    mode: W6Mode,
    scratch: &mut W6StreamScratch,
    writer: &mut W,
) -> Result<W6Stats, Err> {
    let data_len = data.len();
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let t = threads.max(1);
    let cb = chunk_bytes.max(65_536);

    // Low-thread / small-member bypass to proven `direct_1t` (`192 KiB` L4 ring).
    if t == 1 || (t == 2 && data_len < BYPASS_2T_BYTES) || (t >= 3 && data_len < cb * 2) {
        let (out_b, members, crc) = decode_stream_direct(data, L4_RING_192K, writer)?;
        return Ok(W6Stats {
            members,
            chunks_found: members,
            chunks_kept: members,
            direct_c0_chunks: members,
            out_bytes: out_b,
            crc32_last: crc,
            ..Default::default()
        });
    }

    let padded = pad_input(data);
    decode_stream_padded_w6(&padded, data_len, cb, t, mode, scratch, writer)
}

pub fn decode_stream_padded_w6<W: Write + Send>(
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    mode: W6Mode,
    scratch: &mut W6StreamScratch,
    writer: &mut W,
) -> Result<W6Stats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let t = threads.max(1);
    let cb = chunk_bytes.max(65_536);
    if t == 1 || (t == 2 && data_len < BYPASS_2T_BYTES) || (t >= 3 && data_len < cb * 2) {
        let (out_b, members, crc) =
            decode_stream_l4_ring_stats::<true, _>(padded, data_len, L4_RING_192K, writer)?;
        return Ok(W6Stats {
            members,
            chunks_found: members,
            chunks_kept: members,
            direct_c0_chunks: members,
            out_bytes: out_b,
            crc32_last: crc,
            ..Default::default()
        });
    }

    let mut stats = W6Stats::default();
    let mut member_off = 0usize;
    let enable_palette = mode != W6Mode::SfTokOnly;
    let defer_k8_to_sink = t >= 6;

    while member_off < data_len {
        let body = parse_header_bounded(padded, member_off, data_len)?;
        let member_rem = data_len - member_off;
        if member_rem < cb * 2 {
            // Small trailing member: decode directly via `direct_1t` (zero thread spawn!).
            let (out_b, members, crc) =
                decode_stream_direct(&padded[member_off..data_len], L4_RING_192K, writer)?;
            stats.members += members;
            stats.chunks_found += members;
            stats.chunks_kept += members;
            stats.direct_c0_chunks += members;
            stats.out_bytes += out_b;
            stats.crc32_last = crc;
            break;
        }

        let plan = find_chunks_repaired(
            padded,
            body,
            data_len,
            cb,
            t,
            FinderConfig::default(),
        );
        let n_chunks = plan.starts.len() - 1;
        if n_chunks <= 1 {
            // Single chunk (e.g., stored/short member): decode directly via `run_direct_c0_stream`!
            if scratch.c0_ring.len() < L4_RING_CAP {
                scratch.c0_ring = vec![0u8; L4_RING_CAP];
            }
            let c0 = run_direct_c0_stream(
                padded,
                data_len,
                (body as u64) * 8,
                u64::MAX,
                &mut scratch.c0_tables,
                &mut scratch.c0_ring,
                writer,
            )?;
            if !c0.finished {
                return Err("truncated deflate stream");
            }
            let trailer = verify_deflate_end_bounded(c0.end_bitpos, body, data_len)?;
            let next_off = verify_trailer_bounded(
                &padded[..data_len],
                trailer,
                data_len,
                c0.crc,
                c0.out_bytes as u32,
            )?;
            stats.members += 1;
            stats.chunks_found += 1;
            stats.chunks_kept += 1;
            stats.direct_c0_chunks += 1;
            stats.out_bytes += c0.out_bytes as u64;
            stats.crc32_last = c0.crc;
            member_off = next_off;
            continue;
        }

        // Parallel multi-chunk member (`n_chunks >= 2`)!
        // Worker 0 (calling thread) runs Chunk 0 (`DirectC0` -> `writer`) IMMEDIATELY while
        // Workers `1..t-1` concurrently decode speculative chunks `1..n_chunks-1` in Pass 1!
        let cap = (t + 2).max(4);
        let c0_stop_bp = chunk_stop_bp(
            &plan.starts,
            0,
            plan.provisional_body_end,
            plan.bounded_by_candidate,
        );

        let shared_slots = std::mem::take(&mut scratch.free_slots);
        let shared_out = std::mem::take(&mut scratch.free_out_bufs);
        let shared_slabs = std::mem::take(&mut scratch.slab_pool);

        let mut st_init = StreamShared {
            starts: plan.starts,
            provisional_body_end: plan.provisional_body_end,
            bounded_by_candidate: plan.bounded_by_candidate,
            next_header_candidate: plan.next_header_candidate,
            chunks_found: n_chunks,
            extending_plan: false,
            next_p1_idx: 1, // Chunk 0 runs directly via `run_direct_c0_stream`!
            member_done_dispatch: false,
            commit_queue: VecDeque::new(),
            continuing_front: false,
            cur_win_ready: false, // Becomes `true` the instant Chunk 0 finishes!
            next_seq: 1,
            prev_win: vec![0u8; WINDOW].try_into().unwrap(),
            cur_hist: 0,
            replay_queue: VecDeque::new(),
            write_map: BTreeMap::new(),
            next_write_seq: 1,
            writing: true, // Held by Chunk 0 until Chunk 0 finishes streaming to `writer`!
            free_slots: shared_slots,
            free_out_bufs: shared_out,
            slab_pool: shared_slabs,
            member_crc: crc32fast::Hasher::new(),
            member_out_bytes: 0,
            member_end_bitpos: None,
            member_finished: false,
            fatal: None,
            chunks_kept: 0,
            fp_recoveries: 0,
            ringfree_chunks: 0,
            palette_chunks: 0,
            concrete_chunks: 0,
            palette_bytes: 0,
            concrete_bytes: 0,
            tok_bytes: 0,
            collisions: 0,
            bailouts: 0,
            remaps: 0,
        };
        let _ = &mut st_init;

        let state = Mutex::new(st_init);
        let cvar = Condvar::new();
        let writer_mtx = Mutex::new(writer as &mut W);

        // Drain helper: commits ready speculative chunks in order, chaining `end_bitpos` and
        // triggering FP `ContinueFront` or `ExtendPlan` if needed.
        let drain_commits = |st: &mut StreamShared| -> StreamDrainAction {
            loop {
                if st.fatal.is_some()
                    || st.member_finished
                    || st.continuing_front
                    || st.extending_plan
                    || !st.cur_win_ready
                {
                    return StreamDrainAction::None;
                }
                let front_done = match st.commit_queue.front() {
                    Some(pc) => pc.done.is_some(),
                    None => return StreamDrainAction::None,
                };
                if !front_done {
                    return StreamDrainAction::None;
                }
                let mut pc = st.commit_queue.pop_front().unwrap();
                let mut slot = match pc.done.take().unwrap() {
                    Ok(s) => s,
                    Err(e) => {
                        st.fatal = Some(e);
                        return StreamDrainAction::None;
                    }
                };
                let end_bp = slot.end_bitpos;
                if slot.finished {
                    // Discard any remaining queued chunks for this member
                    while let Some(mut rem) = st.commit_queue.pop_front() {
                        if let Some(Ok(mut s)) = rem.done.take() {
                            s.reset(&mut st.slab_pool, false);
                            st.free_slots.push(s);
                        }
                    }
                    st.member_done_dispatch = true;
                    slot.seal_for_commit();
                    st.member_end_bitpos = Some(end_bp);
                    st.member_finished = true;
                    st.chunks_kept += 1;
                    record_slot_stats(st, &slot);
                    let seq = st.next_seq;
                    st.next_seq += 1;
                    let win_copy = st.prev_win.clone();
                    let hist = st.cur_hist;
                    st.replay_queue.push_back(StreamReplayJob {
                        seq,
                        slot,
                        prev_win: win_copy,
                        hist_len: hist,
                        is_ringfree_handoff: false,
                        defer_k8_to_sink,
                    });
                    return StreamDrainAction::None;
                }

                // Check if next chunk in `commit_queue` matches `end_bp`!
                let mut matched_next = false;
                while let Some(next_pc) = st.commit_queue.front() {
                    if next_pc.start_bp == end_bp {
                        matched_next = true;
                        break;
                    } else if next_pc.start_bp < end_bp {
                        // False positive next chunk! Discard it.
                        let mut bad = st.commit_queue.pop_front().unwrap();
                        st.fp_recoveries += 1;
                        if let Some(Ok(mut s)) = bad.done.take() {
                            s.reset(&mut st.slab_pool, false);
                            st.free_slots.push(s);
                        }
                    } else {
                        // `end_bp < next_pc.start_bp`: we stopped early (e.g. `stop_bp` was a FP!).
                        // Continue front chunk up to `next_pc.start_bp`!
                        let new_stop = next_pc.start_bp;
                        st.continuing_front = true;
                        st.commit_queue.push_front(StreamPendingCommit {
                            start_bp: pc.start_bp,
                            stop_bp: new_stop,
                            done: None,
                        });
                        return StreamDrainAction::ContinueFront(slot, new_stop);
                    }
                }

                if matched_next {
                    // Exact chaining certified! Commit this chunk!
                    slot.seal_for_commit();
                    st.chunks_kept += 1;
                    record_slot_stats(st, &slot);
                    let seq = st.next_seq;
                    st.next_seq += 1;
                    let win_copy = st.prev_win.clone();
                    let hist = st.cur_hist;
                    if slot.has_phi {
                        let mut next_win: Box<[u8; WINDOW]> =
                            vec![0u8; WINDOW].try_into().unwrap();
                        match resolve_phi_checked(
                            &slot.phi,
                            &st.prev_win,
                            hist,
                            slot.total_out,
                            &mut next_win,
                        ) {
                            Ok(nh) => {
                                st.prev_win = next_win;
                                st.cur_hist = nh;
                            }
                            Err(e) => {
                                st.fatal = Some(e);
                                return StreamDrainAction::None;
                            }
                        }
                        st.replay_queue.push_back(StreamReplayJob {
                            seq,
                            slot,
                            prev_win: win_copy,
                            hist_len: hist,
                            is_ringfree_handoff: false,
                            defer_k8_to_sink,
                        });
                    } else {
                        // `RingFreeTok` chunk: pause commit of `k+1` until Pass 2 extracts `W_{k+1}`!
                        st.cur_win_ready = false;
                        st.replay_queue.push_front(StreamReplayJob {
                            seq,
                            slot,
                            prev_win: win_copy,
                            hist_len: hist,
                            is_ringfree_handoff: true,
                            defer_k8_to_sink: false,
                        });
                        return StreamDrainAction::None;
                    }
                    continue;
                }

                // `commit_queue` is empty after popping front, and `!slot.finished`:
                let n = st.starts.len() - 1;
                if st.next_p1_idx < n {
                    // Next chunk hasn't been dispatched yet; check if its start matches `end_bp`
                    while st.next_p1_idx < n && st.starts[st.next_p1_idx] < end_bp {
                        st.next_p1_idx += 1;
                        st.fp_recoveries += 1;
                    }
                    if st.next_p1_idx < n && st.starts[st.next_p1_idx] == end_bp {
                        // Exact match with not-yet-dispatched chunk! Commit this chunk now!
                        slot.seal_for_commit();
                        st.chunks_kept += 1;
                        record_slot_stats(st, &slot);
                        let seq = st.next_seq;
                        st.next_seq += 1;
                        let win_copy = st.prev_win.clone();
                        let hist = st.cur_hist;
                        if slot.has_phi {
                            let mut next_win: Box<[u8; WINDOW]> =
                                vec![0u8; WINDOW].try_into().unwrap();
                            match resolve_phi_checked(
                                &slot.phi,
                                &st.prev_win,
                                hist,
                                slot.total_out,
                                &mut next_win,
                            ) {
                                Ok(nh) => {
                                    st.prev_win = next_win;
                                    st.cur_hist = nh;
                                }
                                Err(e) => {
                                    st.fatal = Some(e);
                                    return StreamDrainAction::None;
                                }
                            }
                            st.replay_queue.push_back(StreamReplayJob {
                                seq,
                                slot,
                                prev_win: win_copy,
                                hist_len: hist,
                                is_ringfree_handoff: false,
                                defer_k8_to_sink,
                            });
                        } else {
                            st.cur_win_ready = false;
                            st.replay_queue.push_front(StreamReplayJob {
                                seq,
                                slot,
                                prev_win: win_copy,
                                hist_len: hist,
                                is_ringfree_handoff: true,
                                defer_k8_to_sink: false,
                            });
                            return StreamDrainAction::None;
                        }
                        continue;
                    } else if st.next_p1_idx < n {
                        let new_stop = st.starts[st.next_p1_idx];
                        st.continuing_front = true;
                        st.commit_queue.push_front(StreamPendingCommit {
                            start_bp: pc.start_bp,
                            stop_bp: new_stop,
                            done: None,
                        });
                        return StreamDrainAction::ContinueFront(slot, new_stop);
                    }
                }

                // We reached the end of the current plan without `BFINAL=1`!
                if st.bounded_by_candidate {
                    // Fake `1f 8b 08` candidate inside compressed data -> ExtendPlan (W5 F3)!
                    let prev_cand = st.next_header_candidate.unwrap_or(st.provisional_body_end);
                    let scan_from = ((end_bp / 8) as usize).max(prev_cand);
                    st.bounded_by_candidate = false;
                    st.extending_plan = true;
                    st.commit_queue.push_front(StreamPendingCommit {
                        start_bp: pc.start_bp,
                        stop_bp: u64::MAX,
                        done: Some(Ok(slot)),
                    });
                    return StreamDrainAction::ExtendPlan(scan_from, prev_cand);
                } else {
                    // Continue to EOF (`u64::MAX`)
                    if pc.stop_bp == u64::MAX {
                        st.fatal = Some("truncated deflate stream");
                        return StreamDrainAction::None;
                    }
                    st.continuing_front = true;
                    st.commit_queue.push_front(StreamPendingCommit {
                        start_bp: pc.start_bp,
                        stop_bp: u64::MAX,
                        done: None,
                    });
                    return StreamDrainAction::ContinueFront(slot, u64::MAX);
                }
            }
        };

        // Shared worker loop (also entered by Worker 0 immediately after Chunk 0 finishes!)
        let worker_loop = || {
            let mut local_slabs = SlabPool::default();
            {
                let mut st = state.lock().unwrap();
                st.slab_pool.take_up_to(&mut local_slabs, 16);
            }
            let mut sink_16k = [0u8; STRIPE_16K];
            loop {
                let item = {
                    let mut st = state.lock().unwrap();
                    loop {
                        if st.fatal.is_some() {
                            break StreamPipeItem::Done;
                        }
                        // Priority 1: Sequential Write (if next_write_seq ready and no active writer)
                        if !st.writing {
                            let next_seq = st.next_write_seq;
                            if let Some(job) = st.write_map.remove(&next_seq) {
                                st.writing = true;
                                break StreamPipeItem::Write(job);
                            }
                        }
                        // Priority 2: Drain commits (may trigger ContinueFront or ExtendPlan)
                        match drain_commits(&mut st) {
                            StreamDrainAction::ContinueFront(slot, stop_bp) => {
                                break StreamPipeItem::ContinueFront(slot, stop_bp);
                            }
                            StreamDrainAction::ExtendPlan(scan_from, prev_cand) => {
                                break StreamPipeItem::ExtendPlan(scan_from, prev_cand);
                            }
                            StreamDrainAction::None => {}
                        }
                        if st.fatal.is_some() {
                            break StreamPipeItem::Done;
                        }
                        // Priority 3: Replay / Resolve (RingFree handoff is at front!)
                        if let Some(job) = st.replay_queue.pop_front() {
                            break StreamPipeItem::Replay(job);
                        }
                        // Priority 4: Start next Pass-1 speculative chunk (respecting bounded `cap`)
                        let in_flight = st.commit_queue.len()
                            + st.replay_queue.len()
                            + st.write_map.len();
                        let n = st.starts.len() - 1;
                        if !st.member_done_dispatch
                            && !st.extending_plan
                            && st.next_p1_idx < n
                            && in_flight < cap
                        {
                            let idx = st.next_p1_idx;
                            st.next_p1_idx += 1;
                            let sbp = st.starts[idx];
                            let stop_bp = chunk_stop_bp(
                                &st.starts,
                                idx,
                                st.provisional_body_end,
                                st.bounded_by_candidate,
                            );
                            let rf = is_ringfree_chunk(
                                idx,
                                n,
                                t,
                                st.bounded_by_candidate,
                                mode,
                                false,
                            );
                            let mut slot = st.free_slots.pop().unwrap_or_else(W6Slot::new);
                            slot.reset(&mut st.slab_pool, rf);
                            st.commit_queue.push_back(StreamPendingCommit {
                                start_bp: sbp,
                                stop_bp,
                                done: None,
                            });
                            break StreamPipeItem::StartP1(sbp, stop_bp, rf, slot);
                        }
                        // Check termination: member finished + all queues & writes drained!
                        if st.member_finished
                            && st.commit_queue.is_empty()
                            && st.replay_queue.is_empty()
                            && st.write_map.is_empty()
                            && !st.writing
                            && st.next_write_seq == st.next_seq
                        {
                            break StreamPipeItem::Done;
                        }
                        st = cvar.wait(st).unwrap();
                    }
                };

                match item {
                    StreamPipeItem::Done => {
                        let mut st = state.lock().unwrap();
                        local_slabs.drain_into(&mut st.slab_pool);
                        cvar.notify_all();
                        break;
                    }
                    StreamPipeItem::StartP1(start_bp, stop_bp, is_rf, mut slot) => {
                        let res = if is_rf {
                            run_chunk_ringfree(padded, data_len, start_bp, stop_bp, &mut slot, false)
                        } else {
                            run_chunk_bridge_palette(
                                padded,
                                data_len,
                                start_bp,
                                stop_bp,
                                &mut slot,
                                &mut local_slabs,
                                enable_palette,
                                false,
                            )
                        };
                        let mut st = state.lock().unwrap();
                        if let Some(pc) =
                            st.commit_queue.iter_mut().find(|c| c.start_bp == start_bp && c.done.is_none())
                        {
                            pc.done = Some(res.map(|()| slot));
                        } else {
                            // Discarded because earlier chunk already finished member
                            slot.reset(&mut st.slab_pool, false);
                            st.free_slots.push(slot);
                        }
                        cvar.notify_all();
                    }
                    StreamPipeItem::ContinueFront(mut slot, stop_bp) => {
                        let start_bp = slot.end_bitpos;
                        let res = if slot.is_ringfree {
                            run_chunk_ringfree(padded, data_len, start_bp, stop_bp, &mut slot, true)
                        } else {
                            run_chunk_bridge_palette(
                                padded,
                                data_len,
                                start_bp,
                                stop_bp,
                                &mut slot,
                                &mut local_slabs,
                                enable_palette,
                                true,
                            )
                        };
                        let mut st = state.lock().unwrap();
                        st.continuing_front = false;
                        if let Some(front) = st.commit_queue.front_mut() {
                            front.done = Some(res.map(|()| slot));
                        }
                        cvar.notify_all();
                    }
                    StreamPipeItem::ExtendPlan(scan_from, prev_cand) => {
                        let ext = find_chunks_repaired_after(
                            padded,
                            scan_from,
                            prev_cand.saturating_add(1),
                            data_len,
                            cb,
                            t,
                            FinderConfig::default(),
                        );
                        let mut st = state.lock().unwrap();
                        let added = ext.starts.len().saturating_sub(1);
                        // Append new chunk starts (skipping sentinel)
                        let sentinel = st.starts.pop().unwrap_or((data_len as u64) * 8);
                        for &bp in &ext.starts[..added] {
                            if st.starts.last().map_or(true, |&last| bp > last) {
                                st.starts.push(bp);
                                st.chunks_found += 1;
                            }
                        }
                        st.starts.push(sentinel);
                        st.provisional_body_end = ext.provisional_body_end;
                        st.bounded_by_candidate = ext.bounded_by_candidate;
                        st.next_header_candidate = ext.next_header_candidate;
                        st.extending_plan = false;
                        cvar.notify_all();
                    }
                    StreamPipeItem::Replay(mut job) => {
                        let res = execute_stream_replay(&mut job, &state);
                        let mut st = state.lock().unwrap();
                        match res {
                            Ok((write_job, handoff_win)) => {
                                if let Some((nw, nh)) = handoff_win {
                                    st.prev_win = nw;
                                    st.cur_hist = nh;
                                    st.cur_win_ready = true;
                                }
                                st.write_map.insert(job.seq, write_job);
                            }
                            Err(e) => {
                                st.fatal = Some(e);
                            }
                        }
                        cvar.notify_all();
                    }
                    StreamPipeItem::Write(mut job) => {
                        let write_res = {
                            let mut w = writer_mtx.lock().unwrap();
                            execute_stream_write(&mut job, &mut sink_16k, &mut **w)
                        };
                        let mut st = state.lock().unwrap();
                        match write_res {
                            Ok(chunk_crc) => {
                                let rhs = crc32fast::Hasher::new_with_initial_len(
                                    chunk_crc,
                                    job.chunk_len as u64,
                                );
                                st.member_crc.combine(&rhs);
                                st.member_out_bytes += job.chunk_len as u64;
                            }
                            Err(e) => {
                                st.fatal = Some(e);
                            }
                        }
                        // Recycle buffers & slabs with ZERO `memset`!
                        for item in job.items.drain(..) {
                            match item {
                                WriteSegment::ResolvedBuf { buf, .. } => {
                                    if st.free_out_bufs.len() < cap * 2 {
                                        st.free_out_bufs.push(buf);
                                    }
                                }
                                WriteSegment::ResolvedSlab(s) | WriteSegment::DeferredSlab(s) => {
                                    st.slab_pool.release(s);
                                }
                            }
                        }
                        job.slot.reset(&mut st.slab_pool, false);
                        st.free_slots.push(job.slot);
                        st.next_write_seq += 1;
                        st.writing = false;
                        cvar.notify_all();
                    }
                }
            }
        };

        // Run Chunk 0 directly on calling thread while `(t - 1)` workers run Pass 1!
        let c0_ring_ref = &mut scratch.c0_ring;
        let c0_tables_ref = &mut scratch.c0_tables;
        if c0_ring_ref.len() < L4_RING_CAP {
            *c0_ring_ref = vec![0u8; L4_RING_CAP];
        }

        std::thread::scope(|sc| {
            for _ in 0..(t - 1) {
                sc.spawn(&worker_loop);
            }
            // Worker 0 decodes Chunk 0 (`DirectC0` L4 streaming ring -> `writer`)!
            let c0_res = {
                let mut w = writer_mtx.lock().unwrap();
                run_direct_c0_stream(
                    padded,
                    data_len,
                    (body as u64) * 8,
                    c0_stop_bp,
                    c0_tables_ref,
                    c0_ring_ref,
                    &mut **w,
                )
            };
            let mut c0_continue_loop = false;
            let mut c0_cur: Option<DirectC0Result> = None;
            {
                let mut st = state.lock().unwrap();
                match c0_res {
                    Err(e) => {
                        st.fatal = Some(e);
                        st.writing = false;
                        cvar.notify_all();
                    }
                    Ok(c0) => {
                        if c0.finished {
                            // Whole member finished inside Chunk 0!
                            st.member_crc =
                                crc32fast::Hasher::new_with_initial_len(c0.crc, c0.out_bytes as u64);
                            st.member_out_bytes = c0.out_bytes as u64;
                            st.member_end_bitpos = Some(c0.end_bitpos);
                            st.member_finished = true;
                            st.member_done_dispatch = true;
                            st.chunks_kept += 1;
                            while let Some(mut rem) = st.commit_queue.pop_front() {
                                if let Some(Ok(mut s)) = rem.done.take() {
                                    s.reset(&mut st.slab_pool, false);
                                    st.free_slots.push(s);
                                }
                            }
                            st.writing = false;
                            cvar.notify_all();
                        } else {
                            // Check if Chunk 0 stopped exactly at `starts[1]` (or needs FP continuation!)
                            let end_bp = c0.end_bitpos;
                            let mut matched = false;
                            while let Some(front) = st.commit_queue.front() {
                                if front.start_bp == end_bp {
                                    matched = true;
                                    break;
                                } else if front.start_bp < end_bp {
                                    let mut bad = st.commit_queue.pop_front().unwrap();
                                    st.fp_recoveries += 1;
                                    if let Some(Ok(mut s)) = bad.done.take() {
                                        s.reset(&mut st.slab_pool, false);
                                        st.free_slots.push(s);
                                    }
                                } else {
                                    break;
                                }
                            }
                            if !matched && st.commit_queue.is_empty() {
                                let n = st.starts.len() - 1;
                                while st.next_p1_idx < n && st.starts[st.next_p1_idx] < end_bp {
                                    st.next_p1_idx += 1;
                                    st.fp_recoveries += 1;
                                }
                                if st.next_p1_idx < n && st.starts[st.next_p1_idx] == end_bp {
                                    matched = true;
                                }
                            }
                            if matched {
                                st.member_crc = crc32fast::Hasher::new_with_initial_len(
                                    c0.crc,
                                    c0.out_bytes as u64,
                                );
                                st.member_out_bytes = c0.out_bytes as u64;
                                st.prev_win = c0.win;
                                st.cur_hist = c0.hist_len;
                                st.cur_win_ready = true;
                                st.chunks_kept += 1;
                                st.writing = false;
                                cvar.notify_all();
                            } else {
                                // Chunk 0 overshot/undershot FP Chunk 1: continue Chunk 0 directly!
                                c0_cur = Some(c0);
                                c0_continue_loop = true;
                            }
                        }
                    }
                }
            }

            if c0_continue_loop {
                // Rare FP right at Chunk 1: finish continuing Chunk 0 directly until it matches
                // a valid chunk boundary or finishes the member!
                let mut c0 = c0_cur.unwrap();
                loop {
                    let next_stop = {
                        let mut st = state.lock().unwrap();
                        let end_bp = c0.end_bitpos;
                        let mut target = None;
                        while let Some(front) = st.commit_queue.front() {
                            if front.start_bp == end_bp {
                                target = Some(0u64); // exact match!
                                break;
                            } else if front.start_bp < end_bp {
                                let mut bad = st.commit_queue.pop_front().unwrap();
                                st.fp_recoveries += 1;
                                if let Some(Ok(mut s)) = bad.done.take() {
                                    s.reset(&mut st.slab_pool, false);
                                    st.free_slots.push(s);
                                }
                            } else {
                                target = Some(front.start_bp);
                                break;
                            }
                        }
                        if target.is_none() {
                            let n = st.starts.len() - 1;
                            while st.next_p1_idx < n && st.starts[st.next_p1_idx] < end_bp {
                                st.next_p1_idx += 1;
                                st.fp_recoveries += 1;
                            }
                            if st.next_p1_idx < n {
                                if st.starts[st.next_p1_idx] == end_bp {
                                    target = Some(0u64);
                                } else {
                                    target = Some(st.starts[st.next_p1_idx]);
                                }
                            } else {
                                target = Some(u64::MAX);
                            }
                        }
                        target.unwrap()
                    };

                    if next_stop == 0 {
                        let mut st = state.lock().unwrap();
                        st.member_crc = crc32fast::Hasher::new_with_initial_len(
                            c0.crc,
                            c0.out_bytes as u64,
                        );
                        st.member_out_bytes = c0.out_bytes as u64;
                        st.prev_win = c0.win;
                        st.cur_hist = c0.hist_len;
                        st.cur_win_ready = true;
                        st.chunks_kept += 1;
                        st.writing = false;
                        cvar.notify_all();
                        break;
                    }

                    // Continue Chunk 0 from `c0.end_bitpos` using `c0.win` as initial history!
                    let cont_res = {
                        let mut w = writer_mtx.lock().unwrap();
                        continue_direct_c0_stream(
                            padded,
                            data_len,
                            &mut c0,
                            next_stop,
                            c0_tables_ref,
                            c0_ring_ref,
                            &mut **w,
                        )
                    };
                    match cont_res {
                        Err(e) => {
                            let mut st = state.lock().unwrap();
                            st.fatal = Some(e);
                            st.writing = false;
                            cvar.notify_all();
                            break;
                        }
                        Ok(()) => {
                            if c0.finished {
                                let mut st = state.lock().unwrap();
                                st.member_crc = crc32fast::Hasher::new_with_initial_len(
                                    c0.crc,
                                    c0.out_bytes as u64,
                                );
                                st.member_out_bytes = c0.out_bytes as u64;
                                st.member_end_bitpos = Some(c0.end_bitpos);
                                st.member_finished = true;
                                st.member_done_dispatch = true;
                                st.chunks_kept += 1;
                                while let Some(mut rem) = st.commit_queue.pop_front() {
                                    if let Some(Ok(mut s)) = rem.done.take() {
                                        s.reset(&mut st.slab_pool, false);
                                        st.free_slots.push(s);
                                    }
                                }
                                st.writing = false;
                                cvar.notify_all();
                                break;
                            }
                        }
                    }
                }
            }

            // Worker 0 now joins the shared worker pool!
            worker_loop();
        });

        let mut st = state.into_inner().unwrap();
        scratch.free_slots = std::mem::take(&mut st.free_slots);
        scratch.free_out_bufs = std::mem::take(&mut st.free_out_bufs);
        scratch.slab_pool = std::mem::take(&mut st.slab_pool);

        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bp = st.member_end_bitpos.ok_or("truncated deflate stream")?;
        let final_crc = st.member_crc.finalize();
        let trailer = verify_deflate_end_bounded(end_bp, body, data_len)?;
        let next_off = verify_trailer_bounded(
            &padded[..data_len],
            trailer,
            data_len,
            final_crc,
            st.member_out_bytes as u32,
        )?;

        stats.members += 1;
        stats.chunks_found += st.chunks_found;
        stats.chunks_kept += st.chunks_kept;
        stats.fp_recoveries += st.fp_recoveries;
        stats.direct_c0_chunks += 1;
        stats.ringfree_chunks += st.ringfree_chunks;
        stats.palette_chunks += st.palette_chunks;
        stats.concrete_chunks += st.concrete_chunks;
        stats.palette_bytes += st.palette_bytes;
        stats.concrete_bytes += st.concrete_bytes;
        stats.tok_bytes += st.tok_bytes;
        stats.collisions += st.collisions;
        stats.bailouts += st.bailouts;
        stats.remaps += st.remaps;
        stats.out_bytes += st.member_out_bytes;
        stats.crc32_last = final_crc;
        member_off = next_off;
    }

    Ok(stats)
}

fn record_slot_stats(st: &mut StreamShared, slot: &W6Slot) {
    if slot.is_ringfree {
        st.ringfree_chunks += 1;
    }
    if slot.entered_palette {
        st.palette_chunks += 1;
    }
    if slot.entered_concrete {
        st.concrete_chunks += 1;
    }
    st.palette_bytes += slot.palette_bytes;
    st.concrete_bytes += slot.concrete_bytes;
    st.tok_bytes += slot.token_bytes_emitted;
    st.collisions += slot.collisions;
    st.bailouts += slot.bailouts;
    st.remaps += slot.remaps;
}

/// Continue Chunk 0 in `stream` mode (preserving `prev.win` history across FP continuation).
fn continue_direct_c0_stream<W: Write>(
    inp: &[u8],
    raw_end: usize,
    prev: &mut DirectC0Result,
    stop_bp: u64,
    tables: &mut W6Tables,
    ring_buf: &mut [u8],
    writer: &mut W,
) -> Result<(), Err> {
    use crate::w6::decoder::{body_clean_slice, BodyExit, L4_RING_END};
    let hist = prev.hist_len;
    if hist > 0 {
        ring_buf[..hist].copy_from_slice(&prev.win[WINDOW - hist..WINDOW]);
    }
    let mut o = hist;
    let mut flushed = hist;
    let mut added = 0usize;
    let mut crc = crc32fast::Hasher::new_with_initial_len(prev.crc, prev.out_bytes as u64);
    let mut b = crate::w6::tables::Bits::at(inp, raw_end, prev.end_bitpos)?;

    macro_rules! flush_ring {
        ($final_flush:expr) => {{
            #[allow(unused_assignments)]
            if $final_flush {
                if o > flushed {
                    let s = &ring_buf[flushed..o];
                    crc.update(s);
                    writer.write_all(s).map_err(|_| "write failed")?;
                    flushed = o;
                }
            } else if o > WINDOW {
                let keep_start = o - WINDOW;
                if keep_start > flushed {
                    let s = &ring_buf[flushed..keep_start];
                    crc.update(s);
                    writer.write_all(s).map_err(|_| "write failed")?;
                }
                ring_buf.copy_within(keep_start..o, 0);
                o = WINDOW;
                flushed = flushed.saturating_sub(keep_start);
            }
        }};
    }

    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        prev.blocks += 1;
        if btype == 0 {
            b.align();
            let len = b.take(16)? as u16;
            let nlen = b.take(16)? as u16;
            if len != !nlen {
                return Err("stored length mismatch");
            }
            let n = len as usize;
            let start = (b.bitpos() / 8) as usize;
            let end = start.checked_add(n).ok_or("input overrun")?;
            if end > raw_end || end > inp.len() {
                return Err("input overrun");
            }
            let mut src = &inp[start..end];
            b.pos = end;
            b.bb = 0;
            b.bc = 0;
            added += src.len();
            while !src.is_empty() {
                if o >= L4_RING_END {
                    flush_ring!(false);
                }
                let space = (L4_RING_END - o).max(1);
                let take = src.len().min(space);
                ring_buf[o..o + take].copy_from_slice(&src[..take]);
                o += take;
                src = &src[take..];
            }
        } else {
            tables.load_block(&mut b, btype, None)?;
            loop {
                let before = o;
                let (new_o, ex) =
                    body_clean_slice::<false>(tables, &mut b, &mut ring_buf[..L4_RING_CAP], o, 0)?;
                o = new_o;
                added += o - before;
                match ex {
                    BodyExit::Eob => break,
                    BodyExit::SlabFull => {
                        flush_ring!(false);
                    }
                    BodyExit::PalColl(_) => unreachable!(),
                }
            }
        }
        if bfinal != 0 {
            prev.finished = true;
            break;
        }
    }

    let new_total = prev.out_bytes + added;
    let new_hist = new_total.min(WINDOW);
    if new_hist > 0 {
        prev.win[WINDOW - new_hist..WINDOW].copy_from_slice(&ring_buf[o - new_hist..o]);
    }
    flush_ring!(true);
    prev.out_bytes = new_total;
    prev.hist_len = new_hist;
    prev.end_bitpos = b.bitpos();
    prev.crc = crc.finalize();
    Ok(())
}

/// Execute Pass-2 replay/resolution for a single speculative chunk in `stream` mode.
/// Handles arbitrary segment sequences `[Tokens, Slab*, PostBailoutTokens?, ConcreteSlab*]`
/// with exact window threading (`cur_win` tracks the concrete tail for any post-bailout `Tokens`
/// or `RingFreeTok` handoff, while all `k > 0` `PaletteSlab`s index strictly into `job.prev_win`!).
fn execute_stream_replay(
    job: &mut StreamReplayJob,
    state: &Mutex<StreamShared>,
) -> Result<(StreamWriteJob, Option<(Box<[u8; WINDOW]>, usize)>), Err> {
    let chunk_in_win = &job.prev_win;
    let chunk_in_hist = job.hist_len;

    // Rolling concrete window needed if there is a post-bailout `Tokens` segment OR a `RingFreeTok` handoff.
    let need_rolling_win = job.is_ringfree_handoff || job.slot.bailouts > 0;
    let mut roll_win: Box<[u8; WINDOW]> = if need_rolling_win {
        job.prev_win.clone()
    } else {
        vec![0u8; WINDOW].try_into().unwrap()
    };
    let mut roll_hist = chunk_in_hist;

    let mut items = Vec::with_capacity(job.slot.segments.len());
    let mut any_deferred = false;
    let mut combined_crc = 0u32;
    let mut combined_len = 0usize;

    let segs = std::mem::take(&mut job.slot.segments);
    for (seg_idx, seg) in segs.into_iter().enumerate() {
        match seg {
            ChunkSegment::Tokens(tok) => {
                let out_len = tok.out_len;
                let mut out_buf = {
                    let mut st = state.lock().unwrap();
                    st.free_out_bufs.pop().unwrap_or_default()
                };
                ensure_out_buf_no_memset(&mut out_buf, out_len + LIN_OUT_MARGIN);
                let (win_ref, hist_val) = if seg_idx == 0 {
                    (&**chunk_in_win, chunk_in_hist)
                } else {
                    (&*roll_win, roll_hist)
                };
                let scrc = replay_tokens_crc(&tok, win_ref, hist_val, &mut out_buf[..out_len + LIN_OUT_MARGIN])?;
                if need_rolling_win {
                    roll_hist = advance_window(&mut roll_win, roll_hist, &out_buf[..out_len]);
                }
                combined_crc = combine_crc(combined_crc, combined_len, scrc, out_len);
                combined_len += out_len;
                items.push(WriteSegment::ResolvedBuf {
                    buf: out_buf,
                    len: out_len,
                });
            }
            ChunkSegment::Slab(mut slab) => {
                let slen = slab.len;
                if slab.k == 0 {
                    let scrc = slab.concrete_crc;
                    if need_rolling_win {
                        roll_hist = advance_window(&mut roll_win, roll_hist, slab.payload());
                    }
                    combined_crc = combine_crc(combined_crc, combined_len, scrc, slen);
                    combined_len += slen;
                    items.push(WriteSegment::ResolvedSlab(slab));
                } else if job.defer_k8_to_sink && !need_rolling_win && slab.k <= 8 {
                    // Zero-writeback L1-sink deferral (validated at `t >= 6`, `k <= 8`)
                    any_deferred = true;
                    combined_len += slen;
                    items.push(WriteSegment::DeferredSlab(slab));
                } else {
                    let scrc = resolve_slab_inplace_crc(&mut slab, chunk_in_win, chunk_in_hist)?;
                    if need_rolling_win {
                        roll_hist = advance_window(&mut roll_win, roll_hist, slab.payload());
                    }
                    combined_crc = combine_crc(combined_crc, combined_len, scrc, slen);
                    combined_len += slen;
                    items.push(WriteSegment::ResolvedSlab(slab));
                }
            }
        }
    }

    let handoff = if job.is_ringfree_handoff {
        Some((roll_win, roll_hist))
    } else {
        None
    };

    let slot_out = std::mem::replace(&mut job.slot, W6Slot::new());
    let pw = if any_deferred {
        job.prev_win.clone()
    } else {
        vec![0u8; WINDOW].try_into().unwrap()
    };

    Ok((
        StreamWriteJob {
            items,
            slot: slot_out,
            prev_win: pw,
            hist_len: chunk_in_hist,
            chunk_len: combined_len,
            precomputed_crc: if any_deferred {
                None
            } else {
                Some(combined_crc)
            },
        },
        handoff,
    ))
}

fn execute_stream_write<W: Write>(
    job: &mut StreamWriteJob,
    sink_16k: &mut [u8; STRIPE_16K],
    writer: &mut W,
) -> Result<u32, Err> {
    if let Some(crc) = job.precomputed_crc {
        for seg in &job.items {
            match seg {
                WriteSegment::ResolvedBuf { buf, len } => {
                    if *len > 0 {
                        writer.write_all(&buf[..*len]).map_err(|_| "write failed")?;
                    }
                }
                WriteSegment::ResolvedSlab(s) => {
                    if s.len > 0 {
                        writer.write_all(s.payload()).map_err(|_| "write failed")?;
                    }
                }
                WriteSegment::DeferredSlab(_) => unreachable!(),
            }
        }
        return Ok(crc);
    }

    // Mix of resolved + deferred L1-sink slabs: compute exact combined CRC while streaming!
    let mut crc = 0u32;
    let mut acc_len = 0usize;
    for seg in &job.items {
        match seg {
            WriteSegment::ResolvedBuf { buf, len } => {
                if *len > 0 {
                    let s = &buf[..*len];
                    let sc = crc32fast::hash(s);
                    writer.write_all(s).map_err(|_| "write failed")?;
                    crc = combine_crc(crc, acc_len, sc, *len);
                    acc_len += *len;
                }
            }
            WriteSegment::ResolvedSlab(s) => {
                if s.len > 0 {
                    let sc = if s.k == 0 {
                        s.concrete_crc
                    } else {
                        crc32fast::hash(s.payload())
                    };
                    writer.write_all(s.payload()).map_err(|_| "write failed")?;
                    crc = combine_crc(crc, acc_len, sc, s.len);
                    acc_len += s.len;
                }
            }
            WriteSegment::DeferredSlab(s) => {
                let sc = resolve_slab_to_sink_crc(
                    s,
                    &job.prev_win,
                    job.hist_len,
                    sink_16k,
                    writer,
                )?;
                crc = combine_crc(crc, acc_len, sc, s.len);
                acc_len += s.len;
            }
        }
    }
    Ok(crc)
}

// (SlabPool warm transfer handled directly via SlabPool::take_up_to / drain_into.)

// =========================================================================
// FRESH CONTIGUOUS OUTPUT PIPELINE (`decode_fresh_w6` — ZERO `F9` DOUBLE-WRITE!)
// =========================================================================

pub fn decode_fresh_w6(
    data: &[u8],
    chunk_bytes: usize,
    threads: usize,
    mode: W6Mode,
) -> Result<(Vec<u8>, W6Stats), Err> {
    let data_len = data.len();
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let t = threads.max(1);
    let cb = chunk_bytes.max(65_536);

    if t == 1 || (t == 2 && data_len < BYPASS_2T_BYTES) || (t >= 3 && data_len < cb * 2) {
        let (out, members, crc) = decode_fresh_direct(data)?;
        let out_b = out.len() as u64;
        return Ok((
            out,
            W6Stats {
                members,
                chunks_found: members,
                chunks_kept: members,
                direct_c0_chunks: members,
                out_bytes: out_b,
                crc32_last: crc,
                ..Default::default()
            },
        ));
    }

    let padded = pad_input(data);
    decode_fresh_padded_w6(&padded, data_len, cb, t, mode)
}

pub fn decode_fresh_padded_w6(
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    mode: W6Mode,
) -> Result<(Vec<u8>, W6Stats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let t = threads.max(1);
    let cb = chunk_bytes.max(65_536);
    if t == 1 || (t == 2 && data_len < BYPASS_2T_BYTES) || (t >= 3 && data_len < cb * 2) {
        let (out, members, crc) = decode_fresh_prealloc_stats::<true>(padded, data_len)?;
        let out_b = out.len() as u64;
        return Ok((
            out,
            W6Stats {
                members,
                chunks_found: members,
                chunks_kept: members,
                direct_c0_chunks: members,
                out_bytes: out_b,
                crc32_last: crc,
                ..Default::default()
            },
        ));
    }

    let mut stats = W6Stats::default();
    let mut out: Vec<u8> = Vec::new();
    let mut member_off = 0usize;

    while member_off < data_len {
        let body = parse_header_bounded(padded, member_off, data_len)?;
        let member_rem = data_len - member_off;
        if member_rem < cb * 2 {
            let (tail_out, members, crc) = decode_fresh_direct(&padded[member_off..data_len])?;
            let added = tail_out.len() as u64;
            if out.is_empty() {
                out = tail_out;
            } else {
                out.extend_from_slice(&tail_out);
            }
            stats.members += members;
            stats.chunks_found += members;
            stats.chunks_kept += members;
            stats.direct_c0_chunks += members;
            stats.out_bytes += added;
            stats.crc32_last = crc;
            break;
        }

        let mut plan = find_chunks_repaired(
            padded,
            body,
            data_len,
            cb,
            t,
            FinderConfig::default(),
        );
        let n_chunks = plan.starts.len() - 1;
        let member_base = out.len();

        if n_chunks <= 1 {
            // Single-chunk member: decode directly into `out[member_base..]`!
            let mut tables = W6Tables::default();
            if out.is_empty() && !plan.bounded_by_candidate && data_len >= 8 {
                let isize_hint = u32::from_le_bytes(
                    padded[data_len - 4..data_len].try_into().unwrap(),
                ) as usize;
                let cap = isize_hint
                    .min((member_rem.saturating_mul(32)).max(64 * 1024))
                    .min(PREALLOC_MAX_BYTES);
                out = vec![0u8; cap + LIN_OUT_MARGIN];
            }
            let c0 = run_direct_c0_fresh(
                padded,
                data_len,
                (body as u64) * 8,
                u64::MAX,
                &mut tables,
                &mut out,
                member_base,
            )?;
            if !c0.finished {
                return Err("truncated deflate stream");
            }
            out.truncate(member_base + c0.out_bytes);
            let trailer = verify_deflate_end_bounded(c0.end_bitpos, body, data_len)?;
            let next_off = verify_trailer_bounded(
                &padded[..data_len],
                trailer,
                data_len,
                c0.crc,
                c0.out_bytes as u32,
            )?;
            stats.members += 1;
            stats.chunks_found += 1;
            stats.chunks_kept += 1;
            stats.direct_c0_chunks += 1;
            stats.out_bytes += c0.out_bytes as u64;
            stats.crc32_last = c0.crc;
            member_off = next_off;
            continue;
        }

        // Bomb-safe OS `calloc` upfront preallocation for single-member fast path!
        // Uses W5's proven `(gz * 32).max(64K)` cap (NEVER `inv5`'s 16 MiB floor!).
        if out.is_empty() && !plan.bounded_by_candidate && data_len >= 8 {
            let isize_hint = u32::from_le_bytes(
                padded[data_len - 4..data_len].try_into().unwrap(),
            ) as usize;
            let cap = isize_hint
                .min((member_rem.saturating_mul(32)).max(64 * 1024))
                .min(PREALLOC_MAX_BYTES);
            out = vec![0u8; cap + LIN_OUT_MARGIN];
        }

        if mode != W6Mode::SfTokOnly {
            let next_off = decode_fresh_member_palette_pipelined(
                padded,
                data_len,
                body,
                cb,
                t,
                mode,
                plan,
                member_base,
                &mut out,
                &mut stats,
            )?;
            member_off = next_off;
            continue;
        }

        // Phase 1 (`t` threads in parallel):
        // - Calling thread (Worker 0): `DirectC0-in-out` directly into `out[member_base..]`!
        // - Workers `1..t-1` (plus Worker 0 once Chunk 0 finishes!): speculative chunks `1..n_chunks`
        //   via `SF-TOK` (`RingFreeTok` vs `192 KiB` L2 `BridgePhi`).
        let c0_stop_bp = chunk_stop_bp(
            &plan.starts,
            0,
            plan.provisional_body_end,
            plan.bounded_by_candidate,
        );
        let spec_count = n_chunks - 1;
        let next_idx = AtomicUsize::new(0);
        let spec_results: Vec<Mutex<Option<Result<W6Slot, Err>>>> =
            (0..spec_count).map(|_| Mutex::new(None)).collect();
        let mut c0_tables = W6Tables::default();
        let mut c0_res: Option<Result<DirectC0Result, Err>> = None;

        std::thread::scope(|sc| {
            let run_spec = || loop {
                let j = next_idx.fetch_add(1, Ordering::Relaxed);
                if j >= spec_count {
                    break;
                }
                let idx = j + 1;
                let sbp = plan.starts[idx];
                let stop_bp = chunk_stop_bp(
                    &plan.starts,
                    idx,
                    plan.provisional_body_end,
                    plan.bounded_by_candidate,
                );
                let rf = is_ringfree_chunk(
                    idx,
                    n_chunks,
                    t,
                    plan.bounded_by_candidate,
                    mode,
                    true,
                );
                let mut slot = W6Slot::new();
                slot.is_ringfree = rf;
                slot.has_phi = !rf;
                let r = if rf {
                    run_chunk_ringfree(padded, data_len, sbp, stop_bp, &mut slot, false)
                } else {
                    run_chunk_bridge_fresh(padded, data_len, sbp, stop_bp, &mut slot, false)
                };
                *spec_results[j].lock().unwrap() = Some(r.map(|()| slot));
            };

            for _ in 0..(t - 1) {
                sc.spawn(run_spec);
            }
            // Worker 0 executes Chunk 0 (`DirectC0-in-out`) immediately!
            c0_res = Some(run_direct_c0_fresh(
                padded,
                data_len,
                (body as u64) * 8,
                c0_stop_bp,
                &mut c0_tables,
                &mut out,
                member_base,
            ));
            // Then Worker 0 helps finish any remaining Pass-1 speculative chunks!
            run_spec();
        });

        let mut c0 = c0_res.unwrap()?;
        let mut raw_slots: Vec<Option<Result<W6Slot, Err>>> = spec_results
            .into_iter()
            .map(|m| m.into_inner().unwrap())
            .collect();

        // Exact chaining & FP / ExtendPlan recovery!
        let mut kept_slots: Vec<W6Slot> = Vec::new();
        let mut cur_bp = c0.end_bitpos;
        let mut cur_finished = c0.finished;
        let mut fp_recoveries = 0usize;
        let mut chunks_found = n_chunks;
        let mut scan_j = 0usize;

        while !cur_finished {
            // Find next candidate with `start_bp >= cur_bp`
            while scan_j < raw_slots.len() && plan.starts[scan_j + 1] < cur_bp {
                raw_slots[scan_j] = None;
                scan_j += 1;
                fp_recoveries += 1;
            }
            if scan_j < raw_slots.len() && plan.starts[scan_j + 1] == cur_bp {
                // Exact chain certified!
                let mut slot = raw_slots[scan_j].take().unwrap()?;
                scan_j += 1;
                cur_bp = slot.end_bitpos;
                cur_finished = slot.finished;
                if !cur_finished {
                    // Check if next candidate aligns or if this slot needs continuation
                    while scan_j < raw_slots.len() && plan.starts[scan_j + 1] < cur_bp {
                        raw_slots[scan_j] = None;
                        scan_j += 1;
                        fp_recoveries += 1;
                    }
                    while !cur_finished
                        && (scan_j >= raw_slots.len() || plan.starts[scan_j + 1] != cur_bp)
                    {
                        if scan_j < raw_slots.len() {
                            let new_stop = plan.starts[scan_j + 1];
                            let sbp = slot.end_bitpos;
                            if slot.is_ringfree {
                                run_chunk_ringfree(padded, data_len, sbp, new_stop, &mut slot, true)?;
                            } else {
                                run_chunk_bridge_fresh(padded, data_len, sbp, new_stop, &mut slot, true)?;
                            }
                            cur_bp = slot.end_bitpos;
                            cur_finished = slot.finished;
                            while scan_j < raw_slots.len() && plan.starts[scan_j + 1] < cur_bp {
                                raw_slots[scan_j] = None;
                                scan_j += 1;
                                fp_recoveries += 1;
                            }
                        } else if plan.bounded_by_candidate {
                            // ExtendPlan past fake `1f 8b 08` candidate!
                            let prev_cand = plan
                                .next_header_candidate
                                .unwrap_or(plan.provisional_body_end);
                            let scan_from = ((cur_bp / 8) as usize).max(prev_cand);
                            let ext = find_chunks_repaired_after(
                                padded,
                                scan_from,
                                prev_cand.saturating_add(1),
                                data_len,
                                cb,
                                t,
                                FinderConfig::default(),
                            );
                            plan.bounded_by_candidate = ext.bounded_by_candidate;
                            plan.provisional_body_end = ext.provisional_body_end;
                            plan.next_header_candidate = ext.next_header_candidate;
                            let added = ext.starts.len().saturating_sub(1);
                            if added > 0 {
                                let sentinel = plan.starts.pop().unwrap();
                                let old_n = raw_slots.len();
                                for &bp in &ext.starts[..added] {
                                    if plan.starts.last().map_or(true, |&last| bp > last) {
                                        plan.starts.push(bp);
                                        raw_slots.push(None);
                                        chunks_found += 1;
                                    }
                                }
                                plan.starts.push(sentinel);
                                // Decode newly discovered extension chunks in parallel!
                                let new_count = raw_slots.len() - old_n;
                                let ext_next = AtomicUsize::new(0);
                                let ext_res: Vec<Mutex<Option<Result<W6Slot, Err>>>> =
                                    (0..new_count).map(|_| Mutex::new(None)).collect();
                                let total_n = plan.starts.len() - 1;
                                std::thread::scope(|sc| {
                                    let w = || loop {
                                        let k = ext_next.fetch_add(1, Ordering::Relaxed);
                                        if k >= new_count {
                                            break;
                                        }
                                        let idx = old_n + k + 1;
                                        let sbp = plan.starts[idx];
                                        let stop_bp = chunk_stop_bp(
                                            &plan.starts,
                                            idx,
                                            plan.provisional_body_end,
                                            plan.bounded_by_candidate,
                                        );
                                        let rf = is_ringfree_chunk(
                                            idx,
                                            total_n,
                                            t,
                                            plan.bounded_by_candidate,
                                            mode,
                                            true,
                                        );
                                        let mut s = W6Slot::new();
                                        s.is_ringfree = rf;
                                        s.has_phi = !rf;
                                        let r = if rf {
                                            run_chunk_ringfree(padded, data_len, sbp, stop_bp, &mut s, false)
                                        } else {
                                            run_chunk_bridge_fresh(padded, data_len, sbp, stop_bp, &mut s, false)
                                        };
                                        *ext_res[k].lock().unwrap() = Some(r.map(|()| s));
                                    };
                                    for _ in 0..(t - 1) {
                                        sc.spawn(w);
                                    }
                                    w();
                                });
                                for (k, m) in ext_res.into_iter().enumerate() {
                                    raw_slots[old_n + k] = m.into_inner().unwrap();
                                }
                            } else {
                                // No new chunks found; continue current slot to EOF
                                let sbp = slot.end_bitpos;
                                if slot.is_ringfree {
                                    run_chunk_ringfree(padded, data_len, sbp, u64::MAX, &mut slot, true)?;
                                } else {
                                    run_chunk_bridge_fresh(padded, data_len, sbp, u64::MAX, &mut slot, true)?;
                                }
                                cur_bp = slot.end_bitpos;
                                cur_finished = slot.finished;
                                if !cur_finished {
                                    return Err("truncated deflate stream");
                                }
                            }
                        } else {
                            let sbp = slot.end_bitpos;
                            if slot.is_ringfree {
                                run_chunk_ringfree(padded, data_len, sbp, u64::MAX, &mut slot, true)?;
                            } else {
                                run_chunk_bridge_fresh(padded, data_len, sbp, u64::MAX, &mut slot, true)?;
                            }
                            cur_bp = slot.end_bitpos;
                            cur_finished = slot.finished;
                            if !cur_finished {
                                return Err("truncated deflate stream");
                            }
                        }
                    }
                }
                slot.seal_for_commit();
                kept_slots.push(slot);
            } else {
                // Chunk 0 didn't align with next candidate (FP right after Chunk 0) -> continue Chunk 0 directly in `out`!
                let new_stop = if scan_j < raw_slots.len() {
                    plan.starts[scan_j + 1]
                } else {
                    u64::MAX
                };
                continue_direct_c0_fresh(
                    padded,
                    data_len,
                    &mut c0,
                    new_stop,
                    &mut c0_tables,
                    &mut out,
                    member_base,
                )?;
                cur_bp = c0.end_bitpos;
                cur_finished = c0.finished;
                if !cur_finished && new_stop == u64::MAX {
                    return Err("truncated deflate stream");
                }
            }
        }

        // Exact final output size — ZERO copy of Chunk 0, ZERO `F9` double-write!
        let spec_total_out: usize = kept_slots.iter().map(|s| s.total_out).sum();
        let total_member_len = c0.out_bytes + spec_total_out;
        let final_len = member_base + total_member_len;
        if out.len() < final_len {
            out.resize(final_len, 0);
        } else {
            out.truncate(final_len);
        }

        // Phase 2 (`t` threads in parallel into disjoint `&mut out[off_k..off_k+len_k]` slices!):
        // Dependency-triggered wave worklist:
        // - Every `BridgePhi` chunk resolves `W_{k+1} = resolve_phi(Φ_k, W_k)` immediately on unlock
        //   and cascades to unlock `k+1`, so all `t` chunks `1..=t` start simultaneously in Wave 1!
        // - Every `RingFreeTok` chunk replays directly into its final `&mut [u8]` slice and hands
        //   `W_{k+1}` straight from its resolved slice tail to unlock Wave 2 (`t+1..=2t`)!
        let m = kept_slots.len();
        let mut chunk_crcs = vec![0u32; m];
        let mut chunk_lens = vec![0usize; m];
        let mut tok_bytes_sum = 0u64;
        let mut rf_count = 0usize;
        for (i, s) in kept_slots.iter().enumerate() {
            chunk_lens[i] = s.total_out;
            tok_bytes_sum += s.token_bytes_emitted;
            if s.is_ringfree {
                rf_count += 1;
            }
        }

        if m > 0 {
            let mut rem_slice = &mut out[member_base + c0.out_bytes..final_len];
            let mut slices: Vec<&mut [u8]> = Vec::with_capacity(m);
            for &len in &chunk_lens {
                let (head, tail) = rem_slice.split_at_mut(len);
                slices.push(head);
                rem_slice = tail;
            }

            struct FreshP2Job<'a> {
                idx: usize,
                tok: crate::w6::decoder::TokenStream,
                out_slice: &'a mut [u8],
                win: Box<[u8; WINDOW]>,
                hist_len: usize,
                is_rf_handoff: bool,
            }

            struct FreshP2State<'a> {
                pending_slots: Vec<Option<W6Slot>>,
                pending_slices: Vec<Option<&'a mut [u8]>>,
                ready: VecDeque<FreshP2Job<'a>>,
                done_count: usize,
                fatal: Option<Err>,
                crcs: Vec<u32>,
            }

            let pending_slots: Vec<Option<W6Slot>> = kept_slots.into_iter().map(Some).collect();
            let pending_slices: Vec<Option<&mut [u8]>> = slices.into_iter().map(Some).collect();

            let p2_state = Mutex::new(FreshP2State {
                pending_slots,
                pending_slices,
                ready: VecDeque::new(),
                done_count: 0,
                fatal: None,
                crcs: vec![0u32; m],
            });
            let p2_cvar = Condvar::new();

            // Helper: unlock `start_i` with `(win, hist_len)` and cascade through consecutive `BridgePhi` chunks!
            let unlock_from = |st: &mut FreshP2State<'_>,
                               mut i: usize,
                               mut cur_win: Box<[u8; WINDOW]>,
                               mut cur_hist: usize| {
                while i < m {
                    if st.fatal.is_some() {
                        return;
                    }
                    let mut slot = match st.pending_slots[i].take() {
                        Some(s) => s,
                        None => return,
                    };
                    let out_slice = st.pending_slices[i].take().unwrap();
                    let tok = match slot.segments.pop() {
                        Some(ChunkSegment::Tokens(tk)) => tk,
                        _ => crate::w6::decoder::TokenStream {
                            finalized: true,
                            ..Default::default()
                        },
                    };
                    let win_for_job = cur_win.clone();
                    let hist_for_job = cur_hist;
                    if slot.has_phi && i + 1 < m {
                        let mut next_win: Box<[u8; WINDOW]> =
                            vec![0u8; WINDOW].try_into().unwrap();
                        match resolve_phi_checked(
                            &slot.phi,
                            &cur_win,
                            cur_hist,
                            slot.total_out,
                            &mut next_win,
                        ) {
                            Ok(nh) => {
                                st.ready.push_back(FreshP2Job {
                                    idx: i,
                                    tok,
                                    out_slice,
                                    win: win_for_job,
                                    hist_len: hist_for_job,
                                    is_rf_handoff: false,
                                });
                                cur_win = next_win;
                                cur_hist = nh;
                                i += 1;
                            }
                            Err(e) => {
                                st.fatal = Some(e);
                                return;
                            }
                        }
                    } else {
                        let need_handoff = !slot.has_phi && i + 1 < m;
                        if need_handoff {
                            st.ready.push_front(FreshP2Job {
                                idx: i,
                                tok,
                                out_slice,
                                win: win_for_job,
                                hist_len: hist_for_job,
                                is_rf_handoff: true,
                            });
                        } else {
                            st.ready.push_back(FreshP2Job {
                                idx: i,
                                tok,
                                out_slice,
                                win: win_for_job,
                                hist_len: hist_for_job,
                                is_rf_handoff: false,
                            });
                        }
                        return;
                    }
                }
            };

            // Seed Wave 1 starting at Chunk 1 (`idx = 0` in `kept_slots`) from `c0.win`!
            {
                let mut st = p2_state.lock().unwrap();
                unlock_from(&mut st, 0, c0.win, c0.hist_len);
            }

            std::thread::scope(|sc| {
                let p2_worker = || loop {
                    let job = {
                        let mut st = p2_state.lock().unwrap();
                        loop {
                            if st.fatal.is_some() || st.done_count >= m {
                                break None;
                            }
                            if let Some(j) = st.ready.pop_front() {
                                break Some(j);
                            }
                            st = p2_cvar.wait(st).unwrap();
                        }
                    };
                    let Some(job) = job else {
                        break;
                    };
                    let r = replay_tokens_crc(&job.tok, &job.win, job.hist_len, job.out_slice);
                    let mut st = p2_state.lock().unwrap();
                    match r {
                        Ok(crc) => {
                            st.crcs[job.idx] = crc;
                            st.done_count += 1;
                            if job.is_rf_handoff {
                                let mut nw = job.win;
                                let nh = advance_window(&mut nw, job.hist_len, job.out_slice);
                                unlock_from(&mut st, job.idx + 1, nw, nh);
                            }
                        }
                        Err(e) => {
                            st.fatal = Some(e);
                        }
                    }
                    p2_cvar.notify_all();
                };

                let p2_threads = t.min(m);
                for _ in 0..p2_threads.saturating_sub(1) {
                    sc.spawn(p2_worker);
                }
                p2_worker();
            });

            let p2_final = p2_state.into_inner().unwrap();
            if let Some(e) = p2_final.fatal {
                return Err(e);
            }
            chunk_crcs = p2_final.crcs;
        }

        // Combine CRCs across Chunk 0 + all speculative chunks
        let mut member_crc = crc32fast::Hasher::new_with_initial_len(c0.crc, c0.out_bytes as u64);
        for i in 0..m {
            let rhs = crc32fast::Hasher::new_with_initial_len(chunk_crcs[i], chunk_lens[i] as u64);
            member_crc.combine(&rhs);
        }
        let final_crc = member_crc.finalize();
        let trailer = verify_deflate_end_bounded(cur_bp, body, data_len)?;
        let next_off = verify_trailer_bounded(
            &padded[..data_len],
            trailer,
            data_len,
            final_crc,
            total_member_len as u32,
        )?;

        stats.members += 1;
        stats.chunks_found += chunks_found;
        stats.chunks_kept += 1 + m;
        stats.fp_recoveries += fp_recoveries;
        stats.direct_c0_chunks += 1;
        stats.ringfree_chunks += rf_count;
        stats.tok_bytes += tok_bytes_sum;
        stats.out_bytes += total_member_len as u64;
        stats.crc32_last = final_crc;
        member_off = next_off;
    }

    Ok((out, stats))
}

/// Bounded-LLC Two-Scope `pipelined_t` `fresh` decoder (`#![forbid(unsafe_code)]`, zero `F9`
/// LLC eviction at ANY file size!):
/// - Scope 1 (`t` threads): Worker 0 decodes Chunk 0 (`DirectC0-in-out`) straight into `out[member_base..]`
///   while Workers `1..t-1` simultaneously decode the first `t - 1` speculative chunks via
///   Hardened `Palette-Direct` / `SF-TOK`.
/// - Scope 2 (`t` threads, bounded `cap = (t + 2).max(4)`): pipelines Pass 1 + parallel Pass 2
///   directly into disjoint `&mut out[O_k .. O_k + len_k]` slices (`split_at_mut`, zero `Write` lock,
///   L3-hot `512 KiB` slabs recycled immediately via `SlabPool` with zero `memset`, bomb-safe
///   overflow `Vec` fallback if actual output exceeds `ISIZE` prealloc).
#[allow(clippy::too_many_arguments)]
fn decode_fresh_member_palette_pipelined(
    padded: &[u8],
    data_len: usize,
    body: usize,
    cb: usize,
    t: usize,
    mode: W6Mode,
    mut plan: crate::base::repaired_finder::ChunkPlan,
    member_base: usize,
    out: &mut Vec<u8>,
    stats: &mut W6Stats,
) -> Result<usize, Err> {
    let n_init = plan.starts.len() - 1;
    let c0_stop_bp = chunk_stop_bp(
        &plan.starts,
        0,
        plan.provisional_body_end,
        plan.bounded_by_candidate,
    );
    let init_spec = (n_init - 1).min(t.saturating_sub(1));

    // ---- Scope 1: Chunk 0 (`DirectC0-in-out`) || first `t-1` speculative Pass-1 chunks ----
    let init_slots: Vec<Mutex<Option<Result<W6Slot, Err>>>> =
        (0..init_spec).map(|_| Mutex::new(None)).collect();
    let mut c0_tables = W6Tables::default();
    let mut c0_res: Option<Result<DirectC0Result, Err>> = None;

    std::thread::scope(|sc| {
        for j in 0..init_spec {
            let idx = j + 1;
            let sbp = plan.starts[idx];
            let stop_bp = chunk_stop_bp(
                &plan.starts,
                idx,
                plan.provisional_body_end,
                plan.bounded_by_candidate,
            );
            let rf = is_ringfree_chunk(idx, n_init, t, plan.bounded_by_candidate, mode, true);
            let slot_cell = &init_slots[j];
            sc.spawn(move || {
                let mut local_pool = SlabPool::default();
                let mut slot = W6Slot::new();
                slot.reset(&mut local_pool, rf);
                let r = if rf {
                    run_chunk_ringfree(padded, data_len, sbp, stop_bp, &mut slot, false)
                } else {
                    run_chunk_bridge_palette(
                        padded,
                        data_len,
                        sbp,
                        stop_bp,
                        &mut slot,
                        &mut local_pool,
                        true,
                        false,
                    )
                };
                *slot_cell.lock().unwrap() = Some(r.map(|()| slot));
            });
        }
        c0_res = Some(run_direct_c0_fresh(
            padded,
            data_len,
            (body as u64) * 8,
            c0_stop_bp,
            &mut c0_tables,
            out,
            member_base,
        ));
    });

    let mut c0 = c0_res.unwrap()?;
    let mut init_done: VecDeque<(u64, u64, Result<W6Slot, Err>)> = VecDeque::with_capacity(init_spec);
    for (j, m) in init_slots.into_iter().enumerate() {
        let idx = j + 1;
        let sbp = plan.starts[idx];
        let stop_bp = chunk_stop_bp(
            &plan.starts,
            idx,
            plan.provisional_body_end,
            plan.bounded_by_candidate,
        );
        init_done.push_back((sbp, stop_bp, m.into_inner().unwrap().unwrap()));
    }

    // Handle Chunk 0 finished early OR rare FP right at Chunk 1!
    let mut next_p1_idx = 1 + init_spec;
    let mut fp_recoveries = 0usize;
    let mut chunks_found = n_init;
    if !c0.finished {
        loop {
            let end_bp = c0.end_bitpos;
            let mut matched = false;
            while let Some((sbp, _, _)) = init_done.front() {
                if *sbp == end_bp {
                    matched = true;
                    break;
                } else if *sbp < end_bp {
                    init_done.pop_front();
                    fp_recoveries += 1;
                } else {
                    break;
                }
            }
            if !matched && init_done.is_empty() {
                let n = plan.starts.len() - 1;
                while next_p1_idx < n && plan.starts[next_p1_idx] < end_bp {
                    next_p1_idx += 1;
                    fp_recoveries += 1;
                }
                if next_p1_idx < n && plan.starts[next_p1_idx] == end_bp {
                    matched = true;
                }
            }
            if matched {
                break;
            }
            // Rare FP at Chunk 1: continue Chunk 0 directly in `out`!
            let next_stop = if let Some((sbp, _, _)) = init_done.front() {
                *sbp
            } else if next_p1_idx < plan.starts.len() - 1 {
                plan.starts[next_p1_idx]
            } else if plan.bounded_by_candidate {
                let prev_cand = plan.next_header_candidate.unwrap_or(plan.provisional_body_end);
                let scan_from = ((end_bp / 8) as usize).max(prev_cand);
                let ext = find_chunks_repaired_after(
                    padded,
                    scan_from,
                    prev_cand.saturating_add(1),
                    data_len,
                    cb,
                    t,
                    FinderConfig::default(),
                );
                plan.bounded_by_candidate = ext.bounded_by_candidate;
                plan.provisional_body_end = ext.provisional_body_end;
                plan.next_header_candidate = ext.next_header_candidate;
                let added = ext.starts.len().saturating_sub(1);
                if added > 0 {
                    let sentinel = plan.starts.pop().unwrap();
                    for &bp in &ext.starts[..added] {
                        if plan.starts.last().map_or(true, |&last| bp > last) {
                            plan.starts.push(bp);
                            chunks_found += 1;
                        }
                    }
                    plan.starts.push(sentinel);
                    if next_p1_idx < plan.starts.len() - 1 {
                        plan.starts[next_p1_idx]
                    } else {
                        u64::MAX
                    }
                } else {
                    u64::MAX
                }
            } else {
                u64::MAX
            };
            continue_direct_c0_fresh(
                padded,
                data_len,
                &mut c0,
                next_stop,
                &mut c0_tables,
                out,
                member_base,
            )?;
            if c0.finished {
                break;
            }
            if next_stop == u64::MAX {
                return Err("truncated deflate stream");
            }
        }
    }

    if c0.finished {
        out.truncate(member_base + c0.out_bytes);
        let trailer = verify_deflate_end_bounded(c0.end_bitpos, body, data_len)?;
        let next_off = verify_trailer_bounded(
            &padded[..data_len],
            trailer,
            data_len,
            c0.crc,
            c0.out_bytes as u32,
        )?;
        stats.members += 1;
        stats.chunks_found += chunks_found;
        stats.chunks_kept += 1;
        stats.fp_recoveries += fp_recoveries;
        stats.direct_c0_chunks += 1;
        stats.out_bytes += c0.out_bytes as u64;
        stats.crc32_last = c0.crc;
        return Ok(next_off);
    }

    // ---- Scope 2: Bounded-LLC `pipelined_t` Pass 1 + Parallel Pass 2 straight into `&mut out` ----
    let cap = (t + 2).max(4);
    let tail_start = member_base + c0.out_bytes;
    let tail_slice: &mut [u8] = if out.len() > tail_start {
        &mut out[tail_start..]
    } else {
        &mut []
    };

    struct FreshPending {
        start_bp: u64,
        stop_bp: u64,
        done: Option<Result<W6Slot, Err>>,
    }

    enum FreshDst<'a> {
        Direct(&'a mut [u8]),
        Overflow(Vec<u8>),
    }

    struct FreshPipeJob<'a> {
        seq: u64,
        slot: W6Slot,
        dst: FreshDst<'a>,
        prev_win: Box<[u8; WINDOW]>,
        hist_len: usize,
        is_ringfree_handoff: bool,
    }

    enum FreshPipeItem<'a> {
        ContinueFront(W6Slot, u64),
        ExtendPlan(usize, usize),
        Replay(FreshPipeJob<'a>),
        StartP1(u64, u64, bool, W6Slot),
        Done,
    }

    enum FreshDrainAction {
        None,
        ContinueFront(W6Slot, u64),
        ExtendPlan(usize, usize),
    }

    struct FreshPipeShared<'a> {
        starts: Vec<u64>,
        provisional_body_end: usize,
        bounded_by_candidate: bool,
        next_header_candidate: Option<usize>,
        chunks_found: usize,
        extending_plan: bool,
        next_p1_idx: usize,
        member_done_dispatch: bool,
        commit_queue: VecDeque<FreshPending>,
        continuing_front: bool,
        cur_win_ready: bool,
        next_seq: u64,
        prev_win: Box<[u8; WINDOW]>,
        cur_hist: usize,
        remaining_out: &'a mut [u8],
        direct_written: usize,
        overflow_started: bool,
        replay_queue: VecDeque<FreshPipeJob<'a>>,
        in_flight_replays: usize,
        chunk_crcs: BTreeMap<u64, (u32, usize)>,
        overflow_chunks: BTreeMap<u64, Vec<u8>>,
        free_slots: Vec<W6Slot>,
        slab_pool: SlabPool,
        member_end_bitpos: Option<u64>,
        member_finished: bool,
        fatal: Option<Err>,
        // Stats
        chunks_kept: usize,
        fp_recoveries: usize,
        ringfree_chunks: usize,
        palette_chunks: usize,
        concrete_chunks: usize,
        palette_bytes: u64,
        concrete_bytes: u64,
        tok_bytes: u64,
        collisions: u32,
        bailouts: u32,
        remaps: u32,
    }

    let mut init_cq = VecDeque::with_capacity(init_done.len() + cap);
    for (sbp, stop_bp, res) in init_done {
        init_cq.push_back(FreshPending {
            start_bp: sbp,
            stop_bp,
            done: Some(res),
        });
    }

    let state = Mutex::new(FreshPipeShared {
        starts: plan.starts,
        provisional_body_end: plan.provisional_body_end,
        bounded_by_candidate: plan.bounded_by_candidate,
        next_header_candidate: plan.next_header_candidate,
        chunks_found,
        extending_plan: false,
        next_p1_idx,
        member_done_dispatch: false,
        commit_queue: init_cq,
        continuing_front: false,
        cur_win_ready: true,
        next_seq: 0,
        prev_win: c0.win,
        cur_hist: c0.hist_len,
        remaining_out: tail_slice,
        direct_written: 0,
        overflow_started: false,
        replay_queue: VecDeque::new(),
        in_flight_replays: 0,
        chunk_crcs: BTreeMap::new(),
        overflow_chunks: BTreeMap::new(),
        free_slots: Vec::with_capacity(cap),
        slab_pool: SlabPool::default(),
        member_end_bitpos: None,
        member_finished: false,
        fatal: None,
        chunks_kept: 1,
        fp_recoveries,
        ringfree_chunks: 0,
        palette_chunks: 0,
        concrete_chunks: 0,
        palette_bytes: 0,
        concrete_bytes: 0,
        tok_bytes: 0,
        collisions: 0,
        bailouts: 0,
        remaps: 0,
    });
    let cvar = Condvar::new();

    impl<'a> FreshPipeShared<'a> {
        fn alloc_dst(&mut self, len: usize) -> FreshDst<'a> {
            if !self.overflow_started && self.remaining_out.len() >= len {
                let rem = std::mem::take(&mut self.remaining_out);
                let (head, tail) = rem.split_at_mut(len);
                self.remaining_out = tail;
                self.direct_written += len;
                FreshDst::Direct(head)
            } else {
                self.overflow_started = true;
                FreshDst::Overflow(vec![0u8; len])
            }
        }
    }

    let drain_commits = |st: &mut FreshPipeShared<'_>| -> FreshDrainAction {
        loop {
            if st.fatal.is_some()
                || st.member_finished
                || st.continuing_front
                || st.extending_plan
                || !st.cur_win_ready
            {
                return FreshDrainAction::None;
            }
            let ready = match st.commit_queue.front() {
                Some(pc) => pc.done.is_some(),
                None => false,
            };
            if !ready {
                return FreshDrainAction::None;
            }
            let mut pc = st.commit_queue.pop_front().unwrap();
            let slot = match pc.done.take().unwrap() {
                Ok(s) => s,
                Err(e) => {
                    st.fatal = Some(e);
                    return FreshDrainAction::None;
                }
            };

            let record_and_enqueue = |st: &mut FreshPipeShared<'_>, mut slot: W6Slot, is_final: bool| {
                slot.seal_for_commit();
                st.chunks_kept += 1;
                if slot.is_ringfree {
                    st.ringfree_chunks += 1;
                }
                if slot.entered_palette {
                    st.palette_chunks += 1;
                }
                if slot.entered_concrete {
                    st.concrete_chunks += 1;
                }
                st.palette_bytes += slot.palette_bytes;
                st.concrete_bytes += slot.concrete_bytes;
                st.tok_bytes += slot.token_bytes_emitted;
                st.collisions += slot.collisions;
                st.bailouts += slot.bailouts;
                st.remaps += slot.remaps;

                let seq = st.next_seq;
                st.next_seq += 1;
                let win_copy = st.prev_win.clone();
                let hist = st.cur_hist;
                let dst = st.alloc_dst(slot.total_out);
                if is_final {
                    st.member_end_bitpos = Some(slot.end_bitpos);
                    st.member_finished = true;
                    st.member_done_dispatch = true;
                    while let Some(mut rem) = st.commit_queue.pop_front() {
                        if let Some(Ok(mut s)) = rem.done.take() {
                            s.reset(&mut st.slab_pool, false);
                            st.free_slots.push(s);
                        }
                    }
                    st.replay_queue.push_back(FreshPipeJob {
                        seq,
                        slot,
                        dst,
                        prev_win: win_copy,
                        hist_len: hist,
                        is_ringfree_handoff: false,
                    });
                    return true;
                }
                if slot.has_phi {
                    let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
                    match resolve_phi_checked(
                        &slot.phi,
                        &st.prev_win,
                        hist,
                        slot.total_out,
                        &mut next_win,
                    ) {
                        Ok(nh) => {
                            st.prev_win = next_win;
                            st.cur_hist = nh;
                        }
                        Err(e) => {
                            st.fatal = Some(e);
                            return false;
                        }
                    }
                    st.replay_queue.push_back(FreshPipeJob {
                        seq,
                        slot,
                        dst,
                        prev_win: win_copy,
                        hist_len: hist,
                        is_ringfree_handoff: false,
                    });
                    true
                } else {
                    st.cur_win_ready = false;
                    st.replay_queue.push_front(FreshPipeJob {
                        seq,
                        slot,
                        dst,
                        prev_win: win_copy,
                        hist_len: hist,
                        is_ringfree_handoff: true,
                    });
                    false
                }
            };

            if slot.finished {
                record_and_enqueue(st, slot, true);
                return FreshDrainAction::None;
            }

            let end_bp = slot.end_bitpos;
            let mut matched_next = false;
            while let Some(next_pc) = st.commit_queue.front() {
                if next_pc.start_bp == end_bp {
                    matched_next = true;
                    break;
                } else if next_pc.start_bp < end_bp {
                    let mut bad = st.commit_queue.pop_front().unwrap();
                    st.fp_recoveries += 1;
                    if let Some(Ok(mut s)) = bad.done.take() {
                        s.reset(&mut st.slab_pool, false);
                        st.free_slots.push(s);
                    }
                } else {
                    let new_stop = next_pc.start_bp;
                    st.continuing_front = true;
                    st.commit_queue.push_front(FreshPending {
                        start_bp: pc.start_bp,
                        stop_bp: new_stop,
                        done: None,
                    });
                    return FreshDrainAction::ContinueFront(slot, new_stop);
                }
            }

            if matched_next {
                if !record_and_enqueue(st, slot, false) {
                    return FreshDrainAction::None;
                }
                continue;
            }

            let n = st.starts.len() - 1;
            if st.next_p1_idx < n {
                while st.next_p1_idx < n && st.starts[st.next_p1_idx] < end_bp {
                    st.next_p1_idx += 1;
                    st.fp_recoveries += 1;
                }
                if st.next_p1_idx < n && st.starts[st.next_p1_idx] == end_bp {
                    if !record_and_enqueue(st, slot, false) {
                        return FreshDrainAction::None;
                    }
                    continue;
                } else if st.next_p1_idx < n {
                    let new_stop = st.starts[st.next_p1_idx];
                    st.continuing_front = true;
                    st.commit_queue.push_front(FreshPending {
                        start_bp: pc.start_bp,
                        stop_bp: new_stop,
                        done: None,
                    });
                    return FreshDrainAction::ContinueFront(slot, new_stop);
                }
            }

            if st.bounded_by_candidate {
                let prev_cand = st.next_header_candidate.unwrap_or(st.provisional_body_end);
                let scan_from = ((end_bp / 8) as usize).max(prev_cand);
                st.bounded_by_candidate = false;
                st.extending_plan = true;
                st.commit_queue.push_front(FreshPending {
                    start_bp: pc.start_bp,
                    stop_bp: u64::MAX,
                    done: Some(Ok(slot)),
                });
                return FreshDrainAction::ExtendPlan(scan_from, prev_cand);
            } else {
                if pc.stop_bp == u64::MAX {
                    st.fatal = Some("truncated deflate stream");
                    return FreshDrainAction::None;
                }
                st.continuing_front = true;
                st.commit_queue.push_front(FreshPending {
                    start_bp: pc.start_bp,
                    stop_bp: u64::MAX,
                    done: None,
                });
                return FreshDrainAction::ContinueFront(slot, u64::MAX);
            }
        }
    };

    let worker_loop = || {
        let mut local_slabs = SlabPool::default();
        loop {
            let item = {
                let mut st = state.lock().unwrap();
                loop {
                    if st.fatal.is_some() {
                        break FreshPipeItem::Done;
                    }
                    match drain_commits(&mut st) {
                        FreshDrainAction::ContinueFront(slot, stop_bp) => {
                            break FreshPipeItem::ContinueFront(slot, stop_bp);
                        }
                        FreshDrainAction::ExtendPlan(scan_from, prev_cand) => {
                            break FreshPipeItem::ExtendPlan(scan_from, prev_cand);
                        }
                        FreshDrainAction::None => {}
                    }
                    if st.fatal.is_some() {
                        break FreshPipeItem::Done;
                    }
                    if let Some(job) = st.replay_queue.pop_front() {
                        st.in_flight_replays += 1;
                        break FreshPipeItem::Replay(job);
                    }
                    let in_flight =
                        st.commit_queue.len() + st.replay_queue.len() + st.in_flight_replays;
                    let n = st.starts.len() - 1;
                    if !st.member_done_dispatch
                        && !st.extending_plan
                        && st.next_p1_idx < n
                        && in_flight < cap
                    {
                        let idx = st.next_p1_idx;
                        st.next_p1_idx += 1;
                        let sbp = st.starts[idx];
                        let stop_bp = chunk_stop_bp(
                            &st.starts,
                            idx,
                            st.provisional_body_end,
                            st.bounded_by_candidate,
                        );
                        let rf = is_ringfree_chunk(
                            idx,
                            n,
                            t,
                            st.bounded_by_candidate,
                            mode,
                            true,
                        );
                        let mut slot = st.free_slots.pop().unwrap_or_else(W6Slot::new);
                        slot.reset(&mut st.slab_pool, rf);
                        st.slab_pool.take_up_to(&mut local_slabs, 8);
                        st.commit_queue.push_back(FreshPending {
                            start_bp: sbp,
                            stop_bp,
                            done: None,
                        });
                        break FreshPipeItem::StartP1(sbp, stop_bp, rf, slot);
                    }
                    if st.member_finished
                        && st.commit_queue.is_empty()
                        && st.replay_queue.is_empty()
                        && st.in_flight_replays == 0
                    {
                        break FreshPipeItem::Done;
                    }
                    st = cvar.wait(st).unwrap();
                }
            };

            match item {
                FreshPipeItem::Done => {
                    let mut st = state.lock().unwrap();
                    local_slabs.drain_into(&mut st.slab_pool);
                    cvar.notify_all();
                    break;
                }
                FreshPipeItem::StartP1(start_bp, stop_bp, is_rf, mut slot) => {
                    let res = if is_rf {
                        run_chunk_ringfree(padded, data_len, start_bp, stop_bp, &mut slot, false)
                    } else {
                        run_chunk_bridge_palette(
                            padded,
                            data_len,
                            start_bp,
                            stop_bp,
                            &mut slot,
                            &mut local_slabs,
                            true,
                            false,
                        )
                    };
                    let mut st = state.lock().unwrap();
                    if let Some(pc) = st
                        .commit_queue
                        .iter_mut()
                        .find(|c| c.start_bp == start_bp && c.done.is_none())
                    {
                        pc.done = Some(res.map(|()| slot));
                    } else {
                        slot.reset(&mut st.slab_pool, false);
                        st.free_slots.push(slot);
                    }
                    cvar.notify_all();
                }
                FreshPipeItem::ContinueFront(mut slot, stop_bp) => {
                    let start_bp = slot.end_bitpos;
                    let res = if slot.is_ringfree {
                        run_chunk_ringfree(padded, data_len, start_bp, stop_bp, &mut slot, true)
                    } else {
                        run_chunk_bridge_palette(
                            padded,
                            data_len,
                            start_bp,
                            stop_bp,
                            &mut slot,
                            &mut local_slabs,
                            true,
                            true,
                        )
                    };
                    let mut st = state.lock().unwrap();
                    st.continuing_front = false;
                    if let Some(front) = st.commit_queue.front_mut() {
                        front.done = Some(res.map(|()| slot));
                    }
                    cvar.notify_all();
                }
                FreshPipeItem::ExtendPlan(scan_from, prev_cand) => {
                    let ext = find_chunks_repaired_after(
                        padded,
                        scan_from,
                        prev_cand.saturating_add(1),
                        data_len,
                        cb,
                        t,
                        FinderConfig::default(),
                    );
                    let mut st = state.lock().unwrap();
                    let added = ext.starts.len().saturating_sub(1);
                    let sentinel = st.starts.pop().unwrap_or((data_len as u64) * 8);
                    for &bp in &ext.starts[..added] {
                        if st.starts.last().map_or(true, |&last| bp > last) {
                            st.starts.push(bp);
                            st.chunks_found += 1;
                        }
                    }
                    st.starts.push(sentinel);
                    st.provisional_body_end = ext.provisional_body_end;
                    st.bounded_by_candidate = ext.bounded_by_candidate;
                    st.next_header_candidate = ext.next_header_candidate;
                    st.extending_plan = false;
                    cvar.notify_all();
                }
                FreshPipeItem::Replay(mut job) => {
                    let dst_slice: &mut [u8] = match &mut job.dst {
                        FreshDst::Direct(s) => s,
                        FreshDst::Overflow(v) => v.as_mut_slice(),
                    };
                    let res = execute_fresh_palette_replay(
                        &mut job.slot,
                        &job.prev_win,
                        job.hist_len,
                        job.is_ringfree_handoff,
                        dst_slice,
                    );
                    // Recycle slabs immediately into local pool (zero `memset`!)
                    let mut slot = job.slot;
                    slot.reset(&mut local_slabs, false);
                    let mut st = state.lock().unwrap();
                    st.in_flight_replays -= 1;
                    match res {
                        Ok((crc, clen, handoff)) => {
                            if let Some((nw, nh)) = handoff {
                                st.prev_win = nw;
                                st.cur_hist = nh;
                                st.cur_win_ready = true;
                            }
                            st.chunk_crcs.insert(job.seq, (crc, clen));
                            if let FreshDst::Overflow(v) = job.dst {
                                st.overflow_chunks.insert(job.seq, v);
                            }
                        }
                        Err(e) => {
                            st.fatal = Some(e);
                        }
                    }
                    st.free_slots.push(slot);
                    local_slabs.drain_into(&mut st.slab_pool);
                    cvar.notify_all();
                }
            }
        }
    };

    std::thread::scope(|sc| {
        for _ in 0..(t - 1) {
            sc.spawn(&worker_loop);
        }
        worker_loop();
    });

    let st = state.into_inner().unwrap();
    let fatal = st.fatal;
    let end_bp_opt = st.member_end_bitpos;
    let direct_written = st.direct_written;
    let overflow_chunks = st.overflow_chunks;
    let chunk_crcs = st.chunk_crcs;
    let st_chunks_found = st.chunks_found;
    let st_chunks_kept = st.chunks_kept;
    let st_fp_recoveries = st.fp_recoveries;
    let st_ringfree_chunks = st.ringfree_chunks;
    let st_palette_chunks = st.palette_chunks;
    let st_concrete_chunks = st.concrete_chunks;
    let st_palette_bytes = st.palette_bytes;
    let st_concrete_bytes = st.concrete_bytes;
    let st_tok_bytes = st.tok_bytes;
    let st_collisions = st.collisions;
    let st_bailouts = st.bailouts;
    let st_remaps = st.remaps;
    let _ = st.remaining_out;
    drop(st.replay_queue);

    if let Some(e) = fatal {
        return Err(e);
    }
    let end_bp = end_bp_opt.ok_or("truncated deflate stream")?;
    let direct_end = tail_start + direct_written;
    out.truncate(direct_end);
    for (_, v) in overflow_chunks {
        out.extend_from_slice(&v);
    }

    let mut member_crc = crc32fast::Hasher::new_with_initial_len(c0.crc, c0.out_bytes as u64);
    let mut total_member_len = c0.out_bytes;
    for (_, (ccrc, clen)) in chunk_crcs {
        let rhs = crc32fast::Hasher::new_with_initial_len(ccrc, clen as u64);
        member_crc.combine(&rhs);
        total_member_len += clen;
    }
    let final_crc = member_crc.finalize();
    let trailer = verify_deflate_end_bounded(end_bp, body, data_len)?;
    let next_off = verify_trailer_bounded(
        &padded[..data_len],
        trailer,
        data_len,
        final_crc,
        total_member_len as u32,
    )?;

    stats.members += 1;
    stats.chunks_found += st_chunks_found;
    stats.chunks_kept += st_chunks_kept;
    stats.fp_recoveries += st_fp_recoveries;
    stats.direct_c0_chunks += 1;
    stats.ringfree_chunks += st_ringfree_chunks;
    stats.palette_chunks += st_palette_chunks;
    stats.concrete_chunks += st_concrete_chunks;
    stats.palette_bytes += st_palette_bytes;
    stats.concrete_bytes += st_concrete_bytes;
    stats.tok_bytes += st_tok_bytes;
    stats.collisions += st_collisions;
    stats.bailouts += st_bailouts;
    stats.remaps += st_remaps;
    stats.out_bytes += total_member_len as u64;
    stats.crc32_last = final_crc;
    Ok(next_off)
}

/// Resolve all segments of a speculative `fresh` chunk directly into its disjoint `dst_slice`,
/// returning `(combined_crc, total_len, optional_ringfree_handoff_window)`.
fn execute_fresh_palette_replay(
    slot: &mut W6Slot,
    chunk_in_win: &[u8; WINDOW],
    chunk_in_hist: usize,
    is_ringfree_handoff: bool,
    dst_slice: &mut [u8],
) -> Result<(u32, usize, Option<(Box<[u8; WINDOW]>, usize)>), Err> {
    let need_roll = is_ringfree_handoff || slot.bailouts > 0;
    let mut roll_win: Box<[u8; WINDOW]> = if need_roll {
        Box::new(*chunk_in_win)
    } else {
        vec![0u8; WINDOW].try_into().unwrap()
    };
    let mut roll_hist = chunk_in_hist;

    let mut off = 0usize;
    let mut combined_crc = 0u32;
    let segs = std::mem::take(&mut slot.segments);
    let mut recycled = Vec::with_capacity(segs.len());
    for (seg_idx, seg) in segs.into_iter().enumerate() {
        match seg {
            ChunkSegment::Tokens(tok) => {
                let n = tok.out_len;
                let (wref, hval) = if seg_idx == 0 {
                    (chunk_in_win, chunk_in_hist)
                } else {
                    (&*roll_win, roll_hist)
                };
                // Give `replay_tokens_crc` full remaining slice headroom if followed by a slab!
                let scrc = replay_tokens_crc(&tok, wref, hval, &mut dst_slice[off..])?;
                if need_roll {
                    roll_hist = advance_window(&mut roll_win, roll_hist, &dst_slice[off..off + n]);
                }
                combined_crc = combine_crc(combined_crc, off, scrc, n);
                off += n;
            }
            ChunkSegment::Slab(slab) => {
                let n = slab.len;
                let scrc = resolve_slab_to_dst_slice_crc(
                    &slab,
                    chunk_in_win,
                    chunk_in_hist,
                    &mut dst_slice[off..off + n],
                )?;
                if need_roll {
                    roll_hist = advance_window(&mut roll_win, roll_hist, &dst_slice[off..off + n]);
                }
                combined_crc = combine_crc(combined_crc, off, scrc, n);
                off += n;
                recycled.push(ChunkSegment::Slab(slab));
            }
        }
    }
    slot.segments = recycled;
    let handoff = if is_ringfree_handoff {
        Some((roll_win, roll_hist))
    } else {
        None
    };
    Ok((combined_crc, off, handoff))
}
