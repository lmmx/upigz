#![forbid(unsafe_code)]

use crate::deflate::*;
use std::collections::BinaryHeap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub cmd_idx: u32,
    pub lit_pos: u32,
    pub out_pos: u32,
}

pub fn build_anchors(lits_len: usize, cmds: &[u32], stride: usize) -> Vec<Anchor> {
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
    anchors.push(Anchor {
        cmd_idx: cmds.len() as u32,
        lit_pos: lits_len as u32,
        out_pos: op,
    });
    anchors
}

pub fn run_ring_u16_range(
    lits: &[u8],
    cmds: &[u32],
    start_cmd: usize,
    end_cmd: usize,
    start_lp: usize,
    rewind_at: usize,
) -> ([u16; WINDOW], usize) {
    let mut ring = vec![0u16; rewind_at + 1024];
    for i in 0..WINDOW {
        ring[i] = SYM_BASE | (i as u16);
    }
    let mut o = WINDOW;
    let mut lp = start_lp;
    let mut rewinds = 0usize;
    for &cmd in &cmds[start_cmd..end_cmd] {
        if cmd < LIT_ONLY_TAG {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if o + lr + len >= rewind_at {
                ring.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
                rewinds += 1;
            }
            for i in 0..lr {
                ring[o + i] = lits[lp + i] as u16;
            }
            lp += lr;
            o += lr;
            let s0 = o - dist;
            for i in 0..len {
                ring[o + i] = ring[s0 + i];
            }
            o += len;
        } else {
            let mut rem = (cmd & MAX_LIT_ONLY) as usize;
            while rem > 0 {
                let cap = rewind_at.saturating_sub(o);
                if cap == 0 {
                    ring.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                    rewinds += 1;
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
    let mut phi = [0u16; WINDOW];
    phi.copy_from_slice(&ring[o - WINDOW..o]);
    (phi, rewinds)
}

#[derive(Default, Clone, Debug)]
pub struct TailPhiStats {
    pub spec_chunks: usize,
    pub spec_bytes: usize,
    pub total_cmds: usize,
    pub tail_ring_cmds: usize,
    pub tail_ring_bytes: usize,
    pub s3_hops: usize,
    pub s3_blks_visited: usize,
    pub s3_total_blks: usize,
    pub s3_cmds_scanned: usize,
    pub k0_tail_chunks: usize,
    pub pre_gate_bailouts: usize, // K_tail > k_max (skipped S3 completely!)
    pub mid_trace_bailouts: usize, // hops > hop_budget (wasted S3 hops + full ring!)
    pub s3_success_chunks: usize,
    pub short_chunks: usize,
    pub bailout_ring_cmds: usize,
    pub sum_k_tail: usize,
    pub max_k_tail: usize,
    pub anchor_bytes_total: usize,
    pub verified_exact: bool,
}

impl TailPhiStats {
    pub fn bailout_pct(&self) -> f64 {
        if self.spec_chunks == 0 {
            return 0.0;
        }
        100.0 * (self.pre_gate_bailouts + self.mid_trace_bailouts) as f64 / self.spec_chunks as f64
    }
}

pub fn simulate_tailphi_member(
    member: &ParsedMember,
    chunk_kib: usize,
    tail_target: usize,
    k_max: usize,
    dump_path: Option<&Path>,
) -> TailPhiStats {
    let chunks = plan_chunks(member, chunk_kib);
    let mut st = TailPhiStats::default();
    let mut dump_chunks: Vec<(Vec<u8>, Vec<u32>, usize)> = Vec::new();

    for &(b0, b1, _, _raw_len) in chunks.iter().skip(1) {
        let (lits, cmds, total_out) = encode_chunk_tokens(member, b0, b1);
        st.spec_chunks += 1;
        st.spec_bytes += total_out;
        st.total_cmds += cmds.len();
        if dump_path.is_some() {
            dump_chunks.push((lits.clone(), cmds.clone(), total_out));
        }

        // Ground-truth Phi_k
        let (ref_phi, _) = run_ring_u16_range(&lits, &cmds, 0, cmds.len(), 0, WINDOW + 65_536);

        let anchors = build_anchors(lits.len(), &cmds, 16);
        st.anchor_bytes_total += anchors.len() * 12;

        let a_star = if total_out <= tail_target + WINDOW {
            0usize
        } else {
            let target = (total_out - tail_target) as u32;
            let n = anchors.len() - 1;
            let idx = anchors[..n]
                .partition_point(|a| a.out_pos <= target)
                .saturating_sub(1);
            if (anchors[idx].out_pos as usize) < WINDOW {
                0
            } else {
                idx
            }
        };
        let b_pos = anchors[a_star].out_pos as usize;
        let start_cmd = anchors[a_star].cmd_idx as usize;
        let start_lp = anchors[a_star].lit_pos as usize;

        let (mut phi, _) = run_ring_u16_range(&lits, &cmds, start_cmd, cmds.len(), start_lp, WINDOW + 32_768);
        st.tail_ring_cmds += cmds.len() - start_cmd;
        st.tail_ring_bytes += total_out - b_pos;

        if b_pos == 0 {
            st.short_chunks += 1;
            assert_eq!(phi, ref_phi, "TailPhi short chunk mismatch");
            continue;
        }

        let mut seen = [false; WINDOW];
        let mut uniq_u: Vec<u16> = Vec::with_capacity(k_max + 1);
        let mut pre_bail = false;
        for &v in phi.iter() {
            if v & SYM_BASE != 0 {
                let u = v & 0x7FFF;
                if !seen[u as usize] {
                    seen[u as usize] = true;
                    uniq_u.push(u);
                }
            }
        }
        let k_tail_true = uniq_u.len();
        st.sum_k_tail += k_tail_true;
        st.max_k_tail = st.max_k_tail.max(k_tail_true);

        if k_tail_true == 0 {
            st.k0_tail_chunks += 1;
            assert_eq!(phi, ref_phi, "TailPhi k0 mismatch");
            continue;
        }
        if k_tail_true > k_max {
            pre_bail = true;
        }

        let mut mid_bail = false;
        if !pre_bail {
            let hop_budget = (start_cmd / 6).max(4096);
            let n_blocks = a_star;
            st.s3_total_blks += n_blocks;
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
            let mut blks_vis = 0usize;
            let mut cmds_scan = 0usize;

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
                blks_vis += 1;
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
                    cmds_scan += 1;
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
                            hops += 1;
                            if hops > hop_budget {
                                mid_bail = true;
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
            st.s3_hops += hops;
            st.s3_blks_visited += blks_vis;
            st.s3_cmds_scanned += cmds_scan;

            if !mid_bail {
                st.s3_success_chunks += 1;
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
                assert_eq!(phi, ref_phi, "TailPhi S3 resolved Phi_k mismatch");
            }
        }

        if pre_bail || mid_bail {
            if pre_bail {
                st.pre_gate_bailouts += 1;
            } else {
                st.mid_trace_bailouts += 1;
            }
            st.bailout_ring_cmds += start_cmd;
            let (phi_pre, _) = run_ring_u16_range(&lits, &cmds, 0, start_cmd, 0, WINDOW + 65_536);
            for v in phi.iter_mut() {
                if *v & SYM_BASE != 0 {
                    *v = phi_pre[(*v & 0x7FFF) as usize];
                }
            }
            assert_eq!(phi, ref_phi, "TailPhi bailout compose Phi_k mismatch");
        }
    }

    if let Some(p) = dump_path {
        let f = File::create(p).expect("create chunk dump");
        let mut w = BufWriter::new(f);
        w.write_all(&(dump_chunks.len() as u32).to_le_bytes()).unwrap();
        for (lits, cmds, total_out) in &dump_chunks {
            w.write_all(&(*total_out as u64).to_le_bytes()).unwrap();
            w.write_all(&(lits.len() as u64).to_le_bytes()).unwrap();
            w.write_all(&(cmds.len() as u64).to_le_bytes()).unwrap();
            w.write_all(lits).unwrap();
            for &c in cmds {
                w.write_all(&c.to_le_bytes()).unwrap();
            }
        }
    }

    st.verified_exact = true;
    st
}
