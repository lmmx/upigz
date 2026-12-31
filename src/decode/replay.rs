//! Tokens, the windows between chunks, and pass 2: tokens to bytes, with their CRC-32.

use std::io::Write;

use super::Err;

pub const WINDOW: usize = 32768;
pub const LIN_OUT_MARGIN: usize = 258 + 64; // 322 u16 or u8 margin
/// L2-resident stripe for `replay_to_sink`: `WINDOW (32 KiB) + REPLAY_STRIPE (128 KiB) + 1 KiB`
/// (~161 KiB total, fitting comfortably in a 256 KiB L2 cache while streaming straight to `sink`).
pub const REPLAY_STRIPE: usize = 128 << 10;
pub const REPLAY_BUF_LEN: usize = WINDOW + REPLAY_STRIPE + 1024;

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

/// Split-lane compact token stream representing a DEFLATE chunk (or merged run of chunks).
///
/// Encoding of each `u32` in `cmds`:
/// - `cmd >> 23 < 511`: emit `lit_run = cmd >> 23` literals from `lits`, then match
///   `len = ((cmd >> 15) & 0xFF) + 3` at distance `dist = (cmd & 0x7FFF) + 1`.
/// - `cmd >> 23 == 511`: emit `lit_run = cmd & 0x7FFFFF` literals from `lits` (no match).
#[derive(Default)]
pub struct TokenStream {
    pub lits: Vec<u8>,
    pub cmds: Vec<u32>,
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
    /// Pending literal run carried across continuation calls during FP recovery.
    pub pending_lit_run: u32,
}

impl TokenStream {
    pub fn clear(&mut self) {
        self.lits.clear();
        self.cmds.clear();
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
        self.pending_lit_run = 0;
    }

    /// Flush any pending literal run into `cmds` before replay.
    /// Called once Pass 1 (including any FP-recovery continuations) is complete.
    pub fn finalize_cmds(&mut self) -> Result<(), Err> {
        if self.pending_lit_run > 0 {
            let rem = flush_lits_fallible(&mut self.cmds, self.pending_lit_run)?;
            if rem > 0 {
                self.cmds.try_reserve(1).map_err(|_| super::OOM)?;
                self.cmds.push(LIT_ONLY_TAG | rem);
            }
            self.pending_lit_run = 0;
        }
        Ok(())
    }

    /// Approximate allocated capacity in bytes across both lanes (`lits` + `cmds`).
    pub fn capacity_bytes(&self) -> usize {
        self.lits.capacity() + self.cmds.capacity() * 4
    }
}

#[inline(always)]
pub fn flush_lits(cmds: &mut Vec<u32>, mut lit_run: u32) -> u32 {
    while lit_run > MAX_LIT_RUN {
        let n = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | n);
        lit_run -= n;
    }
    lit_run
}

fn flush_lits_fallible(cmds: &mut Vec<u32>, mut lit_run: u32) -> Result<u32, Err> {
    while lit_run > MAX_LIT_RUN {
        let n = lit_run.min(MAX_LIT_ONLY);
        cmds.try_reserve(1).map_err(|_| super::OOM)?;
        cmds.push(LIT_ONLY_TAG | n);
        lit_run -= n;
    }
    Ok(lit_run)
}

/// Resolve window summary `phi` through `prev` (with valid suffix `prev[WINDOW - hist_len ..]`).
/// Returns the new valid history length `(hist_len + chunk_out_len).min(WINDOW)`.
/// Dead slots `< WINDOW - new_hist_len` are never read because [`replay`]
/// rejects any match with `dist > o + hist_len`.
pub fn resolve_phi_valid(
    phi: &[u16; WINDOW],
    prev: &[u8; WINDOW],
    hist_len: usize,
    chunk_out_len: usize,
    next: &mut [u8; WINDOW],
) -> usize {
    let new_hist = (hist_len + chunk_out_len).min(WINDOW);
    let start = WINDOW - new_hist;
    for i in start..WINDOW {
        let v = phi[i];
        next[i] = if v < 256 {
            v as u8
        } else {
            prev[(v - 256) as usize]
        };
    }
    new_hist
}

#[inline(always)]
fn copy_match_u8(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len {
        out.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            out[o + i] = out[s + i];
        }
    }
}

