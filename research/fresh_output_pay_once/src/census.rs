#![forbid(unsafe_code)]
//! Exact byte-traffic, allocation, zeroing, page-fault, worker-time, and drop census
//! of the actual W3 fresh-output path retained by W5 (`cc8d2643`:
//! `w3_m3a::decode_fresh_padded_composed_stats`), plus structural comparisons against
//! W5 `direct_1t` (`t=1`), W5 `split_direct_2t` (`t=2`), W5 `highthread` fresh ablation,
//! and W3 `m1_lin_composed` fresh.
//!
//! Zero edits to any reference crate. Every output is verified byte-for-byte / CRC-32
//! against `upigz_w5_candidate::run_fresh(Arm::W5Candidate, ...)`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m3a::fast::Err;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};

use crate::proc_metrics::{delta_snap, read_proc_snap};

const MMAP_THRESH: usize = 128 * 1024;

struct FreshChunk {
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
    fp_ring: Option<RingLinear>,
}

/// Exact non-overlapping byte-traffic & stage-time record for one full fresh-output call.
#[derive(Clone, Debug, Default)]
pub struct CensusReport {
    pub corpus: String,
    pub threads: usize,
    pub chunk_bytes: usize,
    pub gz_bytes: usize,
    pub out_bytes: usize,
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub crc32_last: u32,
    pub out_hash_fnv: u64,

    // --- Exact Byte-Traffic Accounting (no double counting) ---
    pub ring_alloc_zero_bytes: u64,
    pub phi_alloc_zero_bytes: u64,
    pub tok_lits_live_bytes: u64,
    pub tok_cmds_live_bytes: u64,
    pub tok_live_bytes: u64,
    pub tok_lits_cap_bytes: u64,
    pub tok_cmds_cap_bytes: u64,
    pub tok_cap_bytes: u64,
    pub tok_discarded_fp_cap_bytes: u64,
    pub tok_vec_realloc_copy_est_bytes: u64,
    pub tok_mmap_regions_ge128k: u64,
    pub tok_mmap_bytes_ge128k: u64,
    pub chunk0_out_bytes: u64,
    pub chunk0_tok_live_bytes: u64,
    pub chunk0_tok_cap_bytes: u64,
    pub windows_alloc_bytes: u64,
    pub out_calloc_demand_zero_bytes: u64,
    pub out_eager_zero_bytes: u64,
    pub out_realloc_copy_bytes: u64,
    pub out_pages_4k: u64,
    pub thread_scopes_spawned: u64,

    // --- Per-Stage Wall Time (ms) & Minor Faults ---
    pub finder_ms: f64,
    pub finder_minflt: u64,
    pub pass1_ms: f64,
    pub pass1_minflt: u64,
    pub pass1_worker_sum_ms: f64,
    pub pass1_worker_max_ms: f64,
    pub chain_fp_ms: f64,
    pub chain_fp_minflt: u64,
    pub out_alloc_ms: f64,
    pub out_alloc_minflt: u64,
    pub window_map_ms: f64,
    pub window_map_minflt: u64,
    pub pass2_ms: f64,
    pub pass2_minflt: u64,
    pub pass2_worker_sum_ms: f64,
    pub pass2_worker_max_ms: f64,
    pub crc_trailer_ms: f64,
    pub drop_intermediates_ms: f64,
    pub call_total_ms: f64,
    pub call_total_minflt: u64,
    pub call_vol_ctxsw: u64,
    pub call_nonvol_ctxsw: u64,
    pub caller_drop_out_ms: f64,
    pub drop_inc_total_ms: f64,

    // --- RSS Watermarks (KiB) ---
    pub rss_before_kib: u64,
    pub rss_peak_inside_call_kib: u64,
    pub rss_after_call_kib: u64,
    pub rss_after_drop_kib: u64,
    pub hwm_after_call_kib: u64,
}

