//! Single-worker direct byte decoder: one pass from compressed DEFLATE bytes straight into
//! concrete `u8` output and incremental `crc32fast`, with no block finder, no 16-bit marker
//! ring, no intermediate token stream, and no worker threads.
//!
//! Serves both single-worker contracts when `threads == 1` and no explicit chunk size was
//! requested:
//! - [`decode_direct_vec`] (`Decoder::decode` / fresh whole output): decodes directly into
//!   the returned `Vec<u8>`, growing in L2-hot stripes inside the `ISIZE`-reserved capacity
//!   so no intermediate chunk buffer or second `memcpy` occurs.
//! - [`decode_direct_to`] (`Decoder::decode_to` / bounded streaming and CLI): decodes into
//!   one reusable L2-resident linear-rewind `u8` buffer (`WINDOW + DIRECT_STRIPE + LIN_OUT_MARGIN`),
//!   hashing and writing each stripe before rewinding the 32 KiB sliding history.
//!
//! Multi-member safety (`FAULT-1` guard): every member tracks its own `member_base` inside
//! the output buffer, enforcing `1 <= dst <= o - member_base` so a match near the start of
//! member `k > 0` can never read retained history bytes from member `k - 1`.

use std::io::{self, Write};

use super::gzip::{parse_header, verify_trailer};
use super::replay::{LIN_OUT_MARGIN, WINDOW};
use super::tables::{
    build_opt, dist_entry, lit_entry, Allow, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT,
    LIT_ENOUGH, SUB,
};
use super::{try_alloc_box_u32, Err, OOM, PAD};

/// Streaming stripe size before flushing to `crc32fast` + `sink` and rewinding 32 KiB history.
/// `WINDOW (32 KiB) + DIRECT_STRIPE (128 KiB) + LIN_OUT_MARGIN (322 B) = 160.3 KiB`,
/// staying inside a 256 KiB L2 cache while keeping rewind traffic to 0.25 B/output byte (read+write 0.50 B/B).
const DIRECT_STRIPE: usize = 128 << 10;

/// Fresh-output stripe size for incremental `Vec<u8>` growth and L2-hot CRC-32 hashing.
const FRESH_STRIPE: usize = 64 << 10;

/// Reusable single-worker state kept lazily inside `Scratch` (zero cost when `threads >= 2`).
pub struct DirectScratch {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
    /// Reusable linear-rewind buffer for `decode_direct_to` (empty until streaming is used).
    buf: Vec<u8>,
}

impl DirectScratch {
    pub fn try_new() -> Result<Self, Err> {
        Ok(Self {
            lit: try_alloc_box_u32::<LIT_ENOUGH>(INVALID)?,
            dist: try_alloc_box_u32::<DIST_ENOUGH>(INVALID)?,
            buf: Vec::new(),
        })
    }

    pub(super) fn try_ensure_stream_buf(&mut self) -> Result<(), Err> {
        let need = WINDOW + DIRECT_STRIPE + LIN_OUT_MARGIN;
        if self.buf.len() < need {
            self.buf = try_alloc_zeroed(need).ok_or(OOM)?;
        }
        Ok(())
    }
}

struct Bits<'a> {
    inp: &'a [u8],
    raw_len: usize,
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(padded: &'a [u8], raw_len: usize, byte_pos: usize) -> Result<Self, Err> {
        if byte_pos > raw_len {
            return Err("input overrun");
        }
        let mut b = Self {
            inp: padded,
            raw_len,
            pos: byte_pos,
            bb: 0,
            bc: 0,
        };
        b.refill()?;
        Ok(b)
    }

    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }

    #[inline(always)]
    fn refill(&mut self) -> Result<(), Err> {
        let w = self
            .inp
            .get(self.pos..self.pos + 8)
            .ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    fn align(&mut self) {
        let r = self.bc & 7;
        self.bb >>= r;
        self.bc -= r;
    }
}

