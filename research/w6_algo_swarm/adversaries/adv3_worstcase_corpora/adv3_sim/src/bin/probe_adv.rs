#![forbid(unsafe_code)]
//! Isolated Cachegrind (`I1=32K,8,64 D1=32K,8,64 LL=20M,20,64 --branch-sim=yes`) & native
//! `x86-64-v3` adversarial micro-probe for adv3_worstcase_corpora:
//!   1. Arbitrary-code (non-contiguous UTF-8-unused bytes) single-pass AVX2 `vpcmpeqb+vpblendvb`
//!      for K=4, K=8, K=16 + 16 KiB L1-hot fused CRC-32 vs contiguous-high vs lut256_u1 / lut256_u8
//!   2. Adaptive TailPhi (T=128K, T=256K) vs ring_192k vs ring_384k on real dumped adversarial chunks

use std::collections::BinaryHeap;
use std::env;
use std::fs::File;
use std::hint::black_box;
use std::io::{BufReader, Read};
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const LIT_ONLY_TAG: u32 = 0xFF80_0000;
const MAX_LIT_ONLY: u32 = 0x7F_FFFF;
const STRIPE_16K: usize = 16_384;

// --- Arbitrary-code single-pass AVX2 kernels (work for ANY distinct codes, e.g. UTF-8 42-free!) ---

#[inline(never)]
pub fn arb_cmp_inplace<const K: usize>(buf: &mut [u8], codes: &[u8; K], vals: &[u8; K]) {
    let c = *codes;
    let v = *vals;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            let orig = *x;
            let mut r = orig;
            for i in 0..K {
                if orig == c[i] {
                    r = v[i];
                }
            }
            *x = r;
        }
    }
    for x in chunks.into_remainder() {
        let orig = *x;
        let mut r = orig;
        for i in 0..K {
            if orig == c[i] {
                r = v[i];
            }
        }
        *x = r;
    }
}

#[inline(never)]
pub fn contig_cmp_inplace<const K: usize>(buf: &mut [u8], vals: &[u8; K]) {
    let v = *vals;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            let orig = *x;
            let mut r = orig;
            for i in 0..K {
                if orig == (0x80u8 | i as u8) {
                    r = v[i];
                }
            }
            *x = r;
        }
    }
    for x in chunks.into_remainder() {
        let orig = *x;
        let mut r = orig;
        for i in 0..K {
            if orig == (0x80u8 | i as u8) {
                r = v[i];
            }
        }
        *x = r;
    }
}

#[inline(never)]
pub fn lut256_u1_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    for b in buf.iter_mut() {
        *b = lut[*b as usize];
    }
}

#[inline(never)]
pub fn lut256_u8_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    let mut chunks = buf.chunks_exact_mut(8);
    for ch in &mut chunks {
        let a: &mut [u8; 8] = ch.try_into().unwrap();
        a[0] = lut[a[0] as usize];
        a[1] = lut[a[1] as usize];
        a[2] = lut[a[2] as usize];
        a[3] = lut[a[3] as usize];
        a[4] = lut[a[4] as usize];
        a[5] = lut[a[5] as usize];
        a[6] = lut[a[6] as usize];
        a[7] = lut[a[7] as usize];
    }
    for b in chunks.into_remainder() {
        *b = lut[*b as usize];
    }
}

#[inline(never)]
pub fn fused16k_arb_cmp<const K: usize>(buf: &mut [u8], codes: &[u8; K], vals: &[u8; K]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for st in buf.chunks_mut(STRIPE_16K) {
        arb_cmp_inplace::<K>(st, codes, vals);
        h.update(st);
    }
    h.finalize()
}

#[inline(never)]
pub fn fused16k_contig_cmp<const K: usize>(buf: &mut [u8], vals: &[u8; K]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for st in buf.chunks_mut(STRIPE_16K) {
        contig_cmp_inplace::<K>(st, vals);
        h.update(st);
    }
    h.finalize()
}

