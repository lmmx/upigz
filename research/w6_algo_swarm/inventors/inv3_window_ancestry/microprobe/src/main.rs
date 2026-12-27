#![forbid(unsafe_code)]
//! Isolated Cachegrind & native micro-probes for Inventor 3 novel primitives:
//!   1. GhostU8 safe-Rust Pass-2 resolvers (LUT256, K<=8/16/32/64 SIMD, tiered, in-place & copy)
//!   2. GhostU8 window scan / collapse / 32K remap
//!   3. TailPhi (Stage 2 TailRing + Stage 3 Backward Max-Heap, binary-search vs O(1) bucketed)
//!      head-to-head against full-chunk u16 RingLinear (384K & 192K) on real calibration chunks.

use std::collections::BinaryHeap;
use std::env;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const MAX_LIT_RUN: u32 = 510;
const LIT_ONLY_TAG: u32 = 511 << 23;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

// ============================================================================
// PART 1: GhostU8 Safe-Rust Pass-2 Resolvers (x86-64-v3 AVX2 auto-vectorization)
// ============================================================================

#[inline(never)]
fn g_lut256_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    for b in buf.iter_mut() {
        *b = lut[*b as usize];
    }
}

#[inline(never)]
fn g_lut256_copy(src: &[u8], dst: &mut [u8], lut: &[u8; 256]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = lut[s as usize];
    }
}

/// Safe-Rust K <= 8 compare-blend (ghosts at 0x80..=0x87, concrete < 0x80)
#[inline(never)]
fn g_k8_cmp_inplace(buf: &mut [u8], vals: &[u8; 8]) {
    let (v0, v1, v2, v3) = (vals[0], vals[1], vals[2], vals[3]);
    let (v4, v5, v6, v7) = (vals[4], vals[5], vals[6], vals[7]);
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let mut y = x;
            if x == 0x80 { y = v0; }
            if x == 0x81 { y = v1; }
            if x == 0x82 { y = v2; }
            if x == 0x83 { y = v3; }
            if x == 0x84 { y = v4; }
            if x == 0x85 { y = v5; }
            if x == 0x86 { y = v6; }
            if x == 0x87 { y = v7; }
            *b = y;
        }
    }
    let rem = buf.len() & !31;
    for b in &mut buf[rem..] {
        let x = *b;
        if x >= 0x80 {
            *b = vals[(x & 7) as usize];
        }
    }
}

/// Safe-Rust K <= 16 compare-blend (ghosts at 0x80..=0x8F)
#[inline(never)]
fn g_k16_cmp_inplace(buf: &mut [u8], vals: &[u8; 16]) {
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let mut y = x;
            for i in 0..16u8 {
                if x == (0x80 | i) {
                    y = vals[i as usize];
                }
            }
            *b = y;
        }
    }
    let rem = buf.len() & !31;
    for b in &mut buf[rem..] {
        let x = *b;
        if x >= 0x80 {
            *b = vals[(x & 15) as usize];
        }
    }
}

/// Safe-Rust K <= 16 nibble lookup: test whether LLVM lowers to vpshufb!
#[inline(never)]
fn g_k16_lut_inplace(buf: &mut [u8], vals: &[u8; 16]) {
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let repl = vals[(x & 15) as usize];
            *b = if (x & 0x80) != 0 { repl } else { x };
        }
    }
    let rem = buf.len() & !31;
    for b in &mut buf[rem..] {
        let x = *b;
        if (x & 0x80) != 0 {
            *b = vals[(x & 15) as usize];
        }
    }
}

/// Safe-Rust K <= 16 branchless nibble-mux (explicit bit-tree over 4 bits, zero memory loads!)
/// Wait: test whether LLVM auto-vectorizes a 4-bit binary mux tree into AVX2 vpshufb or vpblendvb!
#[inline(never)]
fn g_k16_mux_inplace(buf: &mut [u8], vals: &[u8; 16]) {
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let b0 = (x & 1) != 0;
            let b1 = (x & 2) != 0;
            let b2 = (x & 4) != 0;
            let b3 = (x & 8) != 0;
            let a0 = if b0 { vals[1] } else { vals[0] };
            let a1 = if b0 { vals[3] } else { vals[2] };
            let a2 = if b0 { vals[5] } else { vals[4] };
            let a3 = if b0 { vals[7] } else { vals[6] };
            let a4 = if b0 { vals[9] } else { vals[8] };
            let a5 = if b0 { vals[11] } else { vals[10] };
            let a6 = if b0 { vals[13] } else { vals[12] };
            let a7 = if b0 { vals[15] } else { vals[14] };
            let c0 = if b1 { a1 } else { a0 };
            let c1 = if b1 { a3 } else { a2 };
            let c2 = if b1 { a5 } else { a4 };
            let c3 = if b1 { a7 } else { a6 };
            let d0 = if b2 { c1 } else { c0 };
            let d1 = if b2 { c3 } else { c2 };
            let repl = if b3 { d1 } else { d0 };
            *b = if (x & 0x80) != 0 { repl } else { x };
        }
    }
}

/// Safe-Rust K <= 32 compare-blend (0x80..=0x9F)
#[inline(never)]
fn g_k32_cmp_inplace(buf: &mut [u8], vals: &[u8; 32]) {
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let mut y = x;
            for i in 0..32u8 {
                if x == (0x80 | i) {
                    y = vals[i as usize];
                }
            }
            *b = y;
        }
    }
}

/// Safe-Rust K <= 32 two-bank nibble lookup (0x80..=0x9F)
#[inline(never)]
fn g_k32_lut_inplace(buf: &mut [u8], vals: &[u8; 32]) {
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let lo = vals[(x & 15) as usize];
            let hi = vals[(16 | (x & 15)) as usize];
            let repl = if (x & 16) != 0 { hi } else { lo };
            *b = if (x & 0x80) != 0 { repl } else { x };
        }
    }
}

/// Safe-Rust K <= 64 four-bank nibble lookup (0x80..=0xBF)
#[inline(never)]
fn g_k64_lut_inplace(buf: &mut [u8], vals: &[u8; 64]) {
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let idx = (x & 15) as usize;
            let p0 = vals[idx];
            let p1 = vals[16 + idx];
            let p2 = vals[32 + idx];
            let p3 = vals[48 + idx];
            let q0 = if (x & 16) != 0 { p1 } else { p0 };
            let q1 = if (x & 16) != 0 { p3 } else { p2 };
            let repl = if (x & 32) != 0 { q1 } else { q0 };
            *b = if (x & 0x80) != 0 { repl } else { x };
        }
    }
}

/// Safe-Rust K <= 16 copy-to-out (fresh mode)
#[inline(never)]
fn g_k16_cmp_copy(src: &[u8], dst: &mut [u8], vals: &[u8; 16]) {
    for (sc, dc) in src.chunks_exact(32).zip(dst.chunks_exact_mut(32)) {
        for (&x, d) in sc.iter().zip(dc.iter_mut()) {
            let mut y = x;
            for i in 0..16u8 {
                if x == (0x80 | i) {
                    y = vals[i as usize];
                }
            }
            *d = y;
        }
    }
}

