//! The streaming finder: likely dynamic blocks through a 32 KiB table of 16-bit patterns, and stored
//! blocks by their aligned `LEN == !NLEN`.

use super::header::Decoder;

/// 32 KiB nibble-packed 16-bit LUT (L1d-resident on i9-10900K and Xeon 8581C).
/// Even index `x` is stored in the low nibble, odd index `x` in the high nibble.
pub struct Lut16Nibble {
    table: Box<[u8; 32768]>,
}

impl Default for Lut16Nibble {
    fn default() -> Self {
        Self::new()
    }
}

impl Lut16Nibble {
    pub fn new() -> Self {
        let mut table = Box::new([0u8; 32768]);
        for x in 0u32..65536 {
            let mut m = 0u8;
            for k in 0u32..4 {
                let s = x >> k;
                if (s & 0b111) == 0b100 && ((s >> 3) & 31) <= 29 && ((s >> 8) & 31) <= 29 {
                    m |= 1u8 << k;
                }
            }
            let idx = (x >> 1) as usize;
            if x & 1 == 0 {
                table[idx] |= m;
            } else {
                table[idx] |= m << 4;
            }
        }
        Self { table }
    }

    #[inline(always)]
    fn lookup(&self, x: u32) -> u8 {
        let b = self.table[(x >> 1) as usize];
        (b >> ((x & 1) << 2)) & 0x0f
    }

    #[inline(always)]
    fn byte_mask(&self, w: u32) -> u8 {
        let m0 = self.lookup(w & 0xffff);
        let m1 = self.lookup((w >> 4) & 0xffff);
        m0 | (m1 << 4)
    }
}

/// Weight `2^(7 - l)` for each pair `(a, b)` of 3-bit precode lengths (`0` contributes `0`).
/// A canonical prefix code of max length 7 is Kraft-complete iff `sum(weight) == 128`, because
/// `left_k * 2^(7 - k) == 128 - sum_{l <= k} count[l] * 2^(7 - l)` and all remaining terms are `>= 0`.
const PAIR_KRAFT_W: [u8; 64] = {
    const W: [u8; 8] = [0, 64, 32, 16, 8, 4, 2, 1];
    let mut t = [0u8; 64];
    let mut i = 0;
    while i < 64 {
        t[i] = W[i & 7] + W[(i >> 3) & 7];
        i += 1;
    }
    t
};

/// Precode Kraft-completeness check (for positions that
/// already passed the 13-bit `(BFINAL=0, BTYPE=2, HLIT<=29, HDIST<=29)` LUT filter).
#[inline(always)]
pub fn precode_complete(inp: &[u8], bitpos: u64) -> bool {
    let p = (bitpos / 8) as usize;
    let p2 = ((bitpos + 17) / 8) as usize;
    if p + 8 > inp.len() || p2 + 8 > inp.len() {
        return false;
    }
    let w = u64::from_le_bytes(inp[p..p + 8].try_into().unwrap()) >> (bitpos & 7);
    let hclen = ((w >> 13) & 15) as u32 + 4;
    let shift2 = ((bitpos + 17) & 7) as u32;
    let mask = (1u64 << (3 * hclen)) - 1;
    let bits = (u64::from_le_bytes(inp[p2..p2 + 8].try_into().unwrap()) >> shift2) & mask;
    let mut sum = u32::from(PAIR_KRAFT_W[(bits & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 6) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 12) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 18) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 24) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 30) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 36) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 42) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 48) & 63) as usize]);
    sum += u32::from(PAIR_KRAFT_W[((bits >> 54) & 63) as usize]);
    sum == 128
}

/// Exact L1d-resident nibble-packed 16-bit LUT dynamic block finder (`[u8; 32768]` table).
pub fn lut_find_block_nibble(
    lut: &Lut16Nibble,
    dec: &mut Decoder,
    inp: &[u8],
    from: u64,
    to: u64,
) -> Option<u64> {
    if from >= to {
        return None;
    }
    let mut p = (from / 8) as usize;
    let first_skip = (from % 8) as u32;
    let end_p = to.div_ceil(8) as usize;
    let last_valid = (to - 1) / 8;
    let last_bits = ((to - 1) % 8) as u32 + 1;

    while p < end_p {
        if p + 4 > inp.len() {
            break;
        }
        let w = u32::from_le_bytes(inp[p..p + 4].try_into().unwrap());
        let mut m = lut.byte_mask(w);
        if p == (from / 8) as usize && first_skip != 0 {
            m &= !((1u8 << first_skip) - 1);
        }
        if p as u64 == last_valid && last_bits < 8 {
            m &= (1u8 << last_bits) - 1;
        }
        while m != 0 {
            let k = m.trailing_zeros();
            m &= m - 1;
            let bp = p as u64 * 8 + k as u64;
            if precode_complete(inp, bp) && dec.header_ok(inp, bp) {
                return Some(bp);
            }
        }
        p += 1;
    }
    None
}

