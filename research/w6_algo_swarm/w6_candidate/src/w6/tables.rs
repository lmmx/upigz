//! Wave 6 reversible Huffman tables with zero-hot-loop-cost `PAL_COLL = 1 << 12` trapping.
//!
//! Bit layout of `lit` entries (identical to W5 `fast_tables.rs`, using previously-unused bit 12):
//! - bit 31: `LIT` (literal fast-path sign check `(e as i32) < 0`)
//! - bits 16..30: literal byte (0..=255) or length base (3..=258) or subtable base offset
//! - bit 15: `EXC` (exception: EOB, SUB, PAL_COLL, or INVALID)
//! - bit 14: `SUB` (subtable pointer)
//! - bit 13: `EOB` (end of block)
//! - bit 12: `PAL_COLL` (palette collision trap; ONLY set when `LIT` is cleared & `EXC` is set)
//! - bits 8..11: base code bit length (1..=15) or subtable bit width
//! - bits 0..7: total bits to consume (code + extra)

use crate::base::fast_tables::{
    dist_entry, lit_entry, DB, DIST_ENOUGH, EXC, INVALID, LB, LIT, LIT_ENOUGH,
};
use crate::base::repaired_tables::build_opt_inline_rfc;
use crate::base::Err;

/// Unused bit 12 in `lit` table entries (never collides with `SUB = 1<<14` or `EOB = 1<<13`).
pub const PAL_COLL: u32 = 1 << 12;

#[inline(always)]
pub fn lit_entry_pal(sym: usize, l: u32, is_pal: &[bool; 256]) -> u32 {
    if sym < 256 && is_pal[sym] {
        // Clear `LIT`, set `EXC | PAL_COLL`, keep byte value in bits 16..23 and code length in 0..11.
        EXC | PAL_COLL | ((sym as u32) << 16) | (l << 8) | l
    } else {
        lit_entry(sym, l)
    }
}

/// Bitstream reader with strict `raw_end` bounds (identical semantics to W5 `Bits`).
pub struct Bits<'a> {
    pub inp: &'a [u8],
    pub raw_end: usize,
    pub pos: usize,
    pub bb: u64,
    pub bc: u32,
}

impl<'a> Bits<'a> {
    #[inline(always)]
    pub fn at(inp: &'a [u8], raw_end: usize, bitpos: u64) -> Result<Self, Err> {
        let byte = (bitpos / 8) as usize;
        let rem = (bitpos & 7) as u32;
        if byte > raw_end || byte > inp.len() {
            return Err("input overrun");
        }
        let mut b = Self {
            inp,
            raw_end,
            pos: byte,
            bb: 0,
            bc: 0,
        };
        if rem != 0 {
            b.refill()?;
            if b.bc < rem {
                return Err("input overrun");
            }
            b.bb >>= rem;
            b.bc -= rem;
        }
        Ok(b)
    }

    #[inline(always)]
    pub fn bitpos(&self) -> u64 {
        (self.pos as u64) * 8 - (self.bc as u64)
    }

    #[inline(always)]
    pub fn refill(&mut self) -> Result<(), Err> {
        while self.bc < 56 && self.pos < self.raw_end {
            if self.pos + 8 <= self.raw_end {
                let w: [u8; 8] = self.inp[self.pos..self.pos + 8].try_into().unwrap();
                self.bb |= u64::from_le_bytes(w) << self.bc;
                self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
                self.bc |= 56;
                break;
            } else {
                self.bb |= (self.inp[self.pos] as u64) << self.bc;
                self.pos += 1;
                self.bc += 8;
            }
        }
        Ok(())
    }

    #[inline(always)]
    pub fn take(&mut self, n: u32) -> Result<u64, Err> {
        if n == 0 {
            return Ok(0);
        }
        if self.bc < n {
            self.refill()?;
            if self.bc < n {
                return Err("input overrun");
            }
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    pub fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }

    /// Strict safe fast-loop end byte offset (guarantees 8-byte peek strictly inside `inp` and
    /// never reads past `raw_end + 32`, matching W5's `in_end = raw_end.saturating_sub(32)`).
    #[inline(always)]
    pub fn fast_in_end(&self) -> usize {
        self.raw_end.saturating_sub(32)
    }
}

/// Reversible Huffman table state supporting dynamic, fixed, and palette-trapped rebuilds.
#[derive(Clone)]
pub struct W6Tables {
    pub lit: [u32; LIT_ENOUGH],
    pub dist: [u32; DIST_ENOUGH],
    /// Raw lit/len code lengths of the active block (retained so any palette reclaim,
    /// `K=0` promotion, or bailout cleanly rebuilds/restores `lit` including subtables).
    pub raw_lit_lens: [u8; 288],
    pub raw_hlit: usize,
    /// Whether the active block is a fixed Huffman block (`BTYPE=1`).
    pub is_fixed: bool,
    /// Count of literal byte values `0..256` with `raw_lit_lens[b] == 0` in the active block.
    /// Zero for fixed blocks (all 256 literals coded); exact for dynamic blocks.
    pub blk_free_count: usize,
    /// Bitset of literal bytes present in the active block (`raw_lit_lens[b] > 0`).
    pub blk_used: [bool; 256],
}

impl Default for W6Tables {
    fn default() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
            raw_lit_lens: [0u8; 288],
            raw_hlit: 0,
            is_fixed: false,
            blk_free_count: 0,
            blk_used: [false; 256],
        }
    }
}