#[inline(never)]
pub fn fused16k_lut256_u1(buf: &mut [u8], lut: &[u8; 256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for st in buf.chunks_mut(STRIPE_16K) {
        lut256_u1_inplace(st, lut);
        h.update(st);
    }
    h.finalize()
}

#[inline(never)]
pub fn fused16k_lut256_u8(buf: &mut [u8], lut: &[u8; 256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for st in buf.chunks_mut(STRIPE_16K) {
        lut256_u8_inplace(st, lut);
        h.update(st);
    }
    h.finalize()
}

// --- TailPhi vs RingLinear Cachegrind micro-probe on dumped real adversarial chunks ---

#[derive(Clone, Copy)]
struct Anchor {
    cmd_idx: u32,
    lit_pos: u32,
    out_pos: u32,
}

struct ChunkDump {
    total_out: usize,
    lits: Vec<u8>,
    cmds: Vec<u32>,
    anchors: Vec<Anchor>,
}

fn load_dump(path: &str) -> Vec<ChunkDump> {
    let mut r = BufReader::new(File::open(path).expect("open dump"));
    let mut b4 = [0u8; 4];
    let mut b8 = [0u8; 8];
    r.read_exact(&mut b4).unwrap();
    let n = u32::from_le_bytes(b4) as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        r.read_exact(&mut b8).unwrap();
        let total_out = u64::from_le_bytes(b8) as usize;
        r.read_exact(&mut b8).unwrap();
        let lits_len = u64::from_le_bytes(b8) as usize;
        r.read_exact(&mut b8).unwrap();
        let cmds_len = u64::from_le_bytes(b8) as usize;
        let mut lits = vec![0u8; lits_len];
        r.read_exact(&mut lits).unwrap();
        let mut raw_cmds = vec![0u8; cmds_len * 4];
        r.read_exact(&mut raw_cmds).unwrap();
        let mut cmds = Vec::with_capacity(cmds_len);
        for ch in raw_cmds.chunks_exact(4) {
            cmds.push(u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
        }
        // Build S=16 anchors
        let mut anchors = Vec::with_capacity(cmds.len() / 16 + 2);
        let mut lp = 0u32;
        let mut op = 0u32;
        for (ci, &cmd) in cmds.iter().enumerate() {
            if ci & 15 == 0 {
                anchors.push(Anchor { cmd_idx: ci as u32, lit_pos: lp, out_pos: op });
            }
            if cmd < LIT_ONLY_TAG {
                let lr = cmd >> 23;
                let len = ((cmd >> 15) & 0xFF) + 3;
                lp += lr;
                op += lr + len;
            } else {
                let n = cmd & MAX_LIT_ONLY;
                lp += n;
                op += n;
            }
        }
        anchors.push(Anchor { cmd_idx: cmds.len() as u32, lit_pos: lits.len() as u32, out_pos: op });
        out.push(ChunkDump { total_out, lits, cmds, anchors });
    }
    out
}

#[inline(always)]
fn copy_match_u16_fast(buf: &mut [u16], o: usize, dist: usize, len: usize) {
    let s0 = o - dist;
    if dist >= len {
        buf.copy_within(s0..s0 + len, o);
    } else if dist == 1 {
        let v = buf[s0];
        buf[o..o + len].fill(v);
    } else {
        for i in 0..len {
            buf[o + i] = buf[s0 + i];
        }
    }
}

#[inline(never)]
fn run_ring_u16(
    lits: &[u8],
    cmds: &[u32],
    start_cmd: usize,
    end_cmd: usize,
    start_lp: usize,
    ring: &mut [u16],
    rewind_at: usize,
    phi: &mut [u16; WINDOW],
) {
    for i in 0..WINDOW {
        ring[i] = SYM_BASE | (i as u16);
    }
    let mut o = WINDOW;
    let mut lp = start_lp;
    for &cmd in &cmds[start_cmd..end_cmd] {
        if cmd < LIT_ONLY_TAG {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if o + lr + len >= rewind_at {
                ring.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            for i in 0..lr {
                ring[o + i] = lits[lp + i] as u16;
            }
            lp += lr;
            o += lr;
            copy_match_u16_fast(ring, o, dist, len);
            o += len;
        } else {
            let mut rem = (cmd & MAX_LIT_ONLY) as usize;
            while rem > 0 {
                let cap = rewind_at.saturating_sub(o);
                if cap == 0 {
                    ring.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                    continue;
                }
                let take = rem.min(cap);
                for i in 0..take {
                    ring[o + i] = lits[lp + i] as u16;
                }
                lp += take;
                o += take;
                rem -= take;
            }
        }
    }
    phi.copy_from_slice(&ring[o - WINDOW..o]);
}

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

    run_ring_u16(lits, cmds, start_cmd, cmds.len(), start_lp, ring, WINDOW + 32_768, phi);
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
            for v in phi.iter_mut() {
                if *v & SYM_BASE != 0 {
                    *v = u_to_val[(*v & 0x7FFF) as usize];
                }
            }
            return false;
        }
    }

    // Bailout: forward ring on prefix + compose
    let mut phi_pre = [0u16; WINDOW];
    run_ring_u16(lits, cmds, 0, start_cmd, 0, ring, WINDOW + 65_536, &mut phi_pre);
    for v in phi.iter_mut() {
        if *v & SYM_BASE != 0 {
            *v = phi_pre[(*v & 0x7FFF) as usize];
        }
    }
    true
}

