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
    build_opt, dist_entry, Allow, DB, DIST_ENOUGH, EXC, INVALID, LB, LIT_ENOUGH, SUB,
};
use super::{try_alloc_box_u32, Err, OOM, PAD};

/// Streaming stripe size before flushing to `crc32fast` + `sink` and rewinding 32 KiB history.
/// `WINDOW (32 KiB) + DIRECT_STRIPE (128 KiB) + LIN_OUT_MARGIN (322 B) = 160.3 KiB`,
/// staying inside a 256 KiB L2 cache while keeping rewind traffic to 0.25 B/output byte (read+write 0.50 B/B).
const DIRECT_STRIPE: usize = 128 << 10;

/// Fresh-output stripe size for incremental `Vec<u8>` growth and L2-hot CRC-32 hashing.
const FRESH_STRIPE: usize = 64 << 10;

/// Combined contiguous table buffer (`lit` followed by `dist`) so the hot decode loop
/// addresses both tables from a single base register with zero extra pointer spills.
const DIST_OFF: usize = LIT_ENOUGH;
const DIRECT_TABLES_LEN: usize = LIT_ENOUGH + DIST_ENOUGH;

// Direct litlen table entry encoding (32-bit, LB = 11):
//
// 1. Pure literal(s) — bit 31 (DLIT) = 1:
//    - bits  0..8 : total_bits (1..=11 main, 1..=4 subtable)
//    - bits  8..10: literal count (1 or 2)
//    - bits 15..23: lit0
//    - bits 23..31: lit1 (if count == 2; harmless 0 if count == 1)
//
// 2. Direct match (optional leading literal + pre-expanded exact length) — bit 31 = 0, bit 15 (DEXC) = 0:
//    - bits  0..8 : total_bits (1..=11, includes optional lit0 + len_code + len_extra)
//    - bit   8    : has_lit (0 = standalone match, 1 = lit0 + match)
//    - bits 16..24: len - 3 (0..=255 if has_lit == 0, covering 3..=258;
//                            0..=127 in bits 16..23 if has_lit == 1, covering 3..=130)
//    - bits 23..31: lit0 (valid if has_lit == 1; 0 if has_lit == 0)
//
// 3. Exceptional entry — bit 31 = 0, bit 15 (DEXC) = 1:
//    - bit 14 (DSUB):   subtable pointer (sub_start in 16..31, sub_bits in 8..12, LB in 0..8)
//    - bit 13 (DEOB):   end of block (code_len in 0..8)
//    - bit 12 (DEXTRA): match length needing extra_bits extraction (code_len + extra > LB or subtable)
//                       (len_base in 16..25, code_len in 8..12, code_len + extra in 0..6)
//    - none of 12..14:  invalid literal/length code
const DLIT: u32 = 1 << 31;
const DEXC: u32 = 1 << 15;
const DSUB: u32 = 1 << 14;
const DEOB: u32 = 1 << 13;
const DEXTRA: u32 = 1 << 12;
const DINVALID: u32 = DEXC;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

#[inline(always)]
fn direct_lit_base_entry(sym: usize, l: u32, is_subtable: bool) -> u32 {
    match sym {
        0..=255 => DLIT | ((sym as u32) << 15) | (1 << 8) | l,
        256 => DEXC | DEOB | (l << 8) | l,
        257..=285 => {
            let i = sym - 257;
            let ex = LEN_EXTRA[i] as u32;
            if !is_subtable && ex == 0 {
                (((LEN_BASE[i] - 3) as u32) << 16) | l
            } else {
                DEXC | DEXTRA | ((LEN_BASE[i] as u32) << 16) | (l << 8) | (l + ex)
            }
        }
        _ => DINVALID | l,
    }
}

fn build_direct_lit_slow(table: &mut [u32], lens: &[u8]) -> Result<(), Err> {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
    let main = 1usize << LB;
    table[..main].fill(DINVALID);
    let mut rev = [0u32; 288];
    let mut prefix_max = [0u8; 1 << LB];
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let c = next[l as usize];
        next[l as usize] += 1;
        let r = c.reverse_bits() >> (32 - l as u32);
        rev[s] = r;
        if l as u32 > LB {
            let p = (r as usize) & (main - 1);
            prefix_max[p] = prefix_max[p].max(l);
        }
    }
    let mut end = main;
    for (p, &pm) in prefix_max.iter().enumerate() {
        if pm != 0 {
            let sb = pm as u32 - LB;
            if end + (1 << sb) > table.len() {
                return Err("table overflow");
            }
            table[end..end + (1 << sb)].fill(DINVALID);
            table[p] = DEXC | DSUB | ((end as u32) << 16) | (sb << 8) | LB;
            end += 1 << sb;
        }
    }
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (l, r) = (l as u32, rev[s]);
        if l <= LB {
            let e = direct_lit_base_entry(s, l, false);
            let mut i = r as usize;
            while i < main {
                table[i] = e;
                i += 1 << l;
            }
        } else {
            let e = direct_lit_base_entry(s, l - LB, true);
            let p = table[(r as usize) & (main - 1)];
            let (off, sb) = ((p >> 16) as usize & 0x7fff, (p >> 8) & 0xf);
            let mut i = (r >> LB) as usize;
            while i < (1 << sb) {
                table[off + i] = e;
                i += 1 << (l - LB);
            }
        }
    }
    Ok(())
}