/// Validate a stored block chain starting at bit position `start_bp`.
/// Returns `true` if `start_bp` begins a non-final stored block whose `LEN == !NLEN`
/// and following blocks chain cleanly for at least `min_chain` blocks (or hit a valid
/// `BFINAL=1` stored block ending right at `body_end`).
fn valid_stored_chain(inp: &[u8], start_bp: u64, body_end: usize, min_chain: usize) -> bool {
    let mut bp = start_bp;
    let mut chained = 0usize;
    while chained < min_chain {
        let p = (bp / 8) as usize;
        let shift = (bp % 8) as u32;
        if p >= body_end {
            return false;
        }
        let b0 = inp[p];
        let b1 = if p + 1 < inp.len() { inp[p + 1] } else { 0 };
        let hdr = (((b1 as u16) << 8) | b0 as u16) >> shift;
        let bfinal = hdr & 1;
        let btype = (hdr >> 1) & 3;
        if btype != 0 {
            // Chained into a non-stored block (fixed/dynamic); require at least 1 full stored
            // block before trusting, or stop here if already verified.
            return chained >= 1 && btype <= 2;
        }
        let align_p = (bp + 3).div_ceil(8) as usize;
        if align_p + 4 > body_end {
            return false;
        }
        let len = u16::from_le_bytes([inp[align_p], inp[align_p + 1]]);
        let nlen = u16::from_le_bytes([inp[align_p + 2], inp[align_p + 3]]);
        if (len ^ nlen) != 0xffff {
            return false;
        }
        let next_p = align_p + 4 + len as usize;
        if next_p > body_end {
            return false;
        }
        chained += 1;
        if bfinal == 1 {
            return next_p == body_end;
        }
        bp = next_p as u64 * 8;
    }
    true
}

/// Byte-aligned stored-block (`BTYPE=0`, `LEN == !NLEN`) fallback finder.
/// Scans `[from, to)` for a valid `BFINAL=0, BTYPE=0` stored block header whose
/// `LEN == !NLEN` and chains validly to the next block (or EOF at `body_end`).
pub fn find_stored_block(inp: &[u8], from: u64, to: u64, body_end: usize) -> Option<u64> {
    if from >= to {
        return None;
    }
    let min_align = (from + 3).div_ceil(8) as usize;
    let max_align = (to + 2).div_ceil(8) as usize;
    let mut q = min_align.max(1);
    let end_q = max_align.min(body_end.saturating_sub(4));

    while q <= end_q {
        if q + 4 > inp.len() {
            break;
        }
        let w = u32::from_le_bytes(inp[q..q + 4].try_into().unwrap());
        let lo = w & 0xffff;
        let hi = w >> 16;
        if (lo ^ hi) == 0xffff {
            let aligned_bp = (q as u64 - 1) * 8;
            if aligned_bp >= from
                && aligned_bp < to
                && inp[q - 1] == 0
                && valid_stored_chain(inp, aligned_bp, body_end, 2)
            {
                return Some(aligned_bp);
            }
            let bp_lo = ((q as u64).saturating_sub(1) * 8).saturating_sub(2);
            let bp_hi = (q as u64 - 1) * 8 + 5;
            for bp in bp_lo.max(from)..=bp_hi.min(to - 1) {
                if bp == aligned_bp {
                    continue;
                }
                let p = (bp / 8) as usize;
                if p + 1 >= inp.len() {
                    continue;
                }
                let shift = (bp % 8) as u32;
                let b0 = inp[p];
                let b1 = inp[p + 1];
                let hdr = (((b1 as u16) << 8) | b0 as u16) >> shift;
                let pad_bits = (q as u64 * 8) - bp;
                let pad_mask = (1u16 << pad_bits) - 1;
                if (hdr & pad_mask) == 0 && valid_stored_chain(inp, bp, body_end, 2) {
                    return Some(bp);
                }
            }
        }
        q += 1;
    }
    None
}

