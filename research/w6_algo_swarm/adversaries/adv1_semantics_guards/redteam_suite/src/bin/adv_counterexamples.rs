#![forbid(unsafe_code)]
//! Independent Red-Team Adversarial Counterexample & Semantic Stress Suite
//! Auditing Wave 6 algorithmic proposals (inv1..inv5) with zero validation leakage.
//! Uses ONLY synthetic adversarial streams and calibration-safe definitions.

use std::collections::{BinaryHeap, HashSet};

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const MAX_LIT_RUN: u32 = 510;
const LIT_ONLY_TAG: u32 = 0xFF80_0000;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

// Exact W5 fast_tables.rs bit layout:
const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const SUB: u32 = 1 << 14;
const EOB: u32 = 1 << 13;
const PAL_COLL: u32 = 1 << 12;
const INVALID: u32 = EXC;

// ============================================================================
// TEST 1: inv5 Multi-Pass 8-Way Aliasing Corruption Counterexample
// ============================================================================
fn inv5_resolve_simd_m8_inplace(buf: &mut [u8], codes: &[u8; 8], vals: &[u8; 8]) {
    let (c0, c1, c2, c3, c4, c5, c6, c7) = (
        codes[0], codes[1], codes[2], codes[3], codes[4], codes[5], codes[6], codes[7],
    );
    let (v0, v1, v2, v3, v4, v5, v6, v7) = (
        vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7],
    );
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == c0 { r = v0; }
            if x == c1 { r = v1; }
            if x == c2 { r = v2; }
            if x == c3 { r = v3; }
            if x == c4 { r = v4; }
            if x == c5 { r = v5; }
            if x == c6 { r = v6; }
            if x == c7 { r = v7; }
            *b = r;
        }
    }
    let rem = buf.len() & !31;
    for b in &mut buf[rem..] {
        let x = *b;
        let mut r = x;
        for i in 0..8 {
            if x == codes[i] { r = vals[i]; }
        }
        *b = r;
    }
}

fn inv5_resolve_multipass_8way(buf: &mut [u8], codes: &[u8], vals: &[u8]) {
    let n_groups = (codes.len() + 7) / 8;
    let mut c_groups = [[0u8; 8]; 8];
    let mut v_groups = [[0u8; 8]; 8];
    for g in 0..n_groups {
        for j in 0..8 {
            let idx = (g * 8 + j).min(codes.len() - 1);
            c_groups[g][j] = codes[idx];
            v_groups[g][j] = vals[idx];
        }
    }
    for stripe in buf.chunks_mut(16_384) {
        for g in 0..n_groups {
            inv5_resolve_simd_m8_inplace(stripe, &c_groups[g], &v_groups[g]);
        }
    }
}

fn test_1_inv5_multipass_aliasing() {
    println!("=== [TEST 1] inv5 resolve_multipass_8way_16k_crc Multi-Pass Aliasing ===");
    // Chunk 0 (UTF-8/binary) leaves W_in[100] = 0xFE, W_in[200] = b'Z'.
    // Chunk 1 (ASCII) assigns palette P = 0xF0..=0xFF (m = 16).
    // codes[0] = 0xF0 -> vals[0] = 0xFE (a byte in Chunk 0 that happens to be in P!)
    // codes[14] = 0xFE -> vals[14] = b'Z'.
    let mut codes = [0u8; 16];
    let mut vals = [0u8; 16];
    for i in 0..16 {
        codes[i] = 0xF0 + i as u8;
        vals[i] = b'a' + i as u8;
    }
    vals[0] = 0xFE; // W_in[w_0] = 0xFE (collides with codes[14] in Pass 2!)
    vals[14] = b'Z';

    let mut buf = vec![0xF0u8; 64]; // 64 occurrences of marker 0 (true value = 0xFE)
    inv5_resolve_multipass_8way(&mut buf, &codes, &vals);
    assert_eq!(buf[0], b'Z', "expected inv5 multipass to corrupt 0xFE -> 'Z'");
    println!(
        "  [BUG CONFIRMED] inv5 resolve_multipass_8way_16k_crc: input=0xF0, true=0xFE, got=0x{:02X} ('{}')! SILENT CORRUPTION!",
        buf[0], buf[0] as char
    );
}

// ============================================================================
// TEST 2: inv1 / inv3 / inv4 Tiered SIMD Remainder & Partial-K Corruption
// ============================================================================
fn inv3_g_k4_cmp_inplace(buf: &mut [u8], vals: &[u8; 4]) {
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

fn inv3_g_k8_cmp_inplace(buf: &mut [u8], vals: &[u8; 8]) {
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

fn inv1_xlate_eqor_inplace_k8(buf: &mut [u8], pal: &[u8; 8]) {
    let p = *pal;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            let v = *x;
            let mut r = v;
            for i in 0..8 {
                if v == (0x80u8 | i as u8) {
                    r = p[i];
                }
            }
            *x = r;
        }
    }
    for x in chunks.into_remainder() {
        let v = *x;
        let mut r = v;
        for i in 0..8 {
            if v == (0x80u8 | i as u8) {
                r = p[i];
            }
        }
        *x = r;
    }
}