/// Safe-Rust K <= 16 nibble-mux copy-to-out
#[inline(never)]
fn g_k16_mux_copy(src: &[u8], dst: &mut [u8], vals: &[u8; 16]) {
    for (sc, dc) in src.chunks_exact(32).zip(dst.chunks_exact_mut(32)) {
        for (&x, d) in sc.iter().zip(dc.iter_mut()) {
            let b0 = (x & 1) != 0;
            let b1 = (x & 2) != 0;
            let b2 = (x & 4) != 0;
            let b3 = (x & 8) != 0;
            let a0 = if b0 { vals[1] } else { vals[0] };
            let a1 = if b0 { vals[3] } else { vals[2] };
            let a2 = if b0 { vals[5] } else { vals[4] };
            let a3 = if b0 { vals[7] } else { vals[6] };
            let a4 = if b0 { vals[9] } else { vals[8] };
            let a5 = if b0 { vals[11] } else { vals[10] };
            let a6 = if b0 { vals[13] } else { vals[12] };
            let a7 = if b0 { vals[15] } else { vals[14] };
            let c0 = if b1 { a1 } else { a0 };
            let c1 = if b1 { a3 } else { a2 };
            let c2 = if b1 { a5 } else { a4 };
            let c3 = if b1 { a7 } else { a6 };
            let d0 = if b2 { c1 } else { c0 };
            let d1 = if b2 { c3 } else { c2 };
            let repl = if b3 { d1 } else { d0 };
            *d = if (x & 0x80) != 0 { repl } else { x };
        }
    }
}

/// Safe-Rust high-bit-guarded 8-byte SWAR LUT256 (for low ghost density like cg_source-8 14%!)
#[inline(never)]
fn g_swar8_lut256_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    for ch in buf.chunks_exact_mut(8) {
        let w = u64::from_ne_bytes(ch.try_into().unwrap());
        if (w & 0x8080_8080_8080_8080) != 0 {
            for b in ch.iter_mut() {
                *b = lut[*b as usize];
            }
        }
    }
}

/// Safe-Rust tiered 32B block resolver: checks max_byte in 32B chunk!
#[inline(never)]
fn g_tiered_inplace(buf: &mut [u8], lut: &[u8; 256], vals16: &[u8; 16]) {
    for ch in buf.chunks_exact_mut(32) {
        let mut mx = 0u8;
        for &b in ch.iter() {
            mx = mx.max(b);
        }
        if mx < 0x80 {
            continue;
        }
        if mx <= 0x8F {
            for b in ch.iter_mut() {
                let x = *b;
                let mut y = x;
                for i in 0..16u8 {
                    if x == (0x80 | i) {
                        y = vals16[i as usize];
                    }
                }
                *b = y;
            }
        } else {
            for b in ch.iter_mut() {
                *b = lut[*b as usize];
            }
        }
    }
}

/// Safe-Rust K <= 4 compare-blend (ghosts at 0x80..=0x83, concrete < 0x80)
#[inline(never)]
fn g_k4_cmp_inplace(buf: &mut [u8], vals: &[u8; 4]) {
    let (v0, v1, v2, v3) = (vals[0], vals[1], vals[2], vals[3]);
    for ch in buf.chunks_exact_mut(32) {
        for b in ch.iter_mut() {
            let x = *b;
            let mut y = x;
            if x == 0x80 { y = v0; }
            if x == 0x81 { y = v1; }
            if x == 0x82 { y = v2; }
            if x == 0x83 { y = v3; }
            *b = y;
        }
    }
}

/// Fast 4 KiB bitset early-exit `try_collapse_u16_bitset` (L1-resident 4 KiB bitset `[u64; 512]`,
/// only allocates/translates the 32 KiB window on the 1 call per chunk that actually succeeds!)
#[inline(never)]
fn g_try_collapse_u16_bitset(win: &[u16; WINDOW], blk_lits: &[u64; 4], out_w8: &mut [u8; WINDOW]) -> usize {
    let free_upper = 256
        - (blk_lits[0].count_ones()
            + blk_lits[1].count_ones()
            + blk_lits[2].count_ones()
            + blk_lits[3].count_ones()) as usize;
    let mut win_conc = *blk_lits;
    let mut bits = [0u64; 512]; // 4 KiB — fits in 64 L1 cache lines!
    let mut uniq = [0u16; 256];
    let mut k = 0usize;
    for &v in win.iter() {
        if v & SYM_BASE == 0 {
            let b = v as u8;
            win_conc[(b >> 6) as usize] |= 1u64 << (b & 63);
        } else {
            let w = (v & 0x7FFF) as usize;
            let word = w >> 6;
            let mask = 1u64 << (w & 63);
            if (bits[word] & mask) == 0 {
                if k >= free_upper {
                    return usize::MAX; // Fast early exit!
                }
                bits[word] |= mask;
                uniq[k] = w as u16;
                k += 1;
            }
        }
    }
    if k == 0 {
        for i in 0..WINDOW {
            out_w8[i] = win[i] as u8;
        }
        return 0;
    }
    let mut free = [0u8; 256];
    let mut nf = 0usize;
    for b in 128..256usize {
        if (win_conc[b >> 6] >> (b & 63)) & 1 == 0 {
            free[nf] = b as u8;
            nf += 1;
        }
    }
    for b in 0..128usize {
        if (win_conc[b >> 6] >> (b & 63)) & 1 == 0 {
            free[nf] = b as u8;
            nf += 1;
        }
    }
    if k > nf {
        return usize::MAX;
    }
    // Only on the 1 winning collapse per chunk: build direct marker->ghost map for the k markers
    // Use tiny 512-slot open-addressed hash table (2 KiB, L1-resident!) instead of zeroing 32 KiB!
    let mut ht_key = [u16::MAX; 512];
    let mut ht_val = [0u8; 512];
    for i in 0..k {
        let w = uniq[i];
        let mut h = ((w as usize).wrapping_mul(0x9E37) >> 7) & 511;
        while ht_key[h] != u16::MAX {
            h = (h + 1) & 511;
        }
        ht_key[h] = w;
        ht_val[h] = free[i];
    }
    for i in 0..WINDOW {
        let v = win[i];
        out_w8[i] = if v & SYM_BASE == 0 {
            v as u8
        } else {
            let w = v & 0x7FFF;
            let mut h = ((w as usize).wrapping_mul(0x9E37) >> 7) & 511;
            while ht_key[h] != w {
                h = (h + 1) & 511;
            }
            ht_val[h]
        };
    }
    k
}

/// Safe-Rust `try_collapse_u16` window scan micro-probe (early exit vs full collapse)
#[inline(never)]
fn g_try_collapse_u16(win: &[u16; WINDOW], blk_lits: &[u64; 4], out_w8: &mut [u8; WINDOW]) -> usize {
    let free_upper = 256
        - (blk_lits[0].count_ones()
            + blk_lits[1].count_ones()
            + blk_lits[2].count_ones()
            + blk_lits[3].count_ones()) as usize;
    let mut win_conc = *blk_lits;
    let mut seen = [0u16; WINDOW]; // 0 = unseen, else 1 + idx
    let mut uniq = [0u16; 256];
    let mut k = 0usize;
    for &v in win.iter() {
        if v & SYM_BASE == 0 {
            let b = v as u8;
            win_conc[(b >> 6) as usize] |= 1u64 << (b & 63);
        } else {
            let w = (v & 0x7FFF) as usize;
            if seen[w] == 0 {
                if k >= free_upper {
                    return usize::MAX;
                }
                uniq[k] = w as u16;
                k += 1;
                seen[w] = k as u16;
            }
        }
    }
    if k == 0 {
        for i in 0..WINDOW {
            out_w8[i] = win[i] as u8;
        }
        return 0;
    }
    let mut free = [0u8; 256];
    let mut nf = 0usize;
    for b in 128..256usize {
        if (win_conc[b >> 6] >> (b & 63)) & 1 == 0 {
            free[nf] = b as u8;
            nf += 1;
        }
    }
    for b in 0..128usize {
        if (win_conc[b >> 6] >> (b & 63)) & 1 == 0 {
            free[nf] = b as u8;
            nf += 1;
        }
    }
    if k > nf {
        return usize::MAX;
    }
    let mut idx_to_ghost = [0u8; 257];
    for i in 0..k {
        idx_to_ghost[i + 1] = free[i];
    }
    for i in 0..WINDOW {
        let v = win[i];
        out_w8[i] = if v & SYM_BASE == 0 {
            v as u8
        } else {
            idx_to_ghost[seen[(v & 0x7FFF) as usize] as usize]
        };
    }
    k
}

