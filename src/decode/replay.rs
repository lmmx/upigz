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
    if hist_len == WINDOW {
        for (dst, &v) in next.iter_mut().zip(phi) {
            // A marker is 256 + its position. The mask makes the lookup
            // valid for a literal too, so selection need not branch.
            let byte = prev[v.wrapping_sub(256) as usize & (WINDOW - 1)];
            *dst = if v < 256 { v as u8 } else { byte };
        }
        return WINDOW;
    }
    // Before the first complete window, keep the exact suffix path.
    let new_hist = (hist_len + chunk_out_len).min(WINDOW);
    for i in WINDOW - new_hist..WINDOW {
        let v = phi[i];
        next[i] = if v < 256 {
            v as u8
        } else {
            prev[(v - 256) as usize]
        };
    }
    new_hist
}

/// Copy `N` elements, all read before any is written. Through an array and not `copy_within`, because
/// in a build with many codegen units (any crate that depends on this one, by default) the compiler
/// loses `copy_within`'s constant length and calls `memmove` for each group.
#[inline(always)]
fn copy_group<T: Copy, const N: usize>(buf: &mut [T], src: usize, dst: usize) {
    let group = *buf[src..].first_chunk::<N>().unwrap();
    *buf[dst..].first_chunk_mut::<N>().unwrap() = group;
}

/// Copy a match with a full window of history. The fast loops leave a
/// 322-element margin. At most eight literals can eat into it before a
/// match, or 32 in `replay_runs` (longer runs recheck the margin). One
/// span check therefore covers even a 258-element match rounded to 288.
///
/// A group of W elements at distance >= W reads only earlier positions.
/// The next group may read what this one wrote. That handles overlap,
/// including the surplus stores, without splitting the match at the point
/// where its source catches up with the original cursor. Only the first
/// `len` elements become history or enter the CRC.
#[inline(always)]
pub(super) fn copy_groups<T: Copy, const W: usize>(
    buf: &mut [T],
    o: usize,
    len: usize,
    dist: usize,
) {
    const {
        assert!(W == 16 || W == 32);
        assert!(LIN_OUT_MARGIN >= 8 + 288);
    }
    debug_assert!((3..=258).contains(&len) && (1..=WINDOW).contains(&dist));
    const SPAN: usize = WINDOW + 288;
    let block: &mut [T; SPAN] = (&mut buf[o - WINDOW..o + 288]).try_into().unwrap();
    let source = WINDOW.checked_sub(dist).unwrap();
    if dist >= W {
        // Test the length every 64 elements. At 256 only two more
        // elements can be live, so stop after the first 32.
        for j in (0..=256).step_by(64) {
            copy_group::<_, W>(block, source + j, WINDOW + j);
            if W == 16 {
                copy_group::<_, 16>(block, source + j + 16, WINDOW + j + 16);
            }
            if j == 256 {
                break;
            }
            copy_group::<_, W>(block, source + j + 32, WINDOW + j + 32);
            if W == 16 {
                copy_group::<_, 16>(block, source + j + 48, WINDOW + j + 48);
            }
            if len <= j + 64 {
                break;
            }
        }
    } else if dist >= 8 {
        for j in (0..=256).step_by(8) {
            block.copy_within(source + j..source + j + 8, WINDOW + j);
            if len <= j + 8 {
                break;
            }
        }
    } else if dist == 1 {
        let v = block[source];
        block[WINDOW..WINDOW + len].fill(v);
    } else {
        for j in 0..len {
            block[WINDOW + j] = block[source + j];
        }
    }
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

/// The most literals before a match that [`replay_runs`] takes.
const RUN_MAX: u32 = 32;

/// Replay matches with at most 32 literals before them, for as long as one bound covers each whole
/// command. Every such command copies 32 literals, so their number needs no branch and no `memcpy`.
///
/// It needs a full window before `o`, and stops before a command that starts at or past `stop`, has
/// more literals, is literals only, or is near the end of `lits` or `out`. The caller handles that one,
/// so its checksum and flush boundaries stay where they were.
/// Returns the commands and literals consumed, and the new `o`.
#[inline(never)]
fn replay_runs(
    cmds: &[u32],
    lits: &[u8],
    out: &mut [u8],
    o: usize,
    stop: usize,
) -> (usize, usize, usize) {
    const WIDTH: usize = RUN_MAX as usize;
    const SPAN: usize = WINDOW + LIN_OUT_MARGIN;
    const {
        assert!(WIDTH + 288 <= LIN_OUT_MARGIN);
    }
    debug_assert!(o >= WINDOW);
    if o >= stop || out.len() < SPAN || lits.len() < WIDTH {
        return (0, 0, o);
    }
    let mut x = o - WINDOW;
    let last = (stop - 1 - WINDOW).min(out.len() - SPAN);
    let lits_last = lits.len() - WIDTH;
    let mut lp = 0;
    let mut used = 0;
    for &cmd in cmds {
        let n = (cmd >> 23) as usize;
        // A literal-only command has n == 511.
        if x > last || lp > lits_last || n > WIDTH {
            break;
        }
        let block = &mut out[x..x + SPAN];
        // The extra stores are not part of the history. The match
        // starts at the live cursor, so its source precedes them.
        block[WINDOW..WINDOW + WIDTH].copy_from_slice(&lits[lp..lp + WIDTH]);
        let len = (((cmd >> 15) & 255) + 3) as usize;
        let dist = ((cmd & 32767) + 1) as usize;
        copy_groups::<u8, 32>(block, WINDOW + n, len, dist);
        lp += n;
        x += n + len;
        used += 1;
    }
    (used, lp, WINDOW + x)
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

    // Phase 2: a full window precedes the cursor. Leave room for wide stores.
    if out_len > LIN_OUT_MARGIN && lits_len >= 8 {
        let out_safe = out_len - LIN_OUT_MARGIN;
        let lits_safe = lits_len - 8;
        while ci < cmds.len() && o <= out_safe && lp <= lits_safe {
            // (ask here, not in the call: where most runs are longer, a call for each one costs more)
            let (count, live, next) = if cmds[ci] >> 23 <= RUN_MAX {
                replay_runs(&cmds[ci..], &lits[lp..], out, o, hashed + STRIPE)
            } else {
                (0, 0, o)
            };
            if count != 0 {
                ci += count;
                lp += live;
                o = next;
                if o - hashed >= STRIPE {
                    h.update(&out[hashed..o]);
                    hashed = o;
                }
                continue;
            }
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
                copy_groups::<u8, 32>(out, o, len, dist);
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
                // A run of 9..=32 at the edge may have to flush between
                // literals and match. Leave it to the original split path.
                let (count, live, next) = if cmds[ci] >> 23 <= RUN_MAX {
                    replay_runs(&cmds[ci..], &lits[lp..], buf, o, fast_end - 31)
                } else {
                    (0, 0, o)
                };
                if count != 0 {
                    ci += count;
                    lp += live;
                    o = next;
                    continue;
                }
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
                    copy_groups::<u8, 32>(buf, o, len, dist);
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
