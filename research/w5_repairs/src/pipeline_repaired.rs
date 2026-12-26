//! End-to-end glue composing all 4 standalone Wave 5 repaired modules:
//! - `repaired_gzip` (Defect 4: strict `data_len` bounds on header, body EOF, trailer)
//! - `repaired_finder` (Defect 2: interleaved stored-block check + member-boundary awareness)
//! - `repaired_replay` (Defect 1: `lits_len` + 8B zero-pad replay, zero scalar-tail cliff)
//! - `repaired_tables` (Defect 3: `build_opt_inline` + 3-step-preserving `L983` refill cleanup)

use crate::repaired_finder::{find_chunks_repaired, scan_next_member_header, FinderConfig};
use crate::repaired_gzip::{
    parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded, IN_PAD,
};
use crate::repaired_replay::{
    replay_u8_token_stream_repaired, replay_u8_token_stream_repaired_skip0,
};
use crate::repaired_tables::{DirectDecoderRepaired, REFILL_UNCOND};
use upigz_integration_candidate::fast_bce::Decoder as FindDecoder;
use upigz_integration_candidate::m3a::tokens::{RingLinear, TokenDecoder, TokenStream, WINDOW};
use upigz_integration_candidate::m3a::RewindSize;

pub type Err = &'static str;

#[derive(Default, Debug, Clone)]
pub struct RepairedStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub fake_member_skips: usize,
    pub out_bytes: usize,
    pub crc32_last: u32,
    pub build_slow_hits: u64,
}

/// Direct single-thread gzip decoder combining repaired `build_opt_inline`, 3-step-safe
/// `REFILL_MODE`, and strict `data_len` header/body-EOF/trailer verification.
pub fn decode_direct_repaired<const REFILL_MODE: u8>(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, RepairedStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if data_len > padded.len() || padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let mut dec = DirectDecoderRepaired::<REFILL_MODE>::default();
    let mut out = Vec::new();
    let mut stats = RepairedStats::default();
    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header_bounded(padded, pos, data_len)?;
        if body.checked_add(8).map_or(true, |x| x > data_len) {
            return Err("truncated gzip trailer");
        }
        let member_start = out.len();
        let end_bitpos = dec.decode_vec_bounded(padded, body, data_len, &mut out)?;
        let end_byte = verify_deflate_end_bounded(end_bitpos, body, data_len)?;
        let member_slice = &out[member_start..];
        let got_crc = crc32fast::hash(member_slice);
        let got_isize = member_slice.len() as u32;
        pos = verify_trailer_bounded(padded, end_byte, data_len, got_crc, got_isize)?;
        stats.members += 1;
        stats.chunks_found += 1;
        stats.chunks_kept += 1;
        stats.out_bytes += member_slice.len();
        stats.crc32_last = got_crc;
    }
    stats.build_slow_hits = dec.build_slow_hits;
    Ok((out, stats))
}

/// Convenience wrapper using the default `REFILL_UNCOND` variant.
pub fn decode_direct_repaired_default(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, RepairedStats), Err> {
    decode_direct_repaired::<REFILL_UNCOND>(padded, data_len)
}

/// Resolve a `u16` marker window `phi` against a concrete prior byte `window`.
#[inline]
fn resolve_phi(phi: &[u16; WINDOW], prev: &[u8; WINDOW], out_win: &mut [u8; WINDOW]) {
    for i in 0..WINDOW {
        let v = phi[i];
        out_win[i] = if v < 256 { v as u8 } else { prev[(v - 256) as usize] };
    }
}