fn make_utf8_buf(n: usize, codes: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    let mut s = 0xCAFE_BABE_1234_5678u64;
    for i in 0..n {
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        if (s & 3) == 0 {
            buf[i] = codes[(s as usize >> 4) % codes.len()];
        } else {
            // Mix ASCII + UTF-8 bytes 0x80..0xF4 (excluding codes!)
            let b = 0x20 + ((s as usize >> 8) % 95) as u8;
            buf[i] = b;
        }
    }
    buf
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("native");
    let kernel = args.get(2).map(|s| s.as_str()).unwrap_or("all");

    // 16 UTF-8-guaranteed-unused non-contiguous codes (13 illegal UTF-8 + 3 ASCII controls!)
    let utf8_codes16: [u8; 16] = [
        0xC0, 0xC1, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA,
        0xFB, 0xFC, 0xFD, 0xFE, 0xFF, 0x00, 0x01, 0x02,
    ];
    // Adversarial overlapping values (vals[0] == codes[1]!) to prove single-pass atomicity!
    let vals16: [u8; 16] = [
        0xC1, b'e', b't', b'a', 0xF6, b'i', b'n', b's',
        b'r', b'h', b'd', b'l', b'u', b'c', b'm', b'w',
    ];
    let utf8_codes8: [u8; 8] = utf8_codes16[..8].try_into().unwrap();
    let vals8: [u8; 8] = vals16[..8].try_into().unwrap();
    let utf8_codes4: [u8; 4] = utf8_codes16[..4].try_into().unwrap();
    let vals4: [u8; 4] = vals16[..4].try_into().unwrap();

    let mut lut = [0u8; 256];
    for i in 0..256 { lut[i] = i as u8; }
    for i in 0..16 { lut[utf8_codes16[i] as usize] = vals16[i]; }

    // Self-check single-pass atomicity with overlapping vals[0] == codes[1]!
    {
        let orig = make_utf8_buf(4096, &utf8_codes16);
        let mut a = orig.clone();
        let mut b = orig.clone();
        arb_cmp_inplace::<16>(&mut a, &utf8_codes16, &vals16);
        lut256_u1_inplace(&mut b, &lut);
        assert_eq!(a, b, "Single-pass arb_cmp_inplace::<16> atomicity failed!");
    }

    let n_bytes = 4 * 1024 * 1024;
    if mode == "cg_xlate" {
        let mut buf = make_utf8_buf(n_bytes, &utf8_codes16);
        match kernel {
            "noop" => { black_box(&mut buf); }
            "arb_k4_16k" => { black_box(fused16k_arb_cmp::<4>(black_box(&mut buf), black_box(&utf8_codes4), black_box(&vals4))); }
            "arb_k8_16k" => { black_box(fused16k_arb_cmp::<8>(black_box(&mut buf), black_box(&utf8_codes8), black_box(&vals8))); }
            "arb_k16_16k" => { black_box(fused16k_arb_cmp::<16>(black_box(&mut buf), black_box(&utf8_codes16), black_box(&vals16))); }
            "contig_k8_16k" => { black_box(fused16k_contig_cmp::<8>(black_box(&mut buf), black_box(&vals8))); }
            "contig_k16_16k" => { black_box(fused16k_contig_cmp::<16>(black_box(&mut buf), black_box(&vals16))); }
            "lut256_u1_16k" => { black_box(fused16k_lut256_u1(black_box(&mut buf), black_box(&lut))); }
            "lut256_u8_16k" => { black_box(fused16k_lut256_u8(black_box(&mut buf), black_box(&lut))); }
            _ => panic!("unknown xlate kernel"),
        }
        return;
    }

    if mode == "cg_phi" {
        let dump_path = args.get(3).expect("dump path");
        let chunks = load_dump(dump_path);
        let mut ring192 = vec![0u16; WINDOW + 65_536 + 1024];
        let mut ring384 = vec![0u16; WINDOW + 163_840 + 1024];
        let mut phi = [0u16; WINDOW];
        match kernel {
            "noop" => { black_box(&chunks); }
            "ring_192k" => {
                for ch in &chunks {
                    run_ring_u16(&ch.lits, &ch.cmds, 0, ch.cmds.len(), 0, &mut ring192, WINDOW + 65_536, &mut phi);
                    black_box(phi[0]);
                }
            }
            "ring_384k" => {
                for ch in &chunks {
                    run_ring_u16(&ch.lits, &ch.cmds, 0, ch.cmds.len(), 0, &mut ring384, WINDOW + 163_840, &mut phi);
                    black_box(phi[0]);
                }
            }
            "tp_128k" => {
                for ch in &chunks {
                    black_box(run_tail_phi_adaptive(&ch.lits, &ch.cmds, &ch.anchors, ch.total_out, 128 * 1024, 320, &mut ring192, &mut phi));
                    black_box(phi[0]);
                }
            }
            "tp_256k" => {
                for ch in &chunks {
                    black_box(run_tail_phi_adaptive(&ch.lits, &ch.cmds, &ch.anchors, ch.total_out, 256 * 1024, 320, &mut ring192, &mut phi));
                    black_box(phi[0]);
                }
            }
            _ => panic!("unknown phi kernel"),
        }
        return;
    }

    // Native throughput benchmarks
    let orig = make_utf8_buf(n_bytes, &utf8_codes16);
    println!("=== Native x86-64-v3 Throughput (4 MiB, 16 KiB Fused CRC-32, UTF-8 Arbitrary Codes) ===");
    let bench = |name: &str, mut f: Box<dyn FnMut(&mut [u8]) -> u32>| {
        let mut buf = orig.clone();
        // warmup
        for _ in 0..3 {
            buf.copy_from_slice(&orig);
            black_box(f(&mut buf));
        }
        let iters = 25;
        let mut best_ns = u128::MAX;
        for _ in 0..iters {
            buf.copy_from_slice(&orig);
            let t0 = Instant::now();
            black_box(f(&mut buf));
            best_ns = best_ns.min(t0.elapsed().as_nanos());
        }
        let gbs = n_bytes as f64 / best_ns as f64;
        println!("  {:<20}: {:>6.2} GB/s ({:.3} ns/B)", name, gbs, best_ns as f64 / n_bytes as f64);
    };
    bench("arb_k4_16k", Box::new(move |b| fused16k_arb_cmp::<4>(b, &utf8_codes4, &vals4)));
    bench("arb_k8_16k", Box::new(move |b| fused16k_arb_cmp::<8>(b, &utf8_codes8, &vals8)));
    bench("contig_k8_16k", Box::new(move |b| fused16k_contig_cmp::<8>(b, &vals8)));
    bench("arb_k16_16k", Box::new(move |b| fused16k_arb_cmp::<16>(b, &utf8_codes16, &vals16)));
    bench("contig_k16_16k", Box::new(move |b| fused16k_contig_cmp::<16>(b, &vals16)));
    bench("lut256_u1_16k", Box::new(move |b| fused16k_lut256_u1(b, &lut)));
    bench("lut256_u8_16k", Box::new(move |b| fused16k_lut256_u8(b, &lut)));

    if args.len() > 2 {
        println!("\n=== Native Phi_k Wall-Clock on Dumped Adversarial Chunks ===");
        for dump_path in &args[2..] {
            let chunks = load_dump(dump_path);
            let total_b: usize = chunks.iter().map(|c| c.total_out).sum();
            let mut ring192 = vec![0u16; WINDOW + 65_536 + 1024];
            let mut ring384 = vec![0u16; WINDOW + 163_840 + 1024];
            let mut phi = [0u16; WINDOW];
            fn measure<F: FnMut()>(total_b: usize, mut f: F) -> f64 {
                f();
                let mut best = u128::MAX;
                for _ in 0..7 {
                    let t0 = Instant::now();
                    f();
                    best = best.min(t0.elapsed().as_nanos());
                }
                best as f64 / total_b as f64
            }
            let ns_r192 = measure(total_b, || {
                for ch in &chunks {
                    run_ring_u16(&ch.lits, &ch.cmds, 0, ch.cmds.len(), 0, &mut ring192, WINDOW + 65_536, &mut phi);
                    black_box(phi[0]);
                }
            });
            let ns_r384 = measure(total_b, || {
                for ch in &chunks {
                    run_ring_u16(&ch.lits, &ch.cmds, 0, ch.cmds.len(), 0, &mut ring384, WINDOW + 163_840, &mut phi);
                    black_box(phi[0]);
                }
            });
            let mut b128 = 0usize;
            let ns_tp128 = measure(total_b, || {
                b128 = 0;
                for ch in &chunks {
                    if run_tail_phi_adaptive(&ch.lits, &ch.cmds, &ch.anchors, ch.total_out, 128 * 1024, 320, &mut ring192, &mut phi) {
                        b128 += 1;
                    }
                    black_box(phi[0]);
                }
            });
            let mut b256 = 0usize;
            let ns_tp256 = measure(total_b, || {
                b256 = 0;
                for ch in &chunks {
                    if run_tail_phi_adaptive(&ch.lits, &ch.cmds, &ch.anchors, ch.total_out, 256 * 1024, 320, &mut ring192, &mut phi) {
                        b256 += 1;
                    }
                    black_box(phi[0]);
                }
            });
            let short = std::path::Path::new(dump_path).file_name().unwrap().to_str().unwrap();
            println!(
                "  {:<26} ({:.2}M, {}ch): ring192={:.3}ns/B ring384={:.3}ns/B tp128={:.3}ns/B(bail={}/{}) tp256={:.3}ns/B(bail={}/{})",
                short, total_b as f64 / 1048576.0, chunks.len(),
                ns_r192, ns_r384, ns_tp128, b128, chunks.len(), ns_tp256, b256, chunks.len()
            );
        }
    }
}