/// Build the direct compound litlen table (`LB = 11`):
/// 1. Validates code lengths identically to `tables::build_opt`.
/// 2. Fills the base 11-bit table via canonical doubling and subtables.
/// 3. Pre-expands length extra bits directly into the 11-bit table whenever `code_len + extra <= 11`.
/// 4. Fuses `lit + lit` (2-byte store) and `lit + direct_len` (branchless leading literal + match length)
///    for all short literals `d <= 11 - min_len`.
#[inline(never)]
fn build_direct_lit(table: &mut [u32], lens: &[u8], allow: Allow) -> Result<(), Err> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    for &l in lens {
        let lu = l as usize;
        count[lu] += 1;
        if lu != 0 {
            if lu > max_len {
                max_len = lu;
            }
            if lu < min_len {
                min_len = lu;
            }
        }
    }
    count[0] = 0;
    if max_len == 0 {
        if allow < Allow::OneBitOrNone {
            return Err("empty code");
        }
        return build_direct_lit_slow(table, lens);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 && allow < Allow::Incomplete && (allow < Allow::OneBit || max_len != 1) {
        return Err("incomplete code");
    }
    if left != 0 || min_len as u32 > LB {
        return build_direct_lit_slow(table, lens);
    }

    let mut offs = [0u16; 16];
    let mut sum = 0u16;
    for l in min_len..=max_len {
        offs[l] = sum;
        sum += count[l];
    }
    let mut sorted = [0u16; 288];
    for (sym, &l) in lens.iter().enumerate() {
        if l != 0 {
            let lu = l as usize;
            let idx = offs[lu] as usize;
            sorted[idx] = sym as u16;
            offs[lu] = idx as u16 + 1;
        }
    }

    let main = 1usize << LB;
    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;
    let main_max = max_len.min(LB as usize);

    // Record main-table length symbols needing extra-bit expansion, ex==0 short lengths,
    // and short literals eligible for compound join.
    let mut len_expand = [(0u16, 0u16, 0u8, 0u8); 29];
    let mut n_expand = 0usize;
    let mut zero_lens = [(0u8, 0u16, 0u8); 8];
    let mut n_zero_lens = 0usize;
    let mut short_lits = [(0u8, 0u16, 0u8); 256];
    let mut n_short = 0usize;
    let max_short_d = (LB as usize).saturating_sub(min_len);
    let mut min_lit_d = 16usize;

    let mut finished_in_main = false;
    while len <= main_max {
        let c = count[len];
        for _ in 0..c {
            let sym = sorted[i] as usize;
            i += 1;
            table[cw] = direct_lit_base_entry(sym, len as u32, false);
            if sym < 256 {
                if len <= max_short_d {
                    short_lits[n_short] = (sym as u8, cw as u16, len as u8);
                    n_short += 1;
                    if len < min_lit_d {
                        min_lit_d = len;
                    }
                }
            } else if (257..=285).contains(&sym) {
                let idx = sym - 257;
                let ex = LEN_EXTRA[idx] as usize;
                if ex == 0 && sym <= 264 {
                    zero_lens[n_zero_lens] = ((LEN_BASE[idx] - 3) as u8, cw as u16, len as u8);
                    n_zero_lens += 1;
                } else if ex > 0 && len + ex <= LB as usize {
                    len_expand[n_expand] = (cw as u16, LEN_BASE[idx], len as u8, ex as u8);
                    n_expand += 1;
                }
            }
            if cw == cur_end - 1 {
                while cur_end < main {
                    let (src, dst) = table.split_at_mut(cur_end);
                    dst[..cur_end].copy_from_slice(src);
                    cur_end <<= 1;
                }
                finished_in_main = true;
                break;
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
        if finished_in_main {
            break;
        }
        len += 1;
        if len as u32 > LB {
            break;
        }
        let (src, dst) = table.split_at_mut(cur_end);
        dst[..cur_end].copy_from_slice(src);
        cur_end <<= 1;
    }

    if !finished_in_main {
        let mut cnt = count;
        let mut cur_end_l = 1usize << len;
        let mut prefix = usize::MAX;
        let mut sub_start = 0usize;
        let mut sub_bits = 0u32;
        let mut next_sub = main;
        loop {
            while cnt[len] == 0 {
                len += 1;
                cur_end_l <<= 1;
                if len > 15 {
                    return Err("bad code");
                }
            }
            let p = cw & (main - 1);
            if p != prefix {
                prefix = p;
                sub_start = next_sub;
                sub_bits = len as u32 - LB;
                let mut used = cnt[len] as u32;
                while used < (1 << sub_bits) {
                    sub_bits += 1;
                    if LB + sub_bits > 15 {
                        return Err("bad code");
                    }
                    used = (used << 1) + cnt[(LB + sub_bits) as usize] as u32;
                }
                next_sub = sub_start + (1 << sub_bits);
                if next_sub > table.len() {
                    return Err("table overflow");
                }
                table[p] = DEXC | DSUB | ((sub_start as u32) << 16) | (sub_bits << 8) | LB;
            }
            let e = direct_lit_base_entry(sorted[i] as usize, len as u32 - LB, true);
            i += 1;
            cnt[len] -= 1;
            let stride = 1usize << (len as u32 - LB);
            let mut j = cw >> LB;
            while j < (1 << sub_bits) {
                table[sub_start + j] = e;
                j += stride;
            }
            if cw == cur_end_l - 1 {
                break;
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
    }

    // Step 1: Pre-expand length extra bits directly into main table (`code_len + extra <= 11`),
    // and collect all short direct lengths (`len <= 130`, `total <= LB - min_lit_d`) by bit length.
    let mut len_counts = [0usize; LB as usize + 1];
    let mut short_lens_unsorted = [(0u8, 0u16, 0u8); 128];
    let mut n_short_lens = 0usize;
    let max_len_d2 = if n_short > 0 {
        LB as usize - min_lit_d
    } else {
        0
    };

    // Expand length extra bits (`code_len + extra <= LB`) into direct match entries and record
    // expanded lengths <= 130 for compound `lit + direct_len` joining.
    for &(cw_u16, base, l, ex) in &len_expand[..n_expand] {
        let total = l as u32 + ex as u32;
        let step = 1usize << total;
        let num_ex = 1usize << ex;
        let cw_base = cw_u16 as usize;
        let keep_for_join = (total as usize) <= max_len_d2 && base <= 115;
        for v in 0..num_ex {
            let mlen = (base as usize + v).min(258);
            let lm3 = (mlen - 3) as u32;
            let entry = (lm3 << 16) | total;
            let cw_v = cw_base | (v << l);
            let mut idx = cw_v;
            while idx < main {
                table[idx] = entry;
                idx += step;
            }
            if keep_for_join {
                short_lens_unsorted[n_short_lens] = (lm3 as u8, cw_v as u16, total as u8);
                n_short_lens += 1;
                len_counts[total as usize] += 1;
            }
        }
    }

    // Step 2: Zero-branch sorted-pair compound join (`lit+lit` and `lit+direct_len`).
    if n_short > 0 {
        // Build cumulative end offsets for `short_lits` (already sorted by `d`!).
        let mut lit_end = [0usize; LB as usize + 1];
        for &(_, _, d) in &short_lits[..n_short] {
            lit_end[d as usize] += 1;
        }
        let mut acc = 0usize;
        for slot in &mut lit_end {
            acc += *slot;
            *slot = acc;
        }

        // Add ex==0 lengths (`257..=264`) recorded in `zero_lens` to `short_lens_unsorted`.
        for &(lm3, cw_u16, l) in &zero_lens[..n_zero_lens] {
            if (l as usize) <= max_len_d2 {
                short_lens_unsorted[n_short_lens] = (lm3, cw_u16, l);
                n_short_lens += 1;
                len_counts[l as usize] += 1;
            }
        }

        // Counting-sort `short_lens_unsorted` by `d` into `short_lens`.
        let mut len_offs = [0usize; LB as usize + 1];
        let mut len_end = [0usize; LB as usize + 1];
        let mut acc = 0usize;
        for d in 0..=LB as usize {
            len_offs[d] = acc;
            acc += len_counts[d];
            len_end[d] = acc;
        }
        let mut short_lens = [(0u8, 0u16, 0u8); 128];
        for &item in &short_lens_unsorted[..n_short_lens] {
            let d = item.2 as usize;
            short_lens[len_offs[d]] = item;
            len_offs[d] += 1;
        }

        // Pass 2a: `lit1 + lit2` (branch-free for total == LB and total == LB - 1).
        let half = main >> 1;
        for &(sym1, cw1, d1) in &short_lits[..n_short] {
            let max_d2 = LB as usize - d1 as usize;
            let end_all = lit_end[max_d2];
            if end_all == 0 {
                continue;
            }
            let base_e = DLIT | ((sym1 as u32) << 15) | (2 << 8);
            let cw1 = cw1 as usize;
            let end_short = if max_d2 >= 2 { lit_end[max_d2 - 2] } else { 0 };
            let end_m1 = lit_end[max_d2 - 1];
            for &(sym2, cw2, d2) in &short_lits[..end_short] {
                let total = d1 as u32 + d2 as u32;
                let entry = base_e | ((sym2 as u32) << 23) | total;
                let step = 1usize << total;
                let mut idx = cw1 | ((cw2 as usize) << d1);
                while idx < main {
                    table[idx] = entry;
                    idx += step;
                }
            }
            let entry_m1 = base_e | (LB - 1);
            for &(sym2, cw2, _) in &short_lits[end_short..end_m1] {
                let entry = entry_m1 | ((sym2 as u32) << 23);
                let idx = cw1 | ((cw2 as usize) << d1);
                table[idx] = entry;
                table[idx + half] = entry;
            }
            let entry_0 = base_e | LB;
            for &(sym2, cw2, _) in &short_lits[end_m1..end_all] {
                table[cw1 | ((cw2 as usize) << d1)] = entry_0 | ((sym2 as u32) << 23);
            }
        }

        // Pass 2b: `lit1 + direct_len` (branch-free for total == LB and total == LB - 1).
        if n_short_lens > 0 {
            for &(sym1, cw1, d1) in &short_lits[..n_short] {
                let max_d2 = LB as usize - d1 as usize;
                let end_all = len_end[max_d2];
                if end_all == 0 {
                    continue;
                }
                let base_e = ((sym1 as u32) << 23) | (1 << 8);
                let cw1 = cw1 as usize;
                let end_short = if max_d2 >= 2 { len_end[max_d2 - 2] } else { 0 };
                let end_m1 = len_end[max_d2 - 1];
                for &(lm3, cw2, d2) in &short_lens[..end_short] {
                    let total = d1 as u32 + d2 as u32;
                    let entry = base_e | ((lm3 as u32) << 16) | total;
                    let step = 1usize << total;
                    let mut idx = cw1 | ((cw2 as usize) << d1);
                    while idx < main {
                        table[idx] = entry;
                        idx += step;
                    }
                }
                let entry_m1 = base_e | (LB - 1);
                for &(lm3, cw2, _) in &short_lens[end_short..end_m1] {
                    let entry = entry_m1 | ((lm3 as u32) << 16);
                    let idx = cw1 | ((cw2 as usize) << d1);
                    table[idx] = entry;
                    table[idx + half] = entry;
                }
                let entry_0 = base_e | LB;
                for &(lm3, cw2, _) in &short_lens[end_m1..end_all] {
                    table[cw1 | ((cw2 as usize) << d1)] = entry_0 | ((lm3 as u32) << 16);
                }
            }
        }
    }

    Ok(())
}

/// Reusable single-worker state kept lazily inside `Scratch` (zero cost when `threads >= 2`).
pub struct DirectScratch {
    tables: Box<[u32; DIRECT_TABLES_LEN]>,
    /// Reusable linear-rewind buffer for `decode_direct_to` (empty until streaming is used).
    buf: Vec<u8>,
}

impl DirectScratch {
    pub fn try_new() -> Result<Self, Err> {
        Ok(Self {
            tables: try_alloc_box_u32::<DIRECT_TABLES_LEN>(DINVALID)?,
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

/// Two-instruction BMI2 (`bzhi` + `shrx`) extra-bits extraction for non-exceptional distance entries.
#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    debug_assert!((e & 0x3f) < 32 && ((e >> 8) & 0x3f) <= 15 && ((e >> 8) & 0x3f) <= (e & 31));
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(e >> 8) as usize
}

/// Extra-bits extraction for `DEXTRA` length entries (masks `code_len` to 4 bits since `DEXTRA` sits at bit 12).
#[inline(always)]
fn extra_dlen(saved: u64, e: u32) -> usize {
    let lo = (e >> 8) & 0xf;
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(lo) as usize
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
                build_direct_lit(&mut self.tables[..LIT_ENOUGH], &l, Allow::Incomplete)?;
                build_opt(
                    &mut self.tables[DIST_OFF..],
                    &d,
                    DB,
                    dist_entry,
                    Allow::Incomplete,
                )?;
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
        build_direct_lit(&mut self.tables[..LIT_ENOUGH], &l[..hlit], Allow::OneBit)?;
        build_opt(
            &mut self.tables[DIST_OFF..],
            &l[hlit..total],
            DB,
            dist_entry,
            Allow::OneBitOrNone,
        )?;
        Ok(())
    }
}

const WIN_EXTRA: usize = 296;
const WIN_LEN: usize = WINDOW + WIN_EXTRA;

#[inline(always)]
fn copy16(win: &mut [u8; WIN_LEN], s: usize, d: usize) {
    debug_assert!(s + 16 <= d);
    let (lo, hi) = win.split_at_mut(d);
    hi[..16].copy_from_slice(&lo[s..s + 16]);
}

#[cold]
#[inline(never)]
fn copy_match_long(win: &mut [u8; WIN_LEN], src: usize, dst_off: usize, len: usize) {
    let mut j = 48usize;
    while j < len {
        copy16(win, src + j, dst_off + j);
        copy16(win, src + j + 16, dst_off + j + 16);
        j += 32;
    }
}

#[cold]
#[inline(never)]
fn copy_match_short(win: &mut [u8; WIN_LEN], dst_off: usize, dst: usize, len: usize) {
    debug_assert!((1..16).contains(&dst) && (3..=258).contains(&len));
    let s = dst_off - dst;
    if dst == 1 {
        let pat = [win[s]; 32];
        let mut j = 0usize;
        while j < len {
            win[dst_off + j..dst_off + j + 32].copy_from_slice(&pat);
            j += 32;
        }
        return;
    }
    for i in 0..16 {
        win[dst_off + i] = win[s + i];
    }
    if len <= 16 {
        return;
    }
    let pat: [u8; 16] = win[dst_off..dst_off + 16].try_into().unwrap();
    let step = 16 - (16 % dst);
    let mut j = step;
    while j < len {
        win[dst_off + j..dst_off + j + 16].copy_from_slice(&pat);
        j += step;
    }
}

#[repr(u8)]
enum FastExit {
    Eob,
    NeedRoom,
    SlowTail,
    InvalidLitLen,
    InvalidDist,
}

struct FastRegs {
    bb: u64,
    bc: u32,
    rem_in: usize,
    rem_out: usize,
}

/// Steady-state direct fast loop (`*o_ref >= member_base + WINDOW && *o_ref >= WINDOW`).
/// Advances `inp` and `out` slices in place with exit state bundled into `FastRegs` so
/// loop-carried state stays in registers with zero per-match stack spills, and single
/// loop-top length checks prove every literal, refill, and match access in bounds.
#[inline(never)]
fn body_fast(
    tables: &[u32; DIRECT_TABLES_LEN],
    mut inp: &[u8],
    mut out: &mut [u8],
    regs: &mut FastRegs,
) -> FastExit {
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;
    let (mut bb, mut bc) = (regs.bb, regs.bc);

    macro_rules! consume {
        ($x:expr) => {{
            bb = bb.wrapping_shr($x);
            bc = bc.wrapping_sub($x);
        }};
    }
    macro_rules! refill_inp {
        () => {{
            let bytes: [u8; 8] = inp[..8].try_into().unwrap();
            bb |= u64::from_le_bytes(bytes).wrapping_shl(bc);
            let adv_b = (7 - ((bc >> 3) & 7)) as usize;
            bc |= 56;
            inp = &inp[adv_b..];
        }};
    }

    if inp.len() < 31 {
        regs.rem_in = inp.len();
        regs.rem_out = out.len();
        return FastExit::SlowTail;
    }
    if out.len() < WIN_LEN {
        regs.rem_in = inp.len();
        regs.rem_out = out.len();
        return FastExit::NeedRoom;
    }
    if (bc & 0xff) < 56 {
        refill_inp!();
    }
    let mut e = tables[(bb & LM) as usize];
    let exit = 'fast: loop {
        if out.len() < WIN_LEN {
            break FastExit::NeedRoom;
        }
        if inp.len() < 31 {
            break FastExit::SlowTail;
        }
        let win: &mut [u8; WIN_LEN] = (&mut out[..WIN_LEN]).try_into().unwrap();

        let mut saved = bb;
        consume!(e);
        let mut adv = 0usize;
        if (e as i32) < 0 {
            let pair = ((e >> 15) as u16).to_le_bytes();
            win[WINDOW..WINDOW + 2].copy_from_slice(&pair);
            adv = ((e >> 8) & 3) as usize;
            e = tables[(bb & LM) as usize];
            saved = bb;
            consume!(e);
            if (e as i32) < 0 {
                let pair = ((e >> 15) as u16).to_le_bytes();
                win[WINDOW + adv..WINDOW + adv + 2].copy_from_slice(&pair);
                let step_o = adv + ((e >> 8) & 3) as usize;
                e = tables[(bb & LM) as usize];
                refill_inp!();
                out = &mut out[step_o..];
                continue 'fast;
            }
        }
        let len: usize;
        if (e as i16) >= 0 {
            // Direct match (95-99% of matches): optional leading literal + pre-expanded length.
            let hl = ((e >> 8) & 1) as usize;
            win[WINDOW + adv] = (e >> 23) as u8;
            adv += hl;
            len = (((e >> 16) & (0xff >> hl)) + 3) as usize;
        } else if e & DEXTRA != 0 {
            len = (((e >> 16) & 0x1ff) as usize + extra_dlen(saved, e)).min(258);
            refill_inp!();
        } else if e & DSUB != 0 {
            refill_inp!();
            let sub_idx =
                ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
            if sub_idx >= LIT_ENOUGH {
                break FastExit::InvalidLitLen;
            }
            e = tables[sub_idx];
            saved = bb;
            consume!(e);
            if (e as i32) < 0 {
                win[WINDOW + adv] = (e >> 15) as u8;
                e = tables[(bb & LM) as usize];
                refill_inp!();
                out = &mut out[adv + 1..];
                continue 'fast;
            }
            if e & DEXTRA != 0 {
                len = (((e >> 16) & 0x1ff) as usize + extra_dlen(saved, e)).min(258);
            } else if e & DEOB != 0 {
                out = &mut out[adv..];
                break FastExit::Eob;
            } else {
                break FastExit::InvalidLitLen;
            }
        } else if e & DEOB != 0 {
            out = &mut out[adv..];
            break FastExit::Eob;
        } else {
            break FastExit::InvalidLitLen;
        }

        // Bit budget here: bc >= 56 - 11 (optional 1st lit) - 11 (direct match) = 34.
        // Non-subtable dist (<= 21 bits) + next litlen peek (11 bits) = 32 <= 34: zero mid-match refill.
        let mut d = tables[DIST_OFF + (bb & DM) as usize];
        if (d as i16) < 0 {
            if d & SUB == 0 {
                break FastExit::InvalidDist;
            }
            refill_inp!();
            consume!(DB);
            let sub_off =
                ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
            if sub_off >= DIST_ENOUGH {
                break FastExit::InvalidDist;
            }
            d = tables[DIST_OFF + sub_off];
            if (d as i16) < 0 {
                break FastExit::InvalidDist;
            }
        }
        let dsaved = bb;
        consume!(d);
        let dst = (d >> 16) as usize + extra_fast(dsaved, d);
        e = tables[(bb & LM) as usize];
        refill_inp!();
        let dst_off = WINDOW + adv;
        // Every valid DEFLATE distance satisfies 1 <= dst <= WINDOW.
        // For dst in 16..=WINDOW, `dm16 = dst - 16 <= WINDOW - 16`, proving `s + 16 <= dst_off`
        // without any extra clamp branch or bounds check.
        let dm16 = dst.wrapping_sub(16);
        if dm16 <= WINDOW - 16 {
            let s = (WINDOW - 16 - dm16) + adv;
            copy16(win, s, dst_off);
            copy16(win, s + 16, dst_off + 16);
            copy16(win, s + 32, dst_off + 32);
            if len > 48 {
                copy_match_long(win, s, dst_off, len);
            }
        } else {
            copy_match_short(win, dst_off, dst, len);
        }
        let step_o = adv + len;
        out = &mut out[step_o..];
        continue 'fast;
    };
    regs.bb = bb;
    regs.bc = bc & 63;
    regs.rem_in = inp.len();
    regs.rem_out = out.len();
    exit
}

/// Exact fallback decode step shared by the <=32 KiB warm-up prefix and the near-EOF tail.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn slow_step(
    tables: &[u32; DIRECT_TABLES_LEN],
    inp: &[u8],
    out: &mut [u8],
    pos: &mut usize,
    bb: &mut u64,
    bc: &mut u32,
    o: &mut usize,
    member_base: usize,
) -> Result<bool, Err> {
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;
    if *bc < 56 {
        let w = inp.get(*pos..*pos + 8).ok_or("input overrun")?;
        *bb |= u64::from_le_bytes(w.try_into().unwrap()) << *bc;
        *pos += (7 - ((*bc >> 3) & 7)) as usize;
        *bc |= 56;
    }
    let mut e = tables[(*bb & LM) as usize];
    if (e as i32) < 0 {
        let consume = e & 0x3f;
        *bb >>= consume;
        *bc -= consume;
        out[*o] = (e >> 15) as u8;
        *o += 1;
        if ((e >> 8) & 3) == 2 {
            out[*o] = (e >> 23) as u8;
            *o += 1;
        }
        return Ok(false);
    }
    let len: usize;
    if (e as i16) >= 0 {
        let consume = e & 0x3f;
        *bb >>= consume;
        *bc -= consume;
        let hl = ((e >> 8) & 1) as usize;
        if hl != 0 {
            out[*o] = (e >> 23) as u8;
            *o += 1;
            len = (((e >> 16) & 0x7f) + 3) as usize;
        } else {
            len = (((e >> 16) & 0xff) + 3) as usize;
        }
    } else {
        if e & DSUB != 0 {
            let consume = e & 0x3f;
            *bb >>= consume;
            *bc -= consume;
            let sub_idx =
                ((e >> 16) & 0x7fff) as usize + (*bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
            if sub_idx >= LIT_ENOUGH {
                return Err("invalid literal/length code");
            }
            e = tables[sub_idx];
            if (e as i32) < 0 {
                let consume = e & 0x3f;
                *bb >>= consume;
                *bc -= consume;
                out[*o] = (e >> 15) as u8;
                *o += 1;
                return Ok(false);
            }
        }
        if e & DEXTRA != 0 {
            let saved = *bb;
            let consume = e & 0x3f;
            *bb >>= consume;
            *bc -= consume;
            len = (((e >> 16) & 0x1ff) as usize + extra(saved, e)).min(258);
        } else if e & DEOB != 0 {
            let consume = e & 0x3f;
            *bb >>= consume;
            *bc -= consume;
            return Ok(true);
        } else {
            return Err("invalid literal/length code");
        }
    }
    if *bc < 32 {
        let w = inp.get(*pos..*pos + 8).ok_or("input overrun")?;
        *bb |= u64::from_le_bytes(w.try_into().unwrap()) << *bc;
        *pos += (7 - ((*bc >> 3) & 7)) as usize;
        *bc |= 56;
    }
    let mut d = tables[DIST_OFF + (*bb & DM) as usize];
    if d & SUB != 0 {
        *bb >>= d & 0x3f;
        *bc -= d & 0xff;
        let sub_off =
            ((d >> 16) & 0x7fff) as usize + (*bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
        if sub_off >= DIST_ENOUGH {
            return Err("invalid distance code");
        }
        d = tables[DIST_OFF + sub_off];
    }
    if d & EXC != 0 {
        return Err("invalid distance code");
    }
    let saved = *bb;
    *bb >>= d & 0x3f;
    *bc -= d & 0xff;
    let dst = (d >> 16) as usize + extra(saved, d);
    if dst == 0 || dst > *o - member_base {
        return Err("distance too far back");
    }
    for t in *o..*o + len {
        out[t] = out[t - dst];
    }
    *o += len;
    Ok(false)
}

impl DirectScratch {
    /// Decode one Huffman block body directly into `out[o..]` until EOB or `o >= safe_limit`.
    /// Requires `out.len() >= safe_limit + LIN_OUT_MARGIN` and `member_base <= *o_ref`.
    /// Enforces `1 <= dst <= o - member_base` on every match.
    #[inline(never)]
    fn body(
        tables: &[u32; DIRECT_TABLES_LEN],
        b: &mut Bits<'_>,
        out: &mut [u8],
        o_ref: &mut usize,
        member_base: usize,
        safe_limit: usize,
    ) -> Result<BodyStop, Err> {
        const {
            assert!(LIN_OUT_MARGIN >= 8 + 288);
        }
        let inp_len = b.raw_len.saturating_add(PAD);
        if b.inp.len() < inp_len {
            return Err("input overrun");
        }
        let inp = &b.inp[..inp_len];
        let out = &mut out[..safe_limit + LIN_OUT_MARGIN];
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let mut o = *o_ref;
        let full_hist_at = member_base.saturating_add(WINDOW).max(WINDOW);

        // Warm-up prefix before a full 32 KiB member window is available (first <=32 KiB of a member).
        while o < full_hist_at {
            if o >= safe_limit {
                *o_ref = o;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::NeedRoom);
            }
            if slow_step(
                tables,
                inp,
                out,
                &mut pos,
                &mut bb,
                &mut bc,
                &mut o,
                member_base,
            )? {
                *o_ref = o;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::EndOfBlock);
            }
        }

        if let (Some(inp_tail), Some(out_tail)) = (
            inp.get(pos..),
            out.get_mut(o - WINDOW..safe_limit + WIN_EXTRA - 1),
        ) {
            let orig_inp_len = inp_tail.len();
            let orig_out_len = out_tail.len();
            let mut regs = FastRegs {
                bb,
                bc,
                rem_in: orig_inp_len,
                rem_out: orig_out_len,
            };
            let exit = body_fast(tables, inp_tail, out_tail, &mut regs);
            pos += orig_inp_len - regs.rem_in;
            o += orig_out_len - regs.rem_out;
            bb = regs.bb;
            bc = regs.bc;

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
                FastExit::InvalidLitLen => return Err("invalid literal/length code"),
                FastExit::InvalidDist => return Err("invalid distance code"),
            }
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
            if slow_step(
                tables,
                inp,
                out,
                &mut pos,
                &mut bb,
                &mut bc,
                &mut o,
                member_base,
            )? {
                break;
            }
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
                        &st.tables,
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
                        &st.tables,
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
                let stop =
                    DirectScratch::body(&st.tables, &mut b, out, &mut o, member_base, safe_limit)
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
                    &st.tables,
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

/// Decode a contiguous DEFLATE range `[start_bitpos..stop_bitpos)` directly into the pre-allocated
/// slice `rem` (with overflow placed in `spill` if `rem` is too short), seeding prior history from
/// `carry.window`/`carry.hist` without `RingLinear`, `TokenStream`, or `replay`.
///
/// Updates `carry` (`window`, `hist`, `crc`, `out_bytes`, `at`, `finished`) and returns the number
/// of bytes written directly into `rem[..written]`. Any bytes beyond `rem.len()` are appended to
/// `spill` in order (guaranteed `spill.is_empty()` whenever `written < rem.len()`).
#[allow(clippy::too_many_arguments)]
pub(super) fn decode_direct_stretch_slice(
    padded: &[u8],
    len: usize,
    start_bitpos: u64,
    stop_bitpos: u64,
    rem: &mut [u8],
    spill: &mut Vec<u8>,
    direct: &mut Option<DirectScratch>,
    carry: &mut super::Carry,
) -> Result<usize, Err> {
    let st = match direct {
        Some(st) => st,
        None => direct.insert(DirectScratch::try_new()?),
    };

    let mut b = Bits::at(padded, len, (start_bitpos / 8) as usize)?;
    let skip = (start_bitpos % 8) as u32;
    if skip > 0 {
        b.bb >>= skip;
        b.bc -= skip;
    }

    let init_h = carry.hist.min(WINDOW);
    let mut crc = crc32fast::Hasher::new();
    let mut total_written = 0usize;
    let mut rem_written = 0usize;
    let mut spill_active = false;

    // Fast direct-into-`rem` mode requires either no prior history (`init_h == 0`) or at least
    // `WINDOW` bytes already materialized inside `rem[..o]`, plus `LIN_OUT_MARGIN + 1` headroom.
    let mut in_rem = init_h == 0 && rem.len() > LIN_OUT_MARGIN + 1;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut member_base = 0usize;
    let mut hist_total: u64 = init_h as u64;

    if !in_rem {
        st.try_ensure_stream_buf()?;
        if init_h > 0 {
            st.buf[WINDOW - init_h..WINDOW].copy_from_slice(&carry.window[WINDOW - init_h..WINDOW]);
        }
        o = WINDOW;
        member_base = WINDOW - init_h;
    }

    let safe_limit_buf = WINDOW + DIRECT_STRIPE;

    let push_chunk = |chunk: &[u8],
                      rem: &mut [u8],
                      rem_written: &mut usize,
                      spill: &mut Vec<u8>,
                      spill_active: &mut bool,
                      crc: &mut crc32fast::Hasher,
                      total_written: &mut usize|
     -> Result<(), Err> {
        if chunk.is_empty() {
            return Ok(());
        }
        crc.update(chunk);
        *total_written += chunk.len();
        let mut rest = chunk;
        if !*spill_active {
            let avail = rem.len() - *rem_written;
            let take = rest.len().min(avail);
            if take > 0 {
                rem[*rem_written..*rem_written + take].copy_from_slice(&rest[..take]);
                *rem_written += take;
                rest = &rest[take..];
            }
        }
        if !rest.is_empty() {
            *spill_active = true;
            spill.try_reserve(rest.len()).map_err(|_| OOM)?;
            spill.extend_from_slice(rest);
        }
        Ok(())
    };

    loop {
        let bp = b.bitpos();
        if bp >= stop_bitpos || bp == u64::MAX {
            break;
        }
        let last = b.take(1)? == 1;
        let t = b.take(2)?;
        if t == 0 {
            let src = st.read_stored(&mut b)?;
            if in_rem {
                if o + src.len() <= rem.len() {
                    rem[o..o + src.len()].copy_from_slice(src);
                    o += src.len();
                    rem_written = o;
                    hist_total += src.len() as u64;
                    if o - hashed >= FRESH_STRIPE {
                        crc.update(&rem[hashed..o]);
                        hashed = o;
                    }
                    total_written += src.len();
                } else {
                    if hashed < o {
                        crc.update(&rem[hashed..o]);
                    }
                    let h = o.min(WINDOW);
                    st.try_ensure_stream_buf()?;
                    if h > 0 {
                        st.buf[WINDOW - h..WINDOW].copy_from_slice(&rem[o - h..o]);
                    }
                    in_rem = false;
                    o = WINDOW;
                    member_base = WINDOW - h;
                    let mut left = src;
                    while !left.is_empty() {
                        if o >= safe_limit_buf {
                            push_chunk(
                                &st.buf[WINDOW..o],
                                rem,
                                &mut rem_written,
                                spill,
                                &mut spill_active,
                                &mut crc,
                                &mut total_written,
                            )?;
                            let h2 = hist_total.min(WINDOW as u64) as usize;
                            if h2 > 0 {
                                st.buf.copy_within(o - h2..o, WINDOW - h2);
                            }
                            o = WINDOW;
                            member_base = WINDOW - h2;
                        }
                        let take = left.len().min(safe_limit_buf - o);
                        st.buf[o..o + take].copy_from_slice(&left[..take]);
                        o += take;
                        hist_total += take as u64;
                        left = &left[take..];
                    }
                }
            } else {
                let mut left = src;
                while !left.is_empty() {
                    if o >= safe_limit_buf {
                        push_chunk(
                            &st.buf[WINDOW..o],
                            rem,
                            &mut rem_written,
                            spill,
                            &mut spill_active,
                            &mut crc,
                            &mut total_written,
                        )?;
                        let h2 = hist_total.min(WINDOW as u64) as usize;
                        if h2 > 0 {
                            st.buf.copy_within(o - h2..o, WINDOW - h2);
                        }
                        o = WINDOW;
                        member_base = WINDOW - h2;
                    }
                    let take = left.len().min(safe_limit_buf - o);
                    st.buf[o..o + take].copy_from_slice(&left[..take]);
                    o += take;
                    hist_total += take as u64;
                    left = &left[take..];
                }
            }
        } else {
            st.tables_opt(&mut b, t)?;
            loop {
                if in_rem {
                    if rem.len() - o <= LIN_OUT_MARGIN + 1 {
                        if hashed < o {
                            crc.update(&rem[hashed..o]);
                        }
                        let h = o.min(WINDOW);
                        st.try_ensure_stream_buf()?;
                        if h > 0 {
                            st.buf[WINDOW - h..WINDOW].copy_from_slice(&rem[o - h..o]);
                        }
                        in_rem = false;
                        o = WINDOW;
                        member_base = WINDOW - h;
                        continue;
                    }
                    let max_safe = rem.len() - LIN_OUT_MARGIN;
                    let safe_limit = max_safe.min(o.saturating_add(FRESH_STRIPE));
                    let prev_o = o;
                    let stop = DirectScratch::body(
                        &st.tables,
                        &mut b,
                        rem,
                        &mut o,
                        member_base,
                        safe_limit,
                    )?;
                    let wrote = o - prev_o;
                    rem_written = o;
                    hist_total += wrote as u64;
                    total_written += wrote;
                    if o - hashed >= FRESH_STRIPE {
                        crc.update(&rem[hashed..o]);
                        hashed = o;
                    }
                    match stop {
                        BodyStop::EndOfBlock => break,
                        BodyStop::NeedRoom => {}
                    }
                } else {
                    let prev_o = o;
                    let stop = DirectScratch::body(
                        &st.tables,
                        &mut b,
                        &mut st.buf,
                        &mut o,
                        member_base,
                        safe_limit_buf,
                    )?;
                    hist_total += (o - prev_o) as u64;
                    match stop {
                        BodyStop::EndOfBlock => break,
                        BodyStop::NeedRoom => {
                            push_chunk(
                                &st.buf[WINDOW..o],
                                rem,
                                &mut rem_written,
                                spill,
                                &mut spill_active,
                                &mut crc,
                                &mut total_written,
                            )?;
                            // Switch zero-copy into `rem` as soon as a full window sits inside
                            // `rem` and sufficient margin remains.
                            if !spill_active
                                && rem_written >= WINDOW
                                && rem.len() - rem_written > LIN_OUT_MARGIN + 1
                            {
                                in_rem = true;
                                o = rem_written;
                                hashed = rem_written;
                                member_base = 0;
                            } else {
                                let h2 = hist_total.min(WINDOW as u64) as usize;
                                if h2 > 0 {
                                    st.buf.copy_within(o - h2..o, WINDOW - h2);
                                }
                                o = WINDOW;
                                member_base = WINDOW - h2;
                            }
                        }
                    }
                }
            }
        }
        if last {
            b.align();
            if in_rem {
                if hashed < o {
                    crc.update(&rem[hashed..o]);
                }
                let h = o.min(WINDOW);
                if h > 0 {
                    carry.window[WINDOW - h..WINDOW].copy_from_slice(&rem[o - h..o]);
                }
                carry.hist = h;
            } else {
                if o > WINDOW {
                    push_chunk(
                        &st.buf[WINDOW..o],
                        rem,
                        &mut rem_written,
                        spill,
                        &mut spill_active,
                        &mut crc,
                        &mut total_written,
                    )?;
                }
                let h = hist_total.min(WINDOW as u64) as usize;
                if h > 0 {
                    carry.window[WINDOW - h..WINDOW].copy_from_slice(&st.buf[o - h..o]);
                }
                carry.hist = h;
            }
            carry.checksum(crc.finalize(), total_written);
            carry.at = b.bitpos();
            carry.finished = true;
            return Ok(rem_written);
        }
    }

    if in_rem {
        if hashed < o {
            crc.update(&rem[hashed..o]);
        }
        let h = o.min(WINDOW);
        if h > 0 {
            carry.window[WINDOW - h..WINDOW].copy_from_slice(&rem[o - h..o]);
        }
        carry.hist = h;
    } else {
        if o > WINDOW {
            push_chunk(
                &st.buf[WINDOW..o],
                rem,
                &mut rem_written,
                spill,
                &mut spill_active,
                &mut crc,
                &mut total_written,
            )?;
        }
        let h = hist_total.min(WINDOW as u64) as usize;
        if h > 0 {
            carry.window[WINDOW - h..WINDOW].copy_from_slice(&st.buf[o - h..o]);
        }
        carry.hist = h;
    }
    carry.checksum(crc.finalize(), total_written);
    carry.at = b.bitpos();
    carry.finished = false;
    Ok(rem_written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_match_short_exhaustive() {
        let mut seed = [0u8; WINDOW];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = ((i.wrapping_mul(131) ^ (i >> 3)) & 0xff) as u8;
        }
        for adv in 0..=3 {
            let dst_off = WINDOW + adv;
            for dst in 1..16 {
                for len in [3, 4, 7, 15, 16, 17, 31, 32, 33, 48, 49, 130, 257, 258] {
                    let mut win = [0u8; WIN_LEN];
                    win[..WINDOW].copy_from_slice(&seed);
                    for k in 0..adv {
                        win[WINDOW + k] = (0xa0 + k) as u8;
                    }
                    let mut expected = win;
                    for i in 0..len {
                        expected[dst_off + i] = expected[dst_off - dst + i];
                    }
                    copy_match_short(&mut win, dst_off, dst, len);
                    assert_eq!(
                        &win[dst_off..dst_off + len],
                        &expected[dst_off..dst_off + len],
                        "mismatch for adv={adv} dst={dst} len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn copy_match_far_and_long_exhaustive() {
        let mut seed = [0u8; WINDOW];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = ((i.wrapping_mul(197) + 17) & 0xff) as u8;
        }
        for adv in 0..=3 {
            let dst_off = WINDOW + adv;
            for dst in [16, 17, 31, 32, 47, 48, 64, 1024, WINDOW - 1, WINDOW] {
                for len in [3, 16, 32, 48, 49, 64, 80, 128, 257, 258] {
                    let mut win = [0u8; WIN_LEN];
                    win[..WINDOW].copy_from_slice(&seed);
                    for k in 0..adv {
                        win[WINDOW + k] = (0x50 + k) as u8;
                    }
                    let mut expected = win;
                    for i in 0..len {
                        expected[dst_off + i] = expected[dst_off - dst + i];
                    }
                    let dm16 = dst.wrapping_sub(16);
                    assert!(dm16 <= WINDOW - 16);
                    let s = (WINDOW - 16 - dm16) + adv;
                    copy16(&mut win, s, dst_off);
                    copy16(&mut win, s + 16, dst_off + 16);
                    copy16(&mut win, s + 32, dst_off + 32);
                    if len > 48 {
                        copy_match_long(&mut win, s, dst_off, len);
                    }
                    assert_eq!(
                        &win[dst_off..dst_off + len],
                        &expected[dst_off..dst_off + len],
                        "mismatch for adv={adv} dst={dst} len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn build_direct_lit_compound_and_boundaries() {
        // Construct a complete canonical code with:
        // - sym 65 ('A'): 2 bits (cw = 0b00)
        // - sym 66 ('B'): 3 bits (cw = 0b010)
        // - sym 256 (EOB): 4 bits
        // - sym 257 (len=3, ex=0): 4 bits
        // - sym 280 (base=115, ex=4 -> 115..=130): 4 bits -> total = 8 <= LB, joinable with 'A' (2+8=10) & 'B' (3+8=11)
        // - sym 281 (base=131, ex=5 -> 131..=162): 4 bits -> total = 9 <= LB, NOT joinable (>130)
        // - sym 285 (len=258, ex=0): 4 bits -> direct match, NOT joinable
        // - sym 67 ('C'): 4 bits -> fills remaining 1/16 weight (1/4 + 1/8 + 6/16? wait: 4+2+6 = 12/16, need 4 more 4-bit syms)
        let mut lens = [0u8; 286];
        lens[65] = 2; // 4/16
        lens[66] = 3; // 2/16
        lens[67] = 4; // 1/16
        lens[68] = 4; // 1/16
        lens[69] = 4; // 1/16
        lens[70] = 4; // 1/16
        lens[256] = 4; // 1/16
        lens[257] = 4; // 1/16
        lens[280] = 4; // 1/16
        lens[281] = 4; // 1/16
        lens[284] = 5; // 1/32 (base=227, ex=5 -> total=10 <= LB)
        lens[285] = 5; // 1/32 (len=258, ex=0)
                       // Sum: 8/32 + 4/32 + 8*2/32 + 2*1/32 = 30/32 -> add 2 more 5-bit syms (282, 283)
        lens[282] = 5;
        lens[283] = 5;

        let mut table = vec![DINVALID; LIT_ENOUGH];
        build_direct_lit(&mut table, &lens, Allow::Complete).unwrap();

        // Check 'A' + 'A' (cw=0b00, 0b00 -> bits=0b0000, len=4):
        let e_aa = table[0];
        assert!(e_aa & DLIT != 0);
        assert_eq!(e_aa & 0xff, 4);
        assert_eq!((e_aa >> 8) & 3, 2);
        assert_eq!(((e_aa >> 15) & 0xff) as u8, 65);
        assert_eq!(((e_aa >> 23) & 0xff) as u8, 65);

        // Verify every direct-match slot with has_lit==1 has len in 3..=130, and has_lit==0 covers 258.
        let mut saw_joined_130 = false;
        let mut saw_direct_258 = false;
        let mut saw_direct_131 = false;
        for &e in &table[..1 << LB] {
            if (e as i32) >= 0 && (e as i16) >= 0 {
                let hl = ((e >> 8) & 1) as usize;
                let len = (((e >> 16) & (0xff >> hl)) + 3) as usize;
                if hl == 1 {
                    assert!((3..=130).contains(&len));
                    if len == 130 {
                        saw_joined_130 = true;
                    }
                } else {
                    assert!((3..=258).contains(&len));
                    if len == 258 {
                        saw_direct_258 = true;
                    }
                    if len == 131 {
                        saw_direct_131 = true;
                    }
                }
            }
        }
        assert!(saw_joined_130);
        assert!(saw_direct_258);
        assert!(saw_direct_131);
    }

    #[test]
    fn build_direct_lit_validation_and_onebit() {
        let mut table = vec![DINVALID; LIT_ENOUGH];
        // Empty code rejected for Allow::OneBit
        assert!(build_direct_lit(&mut table, &[0u8; 286], Allow::OneBit).is_err());
        // Single 1-bit EOB code accepted for Allow::OneBit
        let mut one = [0u8; 286];
        one[256] = 1;
        build_direct_lit(&mut table, &one, Allow::OneBit).unwrap();
        assert_eq!(table[0] & (DEXC | DEOB), DEXC | DEOB);
        assert_eq!(table[1], DINVALID);
        // Over-subscribed code rejected
        let mut over = [0u8; 286];
        over[0] = 1;
        over[1] = 1;
        over[256] = 1;
        assert!(build_direct_lit(&mut table, &over, Allow::Incomplete).is_err());
    }
}