// ============================================================================
// PART 2: TailPhi vs Full-Chunk u16 RingLinear on Real Calibration Chunks
// ============================================================================

#[derive(Clone, Copy)]
struct Anchor {
    cmd_idx: u32,
    lit_pos: u32,
    out_pos: u32,
}

struct ChunkDump {
    lits: Vec<u8>,
    cmds: Vec<u32>,
    out_len: usize,
    ref_phi: [u16; WINDOW],
}

fn build_anchors(lits_len: usize, cmds: &[u32], stride: usize) -> Vec<Anchor> {
    let mut anchors = Vec::with_capacity(cmds.len() / stride + 2);
    let mut lp = 0u32;
    let mut op = 0u32;
    for (ci, &cmd) in cmds.iter().enumerate() {
        if ci % stride == 0 {
            anchors.push(Anchor {
                cmd_idx: ci as u32,
                lit_pos: lp,
                out_pos: op,
            });
        }
        if cmd >= LIT_ONLY_TAG {
            let n = cmd & MAX_LIT_ONLY;
            lp += n;
            op += n;
        } else {
            let lr = cmd >> 23;
            let len = ((cmd >> 15) & 0xFF) + 3;
            lp += lr;
            op += lr + len;
        }
    }
    debug_assert_eq!(lp as usize, lits_len);
    anchors.push(Anchor {
        cmd_idx: cmds.len() as u32,
        lit_pos: lp,
        out_pos: op,
    });
    anchors
}

/// Fast safe-Rust u16 L2-style match copy (matches W5's 16-u16 AVX2 fast path!)
#[inline(always)]
fn copy_match_u16_fast(buf: &mut [u16], o: usize, dist: usize, len: usize) {
    let s = o - dist;
    if dist >= 16 {
        let (hist, tail) = buf.split_at_mut(o);
        if len <= 16 {
            let sa: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
            let da: &mut [u16; 16] = (&mut tail[..16]).try_into().unwrap();
            *da = *sa;
        } else {
            let rounded = (len + 15) & !15;
            if dist >= rounded {
                for (sc, dc) in hist[s..s + rounded]
                    .chunks_exact(16)
                    .zip(tail[..rounded].chunks_exact_mut(16))
                {
                    let sa: &[u16; 16] = sc.try_into().unwrap();
                    let da: &mut [u16; 16] = dc.try_into().unwrap();
                    *da = *sa;
                }
            } else {
                for i in 0..len {
                    buf[o + i] = buf[s + i];
                }
            }
        }
    } else if dist == 1 {
        let pat = [buf[s]; 16];
        let rounded = (len + 15) & !15;
        for dc in buf[o..o + rounded].chunks_exact_mut(16) {
            let da: &mut [u16; 16] = dc.try_into().unwrap();
            *da = pat;
        }
    } else {
        for i in 0..len {
            buf[o + i] = buf[s + i];
        }
    }
}

