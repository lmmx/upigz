//! Wave 6 High-Thread `fresh` Contiguous Decoder (`W6-M6b` & `W6-M7`).
//!
//! Eliminates W5 `decode_fresh_w5` overhead:
//! - Single flat `windows: Vec<u8>` buffer instead of `n` separate `Box<[u8; 32768]>` allocs.
//! - Single `AtomicUsize` work index / `Mutex<VecDeque<...>>` instead of per-chunk `Mutex<&mut Option<...>>`.
//! - LPT descending dispatch (`W6-M6b`): Pass 1 sorted by compressed chunk span, Pass 2 sorted by `out_len`.
//! - Single `std::thread::scope` per phase, capped strictly to `threads.min(n)`.
//! - Exact `W6-M1` 192 KiB `RingLinear` and `W6-M4` SWAR finder.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use crate::dispatch::ChunkPolicy;
use crate::fast_tables::Err;
use crate::pipeline::W6RunStats;
use crate::swar_finder::{find_chunks_swar, find_chunks_swar_after};
use crate::tokens::{
    replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_w5_candidate::repairs::repaired_finder::{
    find_chunks_repaired, find_chunks_repaired_after, ChunkPlan, FinderConfig,
};
use upigz_w5_candidate::repairs::repaired_gzip::{
    parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded,
};

#[derive(Clone, Copy, Debug)]
pub struct W6FreshConfig {
    pub rewind: RewindSize,
    pub swar_finder: bool,
    pub dyn_budget_bytes: usize,
    pub lpt_order: bool,
    pub flat_windows: bool,
    pub chunk_policy: ChunkPolicy,
}

impl W6FreshConfig {
    pub const fn composed_cp1() -> Self {
        Self {
            rewind: RewindSize::R192K,
            swar_finder: true,
            dyn_budget_bytes: 16 * 1024,
            lpt_order: true,
            flat_windows: true,
            chunk_policy: ChunkPolicy::AdaptiveW6,
        }
    }

    pub const fn m6b_only() -> Self {
        Self {
            rewind: RewindSize::R192K,
            swar_finder: false,
            dyn_budget_bytes: 16 * 1024,
            lpt_order: true,
            flat_windows: false,
            chunk_policy: ChunkPolicy::FixedCaller,
        }
    }

    pub const fn m7_only() -> Self {
        Self {
            rewind: RewindSize::R192K,
            swar_finder: true,
            dyn_budget_bytes: 16 * 1024,
            lpt_order: true,
            flat_windows: true,
            chunk_policy: ChunkPolicy::FixedCaller,
        }
    }
}

struct FreshChunk {
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
    fp_ring: Option<RingLinear>,
}

#[inline(always)]
fn chunk_stop_bp(starts: &[u64], idx: usize, provisional_body_end: usize, bounded_by_candidate: bool) -> u64 {
    let n = starts.len() - 1;
    if idx + 1 < n {
        starts[idx + 1]
    } else if bounded_by_candidate {
        (provisional_body_end as u64) * 8
    } else {
        u64::MAX
    }
}

fn append_chunk_plan(
    starts: &mut Vec<u64>,
    provisional_body_end: &mut usize,
    bounded_by_candidate: &mut bool,
    next_header_candidate: &mut Option<usize>,
    next_plan: ChunkPlan,
) -> usize {
    let sentinel = starts.pop();
    debug_assert_eq!(sentinel, Some(u64::MAX));
    let last_existing = starts.last().copied().unwrap_or(0);
    let mut added = 0usize;
    for &bp in next_plan.starts.iter().skip(1) {
        if bp == u64::MAX {
            break;
        }
        if bp > last_existing && bp > starts.last().copied().unwrap_or(0) {
            starts.push(bp);
            added += 1;
        }
    }
    starts.push(u64::MAX);
    *provisional_body_end = next_plan.provisional_body_end;
    *bounded_by_candidate = next_plan.bounded_by_candidate;
    *next_header_candidate = next_plan.next_header_candidate;
    added
}

pub fn decode_fresh_w6(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cfg: W6FreshConfig,
) -> Result<(Vec<u8>, W6RunStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let fcfg = FinderConfig {
        dyn_budget_bytes: cfg.dyn_budget_bytes,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };

    let mut stats = W6RunStats::default();
    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;

        let t_f = Instant::now();
        let plan = if cfg.swar_finder {
            find_chunks_swar(padded, body, data_len, chunk_bytes, threads, fcfg)
        } else {
            find_chunks_repaired(padded, body, data_len, chunk_bytes, threads, fcfg)
        };
        stats.finder_us += t_f.elapsed().as_micros() as u64;

        let mut s = plan.starts;
        let mut provisional_body_end = plan.provisional_body_end;
        let mut bounded_by_candidate = plan.bounded_by_candidate;
        let mut next_header_candidate = plan.next_header_candidate;
        let mut n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        let mut p1_results: Vec<Option<Result<FreshChunk, Err>>> = (0..n).map(|_| None).collect();
        let run_range = |start_idx: usize,
                         end_idx: usize,
                         s_ref: &[u64],
                         prov_end: usize,
                         bbc: bool,
                         dst: &mut [Option<Result<FreshChunk, Err>>]| {
            let count = end_idx - start_idx;
            if count == 0 {
                return;
            }
            // Build dispatch order (optionally LPT descending by compressed byte span).
            let mut order: Vec<usize> = (0..count).collect();
            if cfg.lpt_order && count > 1 {
                order.sort_by(|&a, &b| {
                    let ia = start_idx + a;
                    let ib = start_idx + b;
                    let sa = chunk_stop_bp(s_ref, ia, prov_end, bbc);
                    let sb = chunk_stop_bp(s_ref, ib, prov_end, bbc);
                    let span_a = sa.min((prov_end as u64) * 8).saturating_sub(s_ref[ia]);
                    let span_b = sb.min((prov_end as u64) * 8).saturating_sub(s_ref[ib]);
                    span_b.cmp(&span_a)
                });
            }

            if threads <= 1 || count == 1 {
                let mut dec = TokenDecoder::default();
                let mut ring = RingLinear::new(cfg.rewind);
                for &off in &order {
                    let i = start_idx + off;
                    let stop_bp = chunk_stop_bp(s_ref, i, prov_end, bbc);
                    let mut tok = TokenStream::default();
                    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                    let r = dec.run_start::<false, true, false>(
                        padded, body_end, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi,
                    );
                    let keep_ring = r.is_ok()
                        && !tok.finished
                        && (tok.end_bitpos != stop_bp || (i + 1 == s_ref.len() - 1 && bbc));
                    dst[off] = Some(r.map(|()| {
                        let fp_ring = if keep_ring {
                            Some(std::mem::replace(&mut ring, RingLinear::new(cfg.rewind)))
                        } else {
                            None
                        };
                        FreshChunk { tok, phi, fp_ring }
                    }));
                }
            } else {
                // Single queue + single mutex (no per-chunk Mutex<&mut Option<...>> wrappers).
                let done_q: Mutex<VecDeque<(usize, Result<FreshChunk, Err>)>> =
                    Mutex::new(VecDeque::with_capacity(count));
                let next = AtomicUsize::new(0);
                let worker_count = threads.min(count);
                let run_p1_worker = || {
                    let mut dec = TokenDecoder::default();
                    let mut ring = RingLinear::new(cfg.rewind);
                    loop {
                        let ord_i = next.fetch_add(1, Ordering::Relaxed);
                        if ord_i >= count {
                            break;
                        }
                        let off = order[ord_i];
                        let i = start_idx + off;
                        let stop_bp = chunk_stop_bp(s_ref, i, prov_end, bbc);
                        let mut tok = TokenStream::default();
                        let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                        let r = dec.run_start::<false, true, false>(
                            padded, body_end, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi,
                        );
                        let keep_ring = r.is_ok()
                            && !tok.finished
                            && (tok.end_bitpos != stop_bp
                                || (i + 1 == s_ref.len() - 1 && bbc));
                        let res = r.map(|()| {
                            let fp_ring = if keep_ring {
                                Some(std::mem::replace(&mut ring, RingLinear::new(cfg.rewind)))
                            } else {
                                None
                            };
                            FreshChunk { tok, phi, fp_ring }
                        });
                        done_q.lock().unwrap().push_back((off, res));
                    }
                };
                std::thread::scope(|sc| {
                    for _ in 0..worker_count.saturating_sub(1) {
                        sc.spawn(run_p1_worker);
                    }
                    run_p1_worker();
                });
                for (off, res) in done_q.into_inner().unwrap() {
                    dst[off] = Some(res);
                }
            }
        };

        run_range(0, n, &s, provisional_body_end, bounded_by_candidate, &mut p1_results[..n]);

        let mut active: Vec<FreshChunk> = Vec::with_capacity(n);
        let mut fp_dec: Option<TokenDecoder> = None;
        let mut i = 0usize;
        let mut last_end_bp = 0u64;
        let mut finished = false;
        while i < n {
            let mut cur = p1_results[i].take().unwrap()?;
            let mut next_idx = i + 1;
            while !cur.tok.finished {
                while next_idx < n && s[next_idx] < cur.tok.end_bitpos {
                    let _ = p1_results[next_idx].take();
                    next_idx += 1;
                    stats.fp_recoveries += 1;
                }
                if next_idx >= n && bounded_by_candidate {
                    let old_n = n;
                    let resume_byte = provisional_body_end.max((cur.tok.end_bitpos / 8) as usize);
                    let skip_cand_upto = next_header_candidate
                        .map(|c| c.saturating_add(1))
                        .unwrap_or(0)
                        .max(resume_byte.saturating_add(8));
                    let next_plan = if cfg.swar_finder {
                        find_chunks_swar_after(
                            padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads, fcfg,
                        )
                    } else {
                        find_chunks_repaired_after(
                            padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads, fcfg,
                        )
                    };
                    let added = append_chunk_plan(
                        &mut s,
                        &mut provisional_body_end,
                        &mut bounded_by_candidate,
                        &mut next_header_candidate,
                        next_plan,
                    );
                    stats.chunks_found += added;
                    n = s.len() - 1;
                    if added > 0 {
                        p1_results.resize_with(n, || None);
                        run_range(
                            old_n,
                            n,
                            &s,
                            provisional_body_end,
                            bounded_by_candidate,
                            &mut p1_results[old_n..n],
                        );
                        continue;
                    }
                    if bounded_by_candidate {
                        continue;
                    }
                }
                let stop_bp = if next_idx < n { s[next_idx] } else { u64::MAX };
                if cur.tok.end_bitpos == stop_bp {
                    break;
                }
                let prev_bp = cur.tok.end_bitpos;
                let dec = fp_dec.get_or_insert_with(TokenDecoder::default);
                let ring = cur.fp_ring.get_or_insert_with(|| RingLinear::new(cfg.rewind));
                dec.run_continue::<false, true, false>(
                    padded, body_end, stop_bp, &mut cur.tok, ring, &mut cur.phi,
                )?;
                if !cur.tok.finished && cur.tok.end_bitpos <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            cur.fp_ring = None;
            let fin = cur.tok.finished;
            let end_bp = cur.tok.end_bitpos;
            active.push(cur);
            if fin {
                last_end_bp = end_bp;
                finished = true;
                break;
            }
            i = next_idx;
        }
        if !finished {
            return Err("truncated gzip stream (missing BFINAL)");
        }

        let num_active = active.len();
        // Honor `cfg.flat_windows` so `w6_m6b` cleanly isolates LPT ordering from `w6_m7`'s flat buffer.
        let mut flat_wins: Vec<u8> = if cfg.flat_windows {
            vec![0u8; num_active * WINDOW]
        } else {
            Vec::new()
        };
        let mut box_wins: Vec<Box<[u8; WINDOW]>> = if cfg.flat_windows {
            Vec::new()
        } else {
            Vec::with_capacity(num_active)
        };
        let mut hist_lens: Vec<usize> = Vec::with_capacity(num_active);
        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut cur_hist = 0usize;
        let mut total_member_len = 0usize;

        for (m, ch) in active.iter_mut().enumerate() {
            ch.tok.finalize_cmds();
            stats.tok_bytes += ch.tok.tok_bytes() as u64;
            stats.prefix_bytes += ch.tok.prefix_len as u64;
            stats.chunks_kept += 1;
            total_member_len += ch.tok.out_len;
            if cfg.flat_windows {
                flat_wins[m * WINDOW..(m + 1) * WINDOW].copy_from_slice(&prev_win[..]);
            } else {
                box_wins.push(prev_win.clone());
            }
            hist_lens.push(cur_hist);
            if m + 1 < num_active {
                cur_hist = resolve_phi_valid(
                    &ch.phi,
                    &prev_win,
                    cur_hist,
                    ch.tok.out_len,
                    &mut next_win,
                );
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }

        // LPT descending order for Pass 2 replay by `out_len`.
        let mut p2_order: Vec<usize> = (0..num_active).collect();
        if cfg.lpt_order && num_active > 1 {
            p2_order.sort_by(|&a, &b| active[b].tok.out_len.cmp(&active[a].tok.out_len));
        }

        let base = out.len();
        if base == 0 {
            out = vec![0u8; total_member_len];
        } else {
            out.reserve_exact(total_member_len);
            out.resize(base + total_member_len, 0);
        }
        let mut rem = &mut out[base..base + total_member_len];
        let mut out_slices: Vec<&mut [u8]> = Vec::with_capacity(num_active);
        for ch in &active {
            let (head, tail) = rem.split_at_mut(ch.tok.out_len);
            out_slices.push(head);
            rem = tail;
        }
        // Single queue holding `(chunk_idx, &mut [u8])` with zero per-chunk Mutex wrappers!
        let mut crcs = vec![0u32; num_active];
        let worker_count = threads.min(num_active);
        stats.spawned_workers_max = stats.spawned_workers_max.max(worker_count.saturating_sub(1));
        if worker_count <= 1 {
            for &m in &p2_order {
                let ch = &active[m];
                let wslice: &[u8; WINDOW] = if cfg.flat_windows {
                    (&flat_wins[m * WINDOW..(m + 1) * WINDOW]).try_into().unwrap()
                } else {
                    &box_wins[m]
                };
                crcs[m] = replay_prefix_bce_crc_stripe::<true, true>(
                    &ch.tok,
                    wslice,
                    hist_lens[m],
                    &mut out_slices[m][..ch.tok.prefix_len],
                )?;
            }
        } else {
            // Reorder mutable output slices into a single `Mutex<VecDeque<(usize, &mut [u8])>>`.
            let mut slice_opts: Vec<Option<&mut [u8]>> = out_slices.into_iter().map(Some).collect();
            let mut work_items: VecDeque<(usize, &mut [u8])> = VecDeque::with_capacity(num_active);
            for &m in &p2_order {
                work_items.push_back((m, slice_opts[m].take().unwrap()));
            }
            let work_q = Mutex::new(work_items);
            let done_crcs = Mutex::new(Vec::with_capacity(num_active));
            let err: Mutex<Option<Err>> = Mutex::new(None);
            let run_p2_worker = || loop {
                let Some((m, dst)) = work_q.lock().unwrap().pop_front() else {
                    break;
                };
                if err.lock().unwrap().is_some() {
                    break;
                }
                let ch = &active[m];
                let wslice: &[u8; WINDOW] = if cfg.flat_windows {
                    (&flat_wins[m * WINDOW..(m + 1) * WINDOW]).try_into().unwrap()
                } else {
                    &box_wins[m]
                };
                match replay_prefix_bce_crc_stripe::<true, true>(
                    &ch.tok,
                    wslice,
                    hist_lens[m],
                    &mut dst[..ch.tok.prefix_len],
                ) {
                    Ok(c) => done_crcs.lock().unwrap().push((m, c)),
                    Err(e) => {
                        let mut eg = err.lock().unwrap();
                        if eg.is_none() {
                            *eg = Some(e);
                        }
                    }
                }
            };
            std::thread::scope(|sc| {
                for _ in 0..worker_count.saturating_sub(1) {
                    sc.spawn(run_p2_worker);
                }
                run_p2_worker();
            });
            if let Some(e) = err.into_inner().unwrap() {
                return Err(e);
            }
            for (m, c) in done_crcs.into_inner().unwrap() {
                crcs[m] = c;
            }
        }

        let mut member_crc = crc32fast::Hasher::new();
        for (m, ch) in active.iter().enumerate() {
            let rhs = crc32fast::Hasher::new_with_initial_len(crcs[m], ch.tok.out_len as u64);
            member_crc.combine(&rhs);
        }
        let end_byte = verify_deflate_end_bounded(last_end_bp, body, data_len)?;
        let got_crc = member_crc.finalize();
        pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, total_member_len as u32)?;
        stats.out_bytes += total_member_len as u64;
        stats.crc32_last = got_crc;
    }

    Ok((out, stats))
}

/// Surgical W6-CP2 high-thread `fresh` engine:
/// Retains the exact lean W3 `m3a_lin_composed` token decoder, `R192K` ring, and
/// `replay_u8_fast_bce_direct_crc_stripe`, swapping ONLY chunk discovery to `W6-M4`
/// (`swar_finder` with `dyn_budget_bytes = 0`, member-aware) and strict `repaired_gzip`
/// header/trailer validation.
pub fn decode_fresh_w3_with_swar_finder(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, W6RunStats), Err> {
    use upigz_integration_candidate::m3a::tokens::{
        replay_u8_fast_bce_direct_crc_stripe as w3_replay,
        resolve_phi_valid as w3_resolve_phi,
        RewindSize as W3Rewind,
        RingLinear as W3Ring,
        TokenDecoder as W3Dec,
        TokenStream as W3Tok,
        WINDOW as W3_WIN,
    };

    struct W3Chunk {
        tok: W3Tok,
        phi: Box<[u16; W3_WIN]>,
        fp_ring: Option<W3Ring>,
    }

    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let rewind = W3Rewind::R192K;
    let fcfg = FinderConfig {
        dyn_budget_bytes: 0,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };

    let mut stats = W6RunStats::default();
    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }

        let t_f = Instant::now();
        let plan = find_chunks_swar(padded, body, data_len, chunk_bytes, threads, fcfg);
        stats.finder_us += t_f.elapsed().as_micros() as u64;

        let mut s = plan.starts;
        let mut provisional_body_end = plan.provisional_body_end;
        let mut bounded_by_candidate = plan.bounded_by_candidate;
        let mut next_header_candidate = plan.next_header_candidate;
        let mut n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        let mut p1_results: Vec<Option<Result<W3Chunk, Err>>> = (0..n).map(|_| None).collect();
        let run_range = |start_idx: usize,
                         end_idx: usize,
                         s_ref: &[u64],
                         prov_end: usize,
                         bbc: bool,
                         dst: &mut [Option<Result<W3Chunk, Err>>]| {
            let count = end_idx - start_idx;
            if count == 0 {
                return;
            }
            if threads <= 1 || count == 1 {
                let mut dec = W3Dec::default();
                let mut ring = W3Ring::new(rewind);
                for off in 0..count {
                    let i = start_idx + off;
                    let stop_bp = chunk_stop_bp(s_ref, i, prov_end, bbc);
                    let mut tok = W3Tok::default();
                    let mut phi: Box<[u16; W3_WIN]> = vec![0u16; W3_WIN].try_into().unwrap();
                    let r = dec.run_tokens_fused_lin_start_bce(
                        padded, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi,
                    );
                    let keep_ring = r.is_ok()
                        && !tok.finished
                        && (tok.end_bitpos != stop_bp || (i + 1 == s_ref.len() - 1 && bbc));
                    dst[off] = Some(r.map(|()| {
                        let fp_ring = if keep_ring {
                            Some(std::mem::replace(&mut ring, W3Ring::new(rewind)))
                        } else {
                            None
                        };
                        W3Chunk { tok, phi, fp_ring }
                    }));
                }
            } else {
                let next = AtomicUsize::new(0);
                let slots_m: Vec<Mutex<&mut Option<Result<W3Chunk, Err>>>> =
                    dst.iter_mut().map(Mutex::new).collect();
                let worker_count = threads.min(count);
                let worker = || {
                    let mut dec = W3Dec::default();
                    let mut ring = W3Ring::new(rewind);
                    loop {
                        let off = next.fetch_add(1, Ordering::Relaxed);
                        if off >= count {
                            break;
                        }
                        let i = start_idx + off;
                        let stop_bp = chunk_stop_bp(s_ref, i, prov_end, bbc);
                        let mut tok = W3Tok::default();
                        let mut phi: Box<[u16; W3_WIN]> = vec![0u16; W3_WIN].try_into().unwrap();
                        let r = dec.run_tokens_fused_lin_start_bce(
                            padded, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi,
                        );
                        let keep_ring = r.is_ok()
                            && !tok.finished
                            && (tok.end_bitpos != stop_bp || (i + 1 == s_ref.len() - 1 && bbc));
                        let res = r.map(|()| {
                            let fp_ring = if keep_ring {
                                Some(std::mem::replace(&mut ring, W3Ring::new(rewind)))
                            } else {
                                None
                            };
                            W3Chunk { tok, phi, fp_ring }
                        });
                        **slots_m[off].lock().unwrap() = Some(res);
                    }
                };
                std::thread::scope(|sc| {
                    for _ in 0..worker_count.saturating_sub(1) {
                        sc.spawn(worker);
                    }
                    worker();
                });
            }
        };

        run_range(0, n, &s, provisional_body_end, bounded_by_candidate, &mut p1_results[..n]);

        let mut active: Vec<W3Chunk> = Vec::with_capacity(n);
        let mut fp_dec: Option<W3Dec> = None;
        let mut i = 0usize;
        let mut last_end_bp = 0u64;
        let mut finished = false;
        while i < n {
            let mut cur = p1_results[i].take().unwrap()?;
            let mut next_idx = i + 1;
            while !cur.tok.finished {
                while next_idx < n && s[next_idx] < cur.tok.end_bitpos {
                    let _ = p1_results[next_idx].take();
                    next_idx += 1;
                    stats.fp_recoveries += 1;
                }
                if next_idx >= n && bounded_by_candidate {
                    let old_n = n;
                    let resume_byte = provisional_body_end.max((cur.tok.end_bitpos / 8) as usize);
                    let skip_cand_upto = next_header_candidate
                        .map(|c| c.saturating_add(1))
                        .unwrap_or(0)
                        .max(resume_byte.saturating_add(8));
                    let next_plan = find_chunks_swar_after(
                        padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads, fcfg,
                    );
                    let added = append_chunk_plan(
                        &mut s,
                        &mut provisional_body_end,
                        &mut bounded_by_candidate,
                        &mut next_header_candidate,
                        next_plan,
                    );
                    stats.chunks_found += added;
                    n = s.len() - 1;
                    if added > 0 {
                        p1_results.resize_with(n, || None);
                        run_range(
                            old_n,
                            n,
                            &s,
                            provisional_body_end,
                            bounded_by_candidate,
                            &mut p1_results[old_n..n],
                        );
                        continue;
                    }
                    if bounded_by_candidate {
                        continue;
                    }
                }
                let stop_bp = if next_idx < n { s[next_idx] } else { u64::MAX };
                if cur.tok.end_bitpos == stop_bp {
                    break;
                }
                let prev_bp = cur.tok.end_bitpos;
                let dec = fp_dec.get_or_insert_with(W3Dec::default);
                let ring = cur.fp_ring.get_or_insert_with(|| W3Ring::new(rewind));
                dec.run_tokens_fused_lin_continue_bce(
                    padded, stop_bp, &mut cur.tok, ring, &mut cur.phi,
                )?;
                if !cur.tok.finished && cur.tok.end_bitpos <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            cur.tok.finalize_cmds();
            cur.fp_ring = None;
            stats.tok_bytes += cur.tok.tok_bytes() as u64;
            let fin = cur.tok.finished;
            let end_bp = cur.tok.end_bitpos;
            active.push(cur);
            if fin {
                last_end_bp = end_bp;
                finished = true;
                break;
            }
            i = next_idx;
        }
        if !finished {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        drop(p1_results);

        let num_active = active.len();
        stats.chunks_kept += num_active;
        let mut total_member_len = 0usize;
        let mut hist_lens: Vec<usize> = Vec::with_capacity(num_active);
        for ch in &active {
            hist_lens.push(total_member_len.min(W3_WIN));
            total_member_len = total_member_len
                .checked_add(ch.tok.out_len)
                .ok_or("output size overflow")?;
        }
        stats.prefix_bytes += total_member_len as u64;

        let base = out.len();
        if base == 0 {
            out = vec![0u8; total_member_len];
        } else {
            out.reserve_exact(total_member_len);
            out.resize(base + total_member_len, 0);
        }

        let mut windows: Vec<Box<[u8; W3_WIN]>> = Vec::with_capacity(num_active);
        let mut prev_win: Box<[u8; W3_WIN]> = vec![0u8; W3_WIN].try_into().unwrap();
        let mut next_win: Box<[u8; W3_WIN]> = vec![0u8; W3_WIN].try_into().unwrap();
        let mut cur_hist = 0usize;
        for (m, ch) in active.iter().enumerate() {
            windows.push(prev_win.clone());
            if m + 1 < num_active {
                cur_hist = w3_resolve_phi(
                    &ch.phi,
                    &prev_win,
                    cur_hist,
                    ch.tok.out_len,
                    &mut next_win,
                );
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }

        let mut rem = &mut out[base..base + total_member_len];
        let mut out_slices: Vec<&mut [u8]> = Vec::with_capacity(num_active);
        for ch in &active {
            let (head, tail) = rem.split_at_mut(ch.tok.out_len);
            out_slices.push(head);
            rem = tail;
        }
        let mut crcs = vec![0u32; num_active];
        let worker_count = threads.min(num_active);
        stats.spawned_workers_max = stats.spawned_workers_max.max(worker_count.saturating_sub(1));
        if worker_count <= 1 {
            for m in 0..num_active {
                crcs[m] = w3_replay(&active[m].tok, &windows[m], hist_lens[m], out_slices[m])?;
            }
        } else {
            let next = AtomicUsize::new(0);
            let slice_slots: Vec<Mutex<&mut [u8]>> =
                out_slices.into_iter().map(Mutex::new).collect();
            let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            let err: Mutex<Option<Err>> = Mutex::new(None);
            let worker = || loop {
                let m = next.fetch_add(1, Ordering::Relaxed);
                if m >= num_active {
                    break;
                }
                if err.lock().unwrap().is_some() {
                    break;
                }
                let mut dst = slice_slots[m].lock().unwrap();
                match w3_replay(&active[m].tok, &windows[m], hist_lens[m], &mut dst) {
                    Ok(c) => **crc_slots[m].lock().unwrap() = c,
                    Err(e) => {
                        let mut eg = err.lock().unwrap();
                        if eg.is_none() {
                            *eg = Some(e);
                        }
                    }
                }
            };
            std::thread::scope(|sc| {
                for _ in 0..worker_count.saturating_sub(1) {
                    sc.spawn(worker);
                }
                worker();
            });
            if let Some(e) = err.into_inner().unwrap() {
                return Err(e);
            }
        }

        let mut member_crc = crc32fast::Hasher::new();
        for (m, ch) in active.iter().enumerate() {
            let rhs = crc32fast::Hasher::new_with_initial_len(crcs[m], ch.tok.out_len as u64);
            member_crc.combine(&rhs);
        }
        let end_byte = verify_deflate_end_bounded(last_end_bp, body, data_len)?;
        let got_crc = member_crc.finalize();
        pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, total_member_len as u32)?;
        stats.out_bytes += total_member_len as u64;
        stats.crc32_last = got_crc;
    }

    Ok((out, stats))
}
