//! Parameterized safe-Rust DEFLATE kernel (`#![forbid(unsafe_code)]`) for exact per-lever ablation.
//!
//! Compile-time levers:
//! - `L1`: Single outer-loop `first_chunk::<32>()` input-window cursor (`0` refill panics).
//! - `L2`: Unified output-frame proof + lean 2-tier match copy (`dst >= 32` AVX2 / `dst >= 8`
//!   non-overlapping GP, `#[cold]` overlap & lean `dist 1..7` helpers; zero `while filled < len`
//!   monster, zero `len <= 8` 50/50 branch).
//! - `L3`: Compressed dynamic header & table build (specialized `build_precode`, fused
//!   `codes_complete`, concrete inline entry builders, inline AVX2 table doubling, zero indirect
//!   `Fn` calls, zero redundant `INVALID` pre-fill).

pub type Err = &'static str;

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;

pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const INVALID: u32 = EXC;

pub const OUT_MARGIN: usize = 258 + 64; // 322
pub const SLACK: usize = 16;
const COPY_WIN: usize = 288; // ceil(258 / 32) * 32 = 288 <= OUT_MARGIN

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

macro_rules! rd8 {
    ($s:expr, $i:expr) => {{
        let a: [u8; 8] = $s[$i..$i + 8].try_into().unwrap();
        a
    }};
}

#[inline(always)]
fn lit_entry(sym: usize, l: u32) -> u32 {
    match sym {
        0..=255 => LIT | ((sym as u32) << 16) | (l << 8) | l,
        256 => EXC | EOB | (l << 8) | l,
        257..=285 => {
            let i = sym - 257;
            ((LEN_BASE[i] as u32) << 16) | (l << 8) | (l + LEN_EXTRA[i] as u32)
        }
        _ => INVALID | l,
    }
}

#[inline(always)]
fn dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        INVALID | l
    }
}

#[inline(always)]
fn pre_entry(sym: usize, l: u32) -> u32 {
    ((sym as u32) << 16) | l
}

// ============================================================================
// Baseline table builder (exact ca4c8a7 logic, used when L3 == false)
// ============================================================================

#[cold]
#[inline(never)]
fn build_slow_lit(table: &mut [u32], lens: &[u8]) -> Result<(), Err> {
    build_slow_inner(table, lens, LB, lit_entry)
}

#[cold]
#[inline(never)]
fn build_slow_dist(table: &mut [u32], lens: &[u8]) -> Result<(), Err> {
    build_slow_inner(table, lens, DB, dist_entry)
}

#[cold]
#[inline(never)]
fn build_slow_pre(table: &mut [u32], lens: &[u8]) -> Result<(), Err> {
    build_slow_inner(table, lens, 7, pre_entry)
}

fn build_slow_inner(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: fn(usize, u32) -> u32,
) -> Result<(), Err> {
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
    let main = 1usize << bits;
    table[..main].fill(INVALID);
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
        if l as u32 > bits {
            let p = (r as usize) & (main - 1);
            prefix_max[p] = prefix_max[p].max(l);
        }
    }
    let mut end = main;
    for p in 0..main {
        if prefix_max[p] != 0 {
            let sb = prefix_max[p] as u32 - bits;
            if end + (1 << sb) > table.len() {
                return Err("table overflow");
            }
            table[end..end + (1 << sb)].fill(INVALID);
            table[p] = EXC | SUB | ((end as u32) << 16) | (sb << 8) | bits;
            end += 1 << sb;
        }
    }
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (l, r) = (l as u32, rev[s]);
        if l <= bits {
            let e = entry(s, l);
            let mut i = r as usize;
            while i < main {
                table[i] = e;
                i += 1 << l;
            }
        } else {
            let e = entry(s, l - bits);
            let p = table[(r as usize) & (main - 1)];
            let (off, sb) = ((p >> 16) as usize & 0x7fff, (p >> 8) & 0xf);
            let mut i = (r >> bits) as usize;
            while i < (1 << sb) {
                table[off + i] = e;
                i += 1 << (l - bits);
            }
        }
    }
    Ok(())
}