/// Full-chunk u16 RingLinear replaying cmds[start_cmd..] (used for both full RingLinear baseline & TailPhi Stage 2!)
#[inline(never)]
fn run_ring_u16(
    lits: &[u8],
    cmds: &[u32],
    start_cmd: usize,
    start_lp: usize,
    ring: &mut [u16],
    rewind_at: usize,
    phi: &mut [u16; WINDOW],
) {
    for i in 0..WINDOW {
        ring[i] = SYM_BASE | i as u16;
    }
    let mut o = WINDOW;
    let mut lp = start_lp;
    for &cmd in &cmds[start_cmd..] {
        if o >= rewind_at {
            ring.copy_within(o - WINDOW..o, 0);
            o = WINDOW;
        }
        if cmd < LIT_ONLY_TAG {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lr > 0 {
                for (d, &b) in ring[o..o + lr].iter_mut().zip(&lits[lp..lp + lr]) {
                    *d = b as u16;
                }
                lp += lr;
                o += lr;
                if o >= rewind_at {
                    ring.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
            }
            copy_match_u16_fast(ring, o, dist, len);
            o += len;
        } else {
            let mut rem = (cmd & MAX_LIT_ONLY) as usize;
            while rem > 0 {
                if o >= rewind_at {
                    ring.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let space = (rewind_at - o).max(1);
                let take = rem.min(space);
                for (d, &b) in ring[o..o + take].iter_mut().zip(&lits[lp..lp + take]) {
                    *d = b as u16;
                }
                lp += take;
                o += take;
                rem -= take;
            }
        }
    }
    phi.copy_from_slice(&ring[o - WINDOW..o]);
}

/// TailPhi Stage 2 + Stage 3 (Binary-search anchors OR O(1) 4 KiB bucketed anchors!)
#[inline(never)]
fn run_tail_phi(
    lits: &[u8],
    cmds: &[u32],
    anchors: &[Anchor],
    total_out: usize,
    tail_target: usize,
    use_buckets: bool,
    ring: &mut [u16],
    phi: &mut [u16; WINDOW],
) {
    let a_star = if total_out <= tail_target + WINDOW {
        0usize
    } else {
        let target = (total_out - tail_target) as u32;
        let n = anchors.len() - 1;
        let idx = anchors[..n].partition_point(|a| a.out_pos <= target).saturating_sub(1);
        if (anchors[idx].out_pos as usize) < WINDOW {
            0
        } else {
            idx
        }
    };

    let b_pos = anchors[a_star].out_pos as usize;
    let start_cmd = anchors[a_star].cmd_idx as usize;
    let start_lp = anchors[a_star].lit_pos as usize;

    // Stage 2: L2-resident 128 KiB TailRing
    run_ring_u16(lits, cmds, start_cmd, start_lp, ring, WINDOW + 32_768, phi);
    if b_pos == 0 {
        return;
    }

    // Collect unique surviving marker slots U_tail = activeDom(phi)
    let mut seen = [false; WINDOW];
    let mut uniq_u: Vec<u16> = Vec::with_capacity(256);
    for &v in phi.iter() {
        if v & SYM_BASE != 0 {
            let u = v & 0x7FFF;
            if !seen[u as usize] {
                seen[u as usize] = true;
                uniq_u.push(u);
            }
        }
    }
    if uniq_u.is_empty() {
        return;
    }

    // Optional O(1) 4 KiB coarse bucket table over anchors[0..a_star]
    let n_blocks = a_star;
    let buckets: Vec<u32> = if use_buckets {
        let nb = (b_pos >> 12) + 2;
        let mut bk = vec![0u32; nb];
        let mut ai = 0usize;
        for b in 0..nb {
            let pos = (b as u32) << 12;
            while ai + 1 < n_blocks && anchors[ai + 1].out_pos <= pos {
                ai += 1;
            }
            bk[b] = ai as u32;
        }
        bk
    } else {
        Vec::new()
    };

    let k_tail = uniq_u.len();
    let mut val = vec![0u16; k_tail];
    let mut merge_order: Vec<(u16, u16)> = Vec::new();
    // Pack (vpos: u32, id: u16) into a single u64: ((vpos as u64) << 16) | id as u64!
    let mut heap: BinaryHeap<u64> = BinaryHeap::with_capacity(k_tail);
    for (id, &u) in uniq_u.iter().enumerate() {
        let vpos = (b_pos + u as usize) as u64;
        heap.push((vpos << 16) | (id as u64));
    }

    while let Some(&top) = heap.peek() {
        let top_vpos = (top >> 16) as u32;
        if (top_vpos as usize) < WINDOW {
            while let Some(x) = heap.pop() {
                let vp = (x >> 16) as u16;
                let id = (x & 0xFFFF) as usize;
                val[id] = SYM_BASE | vp;
            }
            break;
        }

        let top_cpos = top_vpos - WINDOW as u32;
        let blk_idx = if use_buckets {
            let mut idx = buckets[(top_cpos >> 12) as usize] as usize;
            while idx + 1 < n_blocks && anchors[idx + 1].out_pos <= top_cpos {
                idx += 1;
            }
            idx
        } else {
            anchors[..n_blocks]
                .partition_point(|a| a.out_pos <= top_cpos)
                .saturating_sub(1)
        };
        let blk_start_cpos = anchors[blk_idx].out_pos;
        let blk_start_vpos_key = ((blk_start_cpos + WINDOW as u32) as u64) << 16;
        let cmd_lo = anchors[blk_idx].cmd_idx as usize;
        let cmd_hi = anchors[blk_idx + 1].cmd_idx as usize;
        let mut cur_cpos = anchors[blk_idx + 1].out_pos;
        let mut cur_lp = anchors[blk_idx + 1].lit_pos as usize;

        for ci in (cmd_lo..cmd_hi).rev() {
            match heap.peek() {
                None => break,
                Some(&x) if x < blk_start_vpos_key => break,
                _ => {}
            }
            let cmd = cmds[ci];
            if cmd < LIT_ONLY_TAG {
                let lr = cmd >> 23;
                let len = ((cmd >> 15) & 0xFF) + 3;
                let dist = (cmd & 0x7FFF) + 1;
                let match_start = cur_cpos - len;
                let lit_start = match_start - lr;
                cur_lp -= lr as usize;

                let ms_key = ((match_start + WINDOW as u32) as u64) << 16;
                while let Some(&x) = heap.peek() {
                    if x < ms_key {
                        break;
                    }
                    heap.pop();
                    let vp = (x >> 16) as u32;
                    let rep_id = (x & 0xFFFF) as u16;
                    while let Some(&x2) = heap.peek() {
                        if (x2 >> 16) as u32 == vp {
                            heap.pop();
                            merge_order.push(((x2 & 0xFFFF) as u16, rep_id));
                        } else {
                            break;
                        }
                    }
                    let cp = vp - WINDOW as u32;
                    let v_ms = match_start + WINDOW as u32;
                    let off = cp - match_start;
                    let rem = if off < dist { off } else { off % dist };
                    let src_vpos = v_ms - dist + rem;
                    if (src_vpos as usize) < WINDOW {
                        val[rep_id as usize] = SYM_BASE | (src_vpos as u16);
                    } else {
                        heap.push(((src_vpos as u64) << 16) | (rep_id as u64));
                    }
                }
                if lr > 0 {
                    let ls_key = ((lit_start + WINDOW as u32) as u64) << 16;
                    while let Some(&x) = heap.peek() {
                        if x < ls_key {
                            break;
                        }
                        heap.pop();
                        let vp = (x >> 16) as u32;
                        let id = (x & 0xFFFF) as usize;
                        let cp = vp - WINDOW as u32;
                        val[id] = lits[cur_lp + (cp - lit_start) as usize] as u16;
                    }
                }
                cur_cpos = lit_start;
            } else {
                let n = cmd & MAX_LIT_ONLY;
                let start_cpos = cur_cpos - n;
                cur_lp -= n as usize;
                let sc_key = ((start_cpos + WINDOW as u32) as u64) << 16;
                while let Some(&x) = heap.peek() {
                    if x < sc_key {
                        break;
                    }
                    heap.pop();
                    let vp = (x >> 16) as u32;
                    let id = (x & 0xFFFF) as usize;
                    let cp = vp - WINDOW as u32;
                    val[id] = lits[cur_lp + (cp - start_cpos) as usize] as u16;
                }
                cur_cpos = start_cpos;
            }
        }
    }

    for &(child, rep) in merge_order.iter().rev() {
        val[child as usize] = val[rep as usize];
    }
    let mut u_to_val = [0u16; WINDOW];
    for (id, &u) in uniq_u.iter().enumerate() {
        u_to_val[u as usize] = val[id];
    }
    for slot in phi.iter_mut() {
        if *slot & SYM_BASE != 0 {
            *slot = u_to_val[(*slot & 0x7FFF) as usize];
        }
    }
}

/// Adaptive TailPhi with Pre-Stage-3 `K_tail` Gate + Mid-Stage-3 Hop-Budget Bailout:
///   - Runs Stage 2 `TailRing` on last `tail_target` bytes -> `phi_tail` + `K_tail`
///   - If `K_tail == 0`: DONE!
///   - If `K_tail <= k_max`: runs Stage 3 backward max-heap with hop budget `hop_budget = b_pos / 200`
///   - If `K_tail > k_max` OR hop budget exceeded: runs forward `RingLinear` on `cmds[0..start_cmd]`
///     and composes `phi = phi_tail ∘ phi_prefix` (exact by `WindowMap.comp`)!
#[inline(never)]
fn run_tail_phi_adaptive(
    lits: &[u8],
    cmds: &[u32],
    anchors: &[Anchor],
    total_out: usize,
    tail_target: usize,
    k_max: usize,
    ring: &mut [u16],
    phi: &mut [u16; WINDOW],
) -> bool {
    let a_star = if total_out <= tail_target + WINDOW {
        0usize
    } else {
        let target = (total_out - tail_target) as u32;
        let n = anchors.len() - 1;
        let idx = anchors[..n].partition_point(|a| a.out_pos <= target).saturating_sub(1);
        if (anchors[idx].out_pos as usize) < WINDOW { 0 } else { idx }
    };
    let b_pos = anchors[a_star].out_pos as usize;
    let start_cmd = anchors[a_star].cmd_idx as usize;
    let start_lp = anchors[a_star].lit_pos as usize;

    run_ring_u16(lits, cmds, start_cmd, start_lp, ring, WINDOW + 32_768, phi);
    if b_pos == 0 {
        return false;
    }

    let mut seen = [false; WINDOW];
    let mut uniq_u: Vec<u16> = Vec::with_capacity(k_max + 1);
    let mut bail = false;
    for &v in phi.iter() {
        if v & SYM_BASE != 0 {
            let u = v & 0x7FFF;
            if !seen[u as usize] {
                if uniq_u.len() >= k_max {
                    bail = true;
                    break;
                }
                seen[u as usize] = true;
                uniq_u.push(u);
            }
        }
    }
    if uniq_u.is_empty() && !bail {
        return false;
    }

    if !bail {
        // Attempt Stage 3 with command-scaled hop budget = start_cmd / 6 (ring_384k costs ~75-90 Ir/cmd,
        // while Stage 3 costs ~250-300 Ir/hop -> break-even is ~0.30 * start_cmd; budget = start_cmd / 6 caps S3 at ~50% of ring_384k!)
        let hop_budget = (start_cmd / 6).max(4096);
        let n_blocks = a_star;
        let nb = (b_pos >> 12) + 2;
        let mut buckets = vec![0u32; nb];
        let mut ai = 0usize;
        for b in 0..nb {
            let pos = (b as u32) << 12;
            while ai + 1 < n_blocks && anchors[ai + 1].out_pos <= pos {
                ai += 1;
            }
            buckets[b] = ai as u32;
        }
        let k_tail = uniq_u.len();
        let mut val = vec![0u16; k_tail];
        let mut merge_order: Vec<(u16, u16)> = Vec::new();
        let mut heap: BinaryHeap<u64> = BinaryHeap::with_capacity(k_tail);
        for (id, &u) in uniq_u.iter().enumerate() {
            heap.push((((b_pos + u as usize) as u64) << 16) | (id as u64));
        }
        let mut hops = 0usize;
        's3: while let Some(&top) = heap.peek() {
            let top_vpos = (top >> 16) as u32;
            if (top_vpos as usize) < WINDOW {
                while let Some(x) = heap.pop() {
                    val[(x & 0xFFFF) as usize] = SYM_BASE | ((x >> 16) as u16);
                }
                break;
            }
            let top_cpos = top_vpos - WINDOW as u32;
            let mut blk_idx = buckets[(top_cpos >> 12) as usize] as usize;
            while blk_idx + 1 < n_blocks && anchors[blk_idx + 1].out_pos <= top_cpos {
                blk_idx += 1;
            }
            let blk_start_cpos = anchors[blk_idx].out_pos;
            let blk_start_vpos_key = ((blk_start_cpos + WINDOW as u32) as u64) << 16;
            let cmd_lo = anchors[blk_idx].cmd_idx as usize;
            let cmd_hi = anchors[blk_idx + 1].cmd_idx as usize;
            let mut cur_cpos = anchors[blk_idx + 1].out_pos;
            let mut cur_lp = anchors[blk_idx + 1].lit_pos as usize;

            for ci in (cmd_lo..cmd_hi).rev() {
                match heap.peek() {
                    None => break,
                    Some(&x) if x < blk_start_vpos_key => break,
                    _ => {}
                }
                let cmd = cmds[ci];
                if cmd < LIT_ONLY_TAG {
                    let lr = cmd >> 23;
                    let len = ((cmd >> 15) & 0xFF) + 3;
                    let dist = (cmd & 0x7FFF) + 1;
                    let match_start = cur_cpos - len;
                    let lit_start = match_start - lr;
                    cur_lp -= lr as usize;

                    let ms_key = ((match_start + WINDOW as u32) as u64) << 16;
                    while let Some(&x) = heap.peek() {
                        if x < ms_key { break; }
                        heap.pop();
                        let vp = (x >> 16) as u32;
                        let rep_id = (x & 0xFFFF) as u16;
                        while let Some(&x2) = heap.peek() {
                            if (x2 >> 16) as u32 == vp {
                                heap.pop();
                                merge_order.push(((x2 & 0xFFFF) as u16, rep_id));
                            } else { break; }
                        }
                        hops += 1;
                        if hops > hop_budget {
                            bail = true;
                            break 's3;
                        }
                        let cp = vp - WINDOW as u32;
                        let v_ms = match_start + WINDOW as u32;
                        let off = cp - match_start;
                        let rem = if off < dist { off } else { off % dist };
                        let src_vpos = v_ms - dist + rem;
                        if (src_vpos as usize) < WINDOW {
                            val[rep_id as usize] = SYM_BASE | (src_vpos as u16);
                        } else {
                            heap.push(((src_vpos as u64) << 16) | (rep_id as u64));
                        }
                    }
                    if lr > 0 {
                        let ls_key = ((lit_start + WINDOW as u32) as u64) << 16;
                        while let Some(&x) = heap.peek() {
                            if x < ls_key { break; }
                            heap.pop();
                            let vp = (x >> 16) as u32;
                            let id = (x & 0xFFFF) as usize;
                            let cp = vp - WINDOW as u32;
                            val[id] = lits[cur_lp + (cp - lit_start) as usize] as u16;
                        }
                    }
                    cur_cpos = lit_start;
                } else {
                    let n = cmd & MAX_LIT_ONLY;
                    let start_cpos = cur_cpos - n;
                    cur_lp -= n as usize;
                    let sc_key = ((start_cpos + WINDOW as u32) as u64) << 16;
                    while let Some(&x) = heap.peek() {
                        if x < sc_key { break; }
                        heap.pop();
                        let vp = (x >> 16) as u32;
                        let id = (x & 0xFFFF) as usize;
                        let cp = vp - WINDOW as u32;
                        val[id] = lits[cur_lp + (cp - start_cpos) as usize] as u16;
                    }
                    cur_cpos = start_cpos;
                }
            }
        }
        if !bail {
            for &(child, rep) in merge_order.iter().rev() {
                val[child as usize] = val[rep as usize];
            }
            let mut u_to_val = [0u16; WINDOW];
            for (id, &u) in uniq_u.iter().enumerate() {
                u_to_val[u as usize] = val[id];
            }
            for slot in phi.iter_mut() {
                if *slot & SYM_BASE != 0 {
                    *slot = u_to_val[(*slot & 0x7FFF) as usize];
                }
            }
            return false;
        }
    }

    // Bailout path: run forward RingLinear on cmds[0..start_cmd] and compose `phi = phi_tail ∘ phi_prefix`!
    let mut phi_prefix = [0u16; WINDOW];
    run_ring_u16(lits, &cmds[..start_cmd], 0, 0, ring, ring.len() - 4096, &mut phi_prefix);
    for slot in phi.iter_mut() {
        if *slot & SYM_BASE != 0 {
            *slot = phi_prefix[(*slot & 0x7FFF) as usize];
        }
    }
    true
}

// --- Minimal DEFLATE decoder ONLY for the `dump` subcommand (never called during CG probe!) ---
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
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

struct BitReader<'a> { data: &'a [u8], bitpos: usize }
impl<'a> BitReader<'a> {
    fn read_bits(&mut self, n: u32) -> u32 {
        let mut v = 0u32;
        for i in 0..n {
            let bp = self.bitpos + i as usize;
            v |= (((self.data[bp >> 3] >> (bp & 7)) & 1) as u32) << i;
        }
        self.bitpos += n as usize;
        v
    }
    fn align(&mut self) { let r = self.bitpos & 7; if r != 0 { self.bitpos += 8 - r; } }
}
struct Huff { lut: Vec<u32>, max_b: u32 }
impl Huff {
    fn build(lens: &[u8]) -> Self {
        let mut bl = [0u32; 16]; let mut mb = 0u32;
        for &l in lens { if l > 0 { bl[l as usize] += 1; mb = mb.max(l as u32); } }
        if mb == 0 { return Self { lut: vec![0; 2], max_b: 1 }; }
        let mut nc = [0u32; 16]; let mut c = 0u32;
        for b in 1..=15 { c = (c + bl[b - 1]) << 1; nc[b] = c; }
        let sz = 1usize << mb; let mut lut = vec![0u32; sz];
        for (s, &len) in lens.iter().enumerate() {
            if len == 0 { continue; }
            let l = len as u32; let code = nc[l as usize]; nc[l as usize] += 1;
            let rev = code.reverse_bits() >> (32 - l); let step = 1usize << l;
            let e = ((s as u32) << 5) | l; let mut idx = rev as usize;
            while idx < sz { lut[idx] = e; idx += step; }
        }
        Self { lut, max_b: mb }
    }
    fn dec(&self, br: &mut BitReader<'_>) -> u32 {
        let avail = (br.data.len() * 8 - br.bitpos).min(self.max_b as usize);
        let mut bits = 0u32;
        for i in 0..avail {
            let bp = br.bitpos + i;
            bits |= (((br.data[bp >> 3] >> (bp & 7)) & 1) as u32) << i;
        }
        let e = self.lut[bits as usize];
        br.bitpos += (e & 31) as usize;
        e >> 5
    }
}