/// Two-instruction BMI2 (`bzhi` + `shrx`) extra-bits extraction for non-exceptional table entries.
/// Valid because non-exceptional entries have `code_len = (e >> 8) <= 15` and `total = (e & 31) <= 28`.
#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    debug_assert!((e & 0x3f) < 32 && ((e >> 8) & 0x3f) <= 15 && ((e >> 8) & 0x3f) <= (e & 31));
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(e >> 8) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    let lo = (e >> 8) & 0xf;
    let n = (e & 0x3f) - lo;
    if n == 0 {
        0
    } else {
        ((saved >> lo) & ((1u64 << n) - 1)) as usize
    }
}

enum BodyStop {
    EndOfBlock,
    NeedRoom,
}

impl DirectScratch {
    fn read_stored<'a>(&self, b: &mut Bits<'a>) -> Result<&'a [u8], Err> {
        b.align();
        let len = b.take(16)? as u16;
        let nlen = b.take(16)? as u16;
        if len != !nlen {
            return Err("stored length mismatch");
        }
        let n = len as usize;
        let start = (b.bitpos() / 8) as usize;
        let end = start.checked_add(n).ok_or("input overrun")?;
        if end > b.raw_len {
            return Err("input overrun");
        }
        let src = &b.inp[start..end];
        b.pos = end;
        b.bb = 0;
        b.bc = 0;
        Ok(src)
    }

    fn tables_opt(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let d = [5u8; 32];
                build_opt(&mut self.lit[..], &l, LB, lit_entry, Allow::Incomplete)?;
                build_opt(&mut self.dist[..], &d, DB, dist_entry, Allow::Incomplete)?;
                Ok(())
            }
            2 => self.dynamic_header_opt(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header_opt(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("too many codes");
        }
        const ORD: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let mut pl = [0u8; 19];
        for &i in &ORD[..hclen] {
            pl[i] = b.take(3)? as u8;
        }
        let mut pt = [INVALID; 128];
        build_opt(
            &mut pt,
            &pl,
            7,
            |s, l| ((s as u32) << 16) | l,
            Allow::Complete,
        )?;
        let total = hlit + hdist;
        let mut l = [0u8; 320 + 160];
        let mut i = 0usize;
        'lens: while i < total {
            if b.bc < 56 {
                b.refill()?;
            }
            for _ in 0..4 {
                let e = pt[(b.bb & 127) as usize];
                if e & EXC != 0 {
                    return Err("invalid precode");
                }
                let sl = e & 0xff;
                b.bb >>= sl;
                b.bc -= sl;
                let sym = e >> 16;
                if sym < 16 {
                    l[i] = sym as u8;
                    i += 1;
                } else if sym == 16 {
                    if i == 0 {
                        return Err("repeat with no previous length");
                    }
                    let n = 3 + (b.bb & 3) as usize;
                    b.bb >>= 2;
                    b.bc -= 2;
                    let v = l[i - 1];
                    l[i..i + 8].copy_from_slice(&[v; 8]);
                    i += n;
                } else if sym == 17 {
                    let n = 3 + (b.bb & 7) as usize;
                    b.bb >>= 3;
                    b.bc -= 3;
                    l[i..i + 16].copy_from_slice(&[0; 16]);
                    i += n;
                } else {
                    let n = 11 + (b.bb & 127) as usize;
                    b.bb >>= 7;
                    b.bc -= 7;
                    l[i..i + 138].fill(0);
                    i += n;
                }
                if i >= total {
                    break 'lens;
                }
            }
        }
        if i > total {
            return Err("code lengths overflow");
        }
        if l[256] == 0 {
            return Err("no end-of-block code");
        }
        build_opt(&mut self.lit[..], &l[..hlit], LB, lit_entry, Allow::OneBit)?;
        build_opt(
            &mut self.dist[..],
            &l[hlit..total],
            DB,
            dist_entry,
            Allow::OneBitOrNone,
        )?;
        Ok(())
    }

    /// Decode one Huffman block body directly into `out[o..]` until EOB or `o >= safe_limit`.
    /// Requires `out.len() >= safe_limit + LIN_OUT_MARGIN` and `member_base <= *o_ref`.
    /// Enforces `1 <= dst <= o - member_base` on every match.
    #[inline(never)]
    fn body(
        lit: &[u32; LIT_ENOUGH],
        dist: &[u32; DIST_ENOUGH],
        b: &mut Bits<'_>,
        out: &mut [u8],
        o_ref: &mut usize,
        member_base: usize,
        safe_limit: usize,
    ) -> Result<BodyStop, Err> {
        const COPY_WIN: usize = 288;
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = b.raw_len.saturating_sub(8 + 7);
        let mut o = *o_ref;

        macro_rules! refill {
            () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }};
        }
        macro_rules! consume {
            ($x:expr) => {{
                bb = bb.wrapping_shr($x);
                bc = bc.wrapping_sub($x);
            }};
        }

        enum FastExit {
            Eob,
            NeedRoom,
            SlowTail,
        }

        let exit = if pos > in_end {
            FastExit::SlowTail
        } else if o >= safe_limit {
            FastExit::NeedRoom
        } else {
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if o >= safe_limit {
                    break FastExit::NeedRoom;
                }
                if pos > in_end {
                    break FastExit::SlowTail;
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    out[o] = l;
                    o += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        out[o] = l;
                        o += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            out[o] = l;
                            o += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break FastExit::Eob;
                        }
                        return Err("invalid literal/length code");
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        out[o] = l;
                        o += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            break FastExit::Eob;
                        }
                        return Err("invalid literal/length code");
                    }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o - member_base {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                let s = o - dst;
                let (hist, tail) = out.split_at_mut(o);
                let dest: &mut [u8; COPY_WIN] = (&mut tail[..COPY_WIN]).try_into().unwrap();
                if dst >= 32 {
                    let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                    let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                    *d0 = *s0;
                    if len > 32 {
                        let rounded = (len + 31) & !31;
                        if dst >= rounded {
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
                                if filled + 32 <= dst {
                                    let sa: &[u8; 32] =
                                        hist[s + filled..s + filled + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] =
                                        (&mut dest[filled..filled + 32]).try_into().unwrap();
                                    *da = *sa;
                                } else if filled >= dst {
                                    let (l, r) = dest.split_at_mut(filled);
                                    let sa: &[u8; 32] =
                                        l[filled - dst..filled - dst + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                                    *da = *sa;
                                } else {
                                    let h_n = (dst - filled).min(step);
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
                } else if dst >= 8 {
                    let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                    let d0: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                    *d0 = *s0;
                    let mut filled = 8usize;
                    while filled < len {
                        let step = 8.min(len - filled);
                        if filled + 8 <= dst {
                            let sa: &[u8; 8] = hist[s + filled..s + filled + 8].try_into().unwrap();
                            let da: &mut [u8; 8] =
                                (&mut dest[filled..filled + 8]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dst {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u8; 8] =
                                l[filled - dst..filled - dst + 8].try_into().unwrap();
                            let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
                            *da = *sa;
                        } else {
                            let h_n = (dst - filled).min(step);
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
                } else if dst == 1 {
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
                    let d_init = dst.min(len);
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
                continue 'fast;
            }
        };

        bc &= 0xff;
        match exit {
            FastExit::Eob => {
                *o_ref = o;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::EndOfBlock);
            }
            FastExit::NeedRoom => {
                *o_ref = o;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::NeedRoom);
            }
            FastExit::SlowTail => {}
        }

        // Exact tail loop (near end of input): zero overshoot, exact room check.
        loop {
            if o >= safe_limit {
                *o_ref = o;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::NeedRoom);
            }
            if bc < 56 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = lit[(bb & LM) as usize];
            if e & SUB != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out[o] = (e >> 16) as u8;
                o += 1;
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    break;
                }
                return Err("invalid literal/length code");
            }
            let saved = bb;
            bb >>= e & 0x3f;
            bc -= e & 0xff;
            let len = ((e >> 16) as usize + extra(saved, e)).min(258);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let sub_idx =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst == 0 || dst > o - member_base {
                return Err("distance too far back");
            }
            for t in o..o + len {
                out[t] = out[t - dst];
            }
            o += len;
        }

        *o_ref = o;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(BodyStop::EndOfBlock)
    }
}