/// Copy a match at offset `o` inside `out` where `dist > o` (source starts in `window`).
/// Enforces exact `BOT` check: `dist > o + hist_len` returns `Err("distance too far back")`.
#[inline(never)]
fn copy_match_with_window(
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
    o: usize,
    len: usize,
    dist: usize,
) -> Result<(), Err> {
    if dist == 0 || dist > o + hist_len {
        return Err("distance too far back");
    }
    if dist <= o {
        copy_match_u8(out, o, len, dist);
        return Ok(());
    }
    let from_win = (dist - o).min(len);
    let win_start = WINDOW - (dist - o);
    out[o..o + from_win].copy_from_slice(&window[win_start..win_start + from_win]);
    if from_win < len {
        // Remainder overlaps into `out[0..]`
        let rem = len - from_win;
        for i in 0..rem {
            out[o + from_win + i] = out[i];
        }
    }
    Ok(())
}

/// Write `tok`'s bytes to `out[..tok.out_len]` and return their CRC-32, taken 64 KiB at a time while
/// they are in cache. `window` is the output before the chunk, of which the last `hist_len` bytes
/// exist: a match reaching further back is an error.
#[inline(never)]
pub fn replay(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    if out.len() < tok.out_len {
        return Err("output overrun");
    }
    let out = &mut out[..tok.out_len];
    let out_len = tok.out_len;
    const STRIPE: usize = 65536;
    const COPY_WIN: usize = 288;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let cmds = &tok.cmds;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Phase 1: early chunk prefix where `o < WINDOW` (matches may straddle `window`).
    while ci < cmds.len() && o < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            copy_match_with_window(window, hist_len, out, o, len, dist)?;
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    // Phase 2: BCE fast loop (`o >= WINDOW`, `out_len > LIN_OUT_MARGIN`, zero window access,
    // zero BOT possibility, safe 32-byte AVX2 `vmovdqu` copies).
    if out_len > LIN_OUT_MARGIN && lits_len >= 8 {
        let out_safe = out_len - LIN_OUT_MARGIN;
        let lits_safe = lits_len - 8;
        while ci < cmds.len() && o <= out_safe && lp <= lits_safe {
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run <= 8 {
                    let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                    let dw: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
                    *dw = *lw;
                } else {
                    if o + lit_run > out_safe || lp + lit_run > lits_len {
                        ci -= 1;
                        break;
                    }
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                }
                lp += lit_run;
                o += lit_run;
                let s = o - dist;
                let (hist, tail) = out.split_at_mut(o);
                let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                else {
                    copy_match_u8(out, o, len, dist);
                    o += len;
                    continue;
                };
                if dist >= 32 {
                    let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                    let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                    *d0 = *s0;
                    if len > 32 {
                        let rounded = (len + 31) & !31;
                        if dist >= rounded {
                            for (sc, dc) in hist[s + 32..s + rounded]
                                .chunks_exact(32)
                                .zip(dest[32..rounded].chunks_exact_mut(32))
                            {
                                let sa: &[u8; 32] = sc.try_into().unwrap();
                                let da: &mut [u8; 32] = dc.try_into().unwrap();
                                *da = *sa;
                            }
                        } else {
                            let mut filled = 32usize;
                            while filled < len {
                                let step = 32.min(len - filled);
                                if filled + 32 <= dist {
                                    let sa: &[u8; 32] =
                                        hist[s + filled..s + filled + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] =
                                        (&mut dest[filled..filled + 32]).try_into().unwrap();
                                    *da = *sa;
                                } else if filled >= dist {
                                    let (l, r) = dest.split_at_mut(filled);
                                    let sa: &[u8; 32] =
                                        l[filled - dist..filled - dist + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                                    *da = *sa;
                                } else {
                                    let h_n = (dist - filled).min(step);
                                    dest[filled..filled + h_n]
                                        .copy_from_slice(&hist[s + filled..s + filled + h_n]);
                                    if step > h_n {
                                        let rem = step - h_n;
                                        let (l, r) = dest.split_at_mut(filled + h_n);
                                        r[..rem].copy_from_slice(&l[..rem]);
                                    }
                                }
                                filled += 32;
                            }
                        }
                    }
                } else if dist >= 8 {
                    let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                    let d0: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                    *d0 = *s0;
                    let mut filled = 8usize;
                    while filled < len {
                        let step = 8.min(len - filled);
                        if filled + 8 <= dist {
                            let sa: &[u8; 8] = hist[s + filled..s + filled + 8].try_into().unwrap();
                            let da: &mut [u8; 8] =
                                (&mut dest[filled..filled + 8]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dist {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u8; 8] =
                                l[filled - dist..filled - dist + 8].try_into().unwrap();
                            let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
                            *da = *sa;
                        } else {
                            let h_n = (dist - filled).min(step);
                            dest[filled..filled + h_n]
                                .copy_from_slice(&hist[s + filled..s + filled + h_n]);
                            if step > h_n {
                                let rem = step - h_n;
                                let (l, r) = dest.split_at_mut(filled + h_n);
                                r[..rem].copy_from_slice(&l[..rem]);
                            }
                        }
                        filled += 8;
                    }
                } else if dist == 1 {
                    let pat = [hist[s]; 32];
                    let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                    *d0 = pat;
                    if len > 32 {
                        let rounded = (len + 31) & !31;
                        for dc in dest[32..rounded].chunks_exact_mut(32) {
                            let da: &mut [u8; 32] = dc.try_into().unwrap();
                            *da = pat;
                        }
                    }
                } else {
                    let d_init = dist.min(len);
                    dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
                    let mut filled = d_init;
                    while filled < len {
                        let step = filled.min(len - filled);
                        let (l, r) = dest.split_at_mut(filled);
                        r[..step].copy_from_slice(&l[..step]);
                        filled += step;
                    }
                }
                o += len;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if lp + n > lits_len || o + n > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
            }
            if o - hashed >= STRIPE {
                h.update(&out[hashed..o]);
                hashed = o;
            }
        }
    }

    // Phase 3: exact tail loop (zero overshoot, handles buffers <= LIN_OUT_MARGIN).
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            if dist <= o {
                copy_match_u8(out, o, len, dist);
            } else {
                copy_match_with_window(window, hist_len, out, o, len, dist)?;
            }
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    if lp != lits_len || o != out_len {
        return Err("token stream length mismatch");
    }
    if hashed < o {
        h.update(&out[hashed..o]);
    }
    Ok(h.finalize())
}

#[inline]
fn flush_and_rewind(
    buf: &mut [u8],
    o: &mut usize,
    base: &mut usize,
    emitted: &mut usize,
    h: &mut crc32fast::Hasher,
    sink: &mut impl Write,
) -> Result<(), Err> {
    let cur = *o;
    let chunk = &buf[WINDOW..cur];
    h.update(chunk);
    sink.write_all(chunk).map_err(|_| "sink write failed")?;
    *emitted += cur - WINDOW;
    buf.copy_within(cur - WINDOW..cur, 0);
    *o = WINDOW;
    *base = 0;
    Ok(())
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn emit_lits_striped(
    buf: &mut [u8],
    o: &mut usize,
    base: &mut usize,
    emitted: &mut usize,
    lits: &[u8],
    lp: &mut usize,
    mut rem: usize,
    h: &mut crc32fast::Hasher,
    sink: &mut impl Write,
) -> Result<(), Err> {
    const FLUSH_AT: usize = WINDOW + REPLAY_STRIPE;
    while rem > 0 {
        if *o >= FLUSH_AT {
            flush_and_rewind(buf, o, base, emitted, h, sink)?;
        }
        let take = rem.min(FLUSH_AT - *o);
        buf[*o..*o + take].copy_from_slice(&lits[*lp..*lp + take]);
        *lp += take;
        *o += take;
        rem -= take;
    }
    if *o >= FLUSH_AT {
        flush_and_rewind(buf, o, base, emitted, h, sink)?;
    }
    Ok(())
}

/// Replay `tok` directly to `sink` using one reusable L2-resident linear-rewind buffer
/// (`buf.len() >= REPLAY_BUF_LEN`), returning its CRC-32.
///
/// Verified by storage-effects Witness 13 (`witness_striped_head_replay_exact`):
/// - When `hist_len == WINDOW` (every chunk after Chunk 0), `buf[..WINDOW]` is seeded with
///   `window` so `o` starts at `WINDOW` and enters the AVX2 BCE fast loop from byte 0.
/// - Any `BOT` error (`dist > emitted + hist_len`) occurs strictly within the first `< 32 KiB`,
///   before the first 128 KiB stripe flush ever writes to `sink`.
#[inline(never)]
pub fn replay_to_sink(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    buf: &mut [u8],
    sink: &mut impl Write,
) -> Result<u32, Err> {
    if buf.len() < REPLAY_BUF_LEN {
        return Err("output overrun");
    }
    let out_len = tok.out_len;
    const FLUSH_AT: usize = WINDOW + REPLAY_STRIPE;
    const COPY_WIN: usize = 288;

    let mut base = WINDOW - hist_len;
    if hist_len > 0 {
        buf[base..WINDOW].copy_from_slice(&window[base..WINDOW]);
    }
    let mut o = WINDOW;
    let mut emitted = 0usize;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let cmds = &tok.cmds;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Phase 1: only runs when `hist_len < WINDOW` (e.g. Chunk 0), enforcing exact `BOT` checks
    // until `o - base >= WINDOW`.
    while ci < cmds.len() && o - base < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || emitted + (o - WINDOW) + n > out_len {
                return Err("token stream length mismatch");
            }
            emit_lits_striped(
                buf,
                &mut o,
                &mut base,
                &mut emitted,
                lits,
                &mut lp,
                n,
                &mut h,
                sink,
            )?;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || emitted + (o - WINDOW) + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                emit_lits_striped(
                    buf,
                    &mut o,
                    &mut base,
                    &mut emitted,
                    lits,
                    &mut lp,
                    lit_run,
                    &mut h,
                    sink,
                )?;
            }
            if emitted + (o - WINDOW) + len > out_len {
                return Err("token stream length mismatch");
            }
            if dist == 0 || dist > o - base {
                return Err("distance too far back");
            }
            copy_match_u8(buf, o, len, dist);
            o += len;
            if o >= FLUSH_AT {
                flush_and_rewind(buf, &mut o, &mut base, &mut emitted, &mut h, sink)?;
            }
        }
    }
    if o - base >= WINDOW {
        base = 0;
    }

    // Phase 2+3: alternating AVX2 BCE fast stripes (`o <= fast_end`) and exact command / flush
    // handling. Once here (`base == 0` and `o >= WINDOW`), every DEFLATE distance `1..=32768`
    // is in bounds (`o - dist >= 0`) with zero `BOT` possibility.
    let lits_safe = lits_len.saturating_sub(8);
    while ci < cmds.len() {
        if o >= FLUSH_AT {
            flush_and_rewind(buf, &mut o, &mut base, &mut emitted, &mut h, sink)?;
        }
        let out_cap_o = WINDOW + (out_len - emitted);
        if lits_len >= 8 && out_cap_o > WINDOW + LIN_OUT_MARGIN {
            let fast_end = FLUSH_AT.min(out_cap_o - LIN_OUT_MARGIN);
            while ci < cmds.len() && o <= fast_end && lp <= lits_safe {
                let cmd = cmds[ci];
                ci += 1;
                if cmd < LIT_ONLY_TAG {
                    let lit_run = (cmd >> 23) as usize;
                    let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                    let dist = ((cmd & 0x7FFF) + 1) as usize;
                    if lit_run <= 8 {
                        let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                        let dw: &mut [u8; 8] = (&mut buf[o..o + 8]).try_into().unwrap();
                        *dw = *lw;
                    } else {
                        if o + lit_run > fast_end || lp + lit_run > lits_len {
                            ci -= 1;
                            break;
                        }
                        buf[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                    }
                    lp += lit_run;
                    o += lit_run;
                    let s = o - dist;
                    let (hist, tail) = buf.split_at_mut(o);
                    let dest: &mut [u8; COPY_WIN] = (&mut tail[..COPY_WIN]).try_into().unwrap();
                    if dist >= 32 {
                        let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                        let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                        *d0 = *s0;
                        if len > 32 {
                            let rounded = (len + 31) & !31;
                            if dist >= rounded {
                                for (sc, dc) in hist[s + 32..s + rounded]
                                    .chunks_exact(32)
                                    .zip(dest[32..rounded].chunks_exact_mut(32))
                                {
                                    let sa: &[u8; 32] = sc.try_into().unwrap();
                                    let da: &mut [u8; 32] = dc.try_into().unwrap();
                                    *da = *sa;
                                }
                            } else {
                                let mut filled = 32usize;
                                while filled < len {
                                    let step = 32.min(len - filled);
                                    if filled + 32 <= dist {
                                        let sa: &[u8; 32] =
                                            hist[s + filled..s + filled + 32].try_into().unwrap();
                                        let da: &mut [u8; 32] =
                                            (&mut dest[filled..filled + 32]).try_into().unwrap();
                                        *da = *sa;
                                    } else if filled >= dist {
                                        let (l, r) = dest.split_at_mut(filled);
                                        let sa: &[u8; 32] = l[filled - dist..filled - dist + 32]
                                            .try_into()
                                            .unwrap();
                                        let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                                        *da = *sa;
                                    } else {
                                        let h_n = (dist - filled).min(step);
                                        dest[filled..filled + h_n]
                                            .copy_from_slice(&hist[s + filled..s + filled + h_n]);
                                        if step > h_n {
                                            let rem = step - h_n;
                                            let (l, r) = dest.split_at_mut(filled + h_n);
                                            r[..rem].copy_from_slice(&l[..rem]);
                                        }
                                    }
                                    filled += 32;
                                }
                            }
                        }
                    } else if dist >= 8 {
                        let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                        let d0: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                        *d0 = *s0;
                        let mut filled = 8usize;
                        while filled < len {
                            let step = 8.min(len - filled);
                            if filled + 8 <= dist {
                                let sa: &[u8; 8] =
                                    hist[s + filled..s + filled + 8].try_into().unwrap();
                                let da: &mut [u8; 8] =
                                    (&mut dest[filled..filled + 8]).try_into().unwrap();
                                *da = *sa;
                            } else if filled >= dist {
                                let (l, r) = dest.split_at_mut(filled);
                                let sa: &[u8; 8] =
                                    l[filled - dist..filled - dist + 8].try_into().unwrap();
                                let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
                                *da = *sa;
                            } else {
                                let h_n = (dist - filled).min(step);
                                dest[filled..filled + h_n]
                                    .copy_from_slice(&hist[s + filled..s + filled + h_n]);
                                if step > h_n {
                                    let rem = step - h_n;
                                    let (l, r) = dest.split_at_mut(filled + h_n);
                                    r[..rem].copy_from_slice(&l[..rem]);
                                }
                            }
                            filled += 8;
                        }
                    } else if dist == 1 {
                        let pat = [hist[s]; 32];
                        let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                        *d0 = pat;
                        if len > 32 {
                            let rounded = (len + 31) & !31;
                            for dc in dest[32..rounded].chunks_exact_mut(32) {
                                let da: &mut [u8; 32] = dc.try_into().unwrap();
                                *da = pat;
                            }
                        }
                    } else {
                        let d_init = dist.min(len);
                        dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
                        let mut filled = d_init;
                        while filled < len {
                            let step = filled.min(len - filled);
                            let (l, r) = dest.split_at_mut(filled);
                            r[..step].copy_from_slice(&l[..step]);
                            filled += step;
                        }
                    }
                    o += len;
                } else {
                    ci -= 1;
                    break;
                }
            }
            if ci >= cmds.len() {
                break;
            }
            if o >= FLUSH_AT {
                flush_and_rewind(buf, &mut o, &mut base, &mut emitted, &mut h, sink)?;
                continue;
            }
        }

        // Exact handling for one command (`LIT_ONLY_TAG`, `lit_run > 8`, or final tail).
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || emitted + (o - WINDOW) + n > out_len {
                return Err("token stream length mismatch");
            }
            emit_lits_striped(
                buf,
                &mut o,
                &mut base,
                &mut emitted,
                lits,
                &mut lp,
                n,
                &mut h,
                sink,
            )?;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || emitted + (o - WINDOW) + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                emit_lits_striped(
                    buf,
                    &mut o,
                    &mut base,
                    &mut emitted,
                    lits,
                    &mut lp,
                    lit_run,
                    &mut h,
                    sink,
                )?;
            }
            if emitted + (o - WINDOW) + len > out_len {
                return Err("token stream length mismatch");
            }
            copy_match_u8(buf, o, len, dist);
            o += len;
            if o >= FLUSH_AT {
                flush_and_rewind(buf, &mut o, &mut base, &mut emitted, &mut h, sink)?;
            }
        }
    }

    if o > WINDOW {
        let tail = &buf[WINDOW..o];
        h.update(tail);
        sink.write_all(tail).map_err(|_| "sink write failed")?;
        emitted += o - WINDOW;
    }
    if lp != lits_len || emitted != out_len {
        return Err("token stream length mismatch");
    }
    Ok(h.finalize())
}