fn dump_chunks(gz_path: &str, chunk_kib: usize, out_path: &str) {
    let data = fs::read(gz_path).unwrap();
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 { let xl = u16::from_le_bytes([data[pos], data[pos+1]]) as usize; pos += 2 + xl; }
    if flg & 8 != 0 { while data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 16 != 0 { while data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 2 != 0 { pos += 2; }

    let mut br = BitReader { data: &data, bitpos: pos * 8 };
    let fixed_lt = { let mut l = [0u8; 288]; for i in 0..=143 { l[i]=8; } for i in 144..=255 { l[i]=9; } for i in 256..=279 { l[i]=7; } for i in 280..=287 { l[i]=8; } Huff::build(&l) };
    let fixed_dt = Huff::build(&[5u8; 32]);
    let mut blocks: Vec<(usize, Vec<u8>, Vec<u32>, usize)> = Vec::new();
    loop {
        let sbp = br.bitpos;
        let bf = br.read_bits(1);
        let bt = br.read_bits(2);
        let mut lits = Vec::new(); let mut cmds = Vec::new(); let mut lr = 0u32; let mut ol = 0usize;
        if bt == 0 {
            br.align();
            let len = br.read_bits(16) as usize; let _ = br.read_bits(16);
            let idx = br.bitpos >> 3;
            lits.extend_from_slice(&data[idx..idx + len]);
            br.bitpos += len * 8;
            lr += len as u32; ol += len;
        } else {
            let (lt_o, dt_o);
            let (lt, dt) = if bt == 1 { (&fixed_lt, &fixed_dt) } else {
                let hl = br.read_bits(5) as usize + 257; let hd = br.read_bits(5) as usize + 1; let hc = br.read_bits(4) as usize + 4;
                let mut cl = [0u8; 19]; for i in 0..hc { cl[CL_ORDER[i]] = br.read_bits(3) as u8; }
                let clt = Huff::build(&cl);
                let mut lens = Vec::with_capacity(hl + hd);
                while lens.len() < hl + hd {
                    let s = clt.dec(&mut br);
                    match s {
                        0..=15 => lens.push(s as u8),
                        16 => { let p = *lens.last().unwrap(); let r = br.read_bits(2) as usize + 3; for _ in 0..r { lens.push(p); } }
                        17 => { let r = br.read_bits(3) as usize + 3; for _ in 0..r { lens.push(0); } }
                        _ => { let r = br.read_bits(7) as usize + 11; for _ in 0..r { lens.push(0); } }
                    }
                }
                lt_o = Huff::build(&lens[..hl]); dt_o = Huff::build(&lens[hl..hl+hd]); (&lt_o, &dt_o)
            };
            loop {
                let s = lt.dec(&mut br);
                if s < 256 { lits.push(s as u8); lr += 1; ol += 1; }
                else if s == 256 { break; }
                else {
                    let li = (s - 257) as usize;
                    let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32) as usize;
                    let ds = dt.dec(&mut br) as usize;
                    let dist = DIST_BASE[ds] as usize + br.read_bits(DIST_EXTRA[ds] as u32) as usize;
                    while lr > MAX_LIT_RUN { let c = lr.min(MAX_LIT_ONLY); cmds.push(LIT_ONLY_TAG | c); lr -= c; }
                    cmds.push((lr << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
                    lr = 0; ol += len;
                }
            }
        }
        while lr > 0 { let c = lr.min(MAX_LIT_ONLY); cmds.push(LIT_ONLY_TAG | c); lr -= c; }
        blocks.push((sbp, lits, cmds, ol));
        if bf != 0 { break; }
    }

    let chunk_bits = chunk_kib * 1024 * 8;
    let mut starts = vec![0usize];
    let mut tgt = pos * 8 + chunk_bits;
    for (i, b) in blocks.iter().enumerate().skip(1) {
        if b.0 >= tgt { starts.push(i); tgt = b.0 + chunk_bits; }
    }
    starts.push(blocks.len());
    let n_chunks = starts.len() - 1;

    let mut out_bytes = Vec::new();
    let spec_n = (n_chunks - 1) as u32;
    out_bytes.extend_from_slice(&spec_n.to_le_bytes());
    let mut ring = vec![0u16; WINDOW + 65536 + 512];
    let mut phi = [0u16; WINDOW];
    for c in 1..n_chunks {
        let mut lits = Vec::new();
        let mut cmds = Vec::new();
        let mut ol = 0usize;
        for bi in starts[c]..starts[c + 1] {
            lits.extend_from_slice(&blocks[bi].1);
            cmds.extend_from_slice(&blocks[bi].2);
            ol += blocks[bi].3;
        }
        run_ring_u16(&lits, &cmds, 0, 0, &mut ring, WINDOW + 65536, &mut phi);
        out_bytes.extend_from_slice(&(ol as u32).to_le_bytes());
        out_bytes.extend_from_slice(&(lits.len() as u32).to_le_bytes());
        out_bytes.extend_from_slice(&(cmds.len() as u32).to_le_bytes());
        out_bytes.extend_from_slice(&lits);
        for &cmd in &cmds { out_bytes.extend_from_slice(&cmd.to_le_bytes()); }
        for &v in &phi { out_bytes.extend_from_slice(&v.to_le_bytes()); }
    }
    fs::write(out_path, &out_bytes).unwrap();
    eprintln!("dumped {} spec chunks to {} ({} bytes)", spec_n, out_path, out_bytes.len());
}

fn load_dump(path: &str) -> Vec<ChunkDump> {
    let data = fs::read(path).unwrap();
    let mut p = 0usize;
    let n = u32::from_le_bytes(data[p..p+4].try_into().unwrap()) as usize; p += 4;
    let mut res = Vec::with_capacity(n);
    for _ in 0..n {
        let out_len = u32::from_le_bytes(data[p..p+4].try_into().unwrap()) as usize; p += 4;
        let lits_len = u32::from_le_bytes(data[p..p+4].try_into().unwrap()) as usize; p += 4;
        let cmds_len = u32::from_le_bytes(data[p..p+4].try_into().unwrap()) as usize; p += 4;
        let lits = data[p..p+lits_len].to_vec(); p += lits_len;
        let mut cmds = Vec::with_capacity(cmds_len);
        for _ in 0..cmds_len {
            cmds.push(u32::from_le_bytes(data[p..p+4].try_into().unwrap())); p += 4;
        }
        let mut ref_phi = [0u16; WINDOW];
        for i in 0..WINDOW {
            ref_phi[i] = u16::from_le_bytes(data[p..p+2].try_into().unwrap()); p += 2;
        }
        res.push(ChunkDump { lits, cmds, out_len, ref_phi });
    }
    res
}

fn make_ghost_buf(len: usize, ghost_pct: u32, k: usize) -> (Vec<u8>, [u8; 256], [u8; 64]) {
    let mut buf = vec![0u8; len];
    let mut x = 0x1234_5678_9ABC_DEF0u64;
    for b in buf.iter_mut() {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        let r = (x % 100) as u32;
        if r < ghost_pct {
            // Zipf-like skew among 0..k
            let g = if (x >> 8) & 3 != 0 {
                ((x >> 16) as usize) % (k.min(8))
            } else {
                ((x >> 16) as usize) % k
            };
            *b = 0x80 | (g as u8);
        } else {
            *b = 0x20 + (((x >> 24) as u8) % 95);
        }
    }
    let mut lut = [0u8; 256];
    for i in 0..256 { lut[i] = i as u8; }
    let mut vals = [0u8; 64];
    for i in 0..64 {
        let v = b'a' + (i as u8 % 26);
        vals[i] = v;
        lut[0x80 + i] = v;
    }
    (buf, lut, vals)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: inv3_microprobe <cmd> [args...]");
        std::process::exit(1);
    }
    match args[1].as_str() {
        "dump" => {
            dump_chunks(&args[2], args[3].parse().unwrap(), &args[4]);
        }
        "ghost_cg" => {
            // Isolated single-kernel Cachegrind probe on 8 MiB buffer!
            let mode = args[2].as_str();
            let ghost_pct: u32 = args[3].parse().unwrap();
            let k: usize = args[4].parse().unwrap();
            const N: usize = 8 * 1024 * 1024;
            let (mut buf, lut, vals64) = make_ghost_buf(N, ghost_pct, k);
            let mut dst = vec![0u8; N];
            let vals4: [u8; 4] = vals64[..4].try_into().unwrap();
            let vals8: [u8; 8] = vals64[..8].try_into().unwrap();
            let vals16: [u8; 16] = vals64[..16].try_into().unwrap();
            let vals32: [u8; 32] = vals64[..32].try_into().unwrap();
            match mode {
                "noop" => { black_box(&buf); black_box(&dst); }
                "lut256_inplace" => g_lut256_inplace(&mut buf, &lut),
                "lut256_copy" => g_lut256_copy(&buf, &mut dst, &lut),
                "swar8_inplace" => g_swar8_lut256_inplace(&mut buf, &lut),
                "k4_cmp_inplace" => g_k4_cmp_inplace(&mut buf, &vals4),
                "k8_cmp_inplace" => g_k8_cmp_inplace(&mut buf, &vals8),
                "k16_cmp_inplace" => g_k16_cmp_inplace(&mut buf, &vals16),
                "k16_lut_inplace" => g_k16_lut_inplace(&mut buf, &vals16),
                "k16_mux_inplace" => g_k16_mux_inplace(&mut buf, &vals16),
                "k32_cmp_inplace" => g_k32_cmp_inplace(&mut buf, &vals32),
                "k32_lut_inplace" => g_k32_lut_inplace(&mut buf, &vals32),
                "k64_lut_inplace" => g_k64_lut_inplace(&mut buf, &vals64),
                "k16_cmp_copy" => g_k16_cmp_copy(&buf, &mut dst, &vals16),
                "k16_mux_copy" => g_k16_mux_copy(&buf, &mut dst, &vals16),
                "tiered_inplace" => g_tiered_inplace(&mut buf, &lut, &vals16),
                "collapse_scan_100" => {
                    let mut win = [0u16; WINDOW];
                    for i in 0..WINDOW {
                        win[i] = if i % 4 == 0 { SYM_BASE | ((i % 48) as u16) } else { b'x' as u16 };
                    }
                    let blk_lits = [0xFFFF_FFFF_FFFF_FFFFu64, 0xFFFF_FFFF_FFFF_FFFF, 0, 0];
                    let mut w8 = [0u8; WINDOW];
                    let mut acc = 0usize;
                    for _ in 0..100 {
                        acc += g_try_collapse_u16(black_box(&win), black_box(&blk_lits), &mut w8);
                    }
                    black_box(acc);
                    black_box(&w8);
                }
                "collapse_bitset_hit_100" => {
                    let mut win = [0u16; WINDOW];
                    for i in 0..WINDOW {
                        win[i] = if i % 4 == 0 { SYM_BASE | ((i % 48) as u16) } else { b'x' as u16 };
                    }
                    let blk_lits = [0xFFFF_FFFF_FFFF_FFFFu64, 0xFFFF_FFFF_FFFF_FFFF, 0, 0];
                    let mut w8 = [0u8; WINDOW];
                    let mut acc = 0usize;
                    for _ in 0..100 {
                        acc += g_try_collapse_u16_bitset(black_box(&win), black_box(&blk_lits), &mut w8);
                    }
                    black_box(acc);
                    black_box(&w8);
                }
                "collapse_bitset_miss_100" => {
                    let mut win = [0u16; WINDOW];
                    for i in 0..WINDOW {
                        win[i] = if i % 2 == 0 { SYM_BASE | ((i % 2000) as u16) } else { b'x' as u16 };
                    }
                    let blk_lits = [0xFFFF_FFFF_FFFF_FFFFu64, 0xFFFF_FFFF_FFFF_FFFF, 0, 0];
                    let mut w8 = [0u8; WINDOW];
                    let mut acc = 0usize;
                    for _ in 0..100 {
                        acc = acc.wrapping_add(g_try_collapse_u16_bitset(black_box(&win), black_box(&blk_lits), &mut w8));
                    }
                    black_box(acc);
                    black_box(&w8);
                }
                _ => panic!("unknown ghost mode"),
            }
            black_box(&buf);
            black_box(&dst);
        }
        "ghost_bench" => {
            const N: usize = 8 * 1024 * 1024;
            let iters = 20;
            for &(ghost_pct, k) in &[(27u32, 8usize), (27, 16), (27, 32), (27, 64), (14, 32)] {
                let (orig, lut, vals64) = make_ghost_buf(N, ghost_pct, k);
                let mut expected = orig.clone();
                g_lut256_inplace(&mut expected, &lut);
                let vals8: [u8; 8] = vals64[..8].try_into().unwrap();
                let vals16: [u8; 16] = vals64[..16].try_into().unwrap();
                let vals32: [u8; 32] = vals64[..32].try_into().unwrap();
                println!("=== GHOST NATIVE BENCH (N=8MiB, ghost_pct={}%, K={}) ===", ghost_pct, k);
                let mut run = |name: &str, mut f: Box<dyn FnMut(&mut [u8], &mut [u8])>, is_copy: bool| {
                    let mut buf = orig.clone();
                    let mut dst = vec![0u8; N];
                    f(&mut buf, &mut dst);
                    if is_copy { assert_eq!(dst, expected, "{} mismatch", name); }
                    else { assert_eq!(buf, expected, "{} mismatch", name); }
                    let mut best_ns = u128::MAX;
                    for _ in 0..iters {
                        buf.copy_from_slice(&orig);
                        let t0 = Instant::now();
                        f(&mut buf, &mut dst);
                        let dt = t0.elapsed().as_nanos();
                        best_ns = best_ns.min(dt);
                        black_box(&buf); black_box(&dst);
                    }
                    let ns_b = best_ns as f64 / N as f64;
                    let gbs = (N as f64) / (best_ns as f64);
                    println!("  {:18}: {:.3} ns/B ({:.2} GB/s)", name, ns_b, gbs);
                };
                run("lut256_inplace", Box::new(|b, _| g_lut256_inplace(b, &lut)), false);
                run("lut256_copy", Box::new(|b, d| g_lut256_copy(b, d, &lut)), true);
                run("swar8_inplace", Box::new(|b, _| g_swar8_lut256_inplace(b, &lut)), false);
                if k <= 8 {
                    run("k8_cmp_inplace", Box::new(|b, _| g_k8_cmp_inplace(b, &vals8)), false);
                }
                if k <= 16 {
                    run("k16_cmp_inplace", Box::new(|b, _| g_k16_cmp_inplace(b, &vals16)), false);
                    run("k16_lut_inplace", Box::new(|b, _| g_k16_lut_inplace(b, &vals16)), false);
                    run("k16_mux_inplace", Box::new(|b, _| g_k16_mux_inplace(b, &vals16)), false);
                    run("k16_cmp_copy", Box::new(|b, d| g_k16_cmp_copy(b, d, &vals16)), true);
                    run("k16_mux_copy", Box::new(|b, d| g_k16_mux_copy(b, d, &vals16)), true);
                }
                if k <= 32 {
                    run("k32_cmp_inplace", Box::new(|b, _| g_k32_cmp_inplace(b, &vals32)), false);
                    run("k32_lut_inplace", Box::new(|b, _| g_k32_lut_inplace(b, &vals32)), false);
                }
                if k <= 64 {
                    run("k64_lut_inplace", Box::new(|b, _| g_k64_lut_inplace(b, &vals64)), false);
                }
                run("tiered_inplace", Box::new(|b, _| g_tiered_inplace(b, &lut, &vals16)), false);
            }
        }
        "phi_cg" => {
            let mode = args[2].as_str();
            let chunks = load_dump(&args[3]);
            let stride: usize = if args.len() > 4 { args[4].parse().unwrap() } else { 16 };
            let anchors_all: Vec<Vec<Anchor>> = chunks.iter().map(|c| build_anchors(c.lits.len(), &c.cmds, stride)).collect();
            let mut ring384 = vec![0u16; 196_608 + 4096];
            let mut ring192 = vec![0u16; 98_304 + 4096];
            let mut phi = [0u16; WINDOW];
            match mode {
                "noop" => { black_box(&chunks); black_box(&anchors_all); }
                "ring_384k" => {
                    for c in &chunks {
                        run_ring_u16(&c.lits, &c.cmds, 0, 0, &mut ring384, 196_608 - 322, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "ring_192k" => {
                    for c in &chunks {
                        run_ring_u16(&c.lits, &c.cmds, 0, 0, &mut ring192, 98_304 - 322, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "tp_128k_bsearch" => {
                    for (c, a) in chunks.iter().zip(&anchors_all) {
                        run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 128 * 1024, false, &mut ring192, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "tp_128k_bucket" => {
                    for (c, a) in chunks.iter().zip(&anchors_all) {
                        run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 128 * 1024, true, &mut ring192, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "tp_256k_bsearch" => {
                    for (c, a) in chunks.iter().zip(&anchors_all) {
                        run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 256 * 1024, false, &mut ring192, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "tp_256k_bucket" => {
                    for (c, a) in chunks.iter().zip(&anchors_all) {
                        run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 256 * 1024, true, &mut ring192, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "tp_adaptive_128k" => {
                    for (c, a) in chunks.iter().zip(&anchors_all) {
                        run_tail_phi_adaptive(&c.lits, &c.cmds, a, c.out_len, 128 * 1024, 320, &mut ring384, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                "tp_adaptive_256k" => {
                    for (c, a) in chunks.iter().zip(&anchors_all) {
                        run_tail_phi_adaptive(&c.lits, &c.cmds, a, c.out_len, 256 * 1024, 320, &mut ring384, &mut phi);
                        assert_eq!(phi, c.ref_phi);
                    }
                }
                _ => panic!("unknown phi mode"),
            }
            black_box(&phi);
        }
        "phi_bench" => {
            let chunks = load_dump(&args[2]);
            let tot_bytes: usize = chunks.iter().map(|c| c.out_len).sum();
            let a16: Vec<Vec<Anchor>> = chunks.iter().map(|c| build_anchors(c.lits.len(), &c.cmds, 16)).collect();
            let a32: Vec<Vec<Anchor>> = chunks.iter().map(|c| build_anchors(c.lits.len(), &c.cmds, 32)).collect();
            let mut ring384 = vec![0u16; 196_608 + 4096];
            let mut ring192 = vec![0u16; 98_304 + 4096];
            let mut phi = [0u16; WINDOW];
            println!("=== PHI NATIVE BENCH ({}, {} chunks, {} B) ===", args[2], chunks.len(), tot_bytes);
            let iters = 15;
            let mut run = |name: &str, ring: &mut [u16], mut f: Box<dyn FnMut(&mut [u16], &mut [u16; WINDOW])>| {
                let mut best_ns = u128::MAX;
                for _ in 0..iters {
                    let t0 = Instant::now();
                    f(ring, &mut phi);
                    let dt = t0.elapsed().as_nanos();
                    best_ns = best_ns.min(dt);
                    black_box(&phi);
                }
                println!("  {:22}: {:.3} ms ({:.3} ns/B, {:.2} GB/s)",
                    name, best_ns as f64 / 1e6, best_ns as f64 / tot_bytes as f64, tot_bytes as f64 / best_ns as f64);
            };
            run("ring_384k", &mut ring384, Box::new(|r, p| {
                for c in &chunks { run_ring_u16(&c.lits, &c.cmds, 0, 0, r, 196_608 - 322, p); }
            }));
            run("ring_192k", &mut ring192, Box::new(|r, p| {
                for c in &chunks { run_ring_u16(&c.lits, &c.cmds, 0, 0, r, 98_304 - 322, p); }
            }));
            run("tp_128k_s16_bsearch", &mut ring192, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a16) { run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 128*1024, false, r, p); }
            }));
            run("tp_128k_s16_bucket", &mut ring192, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a16) { run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 128*1024, true, r, p); }
            }));
            run("tp_128k_s32_bucket", &mut ring192, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a32) { run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 128*1024, true, r, p); }
            }));
            run("tp_256k_s16_bsearch", &mut ring192, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a16) { run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 256*1024, false, r, p); }
            }));
            run("tp_256k_s16_bucket", &mut ring192, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a16) { run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 256*1024, true, r, p); }
            }));
            run("tp_256k_s32_bucket", &mut ring192, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a32) { run_tail_phi(&c.lits, &c.cmds, a, c.out_len, 256*1024, true, r, p); }
            }));
            run("tp_adaptive_128k_s16", &mut ring384, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a16) { run_tail_phi_adaptive(&c.lits, &c.cmds, a, c.out_len, 128*1024, 320, r, p); }
            }));
            run("tp_adaptive_256k_s16", &mut ring384, Box::new(|r, p| {
                for (c, a) in chunks.iter().zip(&a16) { run_tail_phi_adaptive(&c.lits, &c.cmds, a, c.out_len, 256*1024, 320, r, p); }
            }));
            let mut bails = 0usize;
            for (c, a) in chunks.iter().zip(&a16) {
                if run_tail_phi_adaptive(&c.lits, &c.cmds, a, c.out_len, 128*1024, 320, &mut ring384, &mut phi) {
                    bails += 1;
                }
            }
            println!("  [adaptive_128k bails: {}/{}]", bails, chunks.len());
            let mut bails2 = 0usize;
            for (c, a) in chunks.iter().zip(&a16) {
                if run_tail_phi_adaptive(&c.lits, &c.cmds, a, c.out_len, 256*1024, 320, &mut ring384, &mut phi) {
                    bails2 += 1;
                }
            }
            println!("  [adaptive_256k bails: {}/{}]", bails2, chunks.len());
        }
        _ => panic!("unknown command"),
    }
}
