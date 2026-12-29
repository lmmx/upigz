#![forbid(unsafe_code)]
//! Parallel Pass-1 History Construction & Late-Extinction Composition for `SF-TOK`.
//!
//! All mechanisms run safely inside Pass 1 (zero `unsafe`, zero extra heap beyond
//! the existing `R192K` `RingLinear` scratch buffer and `phi: [u16; WINDOW]`):
//! - `M1`: Exact backward demand-driven ancestry (`backtrace_phi`), `O(1)` RLE splicing,
//!   reusing `ring.buf[..3 * WINDOW]` and a 4 KiB stack-resident `demand: [u64; 512]`.
//! - `M2`: Budgeted `backtrace_phi` (`max_back_bytes`, `max_work_steps`).
//! - `M3`: Decoupled forward `u16` ring replay (`forward_replay_phi`) over `tok.cmds`.
//! - `L1`: Sparse block-boundary `backtrace_phi` late-extinction check (`0` hot-loop cost).
//! - `L2`: Sparse block-boundary trailing-window `S1` clean-ancestry check.

use crate::sftok_ext::materialize_window_ring;
use crate::tokens::{
    copy_match_u16_w5_pub, ensure_tail_cap, RingLinear, TokenStream, LIT_ONLY_TAG, SYM_BASE, WINDOW,
};