fn codes_complete(lens: &[u8]) -> bool {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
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

#[inline(always)]
fn build_opt_base<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    slow: fn(&mut [u32], &[u8]) -> Result<(), Err>,
) -> Result<(), Err> {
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
        return slow(table, lens);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 || min_len as u32 > bits {
        return slow(table, lens);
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

    let main = 1usize << bits;
    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;
    let main_max = max_len.min(bits as usize);
    while len <= main_max {
        let c = count[len];
        for _ in 0..c {
            table[cw] = entry(sorted[i] as usize, len as u32);
            i += 1;
            if cw == cur_end - 1 {
                while cur_end < main {
                    let (src, dst) = table.split_at_mut(cur_end);
                    dst[..cur_end].copy_from_slice(src);
                    cur_end <<= 1;
                }
                return Ok(());
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
        len += 1;
        if len as u32 > bits {
            break;
        }
        let (src, dst) = table.split_at_mut(cur_end);
        dst[..cur_end].copy_from_slice(src);
        cur_end <<= 1;
    }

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
            sub_bits = len as u32 - bits;
            let mut used = cnt[len] as u32;
            while used < (1 << sub_bits) {
                sub_bits += 1;
                if bits + sub_bits > 15 {
                    return Err("bad code");
                }
                used = (used << 1) + cnt[(bits + sub_bits) as usize] as u32;
            }
            next_sub = sub_start + (1 << sub_bits);
            if next_sub > table.len() {
                return Err("table overflow");
            }
            table[p] = EXC | SUB | ((sub_start as u32) << 16) | (sub_bits << 8) | bits;
        }
        let e = entry(sorted[i] as usize, len as u32 - bits);
        i += 1;
        cnt[len] -= 1;
        let stride = 1usize << (len as u32 - bits);
        let mut j = cw >> bits;
        while j < (1 << sub_bits) {
            table[sub_start + j] = e;
            j += stride;
        }
        if cw == cur_end_l - 1 {
            return Ok(());
        }
        let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
        cw &= bit - 1;
        cw |= bit;
    }
}

// ============================================================================
// Lever 3: Compressed dynamic header & table builder
// ============================================================================

/// Inline 32-byte AVX2 doubling copy (zero PLT `memcpy` call overhead).
#[inline(always)]
fn double_table(table: &mut [u32], cur_end: usize) {
    let Some((src, dst)) = table.split_at_mut_checked(cur_end) else {
        return;
    };
    if let (Some(s), Some(d)) = (src.get(..cur_end), dst.get_mut(..cur_end)) {
        d.copy_from_slice(s);
    }
}

/// Specialized precode builder (`19` symbols, `7` bits, `128` entries, zero subtables,
/// zero `sorted[288]`, zero `INVALID` pre-fill on complete codes, fused Kraft check).
#[inline(always)]
fn build_precode_l3<const STRICT: bool>(table: &mut [u32; 128], lens: &[u8; 19]) -> Result<(), Err> {
    let mut count = [0u8; 8];
    let mut max_len = 0usize;
    let mut min_len = 8usize;
    for &l in lens {
        let lu = (l & 7) as usize;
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
        return if STRICT {
            Err("incomplete precode")
        } else {
            build_slow_pre(&mut table[..], lens)
        };
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 {
        return if STRICT {
            Err("incomplete precode")
        } else {
            build_slow_pre(&mut table[..], lens)
        };
    }

    let mut offs = [0u8; 8];
    let mut sum = 0u8;
    for l in min_len..=max_len {
        offs[l] = sum;
        sum += count[l];
    }
    let mut sorted = [0u8; 32];
    for (sym, &l) in lens.iter().enumerate() {
        if l != 0 {
            let lu = (l & 7) as usize;
            let idx = (offs[lu] & 31) as usize;
            sorted[idx] = sym as u8;
            offs[lu] = offs[lu].wrapping_add(1);
        }
    }

    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;
    while len <= max_len {
        let c = count[len];
        for _ in 0..c {
            let sym = sorted[i & 31] as u32;
            table[cw & 127] = (sym << 16) | len as u32;
            i += 1;
            if cw == cur_end - 1 {
                while cur_end < 128 {
                    double_table(&mut table[..], cur_end);
                    cur_end <<= 1;
                }
                return Ok(());
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
        len += 1;
        if len > 7 {
            break;
        }
        double_table(&mut table[..], cur_end);
        cur_end <<= 1;
    }
    Ok(())
}

/// Concrete, zero-indirect-call builder for literal/length (`IS_LIT = true`, `BITS = 11`)
/// and distance (`IS_LIT = false`, `BITS = 8`) tables with fused Kraft completeness check.
#[inline(always)]
fn build_table_l3<const IS_LIT: bool, const STRICT: bool>(
    table: &mut [u32],
    lens: &[u8],
) -> Result<(), Err> {
    let bits: u32 = if IS_LIT { LB } else { DB };
    let main: usize = 1usize << bits;
    let main_mask: usize = main - 1;

    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    for &l in lens {
        let lu = (l & 15) as usize;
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
        if STRICT {
            return Err("incomplete code");
        }
        return if IS_LIT {
            build_slow_lit(table, lens)
        } else {
            build_slow_dist(table, lens)
        };
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 {
        if STRICT {
            return Err("incomplete code");
        }
        return if IS_LIT {
            build_slow_lit(table, lens)
        } else {
            build_slow_dist(table, lens)
        };
    }
    if min_len as u32 > bits {
        return if IS_LIT {
            build_slow_lit(table, lens)
        } else {
            build_slow_dist(table, lens)
        };
    }

    // Exact-sized stack buffer (288 for lit, 32 for dist) -> half the memset vs 512!
    let mut offs = [0u16; 16];
    let mut sum = 0u16;
    for l in min_len..=max_len {
        offs[l] = sum;
        sum += count[l];
    }

    let mut sorted_lit = [0u16; 288];
    let mut sorted_dist = [0u16; 32];
    for (sym, &l) in lens.iter().enumerate() {
        if l != 0 {
            let lu = (l & 15) as usize;
            let idx = offs[lu] as usize;
            if IS_LIT {
                if let Some(slot) = sorted_lit.get_mut(idx) {
                    *slot = sym as u16;
                }
            } else if let Some(slot) = sorted_dist.get_mut(idx) {
                *slot = sym as u16;
            }
            offs[lu] = offs[lu].wrapping_add(1);
        }
    }

    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;
    let main_max = max_len.min(bits as usize);
    while len <= main_max {
        let c = count[len];
        for _ in 0..c {
            let sym = if IS_LIT {
                sorted_lit.get(i).copied().unwrap_or(0) as usize
            } else {
                sorted_dist.get(i).copied().unwrap_or(0) as usize
            };
            let e = if IS_LIT {
                lit_entry(sym, len as u32)
            } else {
                dist_entry(sym, len as u32)
            };
            if let Some(slot) = table.get_mut(cw) {
                *slot = e;
            } else {
                return Err("table overflow");
            }
            i += 1;
            if cw == cur_end - 1 {
                while cur_end < main {
                    double_table(table, cur_end);
                    cur_end <<= 1;
                }
                return Ok(());
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
        len += 1;
        if len as u32 > bits {
            break;
        }
        double_table(table, cur_end);
        cur_end <<= 1;
    }

    let mut cnt = count;
    let mut cur_end_l = 1usize << len;
    let mut prefix = usize::MAX;
    let mut sub_start = 0usize;
    let mut sub_bits = 0u32;
    let mut next_sub = main;
    loop {
        while cnt[len & 15] == 0 {
            len += 1;
            cur_end_l <<= 1;
            if len > 15 {
                return Err("bad code");
            }
        }
        let p = cw & main_mask;
        if p != prefix {
            prefix = p;
            sub_start = next_sub;
            sub_bits = len as u32 - bits;
            let mut used = cnt[len & 15] as u32;
            while used < (1 << sub_bits) {
                sub_bits += 1;
                if bits + sub_bits > 15 {
                    return Err("bad code");
                }
                used = (used << 1) + cnt[((bits + sub_bits) & 15) as usize] as u32;
            }
            next_sub = sub_start + (1 << sub_bits);
            if next_sub > table.len() {
                return Err("table overflow");
            }
            if let Some(slot) = table.get_mut(p) {
                *slot = EXC | SUB | ((sub_start as u32) << 16) | (sub_bits << 8) | bits;
            } else {
                return Err("table overflow");
            }
        }
        let sym = if IS_LIT {
            sorted_lit.get(i).copied().unwrap_or(0) as usize
        } else {
            sorted_dist.get(i).copied().unwrap_or(0) as usize
        };
        let e = if IS_LIT {
            lit_entry(sym, len as u32 - bits)
        } else {
            dist_entry(sym, len as u32 - bits)
        };
        i += 1;
        cnt[len & 15] -= 1;
        let stride = 1usize << (len as u32 - bits);
        let sub_len = 1usize << sub_bits;
        let mut j = cw >> bits;
        while j < sub_len {
            if let Some(slot) = table.get_mut(sub_start + j) {
                *slot = e;
            }
            j += stride;
        }
        if cw == cur_end_l - 1 {
            return Ok(());
        }
        let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
        cw &= bit - 1;
        cw |= bit;
    }
}

// ============================================================================
// Match copy helpers (baseline + L2)
// ============================================================================

#[inline(always)]
fn copy_overlap_small_base(
    hist: &[u8],
    s: usize,
    dist: usize,
    dest: &mut [u8; COPY_WIN],
    len: usize,
) {
    let d_init = dist.min(len);
    dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
    let mut filled = d_init;
    while filled < len {
        let step = filled.min(len - filled);
        let (left, right) = dest.split_at_mut(filled);
        right[..step].copy_from_slice(&left[..step]);
        filled += step;
    }
}

#[inline(always)]
fn copy_match_dist1_base(v: u8, dest: &mut [u8; COPY_WIN], len: usize) {
    let pat = [v; 32];
    let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
    *d0 = pat;
    if len > 32 {
        let rounded = (len + 31) & !31;
        for dc in dest[32..rounded].chunks_exact_mut(32) {
            let da: &mut [u8; 32] = dc.try_into().unwrap();
            *da = pat;
        }
    }
}

/// L2 lean overlap copy for `dist < len` or `dist < 8`.
/// Zero panics, pattern-doubling with 8-byte/32-byte stores (keeps `heldout-elf-l9`'s 10.8%
/// `dist 2..7` fast!).
#[inline(never)]
fn copy_overlap_l2(hist: &[u8], s: usize, dist: usize, dest: &mut [u8; COPY_WIN], len: usize) {
    if dist == 1 {
        let Some(&v) = hist.get(s) else { return };
        let pat = [v; 32];
        let mut off = 0usize;
        while off < len {
            if let Some(d) = dest.get_mut(off..).and_then(|x| x.first_chunk_mut::<32>()) {
                *d = pat;
            }
            off += 32;
        }
        return;
    }
    let d_init = dist.min(len);
    if let (Some(src), Some(dst)) = (hist.get(s..s + d_init), dest.get_mut(..d_init)) {
        dst.copy_from_slice(src);
    } else {
        return;
    }
    let mut filled = d_init;
    while filled < len {
        let step = filled.min(len - filled);
        if let Some((left, right)) = dest.split_at_mut_checked(filled) {
            if let (Some(src), Some(dst)) = (left.get(..step), right.get_mut(..step)) {
                dst.copy_from_slice(src);
            } else {
                break;
            }
        } else {
            break;
        }
        filled += step;
    }
}

/// L2 Tier 2 (`8 <= dst < 32`): branch-minimal exact non-overlapping GP/XMM copy when
/// `dst >= len` (which implies `len <= 31`, covering 99%+ of `binary`'s `dist 8..31`!).
#[inline(always)]
fn copy_tier2_ge8_l2(hist: &[u8], s: usize, dst: usize, dest: &mut [u8; COPY_WIN], len: usize) {
    if dst >= len {
        if len <= 8 {
            if let (Some(sc), Some(dc)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<8>()),
                dest.first_chunk_mut::<8>(),
            ) {
                *dc = *sc;
            }
        } else if len <= 16 {
            if let (Some(s0), Some(s1)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<8>()),
                hist.get(s + len - 8..).and_then(|h| h.first_chunk::<8>()),
            ) {
                dest[..8].copy_from_slice(s0);
                if let Some(d1) = dest.get_mut(len - 8..).and_then(|d| d.first_chunk_mut::<8>()) {
                    *d1 = *s1;
                }
            }
        } else if let (Some(s0), Some(s1)) = (
            hist.get(s..).and_then(|h| h.first_chunk::<16>()),
            hist.get(s + len - 16..).and_then(|h| h.first_chunk::<16>()),
        ) {
            dest[..16].copy_from_slice(s0);
            if let Some(d1) = dest.get_mut(len - 16..).and_then(|d| d.first_chunk_mut::<16>()) {
                *d1 = *s1;
            }
        }
    } else {
        copy_overlap_l2(hist, s, dst, dest, len);
    }
}

/// L2 Tier 1 continuation (`dst >= 32 && len > 32`): straight 32-byte `vmovdqu` loop when
/// `dst >= len` (no rounding-to-32 false overlap — wait: if `dst < rounded` we only copy
/// full 32B chunks while `off + 32 <= dst`, or simpler: `dst >= len` lets us copy full
/// 32B chunks up to `len - 32` + one final overlapping `[len - 32..len]` 32B chunk!).
#[inline(always)]
fn copy_long_ge32_l2(hist: &[u8], s: usize, dst: usize, dest: &mut [u8; COPY_WIN], len: usize) {
    if dst >= len {
        let mut off = 32usize;
        while off + 32 <= len {
            if let (Some(sc), Some(dc)) = (
                hist.get(s + off..).and_then(|h| h.first_chunk::<32>()),
                dest.get_mut(off..).and_then(|d| d.first_chunk_mut::<32>()),
            ) {
                *dc = *sc;
            }
            off += 32;
        }
        if off < len {
            if let (Some(sc), Some(dc)) = (
                hist.get(s + len - 32..).and_then(|h| h.first_chunk::<32>()),
                dest.get_mut(len - 32..).and_then(|d| d.first_chunk_mut::<32>()),
            ) {
                *dc = *sc;
            }
        }
    } else {
        copy_overlap_l2(hist, s, dst, dest, len);
    }
}

// ============================================================================
// Bit reader & Decoder
// ============================================================================

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl Bits<'_> {
    #[inline(always)]
    fn refill(&mut self) -> Result<(), Err> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    fn align(&mut self) {
        let d = self.bc & 7;
        self.bb >>= d;
        self.bc -= d;
    }
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
    }
}

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(e >> 8) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize
}

pub enum Body {
    End(usize),
    Full(usize),
}

pub struct Decoder<const L1: bool, const L2: bool, const L3: bool> {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl<const L1: bool, const L2: bool, const L3: bool> Default for Decoder<L1, L2, L3> {
    fn default() -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl<const L1: bool, const L2: bool, const L3: bool> Decoder<L1, L2, L3> {
    pub fn decode(
        &mut self,
        inp: &[u8],
        start: usize,
        out: &mut [u8],
        limit: usize,
    ) -> Result<(usize, usize), Err> {
        let mut b = Bits {
            inp,
            pos: start,
            bb: 0,
            bc: 0,
        };
        let mut o = 0usize;
        loop {
            let last = b.take(1)? == 1;
            match b.take(2)? {
                0 => o = self.stored(&mut b, out, o, limit)?,
                t => {
                    self.tables(&mut b, t)?;
                    match self.body(&mut b, out, o, limit, false)? {
                        Body::End(n) => o = n,
                        Body::Full(_) => unreachable!(),
                    }
                }
            }
            if last {
                b.align();
                return Ok((o, b.byte_pos()));
            }
        }
    }

    /// Decode a member into a fixed-size ring buffer with optional inline 64 KiB stripe-fused
    /// CRC-32 and `sink` streaming (Lever 4).
    pub fn decode_member_ring<W: std::io::Write>(
        &mut self,
        inp: &[u8],
        start: usize,
        buf: &mut [u8],
        ring_cap: usize,
        fuse_crc: bool,
        sink: &mut W,
    ) -> Result<(usize, u64, u32), Err> {
        const WINDOW: usize = 32768;
        const STRIPE: usize = 65536;
        if ring_cap <= WINDOW + OUT_MARGIN || buf.len() < ring_cap {
            return Err("ring buffer too small");
        }
        let mut b = Bits {
            inp,
            pos: start,
            bb: 0,
            bc: 0,
        };
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut written = 0usize;
        let mut total_out = 0u64;
        let mut hasher = crc32fast::Hasher::new();

        let flush_ring = |buf: &mut [u8],
                          o: &mut usize,
                          hashed: &mut usize,
                          written: &mut usize,
                          total_out: &mut u64,
                          hasher: &mut crc32fast::Hasher,
                          sink: &mut W,
                          final_flush: bool|
         -> Result<(), Err> {
            let end = *o;
            if fuse_crc && end > *hashed {
                hasher.update(&buf[*hashed..end]);
                *hashed = end;
            }
            if final_flush {
                if end > *written {
                    sink.write_all(&buf[*written..end])
                        .map_err(|_| "write failed")?;
                    *total_out += (end - *written) as u64;
                    *written = end;
                }
                return Ok(());
            }
            if end > WINDOW {
                let emit_end = end - WINDOW;
                if emit_end > *written {
                    sink.write_all(&buf[*written..emit_end])
                        .map_err(|_| "write failed")?;
                    *total_out += (emit_end - *written) as u64;
                }
                if fuse_crc && end > *hashed {
                    hasher.update(&buf[*hashed..end]);
                }
                // Wait: if fuse_crc is false, we can only hash what we emit — in separate-CRC
                // ablation we hash at flush time anyway? No, caller tests ring_sepcrc by hashing
                // full slice after writing to Vec! Handle cleanly via end-emit below.
                buf.copy_within(emit_end..end, 0);
                *o = WINDOW;
                *hashed = WINDOW;
                *written = 0;
            }
            Ok(())
        };

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                let h = inp.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err("stored length mismatch");
                }
                let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                let mut sp = 0usize;
                while sp < len {
                    let avail = ring_cap - o;
                    if avail == 0 {
                        flush_ring(
                            buf,
                            &mut o,
                            &mut hashed,
                            &mut written,
                            &mut total_out,
                            &mut hasher,
                            sink,
                            false,
                        )?;
                        continue;
                    }
                    let take = (len - sp).min(avail);
                    buf[o..o + take].copy_from_slice(&src[sp..sp + take]);
                    o += take;
                    sp += take;
                }
                b = Bits {
                    inp,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                loop {
                    match self.body(&mut b, buf, o, ring_cap, true)? {
                        Body::End(n) => {
                            o = n;
                            break;
                        }
                        Body::Full(n) => {
                            o = n;
                            flush_ring(
                                buf,
                                &mut o,
                                &mut hashed,
                                &mut written,
                                &mut total_out,
                                &mut hasher,
                                sink,
                                false,
                            )?;
                        }
                    }
                }
            }
            if fuse_crc && o - hashed >= STRIPE {
                hasher.update(&buf[hashed..o]);
                hashed = o;
            }
            if last {
                b.align();
                flush_ring(
                    buf,
                    &mut o,
                    &mut hashed,
                    &mut written,
                    &mut total_out,
                    &mut hasher,
                    sink,
                    true,
                )?;
                return Ok((b.byte_pos(), total_out, hasher.finalize()));
            }
        }
    }

    pub fn header_ok(&mut self, inp: &[u8], bitpos: u64) -> bool {
        let mut b = Bits {
            inp,
            pos: (bitpos / 8) as usize,
            bb: 0,
            bc: 0,
        };
        let skip = (bitpos % 8) as u32;
        if skip != 0 && b.take(skip).is_err() {
            return false;
        }
        let (Ok(0), Ok(2)) = (b.take(1), b.take(2)) else {
            return false;
        };
        self.dynamic_header_impl::<true>(&mut b).is_ok()
    }

    fn stored(
        &mut self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        o: usize,
        limit: usize,
    ) -> Result<usize, Err> {
        b.align();
        let inp = b.inp;
        let p = b.byte_pos();
        let h = inp.get(p..p + 4).ok_or("input overrun")?;
        let len = u16::from_le_bytes([h[0], h[1]]) as usize;
        if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
            return Err("stored length mismatch");
        }
        let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
        if o + len > limit || o + len > out.len() {
            return Err("output overrun");
        }
        out[o..o + len].copy_from_slice(src);
        *b = Bits {
            inp,
            pos: p + 4 + len,
            bb: 0,
            bc: 0,
        };
        Ok(o + len)
    }

    #[inline(never)]
    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                if L3 {
                    build_table_l3::<true, false>(&mut self.lit[..], &l[..288])?;
                    build_table_l3::<false, false>(&mut self.dist[..], &l[288..320])
                } else {
                    build_opt_base(&mut self.lit[..], &l[..288], LB, lit_entry, build_slow_lit)?;
                    build_opt_base(&mut self.dist[..], &l[288..320], DB, dist_entry, build_slow_dist)
                }
            }
            2 => self.dynamic_header_impl::<false>(b),
            _ => Err("invalid block type"),
        }
    }

    #[inline(always)]
    fn dynamic_header_impl<const STRICT: bool>(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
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
        let mut pt = if L3 { [0u32; 128] } else { [INVALID; 128] };
        if L3 {
            build_precode_l3::<STRICT>(&mut pt, &pl)?;
        } else {
            if STRICT && !codes_complete(&pl) {
                return Err("incomplete precode");
            }
            build_opt_base(&mut pt, &pl, 7, pre_entry, build_slow_pre)?;
        }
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
                    if L3 {
                        l[i..i + 138].fill(0);
                    } else {
                        l[i..i + 138].fill(0);
                    }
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
        if L3 {
            build_table_l3::<true, STRICT>(&mut self.lit[..], &l[..hlit])?;
            build_table_l3::<false, STRICT>(&mut self.dist[..], &l[hlit..total])
        } else {
            if STRICT && (!codes_complete(&l[..hlit]) || !codes_complete(&l[hlit..total])) {
                return Err("incomplete code");
            }
            build_opt_base(&mut self.lit[..], &l[..hlit], LB, lit_entry, build_slow_lit)?;
            build_opt_base(&mut self.dist[..], &l[hlit..total], DB, dist_entry, build_slow_dist)
        }
    }

    #[inline(never)]
    fn body(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
        grow: bool,
    ) -> Result<Body, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        macro_rules! refill_base {
            () => {{
                let w: [u8; 8] = rd8!(inp, pos);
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

        let safe_limit = limit.min(out.len());
        let out = if L2 { &mut out[..safe_limit] } else { out };
        let ended = if safe_limit <= OUT_MARGIN || pos > in_end || o > safe_limit - OUT_MARGIN {
            false
        } else {
            let out_end = safe_limit - OUT_MARGIN;
            if (bc & 0xff) < 56 {
                if L1 {
                    let Some(w) = inp.get(pos..).and_then(|s| s.first_chunk::<8>()) else {
                        return Err("input overrun");
                    };
                    bb |= u64::from_le_bytes(*w).wrapping_shl(bc);
                    pos += (7 - ((bc >> 3) & 7)) as usize;
                    bc |= 56;
                } else {
                    refill_base!();
                }
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if o > out_end {
                    break false;
                }
                if L1 {
                    let Some(win) = inp.get(pos..).and_then(|s| s.first_chunk::<32>()) else {
                        break false;
                    };
                    let mut saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l0 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            let l1 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            saved = bb;
                            consume!(e);
                            if e & LIT != 0 {
                                let l2 = (e >> 16) as u8;
                                e = lit[(bb & LM) as usize];
                                // Refill #1 at offset 0 -> statically in bounds of [u8; 32].
                                let w: [u8; 8] = win[0..8].try_into().unwrap();
                                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                                pos += (7 - ((bc >> 3) & 7)) as usize;
                                bc |= 56;
                                if L2 {
                                    if let Some(d3) = out.get_mut(o..).and_then(|s| s.first_chunk_mut::<3>()) {
                                        *d3 = [l0, l1, l2];
                                    } else {
                                        break false;
                                    }
                                } else {
                                    let d3: &mut [u8; 3] = (&mut out[o..o + 3]).try_into().unwrap();
                                    d3[0] = l0;
                                    d3[1] = l1;
                                    d3[2] = l2;
                                }
                                o += 3;
                                continue;
                            }
                            if L2 {
                                if let Some(d2) = out.get_mut(o..).and_then(|s| s.first_chunk_mut::<2>()) {
                                    *d2 = [l0, l1];
                                } else {
                                    break false;
                                }
                            } else {
                                let d2: &mut [u8; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                                d2[0] = l0;
                                d2[1] = l1;
                            }
                            o += 2;
                        } else {
                            if L2 {
                                if let Some(slot) = out.get_mut(o) {
                                    *slot = l0;
                                } else {
                                    break false;
                                }
                            } else {
                                out[o] = l0;
                            }
                            o += 1;
                        }
                    }
                    if e & EXC != 0 {
                        if e & SUB == 0 {
                            if e & EOB != 0 {
                                break true;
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
                            // Refill #1 at offset 0.
                            let w: [u8; 8] = win[0..8].try_into().unwrap();
                            bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                            pos += (7 - ((bc >> 3) & 7)) as usize;
                            bc |= 56;
                            if L2 {
                                if let Some(slot) = out.get_mut(o) {
                                    *slot = l;
                                } else {
                                    break false;
                                }
                            } else {
                                out[o] = l;
                            }
                            o += 1;
                            continue;
                        }
                        if e & EXC != 0 {
                            if e & EOB != 0 {
                                break true;
                            }
                            return Err("invalid literal/length code");
                        }
                    }
                    let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                    let mut wp = 0usize;
                    let mut d = dist[(bb & DM) as usize];
                    if d & EXC != 0 {
                        if d & SUB == 0 {
                            return Err("invalid distance code");
                        }
                        if (bc & 0xff) < 28 + 11 {
                            let w: [u8; 8] = win[0..8].try_into().unwrap();
                            bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                            wp = (7 - ((bc >> 3) & 7)) as usize;
                            bc |= 56;
                        }
                        consume!(DB);
                        let sub_idx = ((d >> 16) & 0x7fff) as usize
                            + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                        d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                        if d & EXC != 0 {
                            return Err("invalid distance code");
                        }
                    } else if (bc & 0xff) < 28 + 11 {
                        let w: [u8; 8] = win[0..8].try_into().unwrap();
                        bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                        wp = (7 - ((bc >> 3) & 7)) as usize;
                        bc |= 56;
                    }
                    let saved = bb;
                    consume!(d);
                    let dst = (d >> 16) as usize + extra_fast(saved, d);
                    if dst > o || dst == 0 {
                        return Err("distance too far back");
                    }
                    e = lit[(bb & LM) as usize];
                    // Refill #2 at `wp & 7` (<= 7, so end <= 15 <= 32) -> ZERO bounds check!
                    let woff = wp & 7;
                    let w: [u8; 8] = win[woff..woff + 8].try_into().unwrap();
                    bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                    pos += woff + (7 - ((bc >> 3) & 7)) as usize;
                    bc |= 56;
                    let s = o - dst;
                    if !match_copy_impl::<L2>(out, o, s, dst, len) {
                        break false;
                    }
                    o += len;
                    continue 'fast;
                } else {
                    if pos > in_end {
                        break false;
                    }
                    let mut saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l0 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            let l1 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            saved = bb;
                            consume!(e);
                            if e & LIT != 0 {
                                let l2 = (e >> 16) as u8;
                                e = lit[(bb & LM) as usize];
                                refill_base!();
                                if L2 {
                                    if let Some(d3) = out.get_mut(o..).and_then(|s| s.first_chunk_mut::<3>()) {
                                        *d3 = [l0, l1, l2];
                                    } else {
                                        break false;
                                    }
                                } else {
                                    let d3: &mut [u8; 3] = (&mut out[o..o + 3]).try_into().unwrap();
                                    d3[0] = l0;
                                    d3[1] = l1;
                                    d3[2] = l2;
                                }
                                o += 3;
                                continue;
                            }
                            if L2 {
                                if let Some(d2) = out.get_mut(o..).and_then(|s| s.first_chunk_mut::<2>()) {
                                    *d2 = [l0, l1];
                                } else {
                                    break false;
                                }
                            } else {
                                let d2: &mut [u8; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                                d2[0] = l0;
                                d2[1] = l1;
                            }
                            o += 2;
                        } else {
                            if L2 {
                                if let Some(slot) = out.get_mut(o) {
                                    *slot = l0;
                                } else {
                                    break false;
                                }
                            } else {
                                out[o] = l0;
                            }
                            o += 1;
                        }
                    }
                    if e & EXC != 0 {
                        if e & SUB == 0 {
                            if e & EOB != 0 {
                                break true;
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
                            refill_base!();
                            if L2 {
                                if let Some(slot) = out.get_mut(o) {
                                    *slot = l;
                                } else {
                                    break false;
                                }
                            } else {
                                out[o] = l;
                            }
                            o += 1;
                            continue;
                        }
                        if e & EXC != 0 {
                            if e & EOB != 0 {
                                break true;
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
                            refill_base!();
                        }
                        consume!(DB);
                        let sub_idx = ((d >> 16) & 0x7fff) as usize
                            + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                        d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                        if d & EXC != 0 {
                            return Err("invalid distance code");
                        }
                    } else if (bc & 0xff) < 28 + 11 {
                        refill_base!();
                    }
                    let saved = bb;
                    consume!(d);
                    let dst = (d >> 16) as usize + extra_fast(saved, d);
                    if dst > o || dst == 0 {
                        return Err("distance too far back");
                    }
                    e = lit[(bb & LM) as usize];
                    refill_base!();
                    let s = o - dst;
                    if !match_copy_impl::<L2>(out, o, s, dst, len) {
                        break false;
                    }
                    o += len;
                    continue 'fast;
                }
            }
        };

        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(Body::End(o));
        }

        // ---- checked loop: one symbol at a time, exact bounds ----
        loop {
            if grow && o + 258 > safe_limit {
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(Body::Full(o));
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
                let sub_idx = ((e >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & LIT != 0 {
                if o >= safe_limit {
                    return Err("output overrun");
                }
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                if let Some(slot) = out.get_mut(o) {
                    *slot = (e >> 16) as u8;
                } else {
                    return Err("output overrun");
                }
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
            let len = (e >> 16) as usize + extra(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let sub_idx = ((d >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst > o || dst == 0 {
                return Err("distance too far back");
            }
            if o + len > safe_limit {
                return Err("output overrun");
            }
            for t in o..o + len {
                let v = *out.get(t - dst).ok_or("distance too far back")?;
                *out.get_mut(t).ok_or("output overrun")? = v;
            }
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(Body::End(o))
    }
}

#[inline(always)]
fn match_copy_impl<const L2: bool>(
    out: &mut [u8],
    o: usize,
    s: usize,
    dst: usize,
    len: usize,
) -> bool {
    if L2 {
        let Some((hist, tail)) = out.split_at_mut_checked(o) else {
            return false;
        };
        let Some(dest) = tail.first_chunk_mut::<COPY_WIN>() else {
            return false;
        };
        if dst >= 32 {
            if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<32>()) {
                let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                *d0 = *s0;
            }
            if len > 32 {
                copy_long_ge32_l2(hist, s, dst, dest, len);
            }
        } else if dst >= 8 {
            copy_tier2_ge8_l2(hist, s, dst, dest, len);
        } else {
            copy_overlap_l2(hist, s, dst, dest, len);
        }
        true
    } else {
        let (hist, tail) = out.split_at_mut(o);
        let Some(dest) = tail
            .get_mut(..COPY_WIN)
            .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
        else {
            return false;
        };
        if dst >= 32 {
            let s0: &[u8] = &hist[s..s + 32];
            dest[..32].copy_from_slice(s0);
            if len > 32 {
                let rounded_end = (len + 31) & !31;
                if dst >= rounded_end {
                    for (sc, dc) in hist[s + 32..s + rounded_end]
                        .chunks_exact(32)
                        .zip(dest[32..rounded_end].chunks_exact_mut(32))
                    {
                        dc.copy_from_slice(sc);
                    }
                } else {
                    let mut filled = 32;
                    while filled < len {
                        let step = 32.min(len - filled);
                        if filled + 32 <= dst {
                            dest[filled..filled + 32]
                                .copy_from_slice(&hist[s + filled..s + filled + 32]);
                        } else if filled >= dst {
                            let (l, r) = dest.split_at_mut(filled);
                            r[..32].copy_from_slice(&l[filled - dst..filled - dst + 32]);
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
            dest[..8].copy_from_slice(&hist[s..s + 8]);
            let mut filled = 8;
            while filled < len {
                let step = 8.min(len - filled);
                if filled + 8 <= dst {
                    dest[filled..filled + 8].copy_from_slice(&hist[s + filled..s + filled + 8]);
                } else if filled >= dst {
                    let (l, r) = dest.split_at_mut(filled);
                    r[..8].copy_from_slice(&l[filled - dst..filled - dst + 8]);
                } else {
                    let h_n = (dst - filled).min(step);
                    dest[filled..filled + h_n].copy_from_slice(&hist[s + filled..s + filled + h_n]);
                    if step > h_n {
                        let rem = step - h_n;
                        let (l, r) = dest.split_at_mut(filled + h_n);
                        r[..rem].copy_from_slice(&l[..rem]);
                    }
                }
                filled += 8;
            }
        } else if dst == 1 {
            copy_match_dist1_base(hist[s], dest, len);
        } else {
            copy_overlap_small_base(hist, s, dst, dest, len);
        }
        true
    }
}
