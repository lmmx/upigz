#![forbid(unsafe_code)]

use crate::deflate::*;

#[derive(Default, Clone, Debug)]
pub struct DiopSimResult {
    pub n_chunks: usize,
    pub threads: usize,
    pub total_raw: usize,
    pub u_est: usize,
    pub in_out_bytes: usize,
    pub spill_bytes: usize,
    pub self_overlap_bytes: usize,
    pub max_chunk_disp: usize,
    pub bytes_shifted: usize,
    // Exact cold 64B cache-line writes
    pub p1_cold_out_bytes: usize,
    pub p2_new_cold_out_bytes: usize,
    // Cut-bridge accounting (both raw interval [min,max) as proposed AND deduplicated sparse placed union)
    pub raw_bridge_bytes: usize,
    pub raw_bridge_virgin_fault_bytes: usize,
    pub sparse_bridge_bytes_per_cut: usize,
    pub sparse_bridge_union_bytes: usize,
    // Cold writes B/B (out + spill + bridge + tok_pa)
    pub cold_writes_raw_bridge_bb: f64,
    pub cold_writes_sparse_bridge_bb: f64,
    // Estimated evicted DRAM traffic (R+W B/B) when working set > 20 MiB LLC!
    pub evicted_dram_rw_bb: f64,
    // Byte-exact Pass-2 verification
    pub literal_order_corrupted_bytes: usize,
    pub fixed_order_corrupted_bytes: usize,
    pub sign_flips_inside_partitions: usize,
}