/// Direct single-worker bounded-streaming decoder (`Decoder::decode_to` with `threads == 1`).
///
/// Coalesces output inside the single reusable L2-resident buffer (`WINDOW + DIRECT_STRIPE +
/// LIN_OUT_MARGIN`) across empty stored blocks (sync flushes), non-empty stored blocks, and
/// valid concatenated members, flushing to `sink` when a full stripe (`DIRECT_STRIPE = 128 KiB`)
/// is ready or once at EOF after every member's CRC-32 and ISIZE trailer has been verified.
pub fn decode_direct_to(
    padded: &[u8],
    len: usize,
    mut sink: impl Write,
    direct: &mut Option<DirectScratch>,
) -> Result<u64, Err> {
    if len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < len.saturating_add(PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..len];
    let st = match direct {
        Some(st) => st,
        None => direct.insert(DirectScratch::try_new()?),
    };
    st.try_ensure_stream_buf()?;

    let mut pos = 0usize;
    let mut total_out = 0u64;
    let safe_limit = WINDOW + DIRECT_STRIPE;
    // Cursors inside `st.buf`: `WINDOW <= hashed_o <= o`.
    // - `st.buf[WINDOW..o]` holds decoded bytes not yet written to `sink` (may start with
    //   already-verified earlier members followed by the current member).
    // - `st.buf[hashed_o..o]` holds current-member bytes not yet fed to `crc`.
    let mut o = WINDOW;
    let mut hashed_o = WINDOW;

    while pos < len {
        let body_start = parse_header(raw, pos)?;
        if body_start + 8 > len {
            return Err("truncated gzip trailer");
        }
        let mut b = Bits::at(padded, len, body_start)?;
        let mut crc = crc32fast::Hasher::new();
        let mut member_out = 0u64;
        // Start each member with `member_base = o` so `o - member_base == 0` prevents any
        // match from reading prior-member bytes in `st.buf[..o]`.
        let mut member_base = o;

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = st.read_stored(&mut b)?;
                // Empty stored blocks (e.g. Z_SYNC_FLUSH) emit no bytes and preserve both
                // buffered output and member-local history without flushing or rewinding.
                let mut rem = src;
                while !rem.is_empty() {
                    if o >= safe_limit {
                        if o > hashed_o {
                            crc.update(&st.buf[hashed_o..o]);
                        }
                        sink.write_all(&st.buf[WINDOW..o])
                            .map_err(|_| "sink write failed")?;
                        let h = member_out.min(WINDOW as u64) as usize;
                        if h > 0 {
                            st.buf.copy_within(o - h..o, WINDOW - h);
                        }
                        o = WINDOW;
                        hashed_o = WINDOW;
                        member_base = WINDOW - h;
                    }
                    let take = rem.len().min(safe_limit - o);
                    st.buf[o..o + take].copy_from_slice(&rem[..take]);
                    o += take;
                    member_out += take as u64;
                    rem = &rem[take..];
                }
            } else {
                st.tables_opt(&mut b, t)?;
                loop {
                    let prev_o = o;
                    let stop = DirectScratch::body(
                        &st.lit,
                        &st.dist,
                        &mut b,
                        &mut st.buf,
                        &mut o,
                        member_base,
                        safe_limit,
                    )?;
                    member_out += (o - prev_o) as u64;
                    match stop {
                        BodyStop::EndOfBlock => break,
                        BodyStop::NeedRoom => {
                            if o > hashed_o {
                                crc.update(&st.buf[hashed_o..o]);
                            }
                            sink.write_all(&st.buf[WINDOW..o])
                                .map_err(|_| "sink write failed")?;
                            let h = member_out.min(WINDOW as u64) as usize;
                            if h > 0 {
                                st.buf.copy_within(o - h..o, WINDOW - h);
                            }
                            o = WINDOW;
                            hashed_o = WINDOW;
                            member_base = WINDOW - h;
                        }
                    }
                }
            }
            if last {
                b.align();
                break;
            }
        }

        if o > hashed_o {
            crc.update(&st.buf[hashed_o..o]);
        }
        let end = (b.bitpos() / 8) as usize;
        if end > len {
            return Err("truncated gzip trailer");
        }
        pos = verify_trailer(raw, end, crc.finalize(), member_out as u32)?;
        total_out += member_out;
        if o >= safe_limit {
            sink.write_all(&st.buf[WINDOW..o])
                .map_err(|_| "sink write failed")?;
            o = WINDOW;
        }
        hashed_o = o;
    }

    if o > WINDOW {
        sink.write_all(&st.buf[WINDOW..o])
            .map_err(|_| "sink write failed")?;
    }

    Ok(total_out)
}