/// Exact geometric-series doubling copy bytes for a `Vec<T>` grown from cap 0 to `cap` elements.
/// For `u8`: `min_cap = 8`, copies `8 + 16 + ... + cap/2 = cap - 8` bytes.
/// For `u32`: `min_cap = 4` (`16 B`), copies `(4 + 8 + ... + cap/2) * 4 = (cap - 4) * 4` bytes.
fn vec_doubling_copy_bytes(cap_elems: usize, elem_size: usize, min_cap: usize) -> u64 {
    if cap_elems <= min_cap {
        return 0;
    }
    let mut c = min_cap;
    let mut copied_elems = 0u64;
    while c < cap_elems {
        copied_elems += c as u64;
        c = c.saturating_mul(2);
    }
    copied_elems * (elem_size as u64)
}

pub fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Instrumented exact replica of `w3_m3a::decode_fresh_padded_flavor::<true>`
/// (`research/integration_candidate/src/m3a/pipeline.rs:123-455`) — the exact fresh
/// high-thread path retained by W5 `cc8d2643`.
pub fn run_w3_fresh_census(
    corpus: &str,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, CensusReport), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let rewind = RewindSize::R192K;
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);

    let mut rep = CensusReport {
        corpus: corpus.to_string(),
        threads,
        chunk_bytes,
        gz_bytes: data_len,
        ..CensusReport::default()
    };

    let snap_start = read_proc_snap();
    rep.rss_before_kib = snap_start.vm_rss_kib;
    let t_call = Instant::now();

    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;

        // Stage 1: Finder
        let s0 = read_proc_snap();
        let t0 = Instant::now();
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let d0 = delta_snap(s0, read_proc_snap());
        rep.finder_ms += t0.elapsed().as_secs_f64() * 1000.0;
        rep.finder_minflt += d0.minflt;
        if threads > 1 {
            rep.thread_scopes_spawned += 1;
        }
        let n = s.len() - 1;
        rep.chunks_found += n;

        // Stage 2: Parallel Pass 1
        let s1 = read_proc_snap();
        let t1 = Instant::now();
        let mut p1_results: Vec<Option<Result<FreshChunk, Err>>> = (0..n).map(|_| None).collect();
        let mut p1_worker_times: Vec<f64> = Vec::new();

        if threads == 1 || n == 1 {
            let tw = Instant::now();
            let mut dec = TokenDecoder::default();
            let mut ring = RingLinear::new(rewind);
            rep.ring_alloc_zero_bytes += rewind.buf_bytes() as u64;
            for k in 0..n {
                let mut tok = TokenStream::default();
                let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                rep.phi_alloc_zero_bytes += (WINDOW * 2) as u64;
                let r = dec.run_tokens_fused_lin_start_bce(
                    padded,
                    s[k],
                    s[k + 1],
                    &mut tok,
                    &mut ring,
                    &mut phi,
                );
                p1_results[k] = Some(r.map(|()| {
                    let fp_ring = if !tok.finished && tok.end_bitpos != s[k + 1] {
                        rep.ring_alloc_zero_bytes += rewind.buf_bytes() as u64;
                        Some(std::mem::replace(&mut ring, RingLinear::new(rewind)))
                    } else {
                        None
                    };
                    FreshChunk { tok, phi, fp_ring }
                }));
            }
            p1_worker_times.push(tw.elapsed().as_secs_f64() * 1000.0);
        } else {
            let next = AtomicUsize::new(0);
            let slots: Vec<Mutex<&mut Option<Result<FreshChunk, Err>>>> =
                p1_results.iter_mut().map(Mutex::new).collect();
            let worker_count = threads.min(n);
            rep.thread_scopes_spawned += 1;
            let wt_mu: Mutex<Vec<f64>> = Mutex::new(Vec::with_capacity(worker_count));
            let extra_rings = AtomicUsize::new(0);
            rep.ring_alloc_zero_bytes += (worker_count * rewind.buf_bytes()) as u64;
            rep.phi_alloc_zero_bytes += (n * WINDOW * 2) as u64;

            std::thread::scope(|sc| {
                for _ in 0..worker_count {
                    sc.spawn(|| {
                        let tw = Instant::now();
                        let mut dec = TokenDecoder::default();
                        let mut ring = RingLinear::new(rewind);
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            if k >= n {
                                break;
                            }
                            let mut tok = TokenStream::default();
                            let mut phi: Box<[u16; WINDOW]> =
                                vec![0u16; WINDOW].try_into().unwrap();
                            let r = dec.run_tokens_fused_lin_start_bce(
                                padded,
                                s[k],
                                s[k + 1],
                                &mut tok,
                                &mut ring,
                                &mut phi,
                            );
                            let res = r.map(|()| {
                                let fp_ring = if !tok.finished && tok.end_bitpos != s[k + 1] {
                                    extra_rings.fetch_add(1, Ordering::Relaxed);
                                    Some(std::mem::replace(&mut ring, RingLinear::new(rewind)))
                                } else {
                                    None
                                };
                                FreshChunk { tok, phi, fp_ring }
                            });
                            **slots[k].lock().unwrap() = Some(res);
                        }
                        wt_mu.lock().unwrap().push(tw.elapsed().as_secs_f64() * 1000.0);
                    });
                }
            });
            drop(slots);
            rep.ring_alloc_zero_bytes +=
                (extra_rings.load(Ordering::Relaxed) * rewind.buf_bytes()) as u64;
            p1_worker_times = wt_mu.into_inner().unwrap();
        }
        let d1 = delta_snap(s1, read_proc_snap());
        rep.pass1_ms += t1.elapsed().as_secs_f64() * 1000.0;
        rep.pass1_minflt += d1.minflt;
        rep.pass1_worker_sum_ms += p1_worker_times.iter().sum::<f64>();
        rep.pass1_worker_max_ms += p1_worker_times
            .iter()
            .copied()
            .fold(0.0_f64, f64::max);

        // Stage 3: Serial Chaining + FP recovery
        let s2 = read_proc_snap();
        let t2 = Instant::now();
        let mut active: Vec<FreshChunk> = Vec::with_capacity(n);
        let mut fp_dec: Option<TokenDecoder> = None;
        let mut k = 0usize;
        let mut member_end_bitpos: u64 = 0;
        loop {
            let mut cur = match p1_results[k].take().unwrap() {
                Ok(chunk) => chunk,
                Err(e) => return Err(e),
            };
            loop {
                if cur.tok.finished {
                    member_end_bitpos = cur.tok.end_bitpos;
                    cur.tok.finalize_cmds();
                    cur.fp_ring = None;
                    active.push(cur);
                    break;
                }
                let mut j = k + 1;
                while j < n && s[j] < cur.tok.end_bitpos {
                    if let Some(Ok(disc)) = p1_results[j].take() {
                        rep.tok_discarded_fp_cap_bytes +=
                            (disc.tok.lits.capacity() + disc.tok.cmds.capacity() * 4) as u64;
                    }
                    rep.fp_recoveries += 1;
                    j += 1;
                }
                if j < n && cur.tok.end_bitpos == s[j] {
                    cur.tok.finalize_cmds();
                    cur.fp_ring = None;
                    active.push(cur);
                    k = j;
                    break;
                }
                let stop_bp = if j < n { s[j] } else { u64::MAX };
                let prev_bp = cur.tok.end_bitpos;
                let dec = fp_dec.get_or_insert_with(TokenDecoder::default);
                let ring = cur.fp_ring.as_mut().ok_or("missing continuation ring")?;
                dec.run_tokens_fused_lin_continue_bce(
                    padded,
                    stop_bp,
                    &mut cur.tok,
                    ring,
                    &mut cur.phi,
                )?;
                if !cur.tok.finished && cur.tok.end_bitpos <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            if active.last().unwrap().tok.finished {
                break;
            }
        }
        // Account any trailing cancelled speculative chunks (e.g. multi-member past BFINAL)
        for slot_opt in p1_results.into_iter().flatten() {
            if let Ok(disc) = slot_opt {
                rep.tok_discarded_fp_cap_bytes +=
                    (disc.tok.lits.capacity() + disc.tok.cmds.capacity() * 4) as u64;
            }
        }
        let d2 = delta_snap(s2, read_proc_snap());
        rep.chain_fp_ms += t2.elapsed().as_secs_f64() * 1000.0;
        rep.chain_fp_minflt += d2.minflt;
        rep.chunks_kept += active.len();

        // Exact token byte accounting across active chunks
        let num_active = active.len();
        let mut total_len = 0usize;
        let mut hist_lens: Vec<usize> = Vec::with_capacity(num_active);
        for (idx, slot) in active.iter().enumerate() {
            let l_live = slot.tok.lits.len() as u64;
            let c_live = (slot.tok.cmds.len() * 4) as u64;
            let l_cap = slot.tok.lits.capacity() as u64;
            let c_cap = (slot.tok.cmds.capacity() * 4) as u64;
            rep.tok_lits_live_bytes += l_live;
            rep.tok_cmds_live_bytes += c_live;
            rep.tok_live_bytes += l_live + c_live;
            rep.tok_lits_cap_bytes += l_cap;
            rep.tok_cmds_cap_bytes += c_cap;
            rep.tok_cap_bytes += l_cap + c_cap;
            rep.tok_vec_realloc_copy_est_bytes +=
                vec_doubling_copy_bytes(slot.tok.lits.capacity(), 1, 8)
                    + vec_doubling_copy_bytes(slot.tok.cmds.capacity(), 4, 4);
            if l_cap as usize >= MMAP_THRESH {
                rep.tok_mmap_regions_ge128k += 1;
                rep.tok_mmap_bytes_ge128k += l_cap;
            }
            if c_cap as usize >= MMAP_THRESH {
                rep.tok_mmap_regions_ge128k += 1;
                rep.tok_mmap_bytes_ge128k += c_cap;
            }
            if idx == 0 {
                rep.chunk0_out_bytes += slot.tok.out_len as u64;
                rep.chunk0_tok_live_bytes += l_live + c_live;
                rep.chunk0_tok_cap_bytes += l_cap + c_cap;
            }
            hist_lens.push(total_len.min(WINDOW));
            total_len = total_len
                .checked_add(slot.tok.out_len)
                .ok_or("output size overflow")?;
        }

        // Stage 4: Output Allocation (and eager zeroing if base > 0!)
        let s3 = read_proc_snap();
        let t3 = Instant::now();
        let base = out.len();
        if base == 0 {
            out = vec![0u8; total_len];
            rep.out_calloc_demand_zero_bytes += total_len as u64;
        } else {
            let old_cap = out.capacity();
            out.reserve_exact(total_len);
            if old_cap < base + total_len {
                rep.out_realloc_copy_bytes += base as u64;
            }
            out.resize(base + total_len, 0);
            rep.out_eager_zero_bytes += total_len as u64;
        }
        let d3 = delta_snap(s3, read_proc_snap());
        rep.out_alloc_ms += t3.elapsed().as_secs_f64() * 1000.0;
        rep.out_alloc_minflt += d3.minflt;

        // Stage 5: Serial WindowMap hand-off
        let s4 = read_proc_snap();
        let t4 = Instant::now();
        let mut windows: Vec<Box<[u8; WINDOW]>> = Vec::with_capacity(num_active);
        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        rep.windows_alloc_bytes += ((num_active + 2) * WINDOW) as u64;
        let mut cur_hist = 0usize;
        for (m, slot) in active.iter().enumerate() {
            windows.push(prev_win.clone());
            if m + 1 < num_active {
                cur_hist = resolve_phi_valid(
                    &slot.phi,
                    &prev_win,
                    cur_hist,
                    slot.tok.out_len,
                    &mut next_win,
                );
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }
        let d4 = delta_snap(s4, read_proc_snap());
        rep.window_map_ms += t4.elapsed().as_secs_f64() * 1000.0;
        rep.window_map_minflt += d4.minflt;

        // Stage 6: Parallel Pass 2 direct replay + stripe-fused CRC-32
        let s5 = read_proc_snap();
        let t5 = Instant::now();
        let mut rem = &mut out[base..base + total_len];
        let mut out_slices: Vec<&mut [u8]> = Vec::with_capacity(num_active);
        for slot in &active {
            let (head, tail) = rem.split_at_mut(slot.tok.out_len);
            out_slices.push(head);
            rem = tail;
        }
        let mut crcs: Vec<u32> = vec![0u32; num_active];
        let mut p2_worker_times: Vec<f64> = Vec::new();
        if threads == 1 || num_active == 1 {
            let tw = Instant::now();
            for m in 0..num_active {
                crcs[m] = replay_u8_fast_bce_direct_crc_stripe(
                    &active[m].tok,
                    &windows[m],
                    hist_lens[m],
                    out_slices[m],
                )?;
            }
            p2_worker_times.push(tw.elapsed().as_secs_f64() * 1000.0);
        } else {
            let next = AtomicUsize::new(0);
            let slice_slots: Vec<Mutex<&mut [u8]>> =
                out_slices.into_iter().map(Mutex::new).collect();
            let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            let err: Mutex<Option<Err>> = Mutex::new(None);
            let worker_count = threads.min(num_active);
            rep.thread_scopes_spawned += 1;
            let wt_mu: Mutex<Vec<f64>> = Mutex::new(Vec::with_capacity(worker_count));
            std::thread::scope(|sc| {
                for _ in 0..worker_count {
                    sc.spawn(|| {
                        let tw = Instant::now();
                        loop {
                            let m = next.fetch_add(1, Ordering::Relaxed);
                            if m >= num_active {
                                break;
                            }
                            if err.lock().unwrap().is_some() {
                                break;
                            }
                            let mut dst = slice_slots[m].lock().unwrap();
                            let r = replay_u8_fast_bce_direct_crc_stripe(
                                &active[m].tok,
                                &windows[m],
                                hist_lens[m],
                                &mut dst,
                            );
                            match r {
                                Ok(c) => **crc_slots[m].lock().unwrap() = c,
                                Err(e) => {
                                    let mut g = err.lock().unwrap();
                                    if g.is_none() {
                                        *g = Some(e);
                                    }
                                }
                            }
                        }
                        wt_mu.lock().unwrap().push(tw.elapsed().as_secs_f64() * 1000.0);
                    });
                }
            });
            drop(slice_slots);
            drop(crc_slots);
            if let Some(e) = err.into_inner().unwrap() {
                return Err(e);
            }
            p2_worker_times = wt_mu.into_inner().unwrap();
        }
        let d5 = delta_snap(s5, read_proc_snap());
        rep.pass2_ms += t5.elapsed().as_secs_f64() * 1000.0;
        rep.pass2_minflt += d5.minflt;
        rep.pass2_worker_sum_ms += p2_worker_times.iter().sum::<f64>();
        rep.pass2_worker_max_ms += p2_worker_times
            .iter()
            .copied()
            .fold(0.0_f64, f64::max);

        // Peak RSS snapshot INSIDE the call while BOTH `active` AND `out` are alive!
        let snap_peak = read_proc_snap();
        if snap_peak.vm_rss_kib > rep.rss_peak_inside_call_kib {
            rep.rss_peak_inside_call_kib = snap_peak.vm_rss_kib;
        }

        // Stage 7: CRC-32 combine + ISIZE verification
        let t6 = Instant::now();
        let mut h = crc32fast::Hasher::new();
        for (m, slot) in active.iter().enumerate() {
            let chunk_h =
                crc32fast::Hasher::new_with_initial_len(crcs[m], slot.tok.out_len as u64);
            h.combine(&chunk_h);
        }
        let got_crc = h.finalize();
        let end_byte = (member_end_bitpos / 8) as usize;
        pos = verify_trailer(raw, end_byte, got_crc, total_len as u32)?;
        rep.crc_trailer_ms += t6.elapsed().as_secs_f64() * 1000.0;

        rep.members += 1;
        rep.out_bytes += total_len;
        rep.crc32_last = got_crc;

        // Stage 8: Drop intermediates (`active`, `windows`, `hist_lens`, `crcs`) INSIDE the call!
        let t7 = Instant::now();
        drop(active);
        drop(windows);
        drop(hist_lens);
        drop(crcs);
        drop(prev_win);
        drop(next_win);
        rep.drop_intermediates_ms += t7.elapsed().as_secs_f64() * 1000.0;
    }

    rep.call_total_ms = t_call.elapsed().as_secs_f64() * 1000.0;
    let snap_after = read_proc_snap();
    let d_all = delta_snap(snap_start, snap_after);
    rep.call_total_minflt = d_all.minflt;
    rep.call_vol_ctxsw = d_all.vol_ctxsw;
    rep.call_nonvol_ctxsw = d_all.nonvol_ctxsw;
    rep.rss_after_call_kib = snap_after.vm_rss_kib;
    rep.hwm_after_call_kib = snap_after.vm_hwm_kib;
    rep.out_pages_4k = (rep.out_bytes as u64).div_ceil(4096);
    rep.out_hash_fnv = fnv1a_64(&out);

    Ok((out, rep))
}