impl W6Tables {
    /// Parse fixed (`btype == 1`) or dynamic (`btype == 2`) block tables, optionally
    /// trapping active palette codes via `EXC | PAL_COLL`.
    pub fn load_block(
        &mut self,
        b: &mut Bits<'_>,
        btype: u64,
        pal_mask: Option<&[bool; 256]>,
    ) -> Result<(), Err> {
        match btype {
            1 => {
                self.is_fixed = true;
                self.raw_hlit = 288;
                self.raw_lit_lens[..144].fill(8);
                self.raw_lit_lens[144..256].fill(9);
                self.raw_lit_lens[256..280].fill(7);
                self.raw_lit_lens[280..288].fill(8);
                self.blk_free_count = 0;
                self.blk_used = [true; 256];
                self.rebuild_lit_table(pal_mask)?;
                let d = [5u8; 32];
                build_opt_inline_rfc(&mut self.dist[..], &d, DB, dist_entry, true)?;
                Ok(())
            }
            2 => {
                self.is_fixed = false;
                self.load_dynamic(b, pal_mask)
            }
            _ => Err("invalid block type"),
        }
    }

    fn load_dynamic(
        &mut self,
        b: &mut Bits<'_>,
        pal_mask: Option<&[bool; 256]>,
    ) -> Result<(), Err> {
        const ORDER: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("invalid dynamic header counts");
        }
        let mut pl = [0u8; 19];
        for i in 0..hclen {
            pl[ORDER[i]] = b.take(3)? as u8;
        }
        let mut pt = [INVALID; 128];
        build_opt_inline_rfc(
            &mut pt,
            &pl,
            7,
            |s, l| ((s as u32) << 16) | l,
            false,
        )?;

        let total = hlit + hdist;
        let mut l = [0u8; 316];
        let mut i = 0usize;
        while i < total {
            b.refill()?;
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            let cl = e & 0xff;
            if b.bc < cl {
                return Err("input overrun");
            }
            b.bb >>= cl;
            b.bc -= cl;
            let sym = (e >> 16) as usize;
            if sym < 16 {
                l[i] = sym as u8;
                i += 1;
            } else {
                let (val, rep) = match sym {
                    16 => {
                        if i == 0 {
                            return Err("repeat with no previous length");
                        }
                        (l[i - 1], 3 + b.take(2)? as usize)
                    }
                    17 => (0u8, 3 + b.take(3)? as usize),
                    18 => (0u8, 11 + b.take(7)? as usize),
                    _ => return Err("invalid precode symbol"),
                };
                if i + rep > total {
                    return Err("code length overflow");
                }
                l[i..i + rep].fill(val);
                i += rep;
            }
        }
        if l[256] == 0 {
            return Err("missing end-of-block symbol");
        }

        self.raw_hlit = hlit;
        self.raw_lit_lens[..hlit].copy_from_slice(&l[..hlit]);
        let mut free = 0usize;
        for sym in 0..256 {
            let used = l[sym] != 0;
            self.blk_used[sym] = used;
            if !used {
                free += 1;
            }
        }
        self.blk_free_count = free;

        self.rebuild_lit_table(pal_mask)?;
        build_opt_inline_rfc(&mut self.dist[..], &l[hlit..total], DB, dist_entry, true)?;
        Ok(())
    }

    /// Reversibly rebuild `self.lit` (both root and all subtables) from `raw_lit_lens`
    /// with the current `pal_mask` (`None` restores every literal to normal `LIT`).
    /// Eliminates all one-way `patch_lit` stale-trap bugs (Adv 1 Test 3b/3c).
    #[inline(never)]
    pub fn rebuild_lit_table(&mut self, pal_mask: Option<&[bool; 256]>) -> Result<(), Err> {
        match pal_mask {
            Some(mask) => build_opt_inline_rfc(
                &mut self.lit[..],
                &self.raw_lit_lens[..self.raw_hlit],
                LB,
                |s, l| lit_entry_pal(s, l, mask),
                false,
            ),
            None => build_opt_inline_rfc(
                &mut self.lit[..],
                &self.raw_lit_lens[..self.raw_hlit],
                LB,
                lit_entry,
                false,
            ),
        }
    }

    /// Fast in-place reversible update of `self.lit` for a palette state change without
    /// rebuilding the entire Huffman table: scans active table entries once (~6K Ir)
    /// and sets `LIT` vs `EXC | PAL_COLL` strictly according to `pal_mask`.
    #[inline(never)]
    pub fn sync_pal_traps(&mut self, pal_mask: Option<&[bool; 256]>) {
        match pal_mask {
            None => {
                for slot in &mut self.lit[..] {
                    let e = *slot;
                    if (e & (EXC | PAL_COLL)) == (EXC | PAL_COLL) {
                        *slot = (e & !(EXC | PAL_COLL)) | LIT;
                    }
                }
            }
            Some(mask) => {
                for slot in &mut self.lit[..] {
                    let e = *slot;
                    if (e as i32) < 0 {
                        let sym = ((e >> 16) & 0xff) as usize;
                        if mask[sym] {
                            *slot = (e & !LIT) | EXC | PAL_COLL;
                        }
                    } else if (e & (EXC | PAL_COLL)) == (EXC | PAL_COLL) {
                        let sym = ((e >> 16) & 0xff) as usize;
                        if !mask[sym] {
                            *slot = (e & !(EXC | PAL_COLL)) | LIT;
                        }
                    }
                }
            }
        }
    }
}