/// Truly fallible zeroed allocation (`calloc` / anonymous `mmap` demand-zero on Linux).
///
/// Uses [`bytemuck::allocation::try_zeroed_vec`] (`alloc_zeroed` with null check and
/// `Layout::array` overflow guard) so large `ISIZE`-hinted buffers obtain OS zero-filled
/// virtual pages without running userspace `memset(0)`, allowing first-touch page faults to
/// run directly during decode or in parallel across worker threads, while returning `None`
/// (never aborting via `handle_alloc_error`) if the allocator refuses memory or `n` overflows
/// `isize::MAX`.
pub(super) fn try_alloc_zeroed(n: usize) -> Option<Vec<u8>> {
    bytemuck::allocation::try_zeroed_vec(n).ok()
}

/// Direct single-worker fresh-output decoder (`Decoder::decode` with `threads == 1`).
/// Decodes every member directly into the returned `Vec<u8>`, using `calloc` demand-zeroing
/// for the `ISIZE`-hinted buffer so no userspace `memset(0)` or intermediate chunk copy occurs.
pub fn decode_direct_vec(
    padded: &[u8],
    len: usize,
    direct: &mut Option<DirectScratch>,
) -> Result<Vec<u8>, super::super::Error> {
    if len == 0 {
        return Err(super::super::Error::Invalid("empty gzip input"));
    }
    if padded.len() < len.saturating_add(PAD) {
        return Err(super::super::Error::Invalid("input missing padding"));
    }
    let raw = &padded[..len];
    let oom = || super::super::Error::Io(io::Error::from(io::ErrorKind::OutOfMemory));
    let st = match direct {
        Some(st) => st,
        None => direct.insert(DirectScratch::try_new().map_err(|_| oom())?),
    };
    // Allocate via fallible `calloc` demand-zero from RFC 1952 ISIZE hint (bounded by max DEFLATE
    // expansion 1032x), plus `LIN_OUT_MARGIN + 1` so exact-ISIZE streams finish EOB with
    // `o == size < safe_limit`, zero userspace `memset(0)`, and zero end-of-file reallocation.
    let mut out = if let Some(size) = raw.last_chunk() {
        let size = u32::from_le_bytes(*size) as usize;
        let most = len.saturating_mul(1032);
        let hint = size.min(most).saturating_add(LIN_OUT_MARGIN + 1);
        try_alloc_zeroed(hint).unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut pos = 0usize;
    let mut o = 0usize;

    while pos < len {
        let body_start = parse_header(raw, pos).map_err(super::super::Error::Invalid)?;
        if body_start + 8 > len {
            return Err(super::super::Error::Invalid("truncated gzip trailer"));
        }
        let mut b = Bits::at(padded, len, body_start).map_err(super::super::Error::Invalid)?;
        let mut crc = crc32fast::Hasher::new();
        let member_base = o;
        let mut hashed = o;

        loop {
            let last = b.take(1).map_err(super::super::Error::Invalid)? == 1;
            let t = b.take(2).map_err(super::super::Error::Invalid)?;
            if t == 0 {
                let src = st
                    .read_stored(&mut b)
                    .map_err(super::super::Error::Invalid)?;
                let need = o.checked_add(src.len()).ok_or_else(oom)?;
                if need <= out.len() {
                    out[o..need].copy_from_slice(src);
                } else {
                    out.truncate(o);
                    out.try_reserve(src.len()).map_err(|_| oom())?;
                    out.extend_from_slice(src);
                }
                o = need;
                if o - hashed >= FRESH_STRIPE {
                    crc.update(&out[hashed..o]);
                    hashed = o;
                }
            } else {
                st.tables_opt(&mut b, t)
                    .map_err(super::super::Error::Invalid)?;
                loop {
                    let min_len = o.checked_add(LIN_OUT_MARGIN + 1).ok_or_else(oom)?;
                    if out.len() < min_len {
                        let target_len = o.saturating_add(FRESH_STRIPE + LIN_OUT_MARGIN);
                        if out.capacity() >= min_len {
                            let next_len = target_len.min(out.capacity());
                            if next_len > out.len() {
                                out.resize(next_len, 0);
                            }
                        } else {
                            out.try_reserve(target_len - out.len()).map_err(|_| oom())?;
                            out.resize(target_len, 0);
                        }
                    }
                    // Decode in L2-hot stripes so CRC-32 hashes each 64 KiB before L2 eviction
                    // without calling `out.resize` on already `calloc`-allocated pages.
                    let max_safe = out.len() - LIN_OUT_MARGIN;
                    let safe_limit = max_safe.min(o.saturating_add(FRESH_STRIPE));
                    let stop = DirectScratch::body(
                        &st.lit,
                        &st.dist,
                        &mut b,
                        &mut out,
                        &mut o,
                        member_base,
                        safe_limit,
                    )
                    .map_err(super::super::Error::Invalid)?;
                    if o - hashed >= FRESH_STRIPE {
                        crc.update(&out[hashed..o]);
                        hashed = o;
                    }
                    match stop {
                        BodyStop::EndOfBlock => break,
                        BodyStop::NeedRoom => {}
                    }
                }
            }
            if last {
                b.align();
                break;
            }
        }

        if hashed < o {
            crc.update(&out[hashed..o]);
        }
        let end = (b.bitpos() / 8) as usize;
        if end > len {
            return Err(super::super::Error::Invalid("truncated gzip trailer"));
        }
        let member_out = (o - member_base) as u32;
        pos = verify_trailer(raw, end, crc.finalize(), member_out)
            .map_err(super::super::Error::Invalid)?;
    }

    out.truncate(o);
    Ok(out)
}

/// Decode a contiguous DEFLATE range `[start_bitpos..stop_bitpos)` directly into `out[*o_ref..]`
/// in one pass, avoiding `RingLinear`, `TokenStream`, and `replay`.
///
/// `member_base` must satisfy `member_base <= *o_ref` and point to the earliest valid byte of
/// the current member already materialized inside `out[member_base..*o_ref]`, enforcing `FAULT-1`
/// cross-member distance isolation across single-chunk stretches and concatenated members.
#[allow(clippy::too_many_arguments)]
pub(super) fn decode_direct_stretch(
    padded: &[u8],
    len: usize,
    start_bitpos: u64,
    stop_bitpos: u64,
    member_base: usize,
    out: &mut Vec<u8>,
    o_ref: &mut usize,
    direct: &mut Option<DirectScratch>,
    carry: &mut super::Carry,
) -> Result<(), super::super::Error> {
    let oom = || super::super::Error::Io(io::Error::from(io::ErrorKind::OutOfMemory));
    let st = match direct {
        Some(st) => st,
        None => direct.insert(DirectScratch::try_new().map_err(|_| oom())?),
    };

    let mut b =
        Bits::at(padded, len, (start_bitpos / 8) as usize).map_err(super::super::Error::Invalid)?;
    let skip = (start_bitpos % 8) as u32;
    if skip > 0 {
        b.bb >>= skip;
        b.bc -= skip;
    }
    let mut crc = crc32fast::Hasher::new();
    let start_o = *o_ref;
    let mut o = start_o;
    let mut hashed = o;
    debug_assert!(member_base <= start_o);

    loop {
        let bp = b.bitpos();
        if bp >= stop_bitpos {
            if hashed < o {
                crc.update(&out[hashed..o]);
            }
            let written = o - start_o;
            let h = (o - member_base).min(WINDOW);
            if h > 0 {
                carry.window[WINDOW - h..WINDOW].copy_from_slice(&out[o - h..o]);
            }
            carry.hist = h;
            carry.checksum(crc.finalize(), written);
            carry.at = bp;
            carry.finished = false;
            *o_ref = o;
            return Ok(());
        }
        let last = b.take(1).map_err(super::super::Error::Invalid)? == 1;
        let t = b.take(2).map_err(super::super::Error::Invalid)?;
        if t == 0 {
            let src = st
                .read_stored(&mut b)
                .map_err(super::super::Error::Invalid)?;
            let need = o.checked_add(src.len()).ok_or_else(oom)?;
            if need <= out.len() {
                out[o..need].copy_from_slice(src);
            } else {
                out.truncate(o);
                out.try_reserve(src.len()).map_err(|_| oom())?;
                out.extend_from_slice(src);
            }
            o = need;
            if o - hashed >= FRESH_STRIPE {
                crc.update(&out[hashed..o]);
                hashed = o;
            }
        } else {
            st.tables_opt(&mut b, t)
                .map_err(super::super::Error::Invalid)?;
            loop {
                let min_len = o.checked_add(LIN_OUT_MARGIN + 1).ok_or_else(oom)?;
                if out.len() < min_len {
                    let target_len = o.saturating_add(FRESH_STRIPE + LIN_OUT_MARGIN);
                    if out.capacity() >= min_len {
                        let next_len = target_len.min(out.capacity());
                        if next_len > out.len() {
                            out.resize(next_len, 0);
                        }
                    } else {
                        out.try_reserve(target_len - out.len()).map_err(|_| oom())?;
                        out.resize(target_len, 0);
                    }
                }
                let max_safe = out.len() - LIN_OUT_MARGIN;
                let safe_limit = max_safe.min(o.saturating_add(FRESH_STRIPE));
                let stop = DirectScratch::body(
                    &st.lit,
                    &st.dist,
                    &mut b,
                    out,
                    &mut o,
                    member_base,
                    safe_limit,
                )
                .map_err(super::super::Error::Invalid)?;
                if o - hashed >= FRESH_STRIPE {
                    crc.update(&out[hashed..o]);
                    hashed = o;
                }
                match stop {
                    BodyStop::EndOfBlock => break,
                    BodyStop::NeedRoom => {}
                }
            }
        }
        if last {
            b.align();
            if hashed < o {
                crc.update(&out[hashed..o]);
            }
            let written = o - start_o;
            carry.checksum(crc.finalize(), written);
            carry.at = b.bitpos();
            carry.finished = true;
            *o_ref = o;
            return Ok(());
        }
    }
}

/// Decode a contiguous DEFLATE range `[start_bitpos..stop_bitpos)` directly to `sink` in one pass
/// using `DirectScratch`'s 160 KiB L2-resident linear-rewind buffer (zero `RingLinear`, zero
/// `TokenStream`, zero chunk `out` buffer).
///
/// Seeds `st.buf[WINDOW - carry.hist..WINDOW]` from `carry.window`, enforces `FAULT-1` cross-member
/// isolation via `member_base = WINDOW - h`, writes 128 KiB stripes to `sink`, and updates `carry`
/// (`window`, `hist`, `crc`, `out_bytes`, `at`, `finished`) on return.
#[allow(clippy::too_many_arguments)]
pub(super) fn decode_direct_stretch_to(
    padded: &[u8],
    len: usize,
    start_bitpos: u64,
    stop_bitpos: u64,
    sink: &mut impl Write,
    direct: &mut Option<DirectScratch>,
    carry: &mut super::Carry,
) -> Result<(), Err> {
    let st = match direct {
        Some(st) => st,
        None => direct.insert(DirectScratch::try_new()?),
    };
    st.try_ensure_stream_buf()?;

    let mut b = Bits::at(padded, len, (start_bitpos / 8) as usize)?;
    let skip = (start_bitpos % 8) as u32;
    if skip > 0 {
        b.bb >>= skip;
        b.bc -= skip;
    }

    let safe_limit = WINDOW + DIRECT_STRIPE;
    let init_h = carry.hist.min(WINDOW);
    if init_h > 0 {
        st.buf[WINDOW - init_h..WINDOW].copy_from_slice(&carry.window[WINDOW - init_h..WINDOW]);
    }
    let mut o = WINDOW;
    let mut member_base = WINDOW - init_h;
    let mut hist_total: u64 = init_h as u64;
    let mut chunk_written: usize = 0;
    let mut crc = crc32fast::Hasher::new();

    loop {
        let bp = b.bitpos();
        if bp >= stop_bitpos {
            if o > WINDOW {
                let n = o - WINDOW;
                crc.update(&st.buf[WINDOW..o]);
                sink.write_all(&st.buf[WINDOW..o])
                    .map_err(|_| "sink write failed")?;
                chunk_written += n;
            }
            let h = hist_total.min(WINDOW as u64) as usize;
            if h > 0 {
                carry.window[WINDOW - h..WINDOW].copy_from_slice(&st.buf[o - h..o]);
            }
            carry.hist = h;
            carry.checksum(crc.finalize(), chunk_written);
            carry.at = bp;
            carry.finished = false;
            return Ok(());
        }
        let last = b.take(1)? == 1;
        let t = b.take(2)?;
        if t == 0 {
            let src = st.read_stored(&mut b)?;
            let mut rem = src;
            while !rem.is_empty() {
                if o >= safe_limit {
                    let n = o - WINDOW;
                    crc.update(&st.buf[WINDOW..o]);
                    sink.write_all(&st.buf[WINDOW..o])
                        .map_err(|_| "sink write failed")?;
                    chunk_written += n;
                    let h = hist_total.min(WINDOW as u64) as usize;
                    if h > 0 {
                        st.buf.copy_within(o - h..o, WINDOW - h);
                    }
                    o = WINDOW;
                    member_base = WINDOW - h;
                }
                let take = rem.len().min(safe_limit - o);
                st.buf[o..o + take].copy_from_slice(&rem[..take]);
                o += take;
                hist_total += take as u64;
                rem = &rem[take..];
            }
        } else {
            st.tables_opt(&mut b, t)?;
            loop {
                let prev_o = o;
                let stop = DirectScratch::body(
                    &st.lit,
                    &st.dist,
                    &mut b,
                    &mut st.buf,
                    &mut o,
                    member_base,
                    safe_limit,
                )?;
                hist_total += (o - prev_o) as u64;
                match stop {
                    BodyStop::EndOfBlock => break,
                    BodyStop::NeedRoom => {
                        let n = o - WINDOW;
                        crc.update(&st.buf[WINDOW..o]);
                        sink.write_all(&st.buf[WINDOW..o])
                            .map_err(|_| "sink write failed")?;
                        chunk_written += n;
                        let h = hist_total.min(WINDOW as u64) as usize;
                        if h > 0 {
                            st.buf.copy_within(o - h..o, WINDOW - h);
                        }
                        o = WINDOW;
                        member_base = WINDOW - h;
                    }
                }
            }
        }
        if last {
            b.align();
            if o > WINDOW {
                let n = o - WINDOW;
                crc.update(&st.buf[WINDOW..o]);
                sink.write_all(&st.buf[WINDOW..o])
                    .map_err(|_| "sink write failed")?;
                chunk_written += n;
            }
            let h = hist_total.min(WINDOW as u64) as usize;
            if h > 0 {
                carry.window[WINDOW - h..WINDOW].copy_from_slice(&st.buf[o - h..o]);
            }
            carry.hist = h;
            carry.checksum(crc.finalize(), chunk_written);
            carry.at = b.bitpos();
            carry.finished = true;
            return Ok(());
        }
    }
}
