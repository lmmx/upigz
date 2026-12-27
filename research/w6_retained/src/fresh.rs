//! The retained fresh-output change: W6's `w6_fresh_w3_swar` with the caller's chunks.
//!
//! Cut from `research/w6_candidate/src/fresh_w6.rs` at `08209bd1`. The rejected schedules in that
//! file (longest chunk first, one flat window buffer) are gone. The function is unchanged but for its
//! token decoder, which is now this crate's copy (`w3_tokens`), to refuse incomplete codes.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use crate::fast_tables::Err;
use crate::pipeline::{append_chunk_plan, chunk_stop_bp, RunStats, FINDER};
use crate::swar_finder::{find_chunks_swar, find_chunks_swar_after};
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_w5_candidate::repairs::repaired_gzip::{
    parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded,
};

/// W3's `m3a_lin_composed` with its chunk finder replaced: chunk starts come from `swar_finder`,
/// which also knows of later gzip members, and the header, trailer and Huffman code checks are
/// strict. The token decoder, the ring, the replay and the schedule are otherwise W3's.
pub fn decode_fresh(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    use crate::w3_tokens::{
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

    let mut stats = RunStats::default();
    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }

        let t_f = Instant::now();
        let plan = find_chunks_swar(padded, body, data_len, chunk_bytes, threads, FINDER);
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
                        padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads, FINDER,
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