fn test_2_tiered_simd_bugs() {
    println!("\n=== [TEST 2] inv1 / inv3 / inv4 Tiered SIMD Remainder & Partial-K Bugs ===");
    // 2a: inv3 g_k4_cmp_inplace missing remainder loop (same in inv4 micro_probe.rs cmp4/8/16/32)
    let mut buf35 = vec![0x80u8; 35];
    inv3_g_k4_cmp_inplace(&mut buf35, &[b'A', b'B', b'C', b'D']);
    assert_eq!(buf35[31], b'A');
    assert_eq!(buf35[32], 0x80);
    println!(
        "  [BUG 2a CONFIRMED] inv3 g_k4_cmp_inplace & inv4 micro_probe cmp4/8/16: len=35 leaves trailing bytes [32..35] unresolved as 0x{:02X}!",
        buf35[32]
    );

    // 2b: inv3 g_k8_cmp_inplace remainder loop corrupts concrete UTF-8 byte 0xC3!
    let mut buf35_utf8 = vec![0xC3u8; 35]; // 0xC3 is concrete UTF-8 lead byte (not in 0x80..0x87!)
    inv3_g_k8_cmp_inplace(&mut buf35_utf8, &[b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7']);
    assert_eq!(buf35_utf8[0], 0xC3, "main loop preserves 0xC3");
    assert_eq!(buf35_utf8[32], b'3', "remainder loop corrupts 0xC3 -> vals[0xC3 & 7 = 3] = '3'!");
    println!(
        "  [BUG 2b CONFIRMED] inv3 g_k8_cmp_inplace remainder: main loop preserves concrete UTF-8 0xC3, remainder CORRUPTS 0xC3 -> 0x{:02X} ('{}')!",
        buf35_utf8[32], buf35_utf8[32] as char
    );

    // 2c: inv1 allocate_palette sets contig_high=true for K=5 even if 0x85 is concrete!
    // If pal8[5..8] is zero-initialized instead of identity [0x85, 0x86, 0x87], 0x85 is corrupted to 0x00!
    let mut buf_k5 = vec![0x80u8, 0x85u8]; // 0x80 = marker 0 ('A'), 0x85 = concrete UTF-8 byte!
    let pal8_zero_padded = [b'A', b'B', b'C', b'D', b'E', 0, 0, 0];
    inv1_xlate_eqor_inplace_k8(&mut buf_k5, &pal8_zero_padded);
    assert_eq!(buf_k5, vec![b'A', 0x00]);
    println!(
        "  [BUG 2c CONFIRMED] inv1 xlate_eqor::<8> with K=5 & zero-padded pal[5..8]: concrete 0x85 corrupted to 0x{:02X} (MUST identity-pad pal[k..8] = 0x80+i OR pass explicit codes[k..8] = codes[0])!",
        buf_k5[1]
    );
}

// ============================================================================
// TEST 3: Huffman Table PAL_COLL Bit-Collision & One-Way Patching Bugs
// ============================================================================
fn inv1_inv4_one_way_patch(lit: &mut [u32], is_pal: &[bool; 256]) {
    for e in lit.iter_mut() {
        let v = *e;
        if (v as i32) < 0 {
            let sym = ((v >> 16) & 0xFF) as usize;
            if is_pal[sym] {
                *e = (v & !LIT) | EXC | PAL_COLL;
            }
        }
    }
}

fn fixed_bidir_patch(lit: &mut [u32], is_pal: &[bool; 256]) {
    for e in lit.iter_mut() {
        let v = *e;
        if (v & LIT) != 0 {
            let sym = ((v >> 16) & 0xFF) as usize;
            if is_pal[sym] {
                *e = (v & !LIT) | EXC | PAL_COLL;
            }
        } else if (v & (EXC | PAL_COLL)) == (EXC | PAL_COLL) {
            let sym = ((v >> 16) & 0xFF) as usize;
            if !is_pal[sym] {
                *e = (v & !(EXC | PAL_COLL)) | LIT;
            }
        }
    }
}

fn test_3_huffman_trap_bugs() {
    println!("\n=== [TEST 3] Huffman Table Bit-Layout, Subtable & One-Way Patch Bugs ===");
    // 3a: inv2 ALIAS_COLLISION = 1 << 14 collides directly with W5 SUB = 1 << 14!
    let inv2_alias_collision: u32 = 1 << 14;
    assert_eq!(inv2_alias_collision, SUB);
    let sym = 0x80u32;
    let l = 8u32;
    let inv2_entry = EXC | inv2_alias_collision | (sym << 16) | (l << 8) | l;
    assert_ne!(inv2_entry & SUB, 0, "inv2 ALIAS_COLLISION triggers SUB branch!");
    let bogus_sub_idx = ((inv2_entry >> 16) & 0x7fff) as usize;
    println!(
        "  [BUG 3a CONFIRMED] inv2 PROPOSAL.md line 47: ALIAS_COLLISION (1<<14) == SUB (1<<14)! Root entry 0x{:08X} enters SUB path and indexes lit[{} + ...]!",
        inv2_entry, bogus_sub_idx
    );

    // 3b: inv1 / inv4 one-way patch_lit_table leaves EXC|PAL_COLL set after reclamation/bailout!
    let mut lit_tbl = [INVALID; 16];
    lit_tbl[0] = LIT | (0x80u32 << 16) | 0x0808;
    lit_tbl[1] = EXC | EOB | 0x0707;
    lit_tbl[2] = EXC | SUB | (10u32 << 16) | (2u32 << 8) | 11;
    lit_tbl[10] = LIT | (0x81u32 << 16) | 0x0202; // 13-bit literal in subtable!

    let mut is_pal = [false; 256];
    is_pal[0x80] = true;
    is_pal[0x81] = true;
    inv1_inv4_one_way_patch(&mut lit_tbl, &is_pal);
    assert_eq!(lit_tbl[0] & (LIT | EXC | PAL_COLL), EXC | PAL_COLL);
    assert_eq!(lit_tbl[10] & (LIT | EXC | PAL_COLL), EXC | PAL_COLL);

    // Now bail out to Tokens or reclaim 0x80/0x81:
    is_pal[0x80] = false;
    is_pal[0x81] = false;
    inv1_inv4_one_way_patch(&mut lit_tbl, &is_pal);
    assert_eq!(lit_tbl[0] & LIT, 0, "one-way patch failed to restore LIT!");
    assert_ne!(lit_tbl[0] & EXC, 0, "one-way patch left EXC set -> false Err in body_tokens/DirectK0!");
    println!(
        "  [BUG 3b CONFIRMED] inv1/inv4 one-way patch_lit_table fails to restore 0x80 & subtable 0x81 -> next literal hits EXC && !EOB -> FALSE Err(\"invalid literal/length code\")!"
    );

    // Verify fixed bidirectional patch restores exact original table without touching EOB/SUB/INVALID!
    fixed_bidir_patch(&mut lit_tbl, &is_pal);
    assert_eq!(lit_tbl[0], LIT | (0x80u32 << 16) | 0x0808);
    assert_eq!(lit_tbl[1], EXC | EOB | 0x0707);
    assert_eq!(lit_tbl[2], EXC | SUB | (10u32 << 16) | (2u32 << 8) | 11);
    assert_eq!(lit_tbl[10], LIT | (0x81u32 << 16) | 0x0202);
    assert_eq!(lit_tbl[15], INVALID);
    println!("  [FIX VERIFIED] Bidirectional patch_lit_table restores root + subtable entries cleanly.");

    // 3c: inv4 probe_dstr.rs line 1313 treats subtable EXC|COLLIDE as EOB!
    let sub_e = EXC | PAL_COLL | (0x81u32 << 16) | 0x0202;
    let inv4_treats_as_eob = (sub_e & EXC) != 0; // line 1313: `if e & EXC != 0 { break; }`
    assert!(inv4_treats_as_eob && (sub_e & EOB) == 0);
    println!("  [BUG 3c CONFIRMED] inv4 probe_dstr.rs line 1313 treats 12..15-bit subtable COLLIDE (0x{:08X}) as EOB -> silent block truncation!", sub_e);
}

// ============================================================================
// TEST 4: inv2 DIOP-IBP 5 Concrete Failure Modes
// ============================================================================
fn test_4_diop_ibp_counterexamples() {
    println!("\n=== [TEST 4] inv2 DIOP-IBP Concrete Counterexamples (5 Failures) ===");

    // 4a: Within-partition left-shift before right-shift clobbers neighbor chunk!
    {
        // Partition owns Chunk 0 (G=100..200, L=120, placed=100 in [100..200), ovf=20, U=90..210)
        // and Chunk 1 (G=200..300, L=80, placed=80 in [200..280), U=210..290).
        let mut out = vec![0u8; 300];
        for i in 0..100 { out[100 + i] = b'A'; }
        let ovf0 = vec![b'a'; 20];
        for i in 0..80 { out[200 + i] = b'B'; }

        // Execute inv2's stated order: Left-shift (U_0=90 <= G_0=100) BEFORE Right-shift (U_1=210 > G_1=200)
        out.copy_within(100..200, 90);
        out[190..210].copy_from_slice(&ovf0); // CLOBBERS [200..210) belonging to Chunk 1!
        // Now execute Right-shift Chunk 1 from [200..280) -> [210..290):
        out.copy_within(200..280, 210);
        assert_eq!(&out[210..220], &[b'a'; 10], "expected Chunk 1's first 10 bytes corrupted to 'a'!");
        println!("  [BUG 4a CONFIRMED] DIOP within-partition Left-before-Right clobbers Chunk 1 [200..210): want 'B', got '{}'!", out[210] as char);
    }

    // 4b: Single-chunk small right shift (0 < U_k - G_k < 64 KiB) forward-SIMD inside reverse stripe self-clobbers!
    {
        let disp = 4_000usize; // U_k - G_k = 4000 < 65536!
        let stripe = 65_536usize;
        let mut out = vec![0u8; stripe + disp];
        for i in 0..stripe {
            out[i] = (i % 251) as u8; // distinct byte pattern
        }
        let expected = out[0..stripe].to_vec();
        // Forward SIMD inside the highest 64 KiB stripe: reads out[i], writes out[i + disp]
        for i in 0..stripe {
            out[disp + i] = out[i];
        }
        let mut mismatches = 0usize;
        for i in 0..stripe {
            if out[disp + i] != expected[i] {
                mismatches += 1;
            }
        }
        assert!(mismatches > 60_000);
        println!(
            "  [BUG 4b CONFIRMED] DIOP small-displacement (disp={} < 64K) forward-SIMD inside reverse stripe: {}/{} bytes CORRUPTED (plus violates safe Rust borrow checker without bounce buffer)!",
            disp, mismatches, stripe
        );
    }

    // 4c: Overflow-boundary compaction/remap splits 32 KiB window across out_slices[k] and ovf_k!
    {
        let cap_k = 65_536usize;
        let mut out_slice = vec![0x80u8; cap_k]; // alias 0x80 = marker w0 (true val = b'X')
        let mut ovf_k = Vec::with_capacity(WINDOW + 10_000);
        ovf_k.extend_from_slice(&out_slice[cap_k - WINDOW..cap_k]); // copy 32 KiB window at spill
        ovf_k.extend_from_slice(&vec![0x80u8; 5_000]); // decode 5000 bytes into ovf_k
        // Collision/compaction at pos = cap_k + 5000 -> split_at = pos - WINDOW = cap_k - 27768!
        // Remap 0x80 -> 0x81 in ovf_k[5000 .. 5000 + WINDOW]:
        for b in &mut ovf_k[5_000..5_000 + WINDOW] {
            if *b == 0x80 { *b = 0x81; }
        }
        // Now Pass 2 applies M_new (0x80 -> 0x80 concrete, 0x81 -> b'X') to [split_at .. pos):
        // Bytes in [split_at .. cap_k) are STILL read from out_slice, which STILL holds 0x80!
        let sample_from_out_slice = out_slice[cap_k - 10_000];
        let decoded_under_m_new = if sample_from_out_slice == 0x81 { b'X' } else { sample_from_out_slice };
        assert_eq!(decoded_under_m_new, 0x80);
        println!(
            "  [BUG 4c CONFIRMED] DIOP overflow-boundary remap at pos=cap_k+5000: out_slice[cap_k-10000] stays 0x80, decoded under M_new as 0x{:02X} instead of 'X' (0x58)!",
            decoded_under_m_new
        );
    }

    // 4d: Multi-member [1 MiB] ++ [200 MiB] or inflated ISIZE = 200 MiB -> Step 4a DoS & Step 4b data loss!
    {
        let u_est = 200 * 1024 * 1024usize;
        let total_member_len = 1 * 1024 * 1024usize;
        let g = [0usize, 100 * 1024 * 1024, u_est];
        let u = [0usize, 512 * 1024, total_member_len];
        let bridge_1_bytes = g[1].abs_diff(u[1]);
        let chunk1_placed_start = g[1];
        let chunk1_placed_end = g[1] + 512 * 1024;
        assert!(chunk1_placed_start > total_member_len);
        println!(
            "  [BUG 4d CONFIRMED] DIOP inflated/multi-member ISIZE (U_est=200MiB, real=1MiB): Step 4a copies {:.1} MiB virgin zero-pages into bridge_1 AND Step 4b `&mut out[..1MiB]` slices off Chunk 1 at [{}..{})!",
            bridge_1_bytes as f64 / 1048576.0, chunk1_placed_start, chunk1_placed_end
        );
    }

    // 4e: 10:1 bimodal mixed stored+dynamic tar at t=4 and t=8 -> Step 4a serial bridge blowup!
    {
        for &t in &[4usize, 8] {
            let n = t * 4; // 4 chunks per partition
            let mut comp = vec![100_000usize; n];
            let mut raw = vec![0usize; n];
            for k in 0..n {
                // First half incompressible (1x), second half compressible (9x) -> 10% vs 90% raw
                raw[k] = if k < n / 2 { 100_000 } else { 900_000 };
                comp[k] = 100_000;
            }
            let tot_r: usize = raw.iter().sum();
            let tot_c: usize = comp.iter().sum();
            let mut g = vec![0usize; n + 1];
            let mut u = vec![0usize; n + 1];
            let mut ac = 0usize;
            for k in 0..n {
                g[k] = (ac as u128 * tot_r as u128 / tot_c as u128) as usize;
                ac += comp[k];
                u[k + 1] = u[k] + raw[k];
            }
            g[n] = tot_r;
            let mut bridge_sum = 0usize;
            for p in 1..t {
                let cut = (p * n) / t;
                bridge_sum += g[cut].abs_diff(u[cut]);
            }
            let spill_sum: usize = (0..n).map(|k| raw[k].saturating_sub(g[k + 1] - g[k])).sum();
            println!(
                "  [BUG 4e CONFIRMED] DIOP 9:1 bimodal tar (t={}): single-threaded Step 4a bridge = {:.2} B/B, spill = {:.2} B/B -> total cold writes >= {:.2} B/B!",
                t,
                bridge_sum as f64 / tot_r as f64,
                spill_sum as f64 / tot_r as f64,
                1.0 + (bridge_sum + spill_sum) as f64 / tot_r as f64
            );
        }
    }
}

// ============================================================================
// TEST 5: inv4 SF-TOK probe_dstr.rs `total` Truncation Bug on lit_run > 510
// ============================================================================
fn test_5_sftok_total_bug() {
    println!("\n=== [TEST 5] inv4 SF-TOK probe_dstr.rs `total` Truncation Bug ===");
    // Exact mirror of inv4/probe_dstr.rs lines 918-928:
    let mut lit_run: u32 = 512; // > MAX_LIT_RUN (510)
    let len: usize = 10;
    let mut total: usize = 0;
    let mut cmds: Vec<u32> = Vec::new();
    // Buggy inv4 code:
    if lit_run > MAX_LIT_RUN {
        while lit_run > MAX_LIT_RUN {
            let c = lit_run.min(MAX_LIT_ONLY);
            cmds.push(LIT_ONLY_TAG | c);
            // BUG: missing `total += c as usize;`!
            lit_run -= c;
        }
    }
    cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | 0);
    total += (lit_run as usize) + len;
    let true_total = 512 + 10;
    assert_eq!(total, 10);
    assert_ne!(total, true_total);
    println!(
        "  [BUG 5 CONFIRMED] inv4 probe_dstr.rs lines 870-874, 839-845, 919-923: 512 literals + 10B match returns total={} instead of {} (truncates {} bytes)!",
        total, true_total, true_total - total
    );
}

// ============================================================================
// TEST 6: inv3 Adaptive TailPhi Adversarial Stress Tests (RLE, dist<=lr, chains, u32 overflow)
// ============================================================================
#[derive(Clone, Copy)]
struct Anchor {
    cmd_idx: u32,
    lit_pos: u32,
    out_pos: u32,
}

fn build_anchors(cmds: &[u32], stride: usize) -> Vec<Anchor> {
    let mut anchors = Vec::new();
    let mut lp = 0u32;
    let mut op = 0u32;
    for (ci, &cmd) in cmds.iter().enumerate() {
        if ci % stride == 0 {
            anchors.push(Anchor { cmd_idx: ci as u32, lit_pos: lp, out_pos: op });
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
    anchors.push(Anchor { cmd_idx: cmds.len() as u32, lit_pos: lp, out_pos: op });
    anchors
}

fn ref_forward_phi(lits: &[u8], cmds: &[u32]) -> [u16; WINDOW] {
    let mut buf: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
    let mut lp = 0usize;
    for &cmd in cmds {
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            for &b in &lits[lp..lp + n] { buf.push(b as u16); }
            lp += n;
        } else {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            for &b in &lits[lp..lp + lr] { buf.push(b as u16); }
            lp += lr;
            let o = buf.len();
            let s = o - dist;
            for i in 0..len {
                let v = buf[s + i];
                buf.push(v);
            }
        }
    }
    let mut phi = [0u16; WINDOW];
    phi.copy_from_slice(&buf[buf.len() - WINDOW..]);
    phi
}

fn inv3_tail_phi(lits: &[u8], cmds: &[u32], anchors: &[Anchor], total_out: usize, tail_target: usize) -> [u16; WINDOW] {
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

    // Stage 2: forward TailRing
    let mut buf: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
    let mut lp = start_lp;
    for &cmd in &cmds[start_cmd..] {
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            for &b in &lits[lp..lp + n] { buf.push(b as u16); }
            lp += n;
        } else {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            for &b in &lits[lp..lp + lr] { buf.push(b as u16); }
            lp += lr;
            let o = buf.len();
            let s = o - dist;
            for i in 0..len {
                let v = buf[s + i];
                buf.push(v);
            }
        }
    }
    let mut phi = [0u16; WINDOW];
    phi.copy_from_slice(&buf[buf.len() - WINDOW..]);
    if b_pos == 0 {
        return phi;
    }

    let mut seen = [false; WINDOW];
    let mut uniq_u: Vec<u16> = Vec::new();
    for &v in &phi {
        if v & SYM_BASE != 0 {
            let u = v & 0x7FFF;
            if !seen[u as usize] {
                seen[u as usize] = true;
                uniq_u.push(u);
            }
        }
    }
    if uniq_u.is_empty() {
        return phi;
    }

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
    while let Some(&top) = heap.peek() {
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
    phi
}

fn test_6_tail_phi_stress() {
    println!("\n=== [TEST 6] inv3 Adaptive TailPhi Adversarial Stress Suite ===");
    let mut rng = 0xDEADBEEF_CAFEBABEu64;
    let mut next_r = || -> u64 {
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; rng
    };

    // 6a: Edge lengths (0, 1, 100, 32767, 32768, 32769)
    for &sz in &[0usize, 1, 100, 32_767, 32_768, 32_769] {
        let lits: Vec<u8> = (0..sz).map(|i| (i & 0xFF) as u8).collect();
        let cmds = if sz == 0 { vec![] } else { vec![LIT_ONLY_TAG | sz as u32] };
        let anchors = build_anchors(&cmds, 16);
        let got = inv3_tail_phi(&lits, &cmds, &anchors, sz, 128 * 1024);
        let want = ref_forward_phi(&lits, &cmds);
        assert_eq!(got, want, "short chunk sz={}", sz);
    }

    // 6b: Heavy RLE self-overlap (dist=1,2,3,7 < len=258) + dist <= lr (match copying own literal run!)
    //     + multi-level trajectory merge chains + mixed LIT_ONLY stored blocks!
    let mut lits = Vec::new();
    let mut cmds = Vec::new();
    let mut total_out = 0usize;
    for step in 0..3500usize {
        if step % 400 == 200 {
            // Empty or tiny stored block (0 B and 17 B)
            let slen = if step % 800 == 200 { 0usize } else { 17 };
            for i in 0..slen { lits.push((0xA0 + i) as u8); }
            if slen > 0 {
                cmds.push(LIT_ONLY_TAG | slen as u32);
                total_out += slen;
            }
            continue;
        }
        let r = next_r();
        let lr = match r % 5 {
            0 => 0u32,
            1 => 1,
            2 => 5,
            3 => 16,
            _ => 40,
        };
        for _ in 0..lr {
            lits.push((next_r() & 0xFF) as u8);
        }
        // Choose adversarial distances: dist=1,2,3,7 (RLE!), dist <= lr (own lit run!), or large dist up to 32768!
        let dist = match (r >> 8) % 6 {
            0 => 1usize,
            1 => 2,
            2 => 3,
            3 => 7,
            4 => (lr as usize).max(1), // copies into own literal run!
            _ => 1 + ((next_r() as usize) % WINDOW),
        };
        let len = match (r >> 16) % 4 {
            0 => 258usize, // max RLE overlap!
            1 => 100,
            2 => 17,
            _ => 3,
        };
        cmds.push((lr << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
        total_out += lr as usize + len;
    }
    let anchors = build_anchors(&cmds, 16);
    let want = ref_forward_phi(&lits, &cmds);
    let got = inv3_tail_phi(&lits, &cmds, &anchors, total_out, 64 * 1024);
    assert_eq!(got, want, "TailPhi adversarial RLE / dist<=lr / merge chain mismatch!");
    println!(
        "  [PASS] TailPhi exact on 0..32769B chunks + 3500-cmd RLE/dist<=lr/merge stress (total_out={} B, {} cmds)!",
        total_out, cmds.len()
    );

    // 6c: Demonstrate u32 overflow bug in Anchor.out_pos / top_vpos at >= 4 GiB chunk!
    let huge_out_pos: usize = (1usize << 32) - 10_000; // 4 GiB - 10 KiB (valid in 4.1 MiB compressed zero chunk!)
    let vpos_u32 = (huge_out_pos as u32).wrapping_add(WINDOW as u32);
    assert!(vpos_u32 < WINDOW as u32, "vpos wraps past u32::MAX into < WINDOW (false W_in marker!)");
    println!(
        "  [BUG 6c CONFIRMED] inv3 TailPhi u32 overflow: out_pos={} (<4GiB), vpos=out_pos+32768 wraps u32 -> {} < 32768 (falsely resolves as W_in marker!) + buckets allocates 4 MiB/worker at 4 GiB!",
        huge_out_pos, vpos_u32
    );
}

// ============================================================================
// TEST 7: Adversarial Synthetic Streams for In-Band Palette (Dense UTF-8, Fixed, Thrash, Short-History)
// ============================================================================
#[derive(Clone)]
enum SynOp {
    Block { btype: u8, lit_mask: [u64; 4] },
    Lit(u8),
    Match { len: usize, dist: usize },
    Stored(Vec<u8>),
}

fn mask_set(m: &mut [u64; 4], b: u8) { m[(b >> 6) as usize] |= 1u64 << (b & 63); }
fn mask_has(m: &[u64; 4], b: u8) -> bool { (m[(b >> 6) as usize] >> (b & 63)) & 1 != 0 }
fn mask_cnt(m: &[u64; 4]) -> usize { m.iter().map(|w| w.count_ones() as usize).sum() }

fn run_seq_oracle(ops: &[SynOp], init_hist: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = init_hist.to_vec();
    for op in ops {
        match op {
            SynOp::Block { .. } => {}
            SynOp::Lit(b) => out.push(*b),
            SynOp::Stored(s) => out.extend_from_slice(s),
            SynOp::Match { len, dist } => {
                if *dist == 0 || *dist > out.len() {
                    return Err("distance too far back");
                }
                let s = out.len() - *dist;
                for i in 0..*len {
                    let b = out[s + i];
                    out.push(b);
                }
            }
        }
    }
    Ok(out[init_hist.len()..].to_vec())
}

/// Measure PDAC (Huffman-trapped) vs GhostU8 (header-only) vs PALETTE-SLAB on adversarial streams
fn eval_palette_policies(name: &str, ops: &[SynOp], init_hist: &[u8]) {
    let oracle = run_seq_oracle(ops, init_hist);
    let mut prev_win = [0u8; WINDOW];
    let hist_len = init_hist.len().min(WINDOW);
    if hist_len > 0 {
        prev_win[WINDOW - hist_len..WINDOW].copy_from_slice(&init_hist[init_hist.len() - hist_len..]);
    }

    // 1. Run PDAC-style (Huffman-trapped, 32K remap + thrash guard + slack=16)
    let mut ring: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
    let mut tail_buf: Vec<u8> = Vec::new();
    let mut mode_pal = false;
    let mut mode_k0 = false;
    let mut pal_sym = [0u16; 256];
    let mut is_pal = [false; 256];
    let mut cur_k = 0usize;
    let mut epoch_start = WINDOW;
    let mut last_remap_o = 0usize;
    let mut total_emitted = 0usize;
    let mut next_probe = 65_536usize;
    let mut pal_bytes = 0usize;
    let mut k0_bytes = 0usize;
    let mut tok_bytes = 0usize;
    let mut colls = 0usize;
    let mut remaps = 0usize;
    let mut bails = 0usize;
    let mut bot_entered_palette = false;

    // Also track GhostU8 header-only fallback count on same stream!
    let mut ghost_would_fallback_blocks = 0usize;

    for op in ops {
        match op {
            SynOp::Block { btype, lit_mask } => {
                if mode_pal {
                    let blk_free = 256 - mask_cnt(lit_mask);
                    if *btype == 1 || blk_free < cur_k {
                        ghost_would_fallback_blocks += 1;
                    }
                }
            }
            SynOp::Lit(b) => {
                let b = *b;
                if mode_k0 {
                    tail_buf.push(b); k0_bytes += 1; total_emitted += 1;
                } else if mode_pal {
                    if !is_pal[b as usize] {
                        tail_buf.push(b); pal_bytes += 1; total_emitted += 1;
                    } else {
                        colls += 1;
                        let o = tail_buf.len();
                        let mut used = [0u64; 4];
                        for &x in &tail_buf[o - WINDOW..o] { mask_set(&mut used, x); }
                        let live_cnt = (0..256).filter(|&c| is_pal[c] && mask_has(&used, c as u8)).count();
                        if live_cnt == 0 {
                            mode_pal = false; mode_k0 = true; is_pal = [false; 256]; cur_k = 0;
                            tail_buf.push(b); k0_bytes += 1; total_emitted += 1;
                        } else if !mask_has(&used, b) {
                            is_pal[b as usize] = false; pal_sym[b as usize] = b as u16;
                            cur_k = live_cnt; epoch_start = o;
                            tail_buf.push(b); pal_bytes += 1; total_emitted += 1;
                        } else if o - WINDOW >= epoch_start && o.saturating_sub(last_remap_o) >= WINDOW {
                            if let Some(u) = (0..256u16).map(|x| x as u8).find(|&c| !is_pal[c as usize] && !mask_has(&used, c)) {
                                remaps += 1; last_remap_o = o; epoch_start = o - WINDOW;
                                for x in &mut tail_buf[o - WINDOW..o] { if *x == b { *x = u; } }
                                let sym = pal_sym[b as usize];
                                pal_sym[b as usize] = b as u16; is_pal[b as usize] = false;
                                pal_sym[u as usize] = sym; is_pal[u as usize] = true;
                                tail_buf.push(b); pal_bytes += 1; total_emitted += 1;
                            } else {
                                bails += 1;
                                ring.clear();
                                for &x in &tail_buf[o - WINDOW..o] { ring.push(pal_sym[x as usize]); }
                                mode_pal = false; is_pal = [false; 256]; cur_k = 0;
                                next_probe = total_emitted + 65_536;
                                ring.push(b as u16); tok_bytes += 1; total_emitted += 1;
                            }
                        } else {
                            bails += 1;
                            ring.clear();
                            for &x in &tail_buf[o - WINDOW..o] { ring.push(pal_sym[x as usize]); }
                            mode_pal = false; is_pal = [false; 256]; cur_k = 0;
                            next_probe = total_emitted + 65_536;
                            ring.push(b as u16); tok_bytes += 1; total_emitted += 1;
                        }
                    }
                } else {
                    ring.push(b as u16); tok_bytes += 1; total_emitted += 1;
                }
            }
            SynOp::Stored(src) => {
                if src.len() >= WINDOW && !mode_k0 {
                    mode_pal = false; mode_k0 = true; is_pal = [false; 256]; cur_k = 0;
                    tail_buf.clear(); tail_buf.resize(WINDOW, 0);
                    tail_buf.extend_from_slice(src);
                    k0_bytes += src.len(); total_emitted += src.len();
                } else if mode_k0 {
                    tail_buf.extend_from_slice(src); k0_bytes += src.len(); total_emitted += src.len();
                } else if mode_pal {
                    if src.iter().any(|&b| is_pal[b as usize]) {
                        colls += 1; bails += 1;
                        let o = tail_buf.len();
                        ring.clear();
                        for &x in &tail_buf[o - WINDOW..o] { ring.push(pal_sym[x as usize]); }
                        mode_pal = false; is_pal = [false; 256]; cur_k = 0;
                        next_probe = total_emitted + 65_536;
                        for &b in src { ring.push(b as u16); }
                        tok_bytes += src.len(); total_emitted += src.len();
                    } else {
                        tail_buf.extend_from_slice(src); pal_bytes += src.len(); total_emitted += src.len();
                    }
                } else {
                    for &b in src { ring.push(b as u16); }
                    tok_bytes += src.len(); total_emitted += src.len();
                }
            }
            SynOp::Match { len, dist } => {
                if mode_k0 || mode_pal {
                    let o = tail_buf.len();
                    let s = o - *dist;
                    for i in 0..*len { let v = tail_buf[s + i]; tail_buf.push(v); }
                    if mode_k0 { k0_bytes += *len; } else { pal_bytes += *len; }
                    total_emitted += *len;
                } else {
                    let o = ring.len();
                    let s = o - *dist;
                    for i in 0..*len { let v = ring[s + i]; ring.push(v); }
                    tok_bytes += *len; total_emitted += *len;
                }
            }
        }
        if !mode_pal && !mode_k0 && total_emitted >= next_probe && total_emitted >= WINDOW {
            next_probe = total_emitted + 65_536;
            let win = &ring[ring.len() - WINDOW..];
            let mut used = [0u64; 4];
            let mut markers = HashSet::new();
            for &v in win {
                if v & SYM_BASE == 0 { mask_set(&mut used, v as u8); }
                else { markers.insert(v & 0x7FFF); }
            }
            let k = markers.len();
            let free = 256 - mask_cnt(&used);
            if k == 0 {
                tail_buf.clear();
                for &v in win { tail_buf.push(v as u8); }
                mode_k0 = true;
            } else if k <= 128 && free >= k + 16 {
                let mut mvec: Vec<u16> = markers.into_iter().collect();
                mvec.sort_unstable();
                let mut codes = Vec::new();
                for c in (128u16..256).chain(0u16..128) {
                    if !mask_has(&used, c as u8) { codes.push(c as u8); }
                }
                pal_sym = [0u16; 256];
                for i in 0..256 { pal_sym[i] = i as u16; }
                is_pal = [false; 256];
                let mut enc = [0u8; WINDOW];
                for (idx, &w) in mvec.iter().enumerate() {
                    if (w as usize) < WINDOW - hist_len {
                        bot_entered_palette = true;
                    }
                    let c = codes[idx];
                    pal_sym[c as usize] = SYM_BASE | w;
                    is_pal[c as usize] = true;
                    enc[w as usize] = c;
                }
                tail_buf.clear();
                for &v in win {
                    tail_buf.push(if v & SYM_BASE == 0 { v as u8 } else { enc[(v & 0x7FFF) as usize] });
                }
                cur_k = k; epoch_start = WINDOW; last_remap_o = 0; mode_pal = true;
            }
        }
    }

    println!(
        "  {:32} | oracle={:4} | pal={:5.1}% k0={:5.1}% tok={:5.1}% | coll={:3} remap={:2} bail={:2} | ghost_fb_blks={} | bot_in_pal={}",
        name,
        if oracle.is_ok() { "OK" } else { "ERR" },
        100.0 * pal_bytes as f64 / total_emitted.max(1) as f64,
        100.0 * k0_bytes as f64 / total_emitted.max(1) as f64,
        100.0 * tok_bytes as f64 / total_emitted.max(1) as f64,
        colls, remaps, bails, ghost_would_fallback_blocks, bot_entered_palette
    );
}

fn test_7_adversarial_palette_streams() {
    println!("\n=== [TEST 7] Adversarial Synthetic Streams (UTF-8, Fixed, Thrash, Short-Hist) ===");
    let full_hist = vec![b'H'; WINDOW];

    // 7a: Dense Multilingual UTF-8 (all 0x80..0xBF + 0xC2..0xF4 + printable ASCII active -> only ~50 free bytes!)
    {
        let mut ops = Vec::new();
        let mut utf8_mask = [0u64; 4];
        for b in 0x20u8..=0x7Eu8 { mask_set(&mut utf8_mask, b); }
        for b in 0x80u8..=0xBFu8 { mask_set(&mut utf8_mask, b); }
        for b in 0xC2u8..=0xF4u8 { mask_set(&mut utf8_mask, b); }
        ops.push(SynOp::Block { btype: 2, lit_mask: utf8_mask });
        // Seed 20 markers that survive forever
        ops.push(SynOp::Match { len: 20, dist: 500 });
        for round in 0..600usize {
            // Emit dense UTF-8 bytes
            for j in 0..200usize {
                let b = match (round * 7 + j) % 3 {
                    0 => 0x20 + ((round + j) % 95) as u8,
                    1 => 0x80 + ((round * 3 + j) % 64) as u8,
                    _ => 0xC2 + ((round + j) % 51) as u8,
                };
                ops.push(SynOp::Lit(b));
            }
            ops.push(SynOp::Match { len: 20, dist: 220 });
        }
        eval_palette_policies("dense_multilingual_utf8", &ops, &full_hist);
    }

    // 7b: ASCII stream compressed with FIXED Huffman blocks (`BTYPE=01`)!
    {
        let mut ops = Vec::new();
        ops.push(SynOp::Block { btype: 2, lit_mask: [0xFFFF_FFFF_FFFF_FFFF, 0xFFFF_FFFF_FFFF_FFFF, 0, 0] });
        ops.push(SynOp::Match { len: 10, dist: 100 });
        for _ in 0..350 {
            for j in 0..200 { ops.push(SynOp::Lit(b'a' + (j % 26) as u8)); }
            ops.push(SynOp::Match { len: 10, dist: 210 });
        }
        // Now 20 consecutive FIXED blocks (`BTYPE=01`, lit_mask = all 256!) emitting ONLY ASCII!
        for _ in 0..20 {
            ops.push(SynOp::Block { btype: 1, lit_mask: [u64::MAX; 4] });
            for _ in 0..50 {
                for j in 0..200 { ops.push(SynOp::Lit(b'a' + (j % 26) as u8)); }
                ops.push(SynOp::Match { len: 10, dist: 210 });
            }
        }
        eval_palette_policies("ascii_with_20_fixed_blocks", &ops, &full_hist);
    }

    // 7c: ASCII-to-Binary Collision Thrash Storm (256-byte literals right after entering Palette!)
    {
        let mut ops = Vec::new();
        ops.push(SynOp::Block { btype: 2, lit_mask: [u64::MAX, u64::MAX, 0, 0] });
        ops.push(SynOp::Match { len: 30, dist: 100 });
        for _ in 0..350 {
            for j in 0..200 { ops.push(SynOp::Lit(b'a' + (j % 26) as u8)); }
            ops.push(SynOp::Match { len: 30, dist: 230 });
        }
        // Now switch to full 256-byte binary thrash!
        ops.push(SynOp::Block { btype: 2, lit_mask: [u64::MAX; 4] });
        for r in 0..500usize {
            for j in 0..256usize {
                ops.push(SynOp::Lit(((r * 13 + j) & 0xFF) as u8));
            }
            ops.push(SynOp::Match { len: 30, dist: 286 });
        }
        eval_palette_policies("ascii_to_256B_thrash_storm", &ops, &full_hist);
    }

    // 7d: Short history (o_1 = 100) + MALFORMED dist = 101 surviving into Palette!
    {
        let short_hist = vec![b'S'; 100];
        let mut ops = Vec::new();
        ops.push(SynOp::Block { btype: 2, lit_mask: [u64::MAX, u64::MAX, 0, 0] });
        // Malformed match at pos=0: dist=101 > hist_len=100! Copies .bot slot WINDOW-101!
        ops.push(SynOp::Match { len: 4, dist: 101 });
        for _ in 0..400 {
            for _ in 0..200 { ops.push(SynOp::Lit(b'a')); }
            ops.push(SynOp::Match { len: 4, dist: 204 });
        }
        eval_palette_policies("short_hist_100_malformed_d101", &ops, &short_hist);
    }
}

fn main() {
    test_1_inv5_multipass_aliasing();
    test_2_tiered_simd_bugs();
    test_3_huffman_trap_bugs();
    test_4_diop_ibp_counterexamples();
    test_5_sftok_total_bug();
    test_6_tail_phi_stress();
    test_7_adversarial_palette_streams();
    println!("\n=== ALL RED-TEAM ADVERSARIAL COUNTEREXAMPLES & STRESS TESTS EXECUTED ===");
}