const W_MASK: usize = WINDOW - 1;
const DEMAND_WORDS: usize = WINDOW / 64; // 512 * 8 = 4096 B (L1-resident on stack)
const NONE_IDX: u16 = 0xFFFF;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BacktraceResult {
    pub completed: bool,
    pub concrete_window: bool,
    pub live_rem: usize,
    pub active_pos_rem: usize,
    pub cmds_visited: usize,
    pub bytes_walked: usize,
    pub work_steps: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DecaySample {
    pub back_bytes: usize,
    pub live: usize,
    pub active_pos: usize,
}

#[inline(always)]
fn splice_or_move(
    demand: &mut [u64; DEMAND_WORDS],
    head: &mut [u16],
    tail: &mut [u16],
    next: &mut [u16],
    q_dst: usize,
    q_src: usize,
    active_pos: &mut usize,
) {
    let h_d = head[q_dst];
    let t_d = tail[q_dst];
    demand[q_dst >> 6] &= !(1u64 << (q_dst & 63));
    let sw = q_src >> 6;
    let sb = 1u64 << (q_src & 63);
    if (demand[sw] & sb) != 0 {
        next[tail[q_src] as usize] = h_d;
        tail[q_src] = t_d;
        *active_pos -= 1;
    } else {
        demand[sw] |= sb;
        head[q_src] = h_d;
        tail[q_src] = t_d;
    }
}

#[inline(always)]
fn resolve_list_to_val(
    demand: &mut [u64; DEMAND_WORDS],
    head: &[u16],
    next: &[u16],
    phi: &mut [u16; WINDOW],
    q: usize,
    val: u16,
    live: &mut usize,
    active_pos: &mut usize,
) {
    demand[q >> 6] &= !(1u64 << (q & 63));
    let mut cur = head[q];
    while cur != NONE_IDX {
        phi[cur as usize] = val;
        *live -= 1;
        cur = next[cur as usize];
    }
    *active_pos -= 1;
}

/// Core backward demand-driven ancestry resolver.
/// Does NOT require `tok.finalized` and does NOT mutate `tok.cmds` or `tok.lits`.
/// Safe to invoke mid-chunk (e.g. before `ContinueFront` or at block boundaries).
pub fn backtrace_phi(
    tok: &TokenStream,
    scratch_ring: &mut [u16],
    phi: &mut [u16; WINDOW],
    max_back_bytes: usize,
    max_work_steps: usize,
) -> BacktraceResult {
    backtrace_phi_inner(tok, scratch_ring, phi, max_back_bytes, max_work_steps, None)
}

/// Diagnostic variant recording `(live, active_pos)` at backward distance checkpoints.
pub fn backtrace_decay_profile(
    tok: &TokenStream,
    scratch_ring: &mut [u16],
    phi: &mut [u16; WINDOW],
    checkpoints: &[usize],
) -> (BacktraceResult, Vec<DecaySample>) {
    let mut samples = Vec::with_capacity(checkpoints.len());
    let mut prof = (checkpoints, 0usize, &mut samples);
    let res = backtrace_phi_inner(tok, scratch_ring, phi, usize::MAX, usize::MAX, Some(&mut prof));
    (res, samples)
}

fn backtrace_phi_inner(
    tok: &TokenStream,
    scratch_ring: &mut [u16],
    phi: &mut [u16; WINDOW],
    max_back_bytes: usize,
    max_work_steps: usize,
    mut profiler: Option<&mut (&[usize], usize, &mut Vec<DecaySample>)>,
) -> BacktraceResult {
    assert!(scratch_ring.len() >= 3 * WINDOW, "scratch_ring needs >= 3*WINDOW u16s");
    let (head, rest) = scratch_ring[..3 * WINDOW].split_at_mut(WINDOW);
    let (tail, next) = rest.split_at_mut(WINDOW);

    let total = tok.prefix_len;
    let mut demand = [0u64; DEMAND_WORDS];
    let mut live = 0usize;
    let mut active_pos = 0usize;
    let mut any_symbolic = false;

    let start_pos = total as isize - WINDOW as isize;
    for i in 0..WINDOW {
        let pos = start_pos + i as isize;
        if pos < 0 {
            phi[i] = SYM_BASE | ((pos + WINDOW as isize) as u16);
            any_symbolic = true;
        } else {
            let q = (pos as usize) & W_MASK;
            demand[q >> 6] |= 1u64 << (q & 63);
            head[q] = i as u16;
            tail[q] = i as u16;
            next[i] = NONE_IDX;
            live += 1;
            active_pos += 1;
        }
    }

    if live == 0 {
        return BacktraceResult {
            completed: true,
            concrete_window: !any_symbolic && total >= WINDOW,
            live_rem: 0,
            active_pos_rem: 0,
            cmds_visited: 0,
            bytes_walked: 0,
            work_steps: 0,
        };
    }

    let mut p = total;
    let mut lit_pos = if tok.finalized {
        tok.lits_len
    } else {
        tok.lits.len()
    };
    let mut cmds_visited = 0usize;
    let mut work_steps = 0usize;

    macro_rules! record_profile {
        () => {
            if let Some(ref mut pr) = profiler {
                let bw = total - p;
                while pr.1 < pr.0.len() && bw >= pr.0[pr.1] {
                    pr.2.push(DecaySample {
                        back_bytes: bw,
                        live,
                        active_pos,
                    });
                    pr.1 += 1;
                }
            }
        };
    }

    macro_rules! walk_lit_run {
        ($run_len:expr) => {{
            let run = $run_len as usize;
            if run > 0 {
                let p_end = p;
                let p_start = p_end - run;
                let lit_start = lit_pos - run;
                let mut cur_end = p_end;
                while cur_end > p_start && live > 0 {
                    let q_end = cur_end & W_MASK;
                    let seg_len = if q_end == 0 {
                        (cur_end - p_start).min(WINDOW)
                    } else {
                        (cur_end - p_start).min(q_end)
                    };
                    let seg_hi = if q_end == 0 { WINDOW } else { q_end };
                    let seg_lo = seg_hi - seg_len;
                    let abs_lo = cur_end - seg_len;

                    let wi_lo = seg_lo >> 6;
                    let wi_hi = (seg_hi - 1) >> 6;
                    for wi in (wi_lo..=wi_hi).rev() {
                        let bit_lo = if wi == wi_lo { seg_lo & 63 } else { 0 };
                        let bit_hi = if wi == wi_hi { (seg_hi - 1) & 63 } else { 63 };
                        let mask = if bit_hi == 63 {
                            !0u64 << bit_lo
                        } else {
                            ((1u64 << (bit_hi + 1)) - 1) & (!0u64 << bit_lo)
                        };
                        let mut w = demand[wi] & mask;
                        if w != 0 {
                            demand[wi] &= !w;
                            while w != 0 {
                                let b = 63 - w.leading_zeros() as usize;
                                w &= !(1u64 << b);
                                let q = (wi << 6) | b;
                                let abs_p = abs_lo + (q - seg_lo);
                                let lit_byte = tok.lits[lit_start + (abs_p - p_start)];
                                let val = lit_byte as u16;
                                let mut cur = head[q];
                                while cur != NONE_IDX {
                                    phi[cur as usize] = val;
                                    live -= 1;
                                    cur = next[cur as usize];
                                }
                                active_pos -= 1;
                                work_steps += 1;
                            }
                        }
                    }
                    cur_end -= seg_len;
                }
                p = p_start;
                lit_pos = lit_start;
            }
        }};
    }

    macro_rules! walk_sym_subrange {
        ($p_start:expr, $p_end:expr) => {{
            let p_start = $p_start;
            let p_end = $p_end;
            let mut cur_end = p_end;
            while cur_end > p_start && live > 0 {
                let q_end = cur_end & W_MASK;
                let seg_len = if q_end == 0 {
                    (cur_end - p_start).min(WINDOW)
                } else {
                    (cur_end - p_start).min(q_end)
                };
                let seg_hi = if q_end == 0 { WINDOW } else { q_end };
                let seg_lo = seg_hi - seg_len;
                let abs_lo = cur_end - seg_len;

                let wi_lo = seg_lo >> 6;
                let wi_hi = (seg_hi - 1) >> 6;
                for wi in (wi_lo..=wi_hi).rev() {
                    let bit_lo = if wi == wi_lo { seg_lo & 63 } else { 0 };
                    let bit_hi = if wi == wi_hi { (seg_hi - 1) & 63 } else { 63 };
                    let mask = if bit_hi == 63 {
                        !0u64 << bit_lo
                    } else {
                        ((1u64 << (bit_hi + 1)) - 1) & (!0u64 << bit_lo)
                    };
                    let mut w = demand[wi] & mask;
                    if w != 0 {
                        demand[wi] &= !w;
                        while w != 0 {
                            let b = 63 - w.leading_zeros() as usize;
                            w &= !(1u64 << b);
                            let q = (wi << 6) | b;
                            let abs_p = abs_lo + (q - seg_lo);
                            // dist == WINDOW and abs_p < WINDOW => source is W_in[abs_p]
                            let sym = SYM_BASE | (abs_p as u16);
                            any_symbolic = true;
                            let mut cur = head[q];
                            while cur != NONE_IDX {
                                phi[cur as usize] = sym;
                                live -= 1;
                                cur = next[cur as usize];
                            }
                            active_pos -= 1;
                            work_steps += 1;
                        }
                    }
                }
                cur_end -= seg_len;
            }
        }};
    }

    if tok.pending_lit_run > 0 {
        walk_lit_run!(tok.pending_lit_run);
        record_profile!();
        if live == 0 {
            return BacktraceResult {
                completed: true,
                concrete_window: !any_symbolic && total >= WINDOW,
                live_rem: 0,
                active_pos_rem: 0,
                cmds_visited: 0,
                bytes_walked: total - p,
                work_steps,
            };
        }
    }

    for &cmd in tok.cmds.iter().rev() {
        let bytes_walked = total - p;
        if bytes_walked >= max_back_bytes || work_steps >= max_work_steps {
            return BacktraceResult {
                completed: false,
                concrete_window: false,
                live_rem: live,
                active_pos_rem: active_pos,
                cmds_visited,
                bytes_walked,
                work_steps,
            };
        }
        cmds_visited += 1;
        if cmd >= LIT_ONLY_TAG {
            walk_lit_run!(cmd - LIT_ONLY_TAG);
            record_profile!();
            if live == 0 {
                return BacktraceResult {
                    completed: true,
                    concrete_window: !any_symbolic && total >= WINDOW,
                    live_rem: 0,
                    active_pos_rem: 0,
                    cmds_visited,
                    bytes_walked: total - p,
                    work_steps,
                };
            }
            continue;
        }

        let lit_run = cmd >> 23;
        let len = (((cmd >> 15) & 0xff) as usize) + 3;
        let dist = ((cmd & 0x7fff) as usize) + 1;
        let p_end = p;
        let p_start = p_end - len;

        if dist == WINDOW {
            // For abs_dst >= WINDOW, q_src == q_dst so lists stay put in O(1).
            // Only abs_dst < WINDOW resolves immediately to SYM_BASE | abs_dst.
            if p_start < WINDOW {
                walk_sym_subrange!(p_start, p_end.min(WINDOW));
            }
        } else {
            let mut cur_end = p_end;
            while cur_end > p_start && live > 0 {
                let q_end = cur_end & W_MASK;
                let seg_len = if q_end == 0 {
                    (cur_end - p_start).min(WINDOW)
                } else {
                    (cur_end - p_start).min(q_end)
                };
                let seg_hi = if q_end == 0 { WINDOW } else { q_end };
                let seg_lo = seg_hi - seg_len;
                let abs_lo = cur_end - seg_len;

                let wi_lo = seg_lo >> 6;
                let wi_hi = (seg_hi - 1) >> 6;
                for wi in (wi_lo..=wi_hi).rev() {
                    let bit_lo = if wi == wi_lo { seg_lo & 63 } else { 0 };
                    let bit_hi = if wi == wi_hi { (seg_hi - 1) & 63 } else { 63 };
                    let mut rem_mask = if bit_hi == 63 {
                        !0u64 << bit_lo
                    } else {
                        ((1u64 << (bit_hi + 1)) - 1) & (!0u64 << bit_lo)
                    };
                    loop {
                        let w = demand[wi] & rem_mask;
                        if w == 0 {
                            break;
                        }
                        let b = 63 - w.leading_zeros() as usize;
                        rem_mask = if b == 0 {
                            0
                        } else {
                            rem_mask & ((1u64 << b) - 1)
                        };
                        let q_dst = (wi << 6) | b;
                        let abs_dst = abs_lo + (q_dst - seg_lo);
                        work_steps += 1;
                        if abs_dst < dist {
                            let sym = SYM_BASE | ((abs_dst + WINDOW - dist) as u16);
                            any_symbolic = true;
                            resolve_list_to_val(
                                &mut demand,
                                head,
                                next,
                                phi,
                                q_dst,
                                sym,
                                &mut live,
                                &mut active_pos,
                            );
                        } else {
                            let q_src = (abs_dst - dist) & W_MASK;
                            splice_or_move(
                                &mut demand,
                                head,
                                tail,
                                next,
                                q_dst,
                                q_src,
                                &mut active_pos,
                            );
                        }
                    }
                }
                cur_end -= seg_len;
            }
        }
        p = p_start;
        if live == 0 {
            record_profile!();
            return BacktraceResult {
                completed: true,
                concrete_window: !any_symbolic && total >= WINDOW,
                live_rem: 0,
                active_pos_rem: 0,
                cmds_visited,
                bytes_walked: total - p,
                work_steps,
            };
        }

        if lit_run > 0 {
            walk_lit_run!(lit_run);
            if live == 0 {
                record_profile!();
                return BacktraceResult {
                    completed: true,
                    concrete_window: !any_symbolic && total >= WINDOW,
                    live_rem: 0,
                    active_pos_rem: 0,
                    cmds_visited,
                    bytes_walked: total - p,
                    work_steps,
                };
            }
        }
        record_profile!();
    }

    // Reached p == 0: remaining demanded slots belong to W_in[q]
    for wi in 0..DEMAND_WORDS {
        let mut w = demand[wi];
        if w != 0 {
            while w != 0 {
                let b = w.trailing_zeros() as usize;
                w &= !(1u64 << b);
                let q = (wi << 6) | b;
                let sym = SYM_BASE | (q as u16);
                any_symbolic = true;
                let mut cur = head[q];
                while cur != NONE_IDX {
                    phi[cur as usize] = sym;
                    live -= 1;
                    cur = next[cur as usize];
                }
                active_pos -= 1;
            }
            demand[wi] = 0;
        }
    }
    debug_assert_eq!(live, 0);
    debug_assert_eq!(active_pos, 0);

    BacktraceResult {
        completed: true,
        concrete_window: !any_symbolic && total >= WINDOW,
        live_rem: 0,
        active_pos_rem: 0,
        cmds_visited,
        bytes_walked: total - p,
        work_steps,
    }
}

/// Decoupled forward `u16` ring replay (`M3`): replays `tok.cmds` + `tok.lits`
/// (+ `tok.pending_lit_run`) into `ring` (no Huffman decode, no bit buffer) and fills `phi`.
pub fn forward_replay_phi(tok: &TokenStream, ring: &mut RingLinear, phi: &mut [u16; WINDOW]) {
    ring.reset();
    let rewind_at = ring.rewind_at;
    let buf = &mut ring.buf;
    let mut o = WINDOW;
    let mut lp = 0usize;
    let lits = if tok.finalized {
        &tok.lits[..tok.lits_len]
    } else {
        &tok.lits[..]
    };

    macro_rules! push_lits {
        ($n:expr) => {{
            let mut rem = $n as usize;
            while rem > 0 {
                if o >= rewind_at {
                    buf.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let take = rem.min((rewind_at - o).max(1));
                for (dst, &b) in buf[o..o + take].iter_mut().zip(&lits[lp..lp + take]) {
                    *dst = b as u16;
                }
                o += take;
                lp += take;
                rem -= take;
            }
        }};
    }

    for &cmd in &tok.cmds {
        if cmd >= LIT_ONLY_TAG {
            push_lits!(cmd - LIT_ONLY_TAG);
            continue;
        }
        let lit_run = cmd >> 23;
        if lit_run > 0 {
            push_lits!(lit_run);
        }
        if o >= rewind_at {
            buf.copy_within(o - WINDOW..o, 0);
            o = WINDOW;
        }
        let len = (((cmd >> 15) & 0xff) as usize) + 3;
        let dist = ((cmd & 0x7fff) as usize) + 1;
        copy_match_u16_w5_pub(buf, o, len, dist);
        o += len;
    }

    if tok.pending_lit_run > 0 {
        push_lits!(tok.pending_lit_run);
    }

    ring.o = o;
    ring.total_out = tok.prefix_len;
    ring.finish(phi);
}

/// Sparse block-boundary trailing-window `S1` clean-ancestry check (`L2`).
/// Scans backwards from `tok.prefix_len` until either a match crosses `clean_since`
/// or `WINDOW` contiguous bytes are proven clean (self-contained in trailing commands).
/// If clean, materializes the concrete trailing window into `tok.tail_buf[..WINDOW]`.
pub fn s1_check_trailing(
    tok: &mut TokenStream,
    lit_run_pending: u32,
    max_back_bytes: usize,
) -> Result<(bool, usize), crate::fast_tables::Err> {
    if tok.prefix_len < WINDOW {
        return Ok((false, 0));
    }
    // Check if the trailing `WINDOW` bytes only reference positions >= `tok.prefix_len - WINDOW`
    // (Wait: more generally, find a cut `clean_p <= tok.prefix_len - WINDOW` where no match in
    // `[clean_p, tok.prefix_len)` has `p_dst - dist < clean_p`.)
    let total = tok.prefix_len;
    let target_clean = total - WINDOW;
    let mut min_src = target_clean;
    let mut p = total.saturating_sub(lit_run_pending as usize);
    let mut lit_pos = (if tok.finalized {
        tok.lits_len
    } else {
        tok.lits.len()
    })
    .saturating_sub(lit_run_pending as usize);

    // If pending literals alone already cover WINDOW bytes, we're trivially clean!
    if lit_run_pending as usize >= WINDOW {
        tok.pending_lit_run = lit_run_pending;
        tok.finalize_cmds();
        let src_start = tok.lits_len - WINDOW;
        ensure_tail_cap(&mut tok.tail_buf, 2 * WINDOW + 512);
        tok.tail_buf[..WINDOW].copy_from_slice(&tok.lits[src_start..tok.lits_len]);
        return Ok((true, WINDOW));
    }

    let mut cut_cmd_idx = tok.cmds.len();
    let mut cut_lit_idx = lit_pos;
    let mut found = false;

    for (idx_rev, &cmd) in tok.cmds.iter().enumerate().rev() {
        if total - p > max_back_bytes {
            break;
        }
        if cmd >= LIT_ONLY_TAG {
            let run = (cmd - LIT_ONLY_TAG) as usize;
            p -= run;
            lit_pos -= run;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xff) as usize) + 3;
            let dist = ((cmd & 0x7fff) as usize) + 1;
            let p_start = p - len;
            if p_start < dist {
                // Reaches into W_in — cannot be self-contained!
                return Ok((false, 0));
            }
            let src_lo = p_start - dist;
            if src_lo < min_src {
                min_src = src_lo;
            }
            p = p_start - lit_run;
            lit_pos -= lit_run;
        }
        if p <= min_src && p <= target_clean {
            // Every match in `tok.cmds[idx_rev..]` has source >= p!
            cut_cmd_idx = idx_rev;
            cut_lit_idx = lit_pos;
            found = true;
            break;
        }
    }

    if !found {
        return Ok((false, 0));
    }
    tok.pending_lit_run = lit_run_pending;
    tok.finalize_cmds();
    let mat_b = materialize_window_ring(tok, cut_cmd_idx, cut_lit_idx, false)?;
    Ok((true, mat_b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{RewindSize, TokenDecoder};
    use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};

    fn xorshift(s: &mut u64) -> u64 {
        let mut x = *s;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *s = x;
        x
    }

    fn verify_phi_matches_bridge(gz: &[u8], split_frac: Option<f64>, tag: &str) {
        let body_end = gz.len() - 8;
        let mut padded = gz.to_vec();
        padded.resize(gz.len() + 64, 0);
        let stop_bp = match split_frac {
            Some(f) => 80 + ((((body_end * 8 - 80) as f64) * f) as u64),
            None => u64::MAX,
        };

        let mut dec = TokenDecoder::default();
        let mut tok_b = TokenStream::default();
        let mut ring_b = RingLinear::new(RewindSize::R192K);
        let mut phi_b: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        dec.run_start::<true, true, false>(&padded, body_end, 80, stop_bp, &mut tok_b, &mut ring_b, &mut phi_b)
            .expect("bridge start");

        // Skip cases where BridgePhi hit dynamic/stored extinction (we only compare non-extinct phi)
        if tok_b.extinct {
            return;
        }
        // Check exact backtrace_phi on unfinalized tok_b (tests pending_lit_run > 0!)
        let mut phi_bt: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        let mut scratch = vec![0u16; 3 * WINDOW];
        let res = backtrace_phi(&tok_b, &mut scratch, &mut phi_bt, usize::MAX, usize::MAX);
        assert!(res.completed, "{tag}: backtrace did not complete");
        assert_eq!(
            &phi_bt[..],
            &phi_b[..],
            "{tag}: unfinalized backtrace_phi mismatch (prefix_len={}, pending={})",
            tok_b.prefix_len,
            tok_b.pending_lit_run
        );
        let want_concrete = phi_b.iter().all(|&v| v < SYM_BASE);
        assert_eq!(
            res.concrete_window,
            want_concrete && tok_b.prefix_len >= WINDOW,
            "{tag}: concrete_window flag mismatch"
        );

        // Check decoupled forward_replay_phi on unfinalized tok_b
        let mut ring_f = RingLinear::new(RewindSize::R192K);
        let mut phi_f: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        forward_replay_phi(&tok_b, &mut ring_f, &mut phi_f);
        assert_eq!(&phi_f[..], &phi_b[..], "{tag}: unfinalized forward_replay_phi mismatch");

        // Check both again after finalize_cmds()
        tok_b.finalize_cmds();
        let res2 = backtrace_phi(&tok_b, &mut scratch, &mut phi_bt, usize::MAX, usize::MAX);
        assert!(res2.completed);
        assert_eq!(&phi_bt[..], &phi_b[..], "{tag}: finalized backtrace_phi mismatch");
        forward_replay_phi(&tok_b, &mut ring_f, &mut phi_f);
        assert_eq!(&phi_f[..], &phi_b[..], "{tag}: finalized forward_replay_phi mismatch");
    }

    #[test]
    fn fuzz_backtrace_and_fwd_phi_exact_vs_bridge() {
        let mut seed = 0xBADC_0FFE_5EED_0001u64;
        for case in 0..64usize {
            let len = match case % 8 {
                0 => 500 + (xorshift(&mut seed) as usize % 2000),
                1 => 30_000 + (xorshift(&mut seed) as usize % 5000),
                2 => 32_768 + (xorshift(&mut seed) as usize % 256),
                3 => 65_536 + (xorshift(&mut seed) as usize % 40_000),
                4 => 140_000 + (xorshift(&mut seed) as usize % 60_000),
                5 => 300_000 + (xorshift(&mut seed) as usize % 150_000),
                6 => 600_000 + (xorshift(&mut seed) as usize % 200_000),
                _ => 80_000 + (xorshift(&mut seed) as usize % 10_000),
            };
            let mut raw = vec![0u8; len];
            match case % 6 {
                0 => {
                    // Long RLE runs (dist == 1 and small dist)
                    let mut i = 0;
                    while i < len {
                        let b = (xorshift(&mut seed) % 16) as u8;
                        let r = 1 + (xorshift(&mut seed) as usize % 512);
                        for j in i..(i + r).min(len) {
                            raw[j] = b;
                        }
                        i += r;
                    }
                }
                1 => {
                    // Period ~32768 to trigger dist == WINDOW!
                    let pat: Vec<u8> = (0..32768).map(|_| (xorshift(&mut seed) % 200) as u8).collect();
                    for (i, b) in raw.iter_mut().enumerate() {
                        *b = pat[i % pat.len()];
                    }
                }
                2 => {
                    // Period 32767 (dist == WINDOW - 1)
                    let pat: Vec<u8> = (0..32767).map(|_| (xorshift(&mut seed) % 180) as u8).collect();
                    for (i, b) in raw.iter_mut().enumerate() {
                        *b = pat[i % pat.len()];
                    }
                }
                3 => {
                    // Structured repeating JSON-like (long-lived dynamic matches)
                    let pat = b"{\"k\":\"parplay_exact_phi_verification\",\"v\":123456}\n";
                    for (i, b) in raw.iter_mut().enumerate() {
                        *b = pat[i % pat.len()];
                    }
                }
                4 => {
                    // High-entropy prefix then structured
                    let split = (len / 2).min(40_000);
                    for b in &mut raw[..split] {
                        *b = xorshift(&mut seed) as u8;
                    }
                    let pat = b"ABCDEFGH12345678";
                    for (i, b) in raw[split..].iter_mut().enumerate() {
                        *b = pat[i % pat.len()];
                    }
                }
                _ => {
                    // Mixed alphabet
                    for b in &mut raw {
                        *b = (xorshift(&mut seed) % 48) as u8;
                    }
                }
            }
            let lvl = [1u8, 6, 9][case % 3];
            let defl = miniz_oxide::deflate::compress_to_vec(&raw, lvl);
            let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
            verify_phi_matches_bridge(&gz, None, &format!("case={case} full"));
            if case % 4 == 0 && gz.len() > 200 {
                verify_phi_matches_bridge(&gz, Some(0.37), &format!("case={case} split=0.37"));
                verify_phi_matches_bridge(&gz, Some(0.73), &format!("case={case} split=0.73"));
            }
        }
    }

    #[test]
    fn backtrace_dist_window_and_rle_edge_cases() {
        let mut tok = TokenStream::default();
        // Emit 32768 literals (0..256 cycling), then match dist=32768 len=100, then RLE match dist=1 len=50,
        // then dist=32767 len=10, then pending_lit_run=5.
        for i in 0..WINDOW {
            tok.lits.push((i & 0xff) as u8);
        }
        tok.cmds.push(LIT_ONLY_TAG | (WINDOW as u32));
        // match len=100 (97<<15), dist=32768 (32767)
        tok.cmds.push((97u32 << 15) | 32767);
        // match len=50 (47<<15), dist=1 (0)
        tok.cmds.push((47u32 << 15) | 0);
        // match len=10 (7<<15), dist=32767 (32766)
        tok.cmds.push((7u32 << 15) | 32766);
        // pending literal run of 5 bytes
        for b in [0xAA, 0xBB, 0xCC, 0xDD, 0xEE] {
            tok.lits.push(b);
        }
        tok.pending_lit_run = 5;
        tok.prefix_len = WINDOW + 100 + 50 + 10 + 5;

        let mut ring_f = RingLinear::new(RewindSize::R192K);
        let mut phi_f: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        forward_replay_phi(&tok, &mut ring_f, &mut phi_f);

        let mut scratch = vec![0u16; 3 * WINDOW];
        let mut phi_bt: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        let res = backtrace_phi(&tok, &mut scratch, &mut phi_bt, usize::MAX, usize::MAX);
        assert!(res.completed);
        assert!(res.concrete_window);
        assert_eq!(&phi_bt[..], &phi_f[..]);

        // Test sparse budget abort returns completed=false cleanly
        let res_b = backtrace_phi(&tok, &mut scratch, &mut phi_bt, 16, usize::MAX);
        assert!(!res_b.completed);

        // Explicit dist=32767, len=20 inside the same 64-bit word (q_dst=10..30 -> q_src=11..31)
        let mut tok_w = TokenStream::default();
        for i in 0..(WINDOW + 10) {
            tok_w.lits.push(((i * 31 + 7) & 0xff) as u8);
        }
        tok_w.cmds.push(LIT_ONLY_TAG | ((WINDOW + 10) as u32));
        // len=20 (17<<15), dist=32767 (32766)
        tok_w.cmds.push((17u32 << 15) | 32766);
        tok_w.prefix_len = WINDOW + 30;
        forward_replay_phi(&tok_w, &mut ring_f, &mut phi_f);
        let res_w = backtrace_phi(&tok_w, &mut scratch, &mut phi_bt, usize::MAX, usize::MAX);
        assert!(res_w.completed);
        assert!(res_w.concrete_window);
        assert_eq!(&phi_bt[..], &phi_f[..]);
    }

    #[test]
    fn sparse_l1_and_l2_late_extinction_exact() {
        // High-entropy stream compressed at level 6 guarantees concrete trailing window.
        let mut raw = vec![0u8; 256 * 1024];
        let mut s = 0x55AA_1234_9988_7766u64;
        for (i, b) in raw.iter_mut().enumerate() {
            *b = if i < 64 * 1024 {
                b"XYZ"[i % 3]
            } else {
                xorshift(&mut s) as u8
            };
        }
        let defl = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
        let body_end = gz.len() - 8;
        let mut padded = gz.clone();
        padded.resize(gz.len() + 64, 0);

        let mut dec = TokenDecoder::default();
        let mut tok = TokenStream::default();
        let mut slabs = crate::tokens::RfSlabs::default();
        dec.run_start_ringfree::<false>(&padded, body_end, 80, u64::MAX, &mut tok, &mut slabs)
            .expect("rf");
        assert!(!tok.extinct);
        assert!(tok.prefix_len >= WINDOW);

        // L1 exact backtrace check should prove the trailing window concrete!
        let mut scratch = vec![0u16; 3 * WINDOW];
        let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        let res = backtrace_phi(&tok, &mut scratch, &mut phi, 256 * 1024, 512 * 1024);
        assert!(res.completed && res.concrete_window, "expected concrete window: {res:?}");

        // Compare extracted window bytes against raw[raw.len() - WINDOW..]
        let got_win: Vec<u8> = phi.iter().map(|&v| v as u8).collect();
        assert_eq!(&got_win[..], &raw[raw.len() - WINDOW..]);

        // L2 trailing S1 check should also confirm exactness if clean
        let mut tok2 = tok.clone();
        let lr = tok2.pending_lit_run;
        let (ok, _mat) = s1_check_trailing(&mut tok2, lr, 256 * 1024).expect("l2");
        if ok {
            assert_eq!(&tok2.tail_buf[..WINDOW], &raw[raw.len() - WINDOW..]);
        }
    }

    #[test]
    fn l2_lit_standalone_late_extinction_exact() {
        use crate::tokens::{advance_window, replay_prefix_bce_crc_stripe, RfSlabs};

        // Build stream where a mid-stream speculative chunk chains symbolic ancestry past 384 KiB:
        // - 40_000 B pseudorandom prefix (yields a deterministic block boundary after ~36 KB compressed)
        // - 26 repeats of seed_blk (30_000 B, < miniz_oxide MAX_DIST=32_506) with 1 byte mutated
        //   every 2048 B so miniz emits dynamic blocks with dist=30_000 keeping >99.9% symbolic ancestry alive past 384 KiB
        // - 80 KiB dynamic literal-rich burst with local 8 B repeat every 1024 B (lit_run < 32 KiB)
        // - 520 KiB repetitive structured text decoded in 1-pass direct mode after L2-lit fires
        let mut s = 0xDEAD_BEEF_9988_7766u64;
        let mut raw = Vec::with_capacity(1_460_000);
        for _ in 0..40_000 {
            raw.push((xorshift(&mut s) & 0x7F) as u8);
        }
        let seed_blk = raw[40_000 - 30_000..40_000].to_vec();
        for rep in 0..26u8 {
            let mut blk = seed_blk.clone();
            for k in (0..30_000).step_by(2048) {
                blk[k] = (blk[k] ^ rep.wrapping_add(1)) & 0x7F;
            }
            raw.extend_from_slice(&blk);
        }
        for i in 0..80 * 1024 {
            if i >= 64 && (i % 1024) < 8 {
                let b = raw[raw.len() - 64];
                raw.push(b);
            } else {
                raw.push(((xorshift(&mut s) & 0x7F) | 0x80) as u8);
            }
        }
        let pat = b"{\"rec\":\"late_extinct_l2_lit_test_record\",\"v\":42}\n";
        for i in 0..520 * 1024 {
            raw.push(pat[i % pat.len()]);
        }

        // Compress with deterministic Sync flushes between segments so block 0 ends right after
        // the 40_000 B prefix, block 1 chains past 384 KiB into RingFreeTok, block 2 is a clean
        // literal-rich dynamic block where L2-lit fires, and block 3 runs in 1-pass direct mode.
        use miniz_oxide::deflate::core::{
            compress, create_comp_flags_from_zip_params, CompressorOxide, TDEFLFlush, TDEFLStatus,
        };
        let mut comp = CompressorOxide::new(create_comp_flags_from_zip_params(6, 0, 0));
        let mut defl = Vec::with_capacity(raw.len() + 4096);
        let segs: &[(usize, usize, TDEFLFlush)] = &[
            (0, 40_000, TDEFLFlush::Sync),
            (40_000, 40_000 + 26 * 30_000, TDEFLFlush::Sync),
            (
                40_000 + 26 * 30_000,
                40_000 + 26 * 30_000 + 80 * 1024,
                TDEFLFlush::Sync,
            ),
            (40_000 + 26 * 30_000 + 80 * 1024, raw.len(), TDEFLFlush::Finish),
        ];
        let mut tmp = vec![0u8; 512 * 1024];
        let mut b0_end_bytes = 0usize;
        for (si, &(lo, hi, flush)) in segs.iter().enumerate() {
            let mut off = lo;
            loop {
                let (st, nin, nout) = compress(&mut comp, &raw[off..hi], &mut tmp, flush);
                defl.extend_from_slice(&tmp[..nout]);
                off += nin;
                if matches!(st, TDEFLStatus::Done) {
                    break;
                }
                assert!(matches!(st, TDEFLStatus::Okay), "unexpected compress status: {st:?}");
                if flush != TDEFLFlush::Finish && off == hi && nout == 0 {
                    break;
                }
                if flush == TDEFLFlush::Sync && off == hi && nout < tmp.len() {
                    break;
                }
            }
            if si == 0 {
                b0_end_bytes = defl.len();
            }
        }
        let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
        let body_end = gz.len() - 8;
        let mut padded = gz.clone();
        padded.resize(gz.len() + 64, 0);

        // Start speculative chunk right after segment 0's Sync flush.
        let mut dec0 = TokenDecoder::default();
        let mut tok0 = TokenStream::default();
        let mut ring0 = RingLinear::new(RewindSize::R192K);
        let mut phi0: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        dec0.run_start::<true, true, false>(
            &padded,
            body_end,
            80,
            ((10 + b0_end_bytes) * 8) as u64,
            &mut tok0,
            &mut ring0,
            &mut phi0,
        )
        .expect("prefix chunk");
        let start_bp = tok0.end_bitpos;
        let chunk_raw_offset = tok0.out_len;
        assert!(
            !tok0.finished && chunk_raw_offset >= WINDOW && chunk_raw_offset < 250 * 1024,
            "unexpected prefix split: finished={} out_len={} end_bp={} body_end_bp={} b0_end_bytes={}",
            tok0.finished,
            chunk_raw_offset,
            start_bp,
            body_end * 8,
            b0_end_bytes
        );
        let mut win0 = [0u8; WINDOW];
        win0.copy_from_slice(&raw[chunk_raw_offset - WINDOW..chunk_raw_offset]);

        let mut dec = TokenDecoder::default();
        let mut tok = TokenStream::default();
        let mut ring = RingLinear::new(RewindSize::R192K);
        let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        let mut slabs = RfSlabs::default();
        dec.run_start_probe_rf_late::<3>(
            &padded, body_end, start_bp, u64::MAX, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024,
        )
        .expect("l2_lit run");
        assert!(tok.finished);
        assert!(
            tok.ringfree,
            "expected probe to transition to RingFreeTok (prefix={}, out_len={}, extinct={})",
            tok.prefix_len, tok.out_len, tok.extinct
        );
        assert!(
            tok.extinct,
            "expected L2-lit to extinguish (prefix={}, bt_calls={}, late_ext={})",
            tok.prefix_len, tok.bt_calls, tok.late_extinct
        );
        assert!(
            tok.late_extinct >= 1,
            "expected late_extinct >= 1 (prefix={}, bt_calls={}, late_ext={}, stored={})",
            tok.prefix_len, tok.bt_calls, tok.late_extinct, tok.extinct_by_stored
        );

        // Verify full byte-for-byte parity with exact win0 and trailing window parity.
        let mut out = vec![0u8; tok.prefix_len];
        let _ = replay_prefix_bce_crc_stripe::<true, true>(&tok, &win0, WINDOW, &mut out).unwrap();
        let end = WINDOW + tok.tail_len;
        out.extend_from_slice(&tok.tail_buf[WINDOW..end]);
        let want = &raw[chunk_raw_offset..];
        assert_eq!(out, want, "L2-lit output mismatch");
        let mut win_out = [0u8; WINDOW];
        let _ = advance_window(&win0, WINDOW, want, &mut win_out);
        assert_eq!(&tok.tail_buf[end - WINDOW..end], &win_out[..], "L2-lit window mismatch");
        assert_eq!(&win_out[..], &raw[raw.len() - WINDOW..]);
    }
}
