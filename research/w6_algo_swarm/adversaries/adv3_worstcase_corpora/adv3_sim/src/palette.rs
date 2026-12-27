#![forbid(unsafe_code)]

use crate::deflate::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PalettePolicy {
    Baseline6A,
    Inv1Pdac,
    Inv2Ibp,
    Inv3GhostU8,
    Hardened,
}

impl PalettePolicy {
    pub fn name(self) -> &'static str {
        match self {
            Self::Baseline6A => "W5-6A",
            Self::Inv1Pdac => "PD-inv1(PDAC)",
            Self::Inv2Ibp => "PD-inv2(IBP)",
            Self::Inv3GhostU8 => "PD-inv3(GhostU8)",
            Self::Hardened => "PD-hardened",
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct PaletteRunStats {
    pub total_raw: usize,
    pub c0_bytes: usize,
    pub spec_bytes: usize,
    pub spec_chunks: usize,
    // Output byte breakdown on speculative chunks
    pub tok_prefix_bytes: usize,
    pub tok_bailout_bytes: usize,
    pub k0_bytes: usize,
    pub pal_k1_4_simd: usize,
    pub pal_k5_8_simd: usize,
    pub pal_k9_16_simd: usize,
    pub pal_lut256_bytes: usize,
    // Operation counts
    pub tok_lits: usize,
    pub tok_matches: usize,
    pub tok_match_bytes: usize,
    pub tok_cmds: usize,
    pub tok_lits_buf: usize,
    pub tok_rewinds: usize,
    pub pal_lits: usize,
    pub pal_matches: usize,
    pub pal_match_bytes: usize,
    pub k0_lits: usize,
    pub k0_matches: usize,
    pub k0_match_bytes: usize,
    pub stored_bytes_total: usize,
    // Novel event counts
    pub probes_fail: usize,
    pub probes_k0_hit: usize,
    pub probes_pal_hit: usize,
    pub probes_skipped_gate: usize,
    pub collisions_total: usize,
    pub coll_dead_k0: usize,
    pub coll_dead_reclaim: usize,
    pub coll_live_remap: usize,
    pub coll_bailouts: usize,
    pub proactive_blk_exits: usize,
    pub reentries_after_bailout: usize,
    pub compact_scans: usize,
    pub compact_promotions: usize,
    pub lit_patches: usize,
    pub epochs_total: usize,
    pub peak_tail_bytes: usize,
    pub verified_exact: bool,
}

impl PaletteRunStats {
    pub fn direct_coverage_pct(&self) -> f64 {
        if self.spec_bytes == 0 {
            return 0.0;
        }
        let d = self.k0_bytes + self.pal_k1_4_simd + self.pal_k5_8_simd + self.pal_k9_16_simd + self.pal_lut256_bytes;
        100.0 * d as f64 / self.spec_bytes as f64
    }

    pub fn simd_tier_pct(&self) -> f64 {
        if self.spec_bytes == 0 {
            return 0.0;
        }
        let s = self.k0_bytes + self.pal_k1_4_simd + self.pal_k5_8_simd + self.pal_k9_16_simd;
        100.0 * s as f64 / self.spec_bytes as f64
    }

    pub fn tok_buf_bb(&self) -> f64 {
        if self.spec_bytes == 0 {
            return 0.0;
        }
        (self.tok_lits_buf + self.tok_cmds * 4) as f64 / self.spec_bytes as f64
    }

    /// Pure speculative-chunk core Ir/B using frozen CFAR v2 prices + Cachegrind-measured novel primitives
    /// (excludes shared finder, block headers, stored+crc, and thread call base for clean apples-to-apples).
    pub fn spec_core_ir_per_byte(&self) -> f64 {
        if self.spec_bytes == 0 {
            return 0.0;
        }
        // Frozen v2 prices:
        // direct_1t: 21.6758 Ir/lit, 87.5012 Ir/match, 0.7086 Ir/match_byte (includes 0.297 Ir/B CRC)
        // w3_m3a:    32.1210 Ir/lit, 196.3008 Ir/match, 2.9032 Ir/match_byte, 0.6307 Ir/cmd
        // Note: w5_highthread pre-extinction uses 192K ring rewinds (~350K Ir per 163K rewind or 150K per 64K)
        let tok_ir = self.tok_lits as f64 * 32.1210
            + self.tok_matches as f64 * 196.3008
            + self.tok_match_bytes as f64 * 2.9032
            + self.tok_cmds as f64 * 0.6307;
        // Pass 1 direct_u8 for Palette & K0 (K0 has inline CRC included in direct_1t; Palette moves CRC to Pass 2 -> net 0 diff)
        let dir_ir = (self.pal_lits + self.k0_lits) as f64 * 21.6758
            + (self.pal_matches + self.k0_matches) as f64 * 87.5012
            + (self.pal_match_bytes + self.k0_match_bytes) as f64 * 0.7086;
        // Pass 2 net translation Ir (CRC already accounted in direct_1t price above -> subtract 0.297 from fused)
        let xlate_ir = self.pal_k1_4_simd as f64 * 0.359
            + self.pal_k5_8_simd as f64 * 0.656
            + self.pal_k9_16_simd as f64 * 1.156
            + self.pal_lut256_bytes as f64 * 2.219; // vpinsrb scalar256_u1 (or 3.19 scalar8way on Skylake; we track both in report)
        // Novel event costs (measured in Cachegrind across inv1..inv5):
        // probe_fail: 6,973 Ir; probe_k0: 8,896 Ir; probe_pal_hit + encode: 416,662 + 184,479 = 601,141 Ir
        // collision scan (32K): 77,800 Ir; live remap (32K): 8,039 Ir (vec) + 77,800 scan;
        // bailout lift (32K u8->u16): 120,000 Ir; lit_table_patch: 25,034 Ir;
        // compact_scan (32K): 78,000 Ir; compact_promo (32K remap + patch): 100,000 Ir;
        // extract_phi: 80,877 Ir per chunk ending in Palette
        let novel_ir = self.probes_fail as f64 * 6_973.0
            + self.probes_k0_hit as f64 * 8_896.0
            + self.probes_pal_hit as f64 * 590_000.0
            + self.collisions_total as f64 * 77_800.0
            + self.coll_live_remap as f64 * 8_039.0
            + (self.coll_bailouts + self.proactive_blk_exits) as f64 * 120_000.0
            + self.lit_patches as f64 * 25_034.0
            + self.compact_scans as f64 * 78_000.0
            + self.compact_promotions as f64 * 100_000.0;
        (tok_ir + dir_ir + xlate_ir + novel_ir) / self.spec_bytes as f64
    }
}

enum Seg {
    Tokens {
        lits: Vec<u8>,
        cmds: Vec<u32>,
    },
    Palette {
        buf: Vec<u8>,
        pal_sym: [u16; 256],
        k: usize,
        simd_eligible: bool,
    },
}

fn probe_window_u16(
    win: &[u16],
    k_max: usize,
    seen_prefix: &[u64; 4],
    cur_blk_lits: &[u64; 4],
    slack: usize,
    require_blk_free: bool,
) -> (usize, Vec<u16>, [u64; 4], usize) {
    let mut or_all = 0u16;
    for &v in win {
        or_all |= v;
    }
    if or_all & SYM_BASE == 0 {
        return (0, Vec::new(), [0u64; 4], 256);
    }
    let mut seen_m = vec![false; WINDOW];
    let mut markers = Vec::with_capacity(k_max + 1);
    let mut win_used = [0u64; 4];
    for &v in win {
        if v & SYM_BASE != 0 {
            let w = v & 0x7FFF;
            if !seen_m[w as usize] {
                seen_m[w as usize] = true;
                markers.push(w);
                if markers.len() > k_max {
                    return (markers.len(), Vec::new(), win_used, 0);
                }
            }
        } else {
            bitset_set(&mut win_used, v as u8);
        }
    }
    let mut forbidden = win_used;
    if require_blk_free {
        bitset_or(&mut forbidden, cur_blk_lits);
    }
    let free_cnt = 256 - bitset_count(&forbidden);
    let _ = seen_prefix;
    if markers.len() + slack > free_cnt {
        return (markers.len(), Vec::new(), win_used, free_cnt);
    }
    (markers.len(), markers, win_used, free_cnt)
}

fn allocate_palette_codes(
    markers: &[u16],
    win_used: &[u64; 4],
    seen_prefix: &[u64; 4],
    cur_blk_lits: &[u64; 4],
    require_blk_free: bool,
) -> Option<([u16; 256], [bool; 256], [u64; 4], bool, bool)> {
    let k = markers.len();
    let mut forbidden = *win_used;
    if require_blk_free {
        bitset_or(&mut forbidden, cur_blk_lits);
    }
    let mut preferred_clean = *win_used;
    bitset_or(&mut preferred_clean, seen_prefix);
    bitset_or(&mut preferred_clean, cur_blk_lits);

    let hi_all_free = (preferred_clean[2] | preferred_clean[3]) == 0;
    let contig_hi_ok = k <= 128
        && (0..k).all(|i| !bitset_get(&preferred_clean, (0x80 + i) as u8));

    let mut codes = Vec::with_capacity(k);
    if contig_hi_ok {
        for i in 0..k {
            codes.push((0x80 + i) as u8);
        }
    } else {
        // Priority: (1) UTF-8 illegal bytes 0xC0,0xC1,0xF5..0xFF not in forbidden/cur_blk;
        // (2) unseen >= 0x80; (3) unseen < 0x80 (control bytes); (4) not in win_used|cur_blk; (5) not in forbidden
        let mut chosen = [false; 256];
        let mut try_add = |b: u8| {
            if codes.len() < k && !chosen[b as usize] && !bitset_get(&forbidden, b) {
                chosen[b as usize] = true;
                codes.push(b);
            }
        };
        // Tier A: UTF-8 impossible bytes + ASCII control bytes not in preferred_clean
        for b in [0xC0u8, 0xC1, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xFF] {
            if !bitset_get(&preferred_clean, b) {
                try_add(b);
            }
        }
        for b in (0x80u16..256).chain(0u16..0x80) {
            if !bitset_get(&preferred_clean, b as u8) {
                try_add(b as u8);
            }
        }
        for b in (0x80u16..256).chain(0u16..0x80) {
            if !bitset_get(&cur_blk_lits, b as u8) {
                try_add(b as u8);
            }
        }
        for b in (0x80u16..256).chain(0u16..0x80) {
            try_add(b as u8);
        }
    }
    if codes.len() < k {
        return None;
    }

    let mut pal_sym = [0u16; 256];
    let mut is_pal = [false; 256];
    let mut pal_mask = [0u64; 4];
    for x in 0..256 {
        pal_sym[x] = x as u16;
    }
    for (i, &w) in markers.iter().enumerate() {
        let c = codes[i];
        pal_sym[c as usize] = SYM_BASE | w;
        is_pal[c as usize] = true;
        bitset_set(&mut pal_mask, c);
    }
    let is_contig_hi = k <= 128 && (0..256).all(|c| is_pal[c] == (c >= 0x80 && c < 0x80 + k));
    Some((pal_sym, is_pal, pal_mask, is_contig_hi, hi_all_free && is_contig_hi))
}

pub fn simulate_palette_member(
    member: &ParsedMember,
    chunk_kib: usize,
    policy: PalettePolicy,
) -> PaletteRunStats {
    let chunks = plan_chunks(member, chunk_kib);
    let mut st = PaletteRunStats {
        total_raw: member.raw.len(),
        ..Default::default()
    };

    let (probe_stride, rewind_stride, slack, compact_stride, allow_arbitrary_simd) = match policy {
        PalettePolicy::Baseline6A => (163_840, 163_840, 0, usize::MAX, false),
        PalettePolicy::Inv1Pdac => (32_768, 65_536, 16, 262_144, false),
        PalettePolicy::Inv2Ibp => (65_536, 65_536, 0, 524_288, false),
        PalettePolicy::Inv3GhostU8 => (65_536, 65_536, 0, 262_144, false),
        PalettePolicy::Hardened => (65_536, 163_840, 8, 262_144, true),
    };

    let mut reconstructed = Vec::with_capacity(member.raw.len());
    let mut prev_win = [0u8; WINDOW];
    let mut cur_hist = 0usize;

    for (ci, &(b0, b1, comp_bytes, raw_len)) in chunks.iter().enumerate() {
        let op0 = member.block_starts[b0].1;
        let op1 = member.block_starts[b1 - 1].2;

        if ci == 0 {
            let start_o = reconstructed.len();
            for op in &member.ops[op0..op1] {
                match op {
                    Op::Lit(b) => reconstructed.push(*b),
                    Op::Stored(s) => reconstructed.extend_from_slice(s),
                    Op::Match { len, dist } => {
                        let o = reconstructed.len();
                        let s0 = o - *dist as usize;
                        for i in 0..*len as usize {
                            let b = reconstructed[s0 + i];
                            reconstructed.push(b);
                        }
                    }
                    _ => {}
                }
            }
            let c0_len = reconstructed.len() - start_o;
            st.c0_bytes = c0_len;
            let cn = c0_len.min(WINDOW);
            prev_win[WINDOW - cn..WINDOW].copy_from_slice(&reconstructed[reconstructed.len() - cn..]);
            cur_hist = cn;
            continue;
        }

        st.spec_chunks += 1;
        st.spec_bytes += raw_len;

        #[derive(PartialEq, Eq, Clone, Copy)]
        enum Mode {
            Tokens,
            Palette,
            ExtinctK0,
        }

        let mut mode = Mode::Tokens;
        let mut ring: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
        let mut cur_lits: Vec<u8> = Vec::new();
        let mut cur_cmds: Vec<u32> = Vec::new();
        let mut pending: u32 = 0;
        let mut cur_tok_out = 0usize;

        let mut tail_buf: Vec<u8> = Vec::new();
        let mut pal_sym = [0u16; 256];
        let mut is_pal = [false; 256];
        let mut pal_mask = [0u64; 4];
        let mut cur_k = 0usize;
        let mut cur_contig_hi = false;
        let mut cur_hi_clean = false;
        let mut epoch_start = WINDOW;
        let mut last_remap_o = 0usize;
        let mut last_compact_o = WINDOW;

        let mut seen_prefix = [0u64; 4];
        let mut cur_blk_lits = [0u64; 4];
        let mut total_emitted = 0usize;
        let mut cur_probe_stride = probe_stride;
        let mut next_probe_at = probe_stride.max(WINDOW);
        let mut consec_low_free = 0usize;
        let mut bailout_count = 0usize;
        let mut reentries = 0usize;
        let mut chunk_collisions = 0usize;
        let mut is_after_bailout = false;
        let mut palette_locked_out = false;

        let mut segments: Vec<Seg> = Vec::new();

        // Also compute ground-truth reference Phi_k via unbounded ring for exactness check
        let mut ref_ring: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
        for op in &member.ops[op0..op1] {
            match op {
                Op::Lit(b) => {
                    if ref_ring.len() >= WINDOW + 65_536 {
                        let o = ref_ring.len();
                        ref_ring.copy_within(o - WINDOW..o, 0);
                        ref_ring.truncate(WINDOW);
                    }
                    ref_ring.push(*b as u16);
                }
                Op::Stored(s) => {
                    if ref_ring.len() + s.len() > WINDOW + 65_536 {
                        let o = ref_ring.len();
                        ref_ring.copy_within(o - WINDOW..o, 0);
                        ref_ring.truncate(WINDOW);
                    }
                    for &b in s {
                        ref_ring.push(b as u16);
                    }
                }
                Op::Match { len, dist } => {
                    if ref_ring.len() + *len as usize > WINDOW + 65_536 {
                        let o = ref_ring.len();
                        ref_ring.copy_within(o - WINDOW..o, 0);
                        ref_ring.truncate(WINDOW);
                    }
                    let o = ref_ring.len();
                    let s0 = o - *dist as usize;
                    for i in 0..*len as usize {
                        let v = ref_ring[s0 + i];
                        ref_ring.push(v);
                    }
                }
                _ => {}
            }
        }
        let ref_phi: Vec<u16> = ref_ring[ref_ring.len() - WINDOW..].to_vec();

        let close_epoch = |tail_buf: &[u8],
                           epoch_start: &mut usize,
                           end_idx: usize,
                           pal_sym: &[u16; 256],
                           k: usize,
                           contig_hi: bool,
                           hi_clean: bool,
                           segments: &mut Vec<Seg>,
                           st: &mut PaletteRunStats| {
            if end_idx > *epoch_start {
                let slice = tail_buf[*epoch_start..end_idx].to_vec();
                let n = slice.len();
                st.epochs_total += 1;
                let simd_ok = match policy {
                    PalettePolicy::Inv2Ibp => hi_clean,
                    PalettePolicy::Hardened => allow_arbitrary_simd,
                    _ => contig_hi,
                };
                if k == 0 {
                    st.k0_bytes += n;
                } else if simd_ok && k <= 4 {
                    st.pal_k1_4_simd += n;
                } else if simd_ok && k <= 8 {
                    st.pal_k5_8_simd += n;
                } else if simd_ok && k <= 16 {
                    st.pal_k9_16_simd += n;
                } else {
                    st.pal_lut256_bytes += n;
                }
                segments.push(Seg::Palette {
                    buf: slice,
                    pal_sym: *pal_sym,
                    k,
                    simd_eligible: simd_ok,
                });
                *epoch_start = end_idx;
            }
        };

        let flush_pending = |cmds: &mut Vec<u32>, pend: &mut u32| {
            while *pend > MAX_LIT_RUN {
                let take = (*pend).min(MAX_LIT_ONLY);
                cmds.push(LIT_ONLY_TAG | take);
                *pend -= take;
            }
        };
        let finalize_pending = |cmds: &mut Vec<u32>, pend: &mut u32| {
            while *pend > 0 {
                let take = (*pend).min(MAX_LIT_ONLY);
                cmds.push(LIT_ONLY_TAG | take);
                *pend -= take;
            }
        };

        // Track remaining raw fraction as proxy for remaining compressed bytes (for Hardened 16K guard)
        let mut block_op_end_raw = 0usize;
        let _ = &mut block_op_end_raw;

        for op in &member.ops[op0..op1] {
            match op {
                Op::BlockStart { btype, lit_present } => {
                    cur_blk_lits = *lit_present;
                    match policy {
                        PalettePolicy::Hardened => {
                            // Do NOT let a fixed block (all 256 bits) poison seen_prefix!
                            if *btype == 2 {
                                bitset_or(&mut seen_prefix, lit_present);
                            }
                        }
                        _ => {
                            bitset_or(&mut seen_prefix, lit_present);
                        }
                    }

                    // Policy-specific block-boundary collision checks while in Mode::Palette!
                    if mode == Mode::Palette {
                        let o = tail_buf.len();
                        let blk_free = 256 - bitset_count(lit_present);
                        if policy == PalettePolicy::Inv2Ibp {
                            let coll_cnt = bitset_and_count(&pal_mask, lit_present);
                            if blk_free == 0 || coll_cnt > 4 {
                                // Inv2 Attack-2 mitigation: proactive block-boundary fallback!
                                st.proactive_blk_exits += 1;
                                close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                ring.clear();
                                for &x in &tail_buf[o - WINDOW..o] {
                                    ring.push(pal_sym[x as usize]);
                                }
                                cur_lits.clear();
                                cur_cmds.clear();
                                pending = 0;
                                cur_tok_out = 0;
                                mode = Mode::Tokens;
                                is_after_bailout = true;
                                bailout_count += 1;
                                if bailout_count >= 2 {
                                    palette_locked_out = true;
                                }
                                next_probe_at = total_emitted + cur_probe_stride;
                                st.lit_patches += 1;
                            } else if cur_hi_clean && (lit_present[2] | lit_present[3]) != 0 {
                                cur_hi_clean = false;
                            }
                        } else if policy == PalettePolicy::Inv3GhostU8 {
                            // Inv3 GhostU8: block-level active_mask.intersects(&blk_lits_mask)!
                            if bitset_intersects(&pal_mask, lit_present) {
                                st.collisions_total += 1;
                                let mut used_in_win = [0u64; 4];
                                for &x in &tail_buf[o - WINDOW..o] {
                                    bitset_set(&mut used_in_win, x);
                                }
                                let mut live_markers = Vec::new();
                                let mut any_coll_live = false;
                                for c in 0..256 {
                                    if is_pal[c] && bitset_get(&used_in_win, c as u8) {
                                        live_markers.push(pal_sym[c] & 0x7FFF);
                                        if bitset_get(lit_present, c as u8) {
                                            any_coll_live = true;
                                        }
                                    }
                                }
                                if live_markers.is_empty() {
                                    st.coll_dead_k0 += 1;
                                    close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                    for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                                    pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                                    mode = Mode::ExtinctK0;
                                } else if !any_coll_live {
                                    st.coll_dead_reclaim += 1;
                                    close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                    pal_mask = [0u64; 4];
                                    for c in 0..256 {
                                        if is_pal[c] && !bitset_get(&used_in_win, c as u8) {
                                            is_pal[c] = false;
                                            pal_sym[c] = c as u16;
                                        } else if is_pal[c] {
                                            bitset_set(&mut pal_mask, c as u8);
                                        }
                                    }
                                    cur_k = live_markers.len();
                                    cur_contig_hi = cur_k <= 128 && (0..256).all(|c| is_pal[c] == (c >= 0x80 && c < 0x80 + cur_k));
                                } else {
                                    // Try to remap entire window avoiding lit_present!
                                    let mut win_c = [0u64; 4];
                                    for c in 0..256 {
                                        if !is_pal[c] && bitset_get(&used_in_win, c as u8) {
                                            bitset_set(&mut win_c, c as u8);
                                        }
                                    }
                                    if o - WINDOW >= epoch_start {
                                        if let Some((new_sym, new_is, new_mask, new_ch, new_hc)) =
                                            allocate_palette_codes(&live_markers, &win_c, &seen_prefix, lit_present, true)
                                        {
                                            st.coll_live_remap += 1;
                                            close_epoch(&tail_buf, &mut epoch_start, o - WINDOW, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                            let mut old_to_new = [0u8; 256];
                                            for x in 0..256 { old_to_new[x] = x as u8; }
                                            for old_c in 0..256 {
                                                if is_pal[old_c] && bitset_get(&used_in_win, old_c as u8) {
                                                    let target_sym = pal_sym[old_c];
                                                    for new_c in 0..256 {
                                                        if new_is[new_c] && new_sym[new_c] == target_sym {
                                                            old_to_new[old_c] = new_c as u8;
                                                            break;
                                                        }
                                                    }
                                                }
                                            }
                                            for x in &mut tail_buf[o - WINDOW..o] {
                                                *x = old_to_new[*x as usize];
                                            }
                                            pal_sym = new_sym; is_pal = new_is; pal_mask = new_mask;
                                            cur_k = live_markers.len(); cur_contig_hi = new_ch; cur_hi_clean = new_hc;
                                        } else {
                                            // Fallback to Tokens (happens on EVERY fixed block!)
                                            st.coll_bailouts += 1;
                                            close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                            ring.clear();
                                            for &x in &tail_buf[o - WINDOW..o] {
                                                ring.push(pal_sym[x as usize]);
                                            }
                                            cur_lits.clear(); cur_cmds.clear(); pending = 0; cur_tok_out = 0;
                                            mode = Mode::Tokens;
                                            is_after_bailout = true;
                                            bailout_count += 1;
                                            if bailout_count >= 2 {
                                                palette_locked_out = true;
                                            }
                                            next_probe_at = total_emitted + cur_probe_stride;
                                        }
                                    } else {
                                        st.coll_bailouts += 1;
                                        close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                        ring.clear();
                                        for &x in &tail_buf[o - WINDOW..o] {
                                            ring.push(pal_sym[x as usize]);
                                        }
                                        cur_lits.clear(); cur_cmds.clear(); pending = 0; cur_tok_out = 0;
                                        mode = Mode::Tokens;
                                        is_after_bailout = true;
                                        bailout_count += 1;
                                        if bailout_count >= 2 {
                                            palette_locked_out = true;
                                        }
                                        next_probe_at = total_emitted + cur_probe_stride;
                                    }
                                }
                            }
                        }
                    }
                }
                Op::Lit(b) => {
                    let b = *b;
                    match mode {
                        Mode::Tokens => {
                            if ring.len() >= WINDOW + rewind_stride {
                                let o = ring.len();
                                ring.copy_within(o - WINDOW..o, 0);
                                ring.truncate(WINDOW);
                                st.tok_rewinds += 1;
                            }
                            ring.push(b as u16);
                            cur_lits.push(b);
                            pending += 1;
                            cur_tok_out += 1;
                            total_emitted += 1;
                            st.tok_lits += 1;
                        }
                        Mode::ExtinctK0 => {
                            tail_buf.push(b);
                            total_emitted += 1;
                            st.k0_lits += 1;
                        }
                        Mode::Palette => {
                            // Inv2 high_bit_clean downgrade if concrete >= 0x80 arrives
                            if policy == PalettePolicy::Inv2Ibp && cur_hi_clean && !is_pal[b as usize] && b >= 0x80 {
                                cur_hi_clean = false;
                                st.lit_patches += 1;
                            }
                            if !is_pal[b as usize] {
                                tail_buf.push(b);
                                total_emitted += 1;
                                st.pal_lits += 1;
                            } else {
                                // Huffman-trap collision!
                                st.collisions_total += 1;
                                chunk_collisions += 1;
                                let o = tail_buf.len();
                                let mut used_in_win = [0u64; 4];
                                for &x in &tail_buf[o - WINDOW..o] {
                                    bitset_set(&mut used_in_win, x);
                                }
                                let mut live_p_cnt = 0usize;
                                let b_live = bitset_get(&used_in_win, b);
                                for c in 0..256 {
                                    if is_pal[c] && bitset_get(&used_in_win, c as u8) {
                                        live_p_cnt += 1;
                                    }
                                }
                                if live_p_cnt == 0 {
                                    st.coll_dead_k0 += 1;
                                    close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                    for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                                    pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                                    mode = Mode::ExtinctK0;
                                    st.lit_patches += 1;
                                    tail_buf.push(b);
                                    total_emitted += 1;
                                    st.k0_lits += 1;
                                } else if !b_live {
                                    st.coll_dead_reclaim += 1;
                                    close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                    pal_mask = [0u64; 4];
                                    for c in 0..256 {
                                        if is_pal[c] && !bitset_get(&used_in_win, c as u8) {
                                            is_pal[c] = false;
                                            pal_sym[c] = c as u16;
                                        } else if is_pal[c] {
                                            bitset_set(&mut pal_mask, c as u8);
                                        }
                                    }
                                    cur_k = live_p_cnt;
                                    cur_contig_hi = cur_k <= 128 && (0..256).all(|c| is_pal[c] == (c >= 0x80 && c < 0x80 + cur_k));
                                    if policy == PalettePolicy::Inv2Ibp && b >= 0x80 {
                                        cur_hi_clean = false;
                                    }
                                    st.lit_patches += 1;
                                    tail_buf.push(b);
                                    total_emitted += 1;
                                    st.pal_lits += 1;
                                } else {
                                    // Live collision! Check policy thrash guard + free byte!
                                    let allow_remap = match policy {
                                        PalettePolicy::Inv1Pdac => {
                                            o - WINDOW >= epoch_start && o.saturating_sub(last_remap_o) >= WINDOW
                                        }
                                        PalettePolicy::Inv2Ibp => o - WINDOW >= epoch_start,
                                        PalettePolicy::Hardened => {
                                            chunk_collisions <= 4
                                                && o - WINDOW >= epoch_start
                                                && o.saturating_sub(last_remap_o) >= WINDOW
                                        }
                                        _ => false,
                                    };
                                    let mut free_u = None;
                                    if allow_remap {
                                        for pass in 0..2 {
                                            for cand in [0xC0u8, 0xC1, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xFF]
                                                .into_iter()
                                                .chain((0x80u16..256).chain(0u16..0x80).map(|v| v as u8))
                                            {
                                                if !is_pal[cand as usize]
                                                    && !bitset_get(&used_in_win, cand)
                                                    && (pass == 1 || !bitset_get(&cur_blk_lits, cand))
                                                {
                                                    free_u = Some(cand);
                                                    break;
                                                }
                                            }
                                            if free_u.is_some() {
                                                break;
                                            }
                                        }
                                    }
                                    if let Some(u) = free_u {
                                        st.coll_live_remap += 1;
                                        last_remap_o = o;
                                        close_epoch(&tail_buf, &mut epoch_start, o - WINDOW, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                        for x in &mut tail_buf[o - WINDOW..o] {
                                            if *x == b {
                                                *x = u;
                                            }
                                        }
                                        let w_sym = pal_sym[b as usize];
                                        pal_sym[b as usize] = b as u16;
                                        is_pal[b as usize] = false;
                                        pal_sym[u as usize] = w_sym;
                                        is_pal[u as usize] = true;
                                        pal_mask = [0u64; 4];
                                        for c in 0..256 {
                                            if is_pal[c] {
                                                bitset_set(&mut pal_mask, c as u8);
                                            }
                                        }
                                        cur_contig_hi = cur_k <= 128 && (0..256).all(|c| is_pal[c] == (c >= 0x80 && c < 0x80 + cur_k));
                                        if policy == PalettePolicy::Inv2Ibp && b >= 0x80 {
                                            cur_hi_clean = false;
                                        }
                                        st.lit_patches += 1;
                                        tail_buf.push(b);
                                        total_emitted += 1;
                                        st.pal_lits += 1;
                                    } else {
                                        // Clean bailout back to Tokens!
                                        st.coll_bailouts += 1;
                                        close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                        ring.clear();
                                        for &x in &tail_buf[o - WINDOW..o] {
                                            ring.push(pal_sym[x as usize]);
                                        }
                                        cur_lits.clear(); cur_cmds.clear(); pending = 0; cur_tok_out = 0;
                                        mode = Mode::Tokens;
                                        is_after_bailout = true;
                                        bailout_count += 1;
                                        match policy {
                                            PalettePolicy::Hardened => {
                                                // Monotonic: stay in Tokens/6A-only after 1 bailout!
                                                palette_locked_out = true;
                                            }
                                            PalettePolicy::Inv2Ibp | PalettePolicy::Inv3GhostU8 => {
                                                if bailout_count >= 2 {
                                                    palette_locked_out = true;
                                                }
                                            }
                                            PalettePolicy::Inv1Pdac => {
                                                // NO lockout in inv1! Re-probes 32K later!
                                            }
                                            PalettePolicy::Baseline6A => {}
                                        }
                                        next_probe_at = total_emitted + cur_probe_stride;
                                        st.lit_patches += 1;
                                        ring.push(b as u16);
                                        cur_lits.push(b);
                                        pending += 1;
                                        cur_tok_out += 1;
                                        total_emitted += 1;
                                        st.tok_lits += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                Op::Stored(src) => {
                    for &b in src {
                        bitset_set(&mut seen_prefix, b);
                    }
                    st.stored_bytes_total += src.len();
                    if src.len() >= WINDOW && mode != Mode::ExtinctK0 {
                        match mode {
                            Mode::Tokens => {
                                finalize_pending(&mut cur_cmds, &mut pending);
                                st.tok_lits_buf += cur_lits.len();
                                st.tok_cmds += cur_cmds.len();
                                if is_after_bailout {
                                    st.tok_bailout_bytes += cur_tok_out;
                                } else {
                                    st.tok_prefix_bytes += cur_tok_out;
                                }
                                segments.push(Seg::Tokens {
                                    lits: std::mem::take(&mut cur_lits),
                                    cmds: std::mem::take(&mut cur_cmds),
                                });
                                cur_tok_out = 0;
                                tail_buf.clear();
                                tail_buf.resize(WINDOW, 0);
                                epoch_start = WINDOW;
                            }
                            Mode::Palette => {
                                let o = tail_buf.len();
                                close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                            }
                            Mode::ExtinctK0 => unreachable!(),
                        }
                        for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                        pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                        mode = Mode::ExtinctK0;
                        tail_buf.extend_from_slice(src);
                        total_emitted += src.len();
                    } else {
                        match mode {
                            Mode::Tokens => {
                                if ring.len() + src.len() > WINDOW + rewind_stride {
                                    let o = ring.len();
                                    ring.copy_within(o - WINDOW..o, 0);
                                    ring.truncate(WINDOW);
                                    st.tok_rewinds += 1;
                                }
                                for &b in src {
                                    ring.push(b as u16);
                                }
                                cur_lits.extend_from_slice(src);
                                pending += src.len() as u32;
                                flush_pending(&mut cur_cmds, &mut pending);
                                cur_tok_out += src.len();
                                total_emitted += src.len();
                            }
                            Mode::ExtinctK0 => {
                                tail_buf.extend_from_slice(src);
                                total_emitted += src.len();
                            }
                            Mode::Palette => {
                                let has_coll = src.iter().any(|&b| is_pal[b as usize]);
                                if !has_coll {
                                    if policy == PalettePolicy::Inv2Ibp && cur_hi_clean && src.iter().any(|&b| b >= 0x80) {
                                        cur_hi_clean = false;
                                    }
                                    tail_buf.extend_from_slice(src);
                                    total_emitted += src.len();
                                } else {
                                    let o = tail_buf.len();
                                    st.collisions_total += 1;
                                    st.coll_bailouts += 1;
                                    close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                                    ring.clear();
                                    for &x in &tail_buf[o - WINDOW..o] {
                                        ring.push(pal_sym[x as usize]);
                                    }
                                    cur_lits.clear(); cur_cmds.clear(); pending = 0; cur_tok_out = 0;
                                    mode = Mode::Tokens;
                                    is_after_bailout = true;
                                    bailout_count += 1;
                                    if policy == PalettePolicy::Hardened || ((policy == PalettePolicy::Inv2Ibp || policy == PalettePolicy::Inv3GhostU8) && bailout_count >= 2) {
                                        palette_locked_out = true;
                                    }
                                    next_probe_at = total_emitted + cur_probe_stride;
                                    st.lit_patches += 1;
                                    for &b in src {
                                        ring.push(b as u16);
                                    }
                                    cur_lits.extend_from_slice(src);
                                    pending += src.len() as u32;
                                    flush_pending(&mut cur_cmds, &mut pending);
                                    cur_tok_out += src.len();
                                    total_emitted += src.len();
                                }
                            }
                        }
                    }
                }
                Op::Match { len, dist } => {
                    let l = *len as usize;
                    let d = *dist as usize;
                    match mode {
                        Mode::Tokens => {
                            if ring.len() + l > WINDOW + rewind_stride {
                                let o = ring.len();
                                ring.copy_within(o - WINDOW..o, 0);
                                ring.truncate(WINDOW);
                                st.tok_rewinds += 1;
                            }
                            let o = ring.len();
                            let s0 = o - d;
                            for i in 0..l {
                                let v = ring[s0 + i];
                                ring.push(v);
                            }
                            flush_pending(&mut cur_cmds, &mut pending);
                            let cmd = (pending << 23) | (((l as u32) - 3) << 15) | ((d as u32) - 1);
                            cur_cmds.push(cmd);
                            pending = 0;
                            cur_tok_out += l;
                            total_emitted += l;
                            st.tok_matches += 1;
                            st.tok_match_bytes += l;
                        }
                        Mode::ExtinctK0 => {
                            let o = tail_buf.len();
                            let s0 = o - d;
                            for i in 0..l {
                                let b = tail_buf[s0 + i];
                                tail_buf.push(b);
                            }
                            total_emitted += l;
                            st.k0_matches += 1;
                            st.k0_match_bytes += l;
                        }
                        Mode::Palette => {
                            let o = tail_buf.len();
                            let s0 = o - d;
                            for i in 0..l {
                                let b = tail_buf[s0 + i];
                                tail_buf.push(b);
                            }
                            total_emitted += l;
                            st.pal_matches += 1;
                            st.pal_match_bytes += l;
                        }
                    }
                }
                Op::BlockEnd => {}
            }

            // Probe check in Mode::Tokens
            if mode == Mode::Tokens && total_emitted >= next_probe_at && total_emitted >= WINDOW {
                let win = &ring[ring.len() - WINDOW..];
                if policy == PalettePolicy::Baseline6A || palette_locked_out {
                    // Only check K == 0 extinction!
                    let mut or_all = 0u16;
                    for &v in win {
                        or_all |= v;
                    }
                    if or_all & SYM_BASE == 0 {
                        st.probes_k0_hit += 1;
                        finalize_pending(&mut cur_cmds, &mut pending);
                        st.tok_lits_buf += cur_lits.len();
                        st.tok_cmds += cur_cmds.len();
                        if is_after_bailout {
                            st.tok_bailout_bytes += cur_tok_out;
                        } else {
                            st.tok_prefix_bytes += cur_tok_out;
                        }
                        segments.push(Seg::Tokens {
                            lits: std::mem::take(&mut cur_lits),
                            cmds: std::mem::take(&mut cur_cmds),
                        });
                        cur_tok_out = 0;
                        tail_buf.clear();
                        tail_buf.extend(win.iter().map(|&v| v as u8));
                        epoch_start = WINDOW;
                        for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                        pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                        mode = Mode::ExtinctK0;
                    } else {
                        st.probes_fail += 1;
                        next_probe_at = total_emitted + cur_probe_stride;
                    }
                } else {
                    // Remaining work guard for Hardened policy: require remaining raw >= 64K (approx 16K comp)
                    let rem_raw = raw_len.saturating_sub(total_emitted);
                    let rem_comp_est = if raw_len > 0 {
                        (comp_bytes as u128 * rem_raw as u128 / raw_len as u128) as usize
                    } else {
                        0
                    };
                    let skip_for_blk_gate = (policy == PalettePolicy::Inv2Ibp || policy == PalettePolicy::Inv3GhostU8)
                        && (256 - bitset_count(&cur_blk_lits) == 0);
                    if skip_for_blk_gate {
                        // Still check K == 0 fast OR check!
                        let mut or_all = 0u16;
                        for &v in win {
                            or_all |= v;
                        }
                        if or_all & SYM_BASE == 0 {
                            st.probes_k0_hit += 1;
                            finalize_pending(&mut cur_cmds, &mut pending);
                            st.tok_lits_buf += cur_lits.len();
                            st.tok_cmds += cur_cmds.len();
                            if is_after_bailout { st.tok_bailout_bytes += cur_tok_out; } else { st.tok_prefix_bytes += cur_tok_out; }
                            segments.push(Seg::Tokens { lits: std::mem::take(&mut cur_lits), cmds: std::mem::take(&mut cur_cmds) });
                            cur_tok_out = 0;
                            tail_buf.clear();
                            tail_buf.extend(win.iter().map(|&v| v as u8));
                            epoch_start = WINDOW;
                            for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                            pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                            mode = Mode::ExtinctK0;
                        } else {
                            st.probes_skipped_gate += 1;
                            next_probe_at = total_emitted + cur_probe_stride;
                        }
                    } else {
                        let req_blk_free = policy == PalettePolicy::Inv2Ibp || policy == PalettePolicy::Inv3GhostU8;
                        let (k, markers, win_used, free_cnt) =
                            probe_window_u16(win, 128, &seen_prefix, &cur_blk_lits, slack, req_blk_free);
                        if k == 0 {
                            st.probes_k0_hit += 1;
                            finalize_pending(&mut cur_cmds, &mut pending);
                            st.tok_lits_buf += cur_lits.len();
                            st.tok_cmds += cur_cmds.len();
                            if is_after_bailout { st.tok_bailout_bytes += cur_tok_out; } else { st.tok_prefix_bytes += cur_tok_out; }
                            segments.push(Seg::Tokens { lits: std::mem::take(&mut cur_lits), cmds: std::mem::take(&mut cur_cmds) });
                            cur_tok_out = 0;
                            tail_buf.clear();
                            tail_buf.extend(win.iter().map(|&v| v as u8));
                            epoch_start = WINDOW;
                            for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                            pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                            mode = Mode::ExtinctK0;
                        } else if !markers.is_empty() && (policy != PalettePolicy::Hardened || rem_comp_est >= 16_384) {
                            if let Some((ps, ip, pm, ch, hc)) = allocate_palette_codes(
                                &markers,
                                &win_used,
                                &seen_prefix,
                                &cur_blk_lits,
                                req_blk_free,
                            ) {
                                st.probes_pal_hit += 1;
                                if is_after_bailout {
                                    st.reentries_after_bailout += 1;
                                    reentries += 1;
                                    let _ = reentries;
                                }
                                finalize_pending(&mut cur_cmds, &mut pending);
                                st.tok_lits_buf += cur_lits.len();
                                st.tok_cmds += cur_cmds.len();
                                if is_after_bailout { st.tok_bailout_bytes += cur_tok_out; } else { st.tok_prefix_bytes += cur_tok_out; }
                                segments.push(Seg::Tokens { lits: std::mem::take(&mut cur_lits), cmds: std::mem::take(&mut cur_cmds) });
                                cur_tok_out = 0;
                                // Build reverse marker->code lookup to encode 32 KiB window
                                let mut m2c = vec![0u8; WINDOW];
                                for c in 0..256 {
                                    if ip[c] {
                                        m2c[(ps[c] & 0x7FFF) as usize] = c as u8;
                                    }
                                }
                                tail_buf.clear();
                                tail_buf.reserve(raw_len.saturating_sub(total_emitted) + WINDOW);
                                for &v in win {
                                    if v & SYM_BASE != 0 {
                                        tail_buf.push(m2c[(v & 0x7FFF) as usize]);
                                    } else {
                                        tail_buf.push(v as u8);
                                    }
                                }
                                epoch_start = WINDOW;
                                last_compact_o = WINDOW;
                                last_remap_o = 0;
                                pal_sym = ps;
                                is_pal = ip;
                                pal_mask = pm;
                                cur_k = k;
                                cur_contig_hi = ch;
                                cur_hi_clean = hc;
                                mode = Mode::Palette;
                                st.lit_patches += 1;
                            } else {
                                st.probes_fail += 1;
                                next_probe_at = total_emitted + cur_probe_stride;
                            }
                        } else {
                            st.probes_fail += 1;
                            if policy == PalettePolicy::Hardened && free_cnt < 16 {
                                consec_low_free += 1;
                                if consec_low_free >= 2 {
                                    cur_probe_stride = (cur_probe_stride * 2).min(262_144);
                                }
                            } else {
                                consec_low_free = 0;
                            }
                            next_probe_at = total_emitted + cur_probe_stride;
                        }
                    }
                }
            }

            // Periodic compaction check in Mode::Palette
            if mode == Mode::Palette && cur_k > 4 && tail_buf.len() >= last_compact_o + compact_stride {
                let o = tail_buf.len();
                last_compact_o = o;
                st.compact_scans += 1;
                let mut used_in_win = [0u64; 4];
                for &x in &tail_buf[o - WINDOW..o] {
                    bitset_set(&mut used_in_win, x);
                }
                let mut live_markers = Vec::new();
                let mut win_c = [0u64; 4];
                for c in 0..256 {
                    if bitset_get(&used_in_win, c as u8) {
                        if is_pal[c] {
                            live_markers.push(pal_sym[c] & 0x7FFF);
                        } else {
                            bitset_set(&mut win_c, c as u8);
                        }
                    }
                }
                let tier_of = |k: usize| -> usize {
                    if k == 0 { 0 } else if k <= 4 { 1 } else if k <= 8 { 2 } else if k <= 16 { 3 } else { 4 }
                };
                if live_markers.is_empty() {
                    st.compact_promotions += 1;
                    close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                    for x in 0..256 { pal_sym[x] = x as u16; is_pal[x] = false; }
                    pal_mask = [0u64; 4]; cur_k = 0; cur_contig_hi = false; cur_hi_clean = false;
                    mode = Mode::ExtinctK0;
                    st.lit_patches += 1;
                } else if tier_of(live_markers.len()) < tier_of(cur_k) && o - WINDOW >= epoch_start {
                    let req_blk_free = policy == PalettePolicy::Inv2Ibp || policy == PalettePolicy::Inv3GhostU8;
                    if let Some((new_sym, new_is, new_mask, new_ch, new_hc)) =
                        allocate_palette_codes(&live_markers, &win_c, &seen_prefix, &cur_blk_lits, req_blk_free)
                    {
                        st.compact_promotions += 1;
                        close_epoch(&tail_buf, &mut epoch_start, o - WINDOW, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                        let mut old_to_new = [0u8; 256];
                        for x in 0..256 { old_to_new[x] = x as u8; }
                        for old_c in 0..256 {
                            if is_pal[old_c] && bitset_get(&used_in_win, old_c as u8) {
                                let tsym = pal_sym[old_c];
                                for new_c in 0..256 {
                                    if new_is[new_c] && new_sym[new_c] == tsym {
                                        old_to_new[old_c] = new_c as u8;
                                        break;
                                    }
                                }
                            }
                        }
                        for x in &mut tail_buf[o - WINDOW..o] {
                            *x = old_to_new[*x as usize];
                        }
                        pal_sym = new_sym; is_pal = new_is; pal_mask = new_mask;
                        cur_k = live_markers.len(); cur_contig_hi = new_ch; cur_hi_clean = new_hc;
                        st.lit_patches += 1;
                    }
                }
            }
        }

        // Finalize chunk & extract Phi_k
        let chunk_phi: Vec<u16> = match mode {
            Mode::Tokens => {
                finalize_pending(&mut cur_cmds, &mut pending);
                st.tok_lits_buf += cur_lits.len();
                st.tok_cmds += cur_cmds.len();
                if is_after_bailout { st.tok_bailout_bytes += cur_tok_out; } else { st.tok_prefix_bytes += cur_tok_out; }
                segments.push(Seg::Tokens { lits: cur_lits, cmds: cur_cmds });
                ring[ring.len() - WINDOW..].to_vec()
            }
            Mode::Palette | Mode::ExtinctK0 => {
                let o = tail_buf.len();
                st.peak_tail_bytes = st.peak_tail_bytes.max(o.saturating_sub(WINDOW));
                close_epoch(&tail_buf, &mut epoch_start, o, &pal_sym, cur_k, cur_contig_hi, cur_hi_clean, &mut segments, &mut st);
                tail_buf[o - WINDOW..o].iter().map(|&x| pal_sym[x as usize]).collect()
            }
        };
        assert_eq!(chunk_phi, ref_phi, "Phi_k mismatch on chunk {} under {:?}", ci, policy);

        // Pass 2 resolve & verify byte-exact equality!
        let chunk_start_in_out = reconstructed.len();
        for seg in segments {
            match seg {
                Seg::Tokens { lits, cmds } => {
                    // Track local window from current end of reconstructed!
                    let mut seg_win = prev_win;
                    let emitted_so_far = reconstructed.len() - chunk_start_in_out;
                    if emitted_so_far > 0 {
                        if emitted_so_far >= WINDOW {
                            seg_win.copy_from_slice(&reconstructed[reconstructed.len() - WINDOW..]);
                        } else {
                            seg_win.copy_within(emitted_so_far..WINDOW, 0);
                            seg_win[WINDOW - emitted_so_far..WINDOW]
                                .copy_from_slice(&reconstructed[chunk_start_in_out..]);
                        }
                    }
                    let h = (cur_hist + emitted_so_far).min(WINDOW);
                    replay_tokens_exact(&lits, &cmds, &seg_win, h, &mut reconstructed)
                        .expect("replay_tokens_exact failed");
                }
                Seg::Palette { buf, pal_sym: ps, k, .. } => {
                    if k == 0 {
                        reconstructed.extend_from_slice(&buf);
                    } else {
                        let mut lut = [0u8; 256];
                        for x in 0..256 {
                            let v = ps[x];
                            if v & SYM_BASE != 0 {
                                let w = (v & 0x7FFF) as usize;
                                assert!(w >= WINDOW - cur_hist, "Short-history bot leaked into Palette!");
                                lut[x] = prev_win[w];
                            } else {
                                lut[x] = v as u8;
                            }
                        }
                        reconstructed.extend(buf.iter().map(|&b| lut[b as usize]));
                    }
                }
            }
        }
        let chunk_out_len = reconstructed.len() - chunk_start_in_out;
        assert_eq!(chunk_out_len, raw_len, "Chunk {} raw_len mismatch", ci);
        // Update prev_win & cur_hist
        if chunk_out_len >= WINDOW {
            prev_win.copy_from_slice(&reconstructed[reconstructed.len() - WINDOW..]);
            cur_hist = WINDOW;
        } else {
            prev_win.copy_within(chunk_out_len..WINDOW, 0);
            prev_win[WINDOW - chunk_out_len..WINDOW]
                .copy_from_slice(&reconstructed[chunk_start_in_out..]);
            cur_hist = (cur_hist + chunk_out_len).min(WINDOW);
        }
    }

    assert_eq!(reconstructed, member.raw, "Byte mismatch under {:?}", policy);
    assert_eq!(crc32fast::hash(&reconstructed), member.crc32, "CRC mismatch under {:?}", policy);
    st.verified_exact = true;
    st
}