/// Process-wide L1d-resident 32 KiB nibble-packed LUT (initialized once, shared read-only).
pub fn global_lut16_nib() -> &'static Lut16Nibble {
    static LUT: std::sync::OnceLock<Lut16Nibble> = std::sync::OnceLock::new();
    LUT.get_or_init(Lut16Nibble::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ref_precode_complete(inp: &[u8], bitpos: u64) -> bool {
        let p = (bitpos / 8) as usize;
        let p2 = ((bitpos + 17) / 8) as usize;
        if p + 8 > inp.len() || p2 + 8 > inp.len() {
            return false;
        }
        let w = u64::from_le_bytes(inp[p..p + 8].try_into().unwrap()) >> (bitpos % 8);
        let hclen = ((w >> 13) & 15) as usize + 4;
        let w2 = u64::from_le_bytes(inp[p2..p2 + 8].try_into().unwrap()) >> ((bitpos + 17) % 8);
        let mut count = [0u32; 8];
        for i in 0..hclen {
            count[((w2 >> (3 * i)) & 7) as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for c in &count[1..] {
            left = (left << 1) - *c as i32;
            if left < 0 {
                return false;
            }
        }
        left == 0
    }

    #[test]
    fn branchless_precode_complete_matches_reference() {
        let mut buf = [0u8; 32];
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut cases = 0usize;
        let mut trues = 0usize;
        for shift in 0u64..8 {
            for hclen in 4u64..=19 {
                let mut pack = |lens: &[u8]| {
                    buf.fill(0);
                    let hdr = 0b100u64 | ((hclen - 4) << 13);
                    let mut bits = [0u8; 16];
                    for b in 0..17u64 {
                        if (hdr >> b) & 1 != 0 {
                            let bp = shift + b;
                            bits[(bp / 8) as usize] |= 1 << (bp % 8);
                        }
                    }
                    for (i, &l) in lens.iter().enumerate() {
                        for b in 0..3u64 {
                            if (l >> b) & 1 != 0 {
                                let bp = shift + 17 + i as u64 * 3 + b;
                                bits[(bp / 8) as usize] |= 1 << (bp % 8);
                            }
                        }
                    }
                    buf[..16].copy_from_slice(&bits);
                    let got = precode_complete(&buf, shift);
                    let want = ref_precode_complete(&buf, shift);
                    assert_eq!(got, want, "shift={shift} hclen={hclen} lens={lens:?}");
                    cases += 1;
                    if got {
                        trues += 1;
                    }
                };
                // Edge cases: all zero, all 1 (oversubscribed at len 1), valid complete codes.
                let mut v = vec![0u8; hclen as usize];
                pack(&v);
                v.fill(1);
                pack(&v);
                if hclen >= 4 {
                    v.fill(0);
                    v[0] = 2;
                    v[1] = 2;
                    v[2] = 2;
                    v[3] = 2;
                    pack(&v);
                    // Oversubscribed earlier + extra tail: [1, 1, 2, 2]
                    v[0] = 1;
                    v[1] = 1;
                    v[2] = 2;
                    v[3] = 2;
                    pack(&v);
                }
                // Trailing garbage bits beyond 3*hclen must be ignored.
                let mut tbuf = [0xffu8; 32];
                let hdr = 0b100u64 | ((hclen - 4) << 13);
                for b in 0..17u64 {
                    let bp = shift + b;
                    if (hdr >> b) & 1 != 0 {
                        tbuf[(bp / 8) as usize] |= 1 << (bp % 8);
                    } else {
                        tbuf[(bp / 8) as usize] &= !(1 << (bp % 8));
                    }
                }
                for i in 0..hclen {
                    let l = if i < 2 { 1u8 } else { 0u8 };
                    for b in 0..3u64 {
                        let bp = shift + 17 + i * 3 + b;
                        if (l >> b) & 1 != 0 {
                            tbuf[(bp / 8) as usize] |= 1 << (bp % 8);
                        } else {
                            tbuf[(bp / 8) as usize] &= !(1 << (bp % 8));
                        }
                    }
                }
                assert!(precode_complete(&tbuf, shift));
                assert!(ref_precode_complete(&tbuf, shift));
                // Random precode vectors
                for _ in 0..64 {
                    let mut x = next();
                    let lens: Vec<u8> = (0..hclen)
                        .map(|_| {
                            let r = (x & 7) as u8;
                            x >>= 3;
                            r
                        })
                        .collect();
                    pack(&lens);
                }
            }
        }
        assert!(cases > 8000 && trues > 100);
        // Short buffer boundary safety
        let short = [0xffu8; 10];
        assert!(!precode_complete(&short, 0));
        assert!(!precode_complete(&short, 24));
    }
}
