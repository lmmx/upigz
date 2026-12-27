//! Item 4: Pipelined 16-bit LUT-Prefiltered Block Finder with Stored-Block Fallback (M6).
//!
//! Zero `unsafe`. Exactness contract:
//! - On dynamic-block spans, `lut_find_block` and `lut_find_block_nibble` return the exact
//!   same `Option<u64>` as `control_par::find_block` (0 false-accepts, 0 missed chunks).
//! - When a span contains no dynamic block (e.g., stored-only incompressible streams),
//!   `find_block_with_stored_fallback` invokes a byte-aligned `LEN == !NLEN` stored-block
//!   chain validator.

use crate::base::fast_bce::Decoder;

/// 64 KiB 16-bit LUT: `table[x]` has bit `k` (`0..4`) set iff bits `k..k+13` of `x`
/// satisfy `(BFINAL=0, BTYPE=2, HLIT<=29, HDIST<=29)`.
pub struct Lut16 {
    table: Box<[u8; 65536]>,
}

impl Default for Lut16 {
    fn default() -> Self {
        Self::new()
    }
}

impl Lut16 {
    pub fn new() -> Self {
        let mut table = Box::new([0u8; 65536]);
        for x in 0u32..65536 {
            let mut m = 0u8;
            for k in 0u32..4 {
                let s = x >> k;
                if (s & 0b111) == 0b100 && ((s >> 3) & 31) <= 29 && ((s >> 8) & 31) <= 29 {
                    m |= 1u8 << k;
                }
            }
            table[x as usize] = m;
        }
        Self { table }
    }

    #[inline(always)]
    fn byte_mask(&self, w: u32) -> u8 {
        let m0 = self.table[(w & 0xffff) as usize];
        let m1 = self.table[((w >> 4) & 0xffff) as usize];
        m0 | (m1 << 4)
    }
}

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

/// Precode Kraft-completeness check matching `src/par.rs::precheck` (for positions that
/// already passed the 13-bit `(BFINAL=0, BTYPE=2, HLIT<=29, HDIST<=29)` LUT filter).
#[inline(always)]
fn precode_complete(inp: &[u8], bitpos: u64) -> bool {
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

/// Exact 16-bit LUT-prefiltered dynamic block finder (`[u8; 65536]` table).
#[allow(dead_code)]
pub fn lut_find_block(
    lut: &Lut16,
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
    let end_p = ((to + 7) / 8) as usize;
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
    let end_p = ((to + 7) / 8) as usize;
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
        let align_p = ((bp + 3 + 7) / 8) as usize;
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
    let min_align = ((from + 3 + 7) / 8) as usize;
    let max_align = ((to - 1 + 3 + 7) / 8) as usize;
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

/// Combined finder using the 32 KiB L1d-resident nibble-packed 16-bit LUT dynamic block finder
/// with byte-aligned stored-block (`LEN == !NLEN`) fallback.
pub fn find_block_nibble_with_stored_fallback(
    lut: &Lut16Nibble,
    dec: &mut Decoder,
    inp: &[u8],
    from: u64,
    to: u64,
    body_end: usize,
) -> Option<u64> {
    if let Some(bp) = lut_find_block_nibble(lut, dec, inp, from, to) {
        return Some(bp);
    }
    find_stored_block(inp, from, to, body_end)
}

/// Parallel chunk-start finder using the 32 KiB L1d-resident `Lut16Nibble` + stored fallback.
/// Always starts with `body * 8` and ends with sentinel `u64::MAX`.
pub fn find_chunks_parallel_nibble(
    inp: &[u8],
    body: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
) -> Vec<u64> {
    if body_end <= body || chunk_bytes == 0 {
        return vec![body as u64 * 8, u64::MAX];
    }
    let n0 = ((body_end - body) + chunk_bytes - 1) / chunk_bytes;
    if n0 <= 1 {
        return vec![body as u64 * 8, u64::MAX];
    }
    let lut = global_lut16_nib();
    if threads <= 1 {
        let mut dec = Decoder::default();
        let mut s = vec![body as u64 * 8];
        for k in 1..n0 {
            let from = (body + k * chunk_bytes) as u64 * 8;
            let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
            if let Some(bp) = find_block_nibble_with_stored_fallback(lut, &mut dec, inp, from, to, body_end) {
                s.push(bp);
            }
        }
        s.push(u64::MAX);
        return s;
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut found: Vec<Option<u64>> = vec![None; n0];
    found[0] = Some(body as u64 * 8);
    let slots: Vec<std::sync::Mutex<&mut Option<u64>>> =
        found.iter_mut().map(std::sync::Mutex::new).collect();
    let next = AtomicUsize::new(1);
    std::thread::scope(|sc| {
        for _ in 0..threads.min(n0 - 1) {
            sc.spawn(|| {
                let mut dec = Decoder::default();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n0 {
                        break;
                    }
                    let from = (body + k * chunk_bytes) as u64 * 8;
                    let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
                    **slots[k].lock().unwrap() =
                        find_block_nibble_with_stored_fallback(lut, &mut dec, inp, from, to, body_end);
                }
            });
        }
    });
    drop(slots);
    let mut s: Vec<u64> = found.into_iter().flatten().collect();
    s.push(u64::MAX);
    s
}