/// Actually execute DIOP-IBP Pass 1 placement + Pass 2 parallel cut-bridge compaction
/// on real chunk bytes, testing BOTH inv2's literal Step-4c order (U<=G then U>G) AND
/// the corrected order (U>G right-to-left, then U<=G left-to-right)!
pub fn simulate_diop_exact(
    member: &ParsedMember,
    chunk_kib: usize,
    threads: usize,
    u_est_override: Option<usize>,
    pa_tok_bb: f64,
) -> DiopSimResult {
    let chunks = plan_chunks(member, chunk_kib);
    let n = chunks.len();
    let total_raw = member.raw.len();
    let total_comp: usize = chunks.iter().map(|c| c.2).sum();
    let u_est = u_est_override.unwrap_or(total_raw);

    // Exact chunk raw slices
    let mut u = vec![0usize; n + 1];
    for k in 0..n {
        u[k + 1] = u[k] + chunks[k].3;
    }
    assert_eq!(u[n], total_raw);

    // Proportional guesses G_k in [0 .. u_est]
    let mut g = vec![0usize; n + 1];
    let mut acc_c = 0usize;
    for k in 0..n {
        g[k] = if k == 0 {
            0
        } else {
            ((acc_c as u128 * u_est as u128) / total_comp.max(1) as u128) as usize
        };
        acc_c += chunks[k].2;
    }
    g[n] = u_est;

    // Pass 1: Place chunk bytes into `out_p1[g[k]..g[k]+placed]` and excess into `ovf[k]`
    let out_alloc_len = u_est.max(total_raw);
    let mut out_p1 = vec![0u8; out_alloc_len];
    let mut placed_lens = vec![0usize; n];
    let mut ovf: Vec<Vec<u8>> = vec![Vec::new(); n];
    let n_lines = (out_alloc_len + 63) / 64;
    let mut touched_p1_line = vec![false; n_lines];
    let mut placed_byte_mask = vec![false; out_alloc_len];

    let mut res = DiopSimResult {
        n_chunks: n,
        threads,
        total_raw,
        u_est,
        ..Default::default()
    };

    for k in 0..n {
        let raw_k = &member.raw[u[k]..u[k + 1]];
        let cap_k = g[k + 1].saturating_sub(g[k]);
        let placed = raw_k.len().min(cap_k);
        let spill = raw_k.len() - placed;
        placed_lens[k] = placed;
        if placed > 0 {
            out_p1[g[k]..g[k] + placed].copy_from_slice(&raw_k[..placed]);
            let l0 = g[k] / 64;
            let l1 = (g[k] + placed + 63) / 64;
            for l in l0..l1.min(n_lines) {
                touched_p1_line[l] = true;
            }
            for i in g[k]..g[k] + placed {
                placed_byte_mask[i] = true;
            }
        }
        if spill > 0 {
            ovf[k].extend_from_slice(&raw_k[placed..]);
        }
        res.in_out_bytes += placed;
        res.spill_bytes += spill;
        res.p1_cold_out_bytes += placed;

        let ov_lo = g[k].max(u[k]);
        let ov_hi = (g[k] + placed).min(u[k + 1]);
        if ov_hi > ov_lo {
            res.self_overlap_bytes += ov_hi - ov_lo;
        }
        let disp = g[k].abs_diff(u[k]);
        res.max_chunk_disp = res.max_chunk_disp.max(disp);
        if g[k] != u[k] || spill > 0 {
            res.bytes_shifted += raw_k.len();
        }
    }

    // Count untouched lines in [0..total_raw) that become cold in Pass 2
    let final_lines = (total_raw + 63) / 64;
    let mut untouched = 0usize;
    for l in 0..final_lines {
        if !touched_p1_line[l] {
            untouched += 1;
        }
    }
    res.p2_new_cold_out_bytes = untouched * 64;

    // Partition chunks into P = min(threads, n) partitions
    let p_cnt = threads.min(n).max(1);
    let mut cuts = Vec::with_capacity(p_cnt + 1);
    cuts.push(0usize);
    for p in 1..p_cnt {
        cuts.push((p * n) / p_cnt);
    }
    cuts.push(n);

    // Compute cut-bridges for p = 1..p_cnt-1
    let mut bridges: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    let mut in_any_sparse_bridge = vec![false; out_alloc_len];
    for p in 1..p_cnt {
        let cc = cuts[p];
        let lo = g[cc].min(u[cc]).min(out_alloc_len);
        let hi = g[cc].max(u[cc]).min(out_alloc_len);
        let span = hi.saturating_sub(lo);
        res.raw_bridge_bytes += span;
        let mut placed_in_span = 0usize;
        for i in lo..hi {
            if placed_byte_mask[i] {
                placed_in_span += 1;
                in_any_sparse_bridge[i] = true;
            }
        }
        res.raw_bridge_virgin_fault_bytes += span - placed_in_span;
        res.sparse_bridge_bytes_per_cut += placed_in_span;
        bridges.push((lo, hi, out_p1[lo..hi].to_vec()));
    }
    res.sparse_bridge_union_bytes = in_any_sparse_bridge.iter().filter(|&&x| x).count();

    // Count intra-partition sign flips (U_k <= G_k followed by U_{k+1} > G_{k+1}, or Chunk 0 spill into Chunk 1)
    for p in 0..p_cnt {
        let a0 = cuts[p];
        let a1 = cuts[p + 1];
        for k in a0..a1.saturating_sub(1) {
            if u[k] <= g[k] && u[k + 1] > g[k + 1] {
                res.sign_flips_inside_partitions += 1;
            }
        }
    }

    // Helper: actually execute Pass 2 across all P partitions using disjoint target slices
    // & read-only bridges + ovf!
    let run_pass2 = |literal_order: bool| -> usize {
        let mut out = out_p1.clone();
        // Split `out[..total_raw]` into P disjoint target slices (exactly as DIOP Step 4b specifies!)
        // We simulate each partition reading ONLY from its own slice [U_{a_p}..U_{a_{p+1}}) OR bridges OR ovf!
        let mut slice_ptrs: Vec<Vec<u8>> = (0..p_cnt)
            .map(|p| {
                let s0 = u[cuts[p]];
                let s1 = if p == p_cnt - 1 {
                    out_alloc_len
                } else {
                    u[cuts[p + 1]]
                };
                out[s0..s1].to_vec()
            })
            .collect();

        for p in 0..p_cnt {
            let a0 = cuts[p];
            let a1 = cuts[p + 1];
            let p_u0 = u[a0];
            let p_u1 = if p == p_cnt - 1 { out_alloc_len } else { u[a1] };
            let own = &mut slice_ptrs[p];

            // Build chunk processing order inside partition p:
            let mut order: Vec<usize> = Vec::with_capacity(a1 - a0);
            if literal_order {
                // Literally as written in inv2 PROPOSAL §2.1 Step 4c:
                // "chunks with U_k <= G_k left-to-right; chunks with U_k > G_k right-to-left"
                for k in a0..a1 {
                    if u[k] <= g[k] {
                        order.push(k);
                    }
                }
                for k in (a0..a1).rev() {
                    if u[k] > g[k] {
                        order.push(k);
                    }
                }
            } else {
                // Corrected topological order: right-shifts (U_k > G_k) right-to-left FIRST,
                // then left-shifts (U_k <= G_k) left-to-right SECOND!
                for k in (a0..a1).rev() {
                    if u[k] > g[k] {
                        order.push(k);
                    }
                }
                for k in a0..a1 {
                    if u[k] <= g[k] {
                        order.push(k);
                    }
                }
            }

            let read_src_byte = |global_pos: usize, own_slice: &[u8]| -> Option<u8> {
                if global_pos >= p_u0 && global_pos < p_u1 {
                    Some(own_slice[global_pos - p_u0])
                } else {
                    // Must come from one of our adjacent cut-bridges (p-1 or p)!
                    if p > 0 {
                        let (lo, hi, ref bdata) = bridges[p - 1];
                        if global_pos >= lo && global_pos < hi {
                            return Some(bdata[global_pos - lo]);
                        }
                    }
                    if p < p_cnt - 1 {
                        let (lo, hi, ref bdata) = bridges[p];
                        if global_pos >= lo && global_pos < hi {
                            return Some(bdata[global_pos - lo]);
                        }
                    }
                    None
                }
            };

            for k in order {
                let placed = placed_lens[k];
                let dst_base = u[k] - p_u0;
                if u[k] <= g[k] {
                    // Left-shift (forward): placed bytes then ovf
                    for i in 0..placed {
                        let b = read_src_byte(g[k] + i, own).unwrap_or(0xEE);
                        own[dst_base + i] = b;
                    }
                    for (i, &b) in ovf[k].iter().enumerate() {
                        own[dst_base + placed + i] = b;
                    }
                } else {
                    // Right-shift (backward): ovf first, then placed bytes in reverse
                    for (i, &b) in ovf[k].iter().enumerate() {
                        own[dst_base + placed + i] = b;
                    }
                    for i in (0..placed).rev() {
                        let b = read_src_byte(g[k] + i, own).unwrap_or(0xEE);
                        own[dst_base + i] = b;
                    }
                }
            }
        }

        // Reassemble and count exact corrupted bytes!
        out.clear();
        for (p, s) in slice_ptrs.into_iter().enumerate() {
            let need = u[cuts[p + 1]] - u[cuts[p]];
            out.extend_from_slice(&s[..need]);
        }
        let mut bad = 0usize;
        for i in 0..total_raw {
            if out[i] != member.raw[i] {
                bad += 1;
            }
        }
        bad
    };

    res.literal_order_corrupted_bytes = run_pass2(true);
    res.fixed_order_corrupted_bytes = run_pass2(false);

    // Cold writes B/B (exact formula matching inv2 + Phase A token writes)
    let raw_b = total_raw.max(1) as f64;
    let tok_bytes = pa_tok_bb * raw_b;
    res.cold_writes_raw_bridge_bb = (res.p1_cold_out_bytes
        + res.spill_bytes
        + res.p2_new_cold_out_bytes
        + res.raw_bridge_bytes) as f64
        / raw_b
        + pa_tok_bb;
    res.cold_writes_sparse_bridge_bb = (res.p1_cold_out_bytes
        + res.spill_bytes
        + res.p2_new_cold_out_bytes
        + res.sparse_bridge_union_bytes) as f64
        / raw_b
        + pa_tok_bb;

    // Evicted DRAM R+W traffic (when total_raw > 20 MiB LLC, Pass 1 writes evict before Pass 2 reads!)
    // Pass 1 writes: in_out (1 WB) + spill (1 WB) + tok_pa (1 WB)
    // Bridge copy (sparse): read from out + write to bridge + read in Pass 2 = 2..3x sparse_bridge
    // Pass 2: read in_out (evicted) + read spill + read tok_pa + write ALL shifted/resolved bytes (total_raw - c0_unshifted)
    // Note: if g[0] == u[0] == 0, chunk 0 placed bytes don't move in Pass 2!
    let c0_unmoved = placed_lens[0];
    let p2_written = total_raw.saturating_sub(c0_unmoved);
    let p2_read_in_out = res.in_out_bytes.saturating_sub(c0_unmoved);
    res.evicted_dram_rw_bb = (res.in_out_bytes as f64 // P1 write out
        + res.spill_bytes as f64 // P1 write ovf
        + tok_bytes // P1 write tok
        + 2.0 * res.sparse_bridge_union_bytes as f64 // bridge write + read (read from out already counted or extra)
        + p2_read_in_out as f64 // P2 read evicted out
        + res.spill_bytes as f64 // P2 read ovf
        + tok_bytes // P2 read tok
        + p2_written as f64) // P2 write final out
        / raw_b;

    res
}