/// End-to-end M3a `fresh` decoder combining repaired finder (Defect 2), repaired replay
/// (Defect 1), and strict `data_len` header/EOF/trailer verification (Defect 4).
/// Gracefully handles fake `1f 8b 08` headers embedded inside compressed payloads!
pub fn decode_m3a_fresh_repaired(
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
    finder_cfg: FinderConfig,
    skip_zero_lit: bool,
) -> Result<(Vec<u8>, RepairedStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if data_len > padded.len() || padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let chunk_bytes = chunk_bytes.max(1);
    let mut out = Vec::new();
    let mut stats = RepairedStats::default();
    let mut pos = 0usize;
    let mut find_dec = FindDecoder::default();
    let mut dec = TokenDecoder::default();
    let mut ring = RingLinear::new(rewind);

    while pos < data_len {
        let body = parse_header_bounded(padded, pos, data_len)?;
        if body.checked_add(8).map_or(true, |x| x > data_len) {
            return Err("truncated gzip trailer");
        }
        let body_end_global = data_len - 8;

        // Discover initial chunk plan (bounded by provisional member candidate if member_aware).
        let plan = find_chunks_repaired(padded, body, data_len, chunk_bytes, 1, finder_cfg);
        let mut s = plan.starts;
        let mut bounded_by_cand = plan.bounded_by_candidate;
        let mut next_cand = plan.next_header_candidate;
        let mut prov_end = plan.provisional_body_end;
        stats.chunks_found += s.len().saturating_sub(1);

        // Pass 1: decode chunk 0 first, then chain against surviving starts `s[j]`.
        let mut active: Vec<(TokenStream, Box<[u16; WINDOW]>)> = Vec::new();
        let mut cur_start = s[0];
        let mut j = 1usize;
        let mut member_end_bitpos = 0u64;

        loop {
            let mut tok = TokenStream::default();
            let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
            let mut stop_bp = if j < s.len() - 1 { s[j] } else { u64::MAX };

            // Bound stop_bp at provisional member end so we detect fake `1f 8b 08` if reached
            // without BFINAL=1 (actually Pass 1 stops only on block boundary >= stop_bp, which is
            // exact for continuation!).
            if bounded_by_cand && stop_bp == u64::MAX {
                stop_bp = (prov_end as u64).saturating_mul(8).saturating_add(8);
            }

            dec.run_tokens_fused_lin_start_bce(
                padded,
                cur_start,
                stop_bp,
                &mut tok,
                &mut ring,
                &mut phi,
            )?;

            loop {
                if tok.finished {
                    tok.finalize_cmds();
                    let end_bp = tok.end_bitpos;
                    active.push((tok, phi));
                    member_end_bitpos = end_bp;
                    break;
                }
                // If we stopped because of a provisional candidate boundary (NOT BFINAL=1),
                // the candidate header was fake payload bytes — skip past it and keep decoding!
                let cur_byte = (tok.end_bitpos / 8) as usize;
                if bounded_by_cand && j >= s.len() - 1 && cur_byte >= prov_end {
                    stats.fake_member_skips += 1;
                    let mut search_from = next_cand
                        .map(|c| c.saturating_add(1))
                        .unwrap_or_else(|| cur_byte.saturating_add(1));
                    let mut found_ahead = None;
                    while let Some(cand2) =
                        scan_next_member_header(&mut find_dec, padded, data_len, search_from, data_len)
                    {
                        let p2 = cand2.saturating_sub(8);
                        let ns2 = (p2 as u64).saturating_mul(8).saturating_add(8);
                        if ns2 > tok.end_bitpos {
                            found_ahead = Some((cand2, p2, ns2));
                            break;
                        }
                        stats.fake_member_skips += 1;
                        search_from = cand2.saturating_add(1);
                    }
                    if let Some((cand2, p2, new_stop)) = found_ahead {
                        prov_end = p2;
                        next_cand = Some(cand2);
                        bounded_by_cand = true;
                        let prev_bp = tok.end_bitpos;
                        dec.run_tokens_fused_lin_continue_bce(
                            padded,
                            new_stop,
                            &mut tok,
                            &mut ring,
                            &mut phi,
                        )?;
                        if !tok.finished && tok.end_bitpos <= prev_bp {
                            return Err("chunk chaining made no progress");
                        }
                        continue;
                    } else {
                        bounded_by_cand = false;
                        next_cand = None;
                        prov_end = body_end_global;
                        // Re-discover remaining chunks in `[cur_byte, data_len - 8)` if span is large.
                        if body_end_global.saturating_sub(cur_byte) > chunk_bytes {
                            let rem_cfg = FinderConfig {
                                member_aware: false,
                                ..finder_cfg
                            };
                            let rem_plan = find_chunks_repaired(
                                padded,
                                cur_byte,
                                data_len,
                                chunk_bytes,
                                1,
                                rem_cfg,
                            );
                            if rem_plan.starts.len() > 2 {
                                stats.chunks_found += rem_plan.starts.len() - 2;
                                // Append newly discovered interior starts after current position.
                                s.pop(); // remove u64::MAX
                                for &ns in &rem_plan.starts[1..rem_plan.starts.len() - 1] {
                                    if ns > tok.end_bitpos {
                                        s.push(ns);
                                    }
                                }
                                s.push(u64::MAX);
                            }
                        }
                        let new_stop = if j < s.len() - 1 { s[j] } else { u64::MAX };
                        let prev_bp = tok.end_bitpos;
                        dec.run_tokens_fused_lin_continue_bce(
                            padded,
                            new_stop,
                            &mut tok,
                            &mut ring,
                            &mut phi,
                        )?;
                        if !tok.finished && tok.end_bitpos <= prev_bp {
                            return Err("chunk chaining made no progress");
                        }
                        continue;
                    }
                }

                // Skip any false-positive candidate starts strictly behind `tok.end_bitpos`.
                while j < s.len() - 1 && s[j] < tok.end_bitpos {
                    stats.fp_recoveries += 1;
                    j += 1;
                }
                if j < s.len() - 1 && tok.end_bitpos == s[j] {
                    tok.finalize_cmds();
                    active.push((tok, phi));
                    cur_start = s[j];
                    j += 1;
                    break;
                }
                // Continue past false positive up to next surviving start.
                let next_stop = if j < s.len() - 1 {
                    s[j]
                } else if bounded_by_cand {
                    (prov_end as u64).saturating_mul(8).saturating_add(8)
                } else {
                    u64::MAX
                };
                let prev_bp = tok.end_bitpos;
                dec.run_tokens_fused_lin_continue_bce(
                    padded,
                    next_stop,
                    &mut tok,
                    &mut ring,
                    &mut phi,
                )?;
                if !tok.finished && tok.end_bitpos <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            if active.last().is_some_and(|(t, _)| t.finished) {
                break;
            }
        }

        // Strict deflate body EOF check (Defect 4).
        let end_byte = verify_deflate_end_bounded(member_end_bitpos, body, data_len)?;

        // Pass 2: resolve concrete windows and replay with Defect 1 repaired replay.
        let total_len: usize = active.iter().map(|(t, _)| t.out_len).sum();
        let mut member_out = vec![0u8; total_len];
        let mut prev_win = [0u8; WINDOW];
        let mut next_win = [0u8; WINDOW];
        let mut hist_len = 0usize;
        let mut off = 0usize;
        let mut member_h = crc32fast::Hasher::new();

        for (tok, phi) in &mut active {
            let chunk_out = &mut member_out[off..off + tok.out_len];
            let chunk_crc = if skip_zero_lit {
                replay_u8_token_stream_repaired_skip0(tok, &prev_win, hist_len, chunk_out)?
            } else {
                replay_u8_token_stream_repaired(tok, &prev_win, hist_len, chunk_out)?
            };
            let ch = crc32fast::Hasher::new_with_initial_len(chunk_crc, tok.out_len as u64);
            member_h.combine(&ch);
            resolve_phi(phi, &prev_win, &mut next_win);
            prev_win = next_win;
            hist_len = hist_len.saturating_add(tok.out_len).min(WINDOW);
            off += tok.out_len;
        }
        if out.is_empty() {
            out = member_out;
        } else {
            out.extend_from_slice(&member_out);
        }

        let got_crc = member_h.finalize();
        pos = verify_trailer_bounded(padded, end_byte, data_len, got_crc, total_len as u32)?;
        stats.members += 1;
        stats.chunks_kept += active.len();
        stats.out_bytes += total_len;
        stats.crc32_last = got_crc;
    }

    Ok((out, stats))
}
