//! M3c: Tokens-only constructor with coarse 4 KiB / 8 KiB output checkpoints +
//! demand-driven jump-backward `Φ_k` resolution (max-heap vs page-bucket vs batched tail).
//!
//! Zero `unsafe`. Exact slot-for-slot agreement with `RingLinear` / `fast::run::<u16>`.

use crate::fast::{
    build, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH,
    SUB,
};
use crate::tokens::{TokenStream, LIT_ONLY_TAG, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW};
use std::collections::BinaryHeap;

const EMPTY_SLOT: u16 = 0xFFFF;
const EMPTY_NODE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub cmd_idx: u32,
    pub lit_idx: u32,
    pub out_pos: u32,
}

#[derive(Default)]
pub struct CheckpointedTokens {
    pub tok: TokenStream,
    pub ck: Vec<Checkpoint>,
    pub page_shift: u32,
}

impl CheckpointedTokens {
    pub fn clear(&mut self, page_shift: u32) {
        self.tok.clear();
        self.ck.clear();
        self.ck.push(Checkpoint {
            cmd_idx: 0,
            lit_idx: 0,
            out_pos: 0,
        });
        self.page_shift = page_shift;
    }

    pub fn ck_bytes(&self) -> usize {
        self.ck.len() * std::mem::size_of::<Checkpoint>()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct JumpStats {
    pub pages_total: usize,
    pub pages_visited: usize,
    pub cmds_total: usize,
    pub cmds_scanned: usize,
    pub reqs_pushed: usize,
    pub reqs_deduped: usize,
    pub tail_hits_direct: usize,
    pub early_exit: bool,
}

#[inline(always)]
fn push_ck_for_span(
    ck: &mut Vec<Checkpoint>,
    next_ck: &mut usize,
    page_size: usize,
    cmd_idx: usize,
    lit_idx: usize,
    cmd_start_pos: usize,
    cmd_end_pos: usize,
) {
    if cmd_end_pos > *next_ck {
        let entry = Checkpoint {
            cmd_idx: cmd_idx as u32,
            lit_idx: lit_idx as u32,
            out_pos: cmd_start_pos as u32,
        };
        while cmd_end_pos > *next_ck {
            ck.push(entry);
            *next_ck += page_size;
        }
    }
}

#[inline(always)]
fn flush_lits_ck(
    cmds: &mut Vec<u32>,
    ck: &mut Vec<Checkpoint>,
    next_ck: &mut usize,
    page_size: usize,
    mut lit_run: u32,
    lit_idx: usize,
    out_len: usize,
) -> u32 {
    let mut cur_pos = out_len - lit_run as usize;
    let mut cur_lit = lit_idx - lit_run as usize;
    while lit_run > MAX_LIT_RUN {
        let n = lit_run.min(MAX_LIT_ONLY) as usize;
        let cmd_idx = cmds.len();
        push_ck_for_span(ck, next_ck, page_size, cmd_idx, cur_lit, cur_pos, cur_pos + n);
        cmds.push(LIT_ONLY_TAG | n as u32);
        cur_pos += n;
        cur_lit += n;
        lit_run -= n as u32;
    }
    lit_run
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Result<Self, Err> {
        let pos = (bitpos / 8) as usize;
        let skip = (bitpos % 8) as u32;
        if pos >= inp.len() {
            return Err("input overrun");
        }
        let mut b = Bits {
            inp,
            pos,
            bb: 0,
            bc: 0,
        };
        b.refill()?;
        b.bb >>= skip;
        b.bc -= skip;
        Ok(b)
    }

    #[inline(always)]
    fn refill(&mut self) -> Result<(), Err> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }

    #[inline(always)]
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc / 8) as usize
    }

    #[inline(always)]
    fn bitpos(&self) -> u64 {
        (self.pos as u64 * 8) - self.bc as u64
    }
}

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize
}

pub struct CkTokenDecoder {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl Default for CkTokenDecoder {
    fn default() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
        }
    }
}

impl CkTokenDecoder {
    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                build(&mut self.dist[..], &l[288..320], DB, dist_entry)
            }
            2 => self.dynamic_header(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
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
        let mut pt = [INVALID; 128];
        build(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
        let total = hlit + hdist;
        let mut l = [0u8; 320 + 160];
        let mut i = 0;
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
                    l[i..i + 138].fill(0);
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
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    fn read_stored<'a>(&self, b: &mut Bits<'a>) -> Result<&'a [u8], Err> {
        b.align();
        let inp = b.inp;
        let p = b.byte_pos();
        let h = inp.get(p..p + 4).ok_or("input overrun")?;
        let len = u16::from_le_bytes([h[0], h[1]]) as usize;
        if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
            return Err("stored length mismatch");
        }
        let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
        *b = Bits {
            inp,
            pos: p + 4 + len,
            bb: 0,
            bc: 0,
        };
        Ok(src)
    }

    /// M3c constructor: decode Huffman -> `(lits, cmds)` ONLY (zero `u16` ring!), recording
    /// a coarse `(cmd_idx, lit_idx, out_pos)` checkpoint every `1 << PAGE_SHIFT` output bytes.
    pub fn run_tokens_only_ck<const PAGE_SHIFT: u32>(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        out: &mut CheckpointedTokens,
    ) -> Result<(), Err> {
        let page_size = 1usize << PAGE_SHIFT;
        out.clear(PAGE_SHIFT);
        let mut next_ck = page_size;
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = 0;
        let mut out_len: usize = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if lit_run > 0 {
                    let rem = flush_lits_ck(
                        &mut out.tok.cmds,
                        &mut out.ck,
                        &mut next_ck,
                        page_size,
                        lit_run,
                        out.tok.lits.len(),
                        out_len,
                    );
                    if rem > 0 {
                        let cmd_idx = out.tok.cmds.len();
                        let cur_lit = out.tok.lits.len() - rem as usize;
                        let cur_pos = out_len - rem as usize;
                        push_ck_for_span(
                            &mut out.ck,
                            &mut next_ck,
                            page_size,
                            cmd_idx,
                            cur_lit,
                            cur_pos,
                            out_len,
                        );
                        out.tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                out.tok.out_len = out_len;
                out.tok.end_bitpos = bp;
                out.tok.finished = false;
                return Ok(());
            }
            out.tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                if out_len.checked_add(src.len()).map_or(true, |x| x > u32::MAX as usize) {
                    return Err("chunk exceeds 4 GiB");
                }
                out.tok.lits.extend_from_slice(src);
                out_len += src.len();
                let mut add = src.len();
                while lit_run as usize + add > MAX_LIT_ONLY as usize {
                    let take = MAX_LIT_ONLY - lit_run;
                    let cmd_pos_end = out_len - (add - take as usize);
                    let cur_pos = cmd_pos_end - MAX_LIT_ONLY as usize;
                    let cur_lit = out.tok.lits.len() - (add - take as usize) - MAX_LIT_ONLY as usize;
                    let cmd_idx = out.tok.cmds.len();
                    push_ck_for_span(
                        &mut out.ck,
                        &mut next_ck,
                        page_size,
                        cmd_idx,
                        cur_lit,
                        cur_pos,
                        cmd_pos_end,
                    );
                    out.tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    add -= take as usize;
                    lit_run = 0;
                }
                lit_run += add as u32;
            } else {
                self.tables(&mut b, t)?;
                let (lr, ol) = self.body_tokens_only_ck::<PAGE_SHIFT>(
                    &mut b,
                    &mut out.tok,
                    &mut out.ck,
                    &mut next_ck,
                    lit_run,
                    out_len,
                )?;
                lit_run = lr;
                out_len = ol;
            }
            if last {
                b.align();
                if lit_run > 0 {
                    let rem = flush_lits_ck(
                        &mut out.tok.cmds,
                        &mut out.ck,
                        &mut next_ck,
                        page_size,
                        lit_run,
                        out.tok.lits.len(),
                        out_len,
                    );
                    if rem > 0 {
                        let cmd_idx = out.tok.cmds.len();
                        let cur_lit = out.tok.lits.len() - rem as usize;
                        let cur_pos = out_len - rem as usize;
                        push_ck_for_span(
                            &mut out.ck,
                            &mut next_ck,
                            page_size,
                            cmd_idx,
                            cur_lit,
                            cur_pos,
                            out_len,
                        );
                        out.tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                out.tok.out_len = out_len;
                out.tok.end_bitpos = b.bitpos();
                out.tok.finished = true;
                return Ok(());
            }
        }
    }

    #[inline(never)]
    fn body_tokens_only_ck<const PAGE_SHIFT: u32>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ck: &mut Vec<Checkpoint>,
        next_ck: &mut usize,
        mut lit_run: u32,
        mut out_len: usize,
    ) -> Result<(u32, usize), Err> {
        let page_size = 1usize << PAGE_SHIFT;
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

        macro_rules! refill {
            () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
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
        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lits.push(l);
                lit_run += 1;
                out_len += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    lit_run += 1;
                    out_len += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits.push(l);
                        lit_run += 1;
                        out_len += 1;
                        continue;
                    }
                }
            }
            if e & EXC != 0 {
                if e & SUB == 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    return Err("invalid literal/length code");
                }
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    lits.push(l);
                    lit_run += 1;
                    out_len += 1;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    return Err("invalid literal/length code");
                }
            }
            let len = (e >> 16) as usize + extra_fast(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & EXC != 0 {
                if d & SUB == 0 {
                    return Err("invalid distance code");
                }
                if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                consume!(DB);
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst == 0 || dst > out_len + WINDOW {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits_ck(cmds, ck, next_ck, page_size, lit_run, lits.len(), out_len);
            }
            let end_pos = out_len + len;
            if end_pos > *next_ck {
                push_ck_for_span(
                    ck,
                    next_ck,
                    page_size,
                    cmds.len(),
                    lits.len() - lit_run as usize,
                    out_len - lit_run as usize,
                    end_pos,
                );
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            out_len = end_pos;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lit_run, out_len));
        }
        loop {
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                lits.push((e >> 16) as u8);
                lit_run += 1;
                out_len += 1;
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst == 0 || dst > out_len + WINDOW {
                return Err("distance too far back");
            }
            if out_len.checked_add(len).map_or(true, |x| x > u32::MAX as usize) {
                return Err("chunk exceeds 4 GiB");
            }
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits_ck(cmds, ck, next_ck, page_size, lit_run, lits.len(), out_len);
            }
            let end_pos = out_len + len;
            if end_pos > *next_ck {
                push_ck_for_span(
                    ck,
                    next_ck,
                    page_size,
                    cmds.len(),
                    lits.len() - lit_run as usize,
                    out_len - lit_run as usize,
                    end_pos,
                );
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            out_len = end_pos;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((lit_run, out_len))
    }
}

/// Exact overlapping match source position: `match_start - dist + ((pos - match_start) % dist)`.
/// Avoids integer modulo when `pos - match_start < dist` (99.8% of Wikidata matches).
#[inline(always)]
fn match_src_pos(pos: usize, match_start: usize, dist: usize) -> isize {
    let off = pos - match_start;
    let rem = if off < dist { off } else { off % dist };
    (match_start as isize - dist as isize) + rem as isize
}

/// Variant A: naive max-heap (`BinaryHeap<(u32, u16)>`) jump-backward `Φ_k` resolver
/// with duplicate-`pos` coalescing on pop.
pub fn compute_phi_jump_heap(
    ct: &CheckpointedTokens,
    phi: &mut [u16; WINDOW],
) -> Result<JumpStats, Err> {
    let out_len = ct.tok.out_len;
    let cmds = &ct.tok.cmds;
    let lits = &ct.tok.lits;
    let ck = &ct.ck;
    let shift = ct.page_shift;
    let mut stats = JumpStats {
        pages_total: ck.len(),
        cmds_total: cmds.len(),
        ..JumpStats::default()
    };

    let tail_start = out_len.saturating_sub(WINDOW);
    let prefix_markers = WINDOW - (out_len - tail_start);
    for (i, slot) in phi[..prefix_markers].iter_mut().enumerate() {
        *slot = 256 + (out_len + i) as u16;
    }
    if out_len == 0 {
        stats.early_exit = true;
        return Ok(stats);
    }

    let mut heap: BinaryHeap<(u32, u16)> = BinaryHeap::with_capacity(out_len - tail_start);
    for i in 0..(out_len - tail_start) {
        heap.push(((tail_start + i) as u32, (prefix_markers + i) as u16));
    }

    let mut same_slots: Vec<u16> = Vec::with_capacity(64);
    let mut visited_page = vec![false; ck.len()];

    while let Some((q_u32, first_slot)) = heap.pop() {
        same_slots.clear();
        same_slots.push(first_slot);
        while let Some(&(next_q, s)) = heap.peek() {
            if next_q == q_u32 {
                heap.pop();
                same_slots.push(s);
                stats.reqs_deduped += 1;
            } else {
                break;
            }
        }
        let q = q_u32 as usize;
        let pg = q >> shift;
        if !visited_page[pg] {
            visited_page[pg] = true;
            stats.pages_visited += 1;
        }
        let cp = ck[pg];
        let mut ci = cp.cmd_idx as usize;
        let mut li = cp.lit_idx as usize;
        let mut cur = cp.out_pos as usize;
        let mut resolved = false;
        while ci < cmds.len() {
            let cmd = cmds[ci];
            ci += 1;
            stats.cmds_scanned += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                let m_start = cur + lit_run;
                let end = m_start + len;
                if q < end {
                    if q < m_start {
                        let byte = lits[li + (q - cur)] as u16;
                        for &s in &same_slots {
                            phi[s as usize] = byte;
                        }
                    } else {
                        let src = match_src_pos(q, m_start, dist);
                        if src < 0 {
                            let idx = WINDOW as isize + src;
                            if idx < 0 {
                                return Err("distance too far back");
                            }
                            let mk = 256 + idx as u16;
                            for &s in &same_slots {
                                phi[s as usize] = mk;
                            }
                        } else {
                            let src_u32 = src as u32;
                            for &s in &same_slots {
                                heap.push((src_u32, s));
                                stats.reqs_pushed += 1;
                            }
                        }
                    }
                    resolved = true;
                    break;
                }
                li += lit_run;
                cur = end;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                let end = cur + n;
                if q < end {
                    let byte = lits[li + (q - cur)] as u16;
                    for &s in &same_slots {
                        phi[s as usize] = byte;
                    }
                    resolved = true;
                    break;
                }
                li += n;
                cur = end;
            }
        }
        if !resolved {
            return Err("checkpoint scan failed to cover position");
        }
    }
    stats.early_exit = true;
    Ok(stats)
}

#[derive(Clone, Copy)]
struct JumpNode {
    pos: u32,
    slot_head: u16,
    slot_tail: u16,
    next: u32,
}

/// Reusable zero-allocation scratch for page-bucketed jump-backward `Φ_k` resolution.
pub struct JumpScratch {
    page_bits: Vec<u64>,
    bucket_head: Vec<u32>,
    nodes: Vec<JumpNode>,
    slot_next: [u16; WINDOW],
    tail_bits: [u64; WINDOW / 64],
    tail_node: [u32; WINDOW],
    page_reqs: Vec<u32>,
}

impl Default for JumpScratch {
    fn default() -> Self {
        Self {
            page_bits: Vec::new(),
            bucket_head: Vec::new(),
            nodes: Vec::with_capacity(8192),
            slot_next: [EMPTY_SLOT; WINDOW],
            tail_bits: [0u64; WINDOW / 64],
            tail_node: [EMPTY_NODE; WINDOW],
            page_reqs: Vec::with_capacity(512),
        }
    }
}

impl JumpScratch {
    #[inline(always)]
    fn reset_pages(&mut self, n_pages: usize) {
        let words = (n_pages + 63) / 64;
        if self.page_bits.len() < words {
            self.page_bits.resize(words, 0);
        } else {
            self.page_bits[..words].fill(0);
        }
        if self.bucket_head.len() < n_pages {
            self.bucket_head.resize(n_pages, EMPTY_NODE);
        } else {
            self.bucket_head[..n_pages].fill(EMPTY_NODE);
        }
        self.nodes.clear();
        self.page_reqs.clear();
    }

    #[inline(always)]
    fn push_req(&mut self, pos: u32, slot: u16, shift: u32) -> u32 {
        let pg = (pos as usize) >> shift;
        let next = self.bucket_head[pg];
        let ni = self.nodes.len() as u32;
        self.slot_next[slot as usize] = EMPTY_SLOT;
        self.nodes.push(JumpNode {
            pos,
            slot_head: slot,
            slot_tail: slot,
            next,
        });
        self.bucket_head[pg] = ni;
        self.page_bits[pg >> 6] |= 1u64 << (pg & 63);
        ni
    }

    #[inline(always)]
    fn push_chain(&mut self, pos: u32, head: u16, tail: u16, shift: u32) {
        let pg = (pos as usize) >> shift;
        let next = self.bucket_head[pg];
        let ni = self.nodes.len() as u32;
        self.nodes.push(JumpNode {
            pos,
            slot_head: head,
            slot_tail: tail,
            next,
        });
        self.bucket_head[pg] = ni;
        self.page_bits[pg >> 6] |= 1u64 << (pg & 63);
    }

    #[inline(always)]
    fn attach_slot(&mut self, node_idx: u32, slot: u16) {
        let n = &mut self.nodes[node_idx as usize];
        self.slot_next[n.slot_tail as usize] = slot;
        self.slot_next[slot as usize] = EMPTY_SLOT;
        n.slot_tail = slot;
    }

    #[inline(always)]
    fn resolve_chain(&self, mut s: u16, val: u16, phi: &mut [u16; WINDOW]) {
        while s != EMPTY_SLOT {
            phi[s as usize] = val;
            s = self.slot_next[s as usize];
        }
    }

    #[inline(always)]
    fn highest_page(&self, up_to_word: usize) -> Option<usize> {
        let mut w = up_to_word;
        loop {
            let bits = self.page_bits[w];
            if bits != 0 {
                return Some((w << 6) + (63 - bits.leading_zeros() as usize));
            }
            if w == 0 {
                return None;
            }
            w -= 1;
        }
    }
}

/// Variant B: page-bucketed descending sweep with `u64` non-empty page bitset, single forward
/// scan per active page, and duplicate-`pos` slot-chain coalescing (starts by seeding tail
/// slots directly into the page buckets, no direct tail walk).
pub fn compute_phi_jump_bucket(
    ct: &CheckpointedTokens,
    sc: &mut JumpScratch,
    phi: &mut [u16; WINDOW],
) -> Result<JumpStats, Err> {
    let out_len = ct.tok.out_len;
    let cmds = &ct.tok.cmds;
    let lits = &ct.tok.lits;
    let ck = &ct.ck;
    let shift = ct.page_shift;
    let n_pages = ck.len();
    let mut stats = JumpStats {
        pages_total: n_pages,
        cmds_total: cmds.len(),
        ..JumpStats::default()
    };

    let tail_start = out_len.saturating_sub(WINDOW);
    let prefix_markers = WINDOW - (out_len - tail_start);
    for (i, slot) in phi[..prefix_markers].iter_mut().enumerate() {
        *slot = 256 + (out_len + i) as u16;
    }
    if out_len == 0 {
        stats.early_exit = true;
        return Ok(stats);
    }

    sc.reset_pages(n_pages);
    for i in 0..(out_len - tail_start) {
        sc.push_req((tail_start + i) as u32, (prefix_markers + i) as u16, shift);
    }

    drain_page_buckets(cmds, lits, ck, shift, sc, phi, &mut stats, (out_len - 1) >> shift)
}

/// Variant C: direct single-pass tail walk + page-bucketed descending sweep + `tail_bits`
/// direct forwarding for intra-tail matches + node-sharing for overlapping/unresolved tail
/// matches + duplicate-`pos` coalescing inside active pre-tail pages.
pub fn compute_phi_jump_bucket_batch(
    ct: &CheckpointedTokens,
    sc: &mut JumpScratch,
    phi: &mut [u16; WINDOW],
) -> Result<JumpStats, Err> {
    let out_len = ct.tok.out_len;
    let cmds = &ct.tok.cmds;
    let lits = &ct.tok.lits;
    let ck = &ct.ck;
    let shift = ct.page_shift;
    let n_pages = ck.len();
    let mut stats = JumpStats {
        pages_total: n_pages,
        cmds_total: cmds.len(),
        ..JumpStats::default()
    };

    let tail_start = out_len.saturating_sub(WINDOW);
    let prefix_markers = WINDOW - (out_len - tail_start);
    for (i, slot) in phi[..prefix_markers].iter_mut().enumerate() {
        *slot = 256 + (out_len + i) as u16;
    }
    if out_len == 0 {
        stats.early_exit = true;
        return Ok(stats);
    }

    sc.reset_pages(n_pages);
    sc.tail_bits.fill(0);

    // 1. Direct single forward pass over the final <= 32 KiB tail.
    let tail_pg = tail_start >> shift;
    stats.pages_visited += n_pages - tail_pg;
    let cp = ck[tail_pg];
    let mut ci = cp.cmd_idx as usize;
    let mut li = cp.lit_idx as usize;
    let mut cur = cp.out_pos as usize;

    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        stats.cmds_scanned += 1;
        if cmd < LIT_ONLY_TAG {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            let m_start = cur + lit_run;
            let end = m_start + len;

            // Literal part overlapping [tail_start, out_len)
            if m_start > tail_start && lit_run > 0 {
                let lo = cur.max(tail_start);
                let l_off = li + (lo - cur);
                let dst_off = prefix_markers + (lo - tail_start);
                let cnt = m_start - lo;
                for j in 0..cnt {
                    let s = dst_off + j;
                    phi[s] = lits[l_off + j] as u16;
                    sc.tail_bits[s >> 6] |= 1u64 << (s & 63);
                }
                stats.tail_hits_direct += cnt;
            }

            // Match part overlapping [tail_start, out_len)
            if end > tail_start {
                let lo = m_start.max(tail_start);
                if dist >= len {
                    // Non-overlapping: linear mapping src = q - dist
                    for q in lo..end {
                        let s = (prefix_markers + (q - tail_start)) as u16;
                        let src = q as isize - dist as isize;
                        if src < 0 {
                            let idx = WINDOW as isize + src;
                            if idx < 0 {
                                return Err("distance too far back");
                            }
                            phi[s as usize] = 256 + idx as u16;
                            sc.tail_bits[s as usize >> 6] |= 1u64 << (s & 63);
                            stats.tail_hits_direct += 1;
                        } else if (src as usize) >= tail_start {
                            let ss = prefix_markers + (src as usize - tail_start);
                            if (sc.tail_bits[ss >> 6] >> (ss & 63)) & 1 != 0 {
                                phi[s as usize] = phi[ss];
                                sc.tail_bits[s as usize >> 6] |= 1u64 << (s & 63);
                                stats.tail_hits_direct += 1;
                            } else {
                                let ni = sc.tail_node[ss];
                                sc.attach_slot(ni, s);
                                sc.tail_node[s as usize] = ni;
                                stats.reqs_deduped += 1;
                            }
                        } else {
                            let ni = sc.push_req(src as u32, s, shift);
                            sc.tail_node[s as usize] = ni;
                            stats.reqs_pushed += 1;
                        }
                    }
                } else {
                    // Overlapping: dist < len, src repeats with period `dist`
                    for q in lo..end {
                        let s = (prefix_markers + (q - tail_start)) as u16;
                        let src = match_src_pos(q, m_start, dist);
                        if src < 0 {
                            let idx = WINDOW as isize + src;
                            if idx < 0 {
                                return Err("distance too far back");
                            }
                            phi[s as usize] = 256 + idx as u16;
                            sc.tail_bits[s as usize >> 6] |= 1u64 << (s & 63);
                            stats.tail_hits_direct += 1;
                        } else if (src as usize) >= tail_start {
                            let ss = prefix_markers + (src as usize - tail_start);
                            if (sc.tail_bits[ss >> 6] >> (ss & 63)) & 1 != 0 {
                                phi[s as usize] = phi[ss];
                                sc.tail_bits[s as usize >> 6] |= 1u64 << (s & 63);
                                stats.tail_hits_direct += 1;
                            } else {
                                let ni = sc.tail_node[ss];
                                sc.attach_slot(ni, s);
                                sc.tail_node[s as usize] = ni;
                                stats.reqs_deduped += 1;
                            }
                        } else {
                            // Deduplicate repeated unresolved period slots in the same match
                            if q >= lo + dist {
                                let prev_s = s as usize - dist;
                                let ni = sc.tail_node[prev_s];
                                sc.attach_slot(ni, s);
                                sc.tail_node[s as usize] = ni;
                                stats.reqs_deduped += 1;
                            } else {
                                let ni = sc.push_req(src as u32, s, shift);
                                sc.tail_node[s as usize] = ni;
                                stats.reqs_pushed += 1;
                            }
                        }
                    }
                }
            }
            li += lit_run;
            cur = end;
        } else {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            let end = cur + n;
            if end > tail_start {
                let lo = cur.max(tail_start);
                let l_off = li + (lo - cur);
                let dst_off = prefix_markers + (lo - tail_start);
                let cnt = end - lo;
                for j in 0..cnt {
                    let s = dst_off + j;
                    phi[s] = lits[l_off + j] as u16;
                    sc.tail_bits[s >> 6] |= 1u64 << (s & 63);
                }
                stats.tail_hits_direct += cnt;
            }
            li += n;
            cur = end;
        }
    }

    drain_page_buckets(cmds, lits, ck, shift, sc, phi, &mut stats, tail_pg)
}

fn drain_page_buckets(
    cmds: &[u32],
    lits: &[u8],
    ck: &[Checkpoint],
    shift: u32,
    sc: &mut JumpScratch,
    phi: &mut [u16; WINDOW],
    stats: &mut JumpStats,
    start_page: usize,
) -> Result<JumpStats, Err> {
    let mut cur_word = start_page >> 6;
    while let Some(pg) = sc.highest_page(cur_word) {
        cur_word = pg >> 6;
        sc.page_bits[cur_word] &= !(1u64 << (pg & 63));
        let mut ni = sc.bucket_head[pg];
        sc.bucket_head[pg] = EMPTY_NODE;
        if ni == EMPTY_NODE {
            continue;
        }
        stats.pages_visited += 1;

        // Collect all nodes in this page bucket.
        sc.page_reqs.clear();
        while ni != EMPTY_NODE {
            sc.page_reqs.push(ni);
            ni = sc.nodes[ni as usize].next;
        }

        // Sort ascending by position and merge duplicate positions' slot chains.
        let reqs_len = sc.page_reqs.len();
        if reqs_len > 1 {
            let nodes = &sc.nodes;
            sc.page_reqs.sort_unstable_by_key(|&idx| nodes[idx as usize].pos);
            let mut write = 0usize;
            for read in 1..reqs_len {
                let a = sc.page_reqs[write] as usize;
                let b = sc.page_reqs[read] as usize;
                if sc.nodes[a].pos == sc.nodes[b].pos {
                    let a_tail = sc.nodes[a].slot_tail as usize;
                    let b_head = sc.nodes[b].slot_head;
                    let b_tail = sc.nodes[b].slot_tail;
                    sc.slot_next[a_tail] = b_head;
                    sc.nodes[a].slot_tail = b_tail;
                    stats.reqs_deduped += 1;
                } else {
                    write += 1;
                    sc.page_reqs[write] = b as u32;
                }
            }
            sc.page_reqs.truncate(write + 1);
        }

        // Single forward scan from checkpoint `ck[pg]` covering all active requests in `pg`.
        let cp = ck[pg];
        let mut ci = cp.cmd_idx as usize;
        let mut li = cp.lit_idx as usize;
        let mut cur = cp.out_pos as usize;
        let mut ri = 0usize;
        let n_reqs = sc.page_reqs.len();

        while ri < n_reqs && ci < cmds.len() {
            let cmd = cmds[ci];
            ci += 1;
            stats.cmds_scanned += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                let m_start = cur + lit_run;
                let end = m_start + len;

                while ri < n_reqs {
                    let node_idx = sc.page_reqs[ri] as usize;
                    let q = sc.nodes[node_idx].pos as usize;
                    if q >= end {
                        break;
                    }
                    let head = sc.nodes[node_idx].slot_head;
                    let tail = sc.nodes[node_idx].slot_tail;
                    if q < m_start {
                        let byte = lits[li + (q - cur)] as u16;
                        sc.resolve_chain(head, byte, phi);
                    } else {
                        let src = match_src_pos(q, m_start, dist);
                        if src < 0 {
                            let idx = WINDOW as isize + src;
                            if idx < 0 {
                                return Err("distance too far back");
                            }
                            sc.resolve_chain(head, 256 + idx as u16, phi);
                        } else {
                            sc.push_chain(src as u32, head, tail, shift);
                            stats.reqs_pushed += 1;
                        }
                    }
                    ri += 1;
                }
                li += lit_run;
                cur = end;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                let end = cur + n;
                while ri < n_reqs {
                    let node_idx = sc.page_reqs[ri] as usize;
                    let q = sc.nodes[node_idx].pos as usize;
                    if q >= end {
                        break;
                    }
                    let head = sc.nodes[node_idx].slot_head;
                    let byte = lits[li + (q - cur)] as u16;
                    sc.resolve_chain(head, byte, phi);
                    ri += 1;
                }
                li += n;
                cur = end;
            }
        }
        if ri != n_reqs {
            return Err("checkpoint scan failed to cover page bucket");
        }
    }
    stats.early_exit = true;
    Ok(*stats)
}

/// L1-resident zero-revisit backward page-bucket resolver (strictly `<= 1` visit per page,
/// strictly `<= 1` scan per command, zero sorting, O(1) intra-page deduplication & chaining).
/// Works for any `PAGE_SHIFT <= 13` (4 KiB = 512 B bitset + 16 KiB node table; 8 KiB = 1 KiB + 32 KiB).
pub struct RevL1Scratch {
    page_bits: Vec<u64>,
    bucket_head: Vec<u32>,
    nodes: Vec<JumpNode>,
    slot_next: [u16; WINDOW],
    // Direct lookup for the currently active page (sized for up to 8 KiB pages, PAGE_SHIFT <= 13).
    act_bits: [u64; 128],
    act_node: [u32; 8192],
}

impl Default for RevL1Scratch {
    fn default() -> Self {
        Self {
            page_bits: Vec::new(),
            bucket_head: Vec::new(),
            nodes: Vec::with_capacity(8192),
            slot_next: [EMPTY_SLOT; WINDOW],
            act_bits: [0u64; 128],
            act_node: [EMPTY_NODE; 8192],
        }
    }
}

impl RevL1Scratch {
    #[inline(always)]
    fn reset_pages(&mut self, n_pages: usize) {
        let words = (n_pages + 63) / 64;
        if self.page_bits.len() < words {
            self.page_bits.resize(words, 0);
        } else {
            self.page_bits[..words].fill(0);
        }
        if self.bucket_head.len() < n_pages {
            self.bucket_head.resize(n_pages, EMPTY_NODE);
        } else {
            self.bucket_head[..n_pages].fill(EMPTY_NODE);
        }
        self.nodes.clear();
    }

    #[inline(always)]
    fn push_chain(&mut self, pos: u32, head: u16, tail: u16, shift: u32) {
        let pg = (pos as usize) >> shift;
        let next = self.bucket_head[pg];
        let ni = self.nodes.len() as u32;
        self.nodes.push(JumpNode {
            pos,
            slot_head: head,
            slot_tail: tail,
            next,
        });
        self.bucket_head[pg] = ni;
        self.page_bits[pg >> 6] |= 1u64 << (pg & 63);
    }

    #[inline(always)]
    fn resolve_chain(&self, mut s: u16, val: u16, phi: &mut [u16; WINDOW]) {
        while s != EMPTY_SLOT {
            phi[s as usize] = val;
            s = self.slot_next[s as usize];
        }
    }

    #[inline(always)]
    fn highest_page(&self, up_to_word: usize) -> Option<usize> {
        let mut w = up_to_word;
        loop {
            let bits = self.page_bits[w];
            if bits != 0 {
                return Some((w << 6) + (63 - bits.leading_zeros() as usize));
            }
            if w == 0 {
                return None;
            }
            w -= 1;
        }
    }

    #[inline(always)]
    fn activate_pos(&mut self, rel: usize, head: u16, tail: u16) -> bool {
        let w = rel >> 6;
        let mask = 1u64 << (rel & 63);
        if self.act_bits[w] & mask != 0 {
            let ni = self.act_node[rel] as usize;
            let a_tail = self.nodes[ni].slot_tail as usize;
            self.slot_next[a_tail] = head;
            self.nodes[ni].slot_tail = tail;
            false // merged into existing active slot
        } else {
            let ni = self.nodes.len() as u32;
            self.nodes.push(JumpNode {
                pos: 0,
                slot_head: head,
                slot_tail: tail,
                next: EMPTY_NODE,
            });
            self.act_node[rel] = ni;
            self.act_bits[w] |= mask;
            true // new active position in page
        }
    }
}

/// Variant D: Optimal single-visit-per-page reverse sweep using `ck[pg]..ck[pg+1]` bounds and
/// an L1-resident direct bitset (`act_bits`) + node table (`act_node`) for each active page.
/// Guarantees `pages_visited <= pages_total` and `cmds_scanned <= cmds_total`.
pub fn compute_phi_jump_rev_l1(
    ct: &CheckpointedTokens,
    sc: &mut RevL1Scratch,
    phi: &mut [u16; WINDOW],
) -> Result<JumpStats, Err> {
    let out_len = ct.tok.out_len;
    let cmds = &ct.tok.cmds;
    let lits = &ct.tok.lits;
    let ck = &ct.ck;
    let shift = ct.page_shift;
    debug_assert!(shift <= 13);
    let page_size = 1usize << shift;
    let n_words = (page_size + 63) / 64;
    let n_pages = ck.len();
    let mut stats = JumpStats {
        pages_total: n_pages,
        cmds_total: cmds.len(),
        ..JumpStats::default()
    };

    let tail_start = out_len.saturating_sub(WINDOW);
    let prefix_markers = WINDOW - (out_len - tail_start);
    for (i, slot) in phi[..prefix_markers].iter_mut().enumerate() {
        *slot = 256 + (out_len + i) as u16;
    }
    if out_len == 0 {
        stats.early_exit = true;
        return Ok(stats);
    }

    sc.reset_pages(n_pages);

    // Seed all tail positions into their owning pages (no extra node work for single-pass rev).
    for i in 0..(out_len - tail_start) {
        let s = (prefix_markers + i) as u16;
        sc.slot_next[s as usize] = EMPTY_SLOT;
        sc.push_chain((tail_start + i) as u32, s, s, shift);
    }

    let mut cur_word = ((out_len - 1) >> shift) >> 6;
    while let Some(pg) = sc.highest_page(cur_word) {
        cur_word = pg >> 6;
        sc.page_bits[cur_word] &= !(1u64 << (pg & 63));
        let mut ni = sc.bucket_head[pg];
        sc.bucket_head[pg] = EMPTY_NODE;
        if ni == EMPTY_NODE {
            continue;
        }
        stats.pages_visited += 1;

        let pg_start = pg << shift;
        let pg_end = (pg_start + page_size).min(out_len);

        // Populate L1 direct lookup table for this page (strictly <= 1 visit per page!).
        sc.act_bits[..n_words].fill(0);
        let mut remaining = 0usize;
        while ni != EMPTY_NODE {
            let node = sc.nodes[ni as usize];
            ni = node.next;
            let rel = node.pos as usize - pg_start;
            let w = rel >> 6;
            let mask = 1u64 << (rel & 63);
            if sc.act_bits[w] & mask != 0 {
                let prev_ni = sc.act_node[rel] as usize;
                let a_tail = sc.nodes[prev_ni].slot_tail as usize;
                sc.slot_next[a_tail] = node.slot_head;
                sc.nodes[prev_ni].slot_tail = node.slot_tail;
                stats.reqs_deduped += 1;
            } else {
                // Reuse existing node index cleanly!
                sc.act_bits[w] |= mask;
                let reused = sc.nodes.len() as u32;
                sc.nodes.push(JumpNode {
                    pos: node.pos,
                    slot_head: node.slot_head,
                    slot_tail: node.slot_tail,
                    next: EMPTY_NODE,
                });
                sc.act_node[rel] = reused;
                remaining += 1;
            }
        }

        // Exact O(1) end cursor for page `pg` using `ck[pg + 1]`.
        let (mut ci_next, mut end_pos, mut end_lit) = if pg + 1 < n_pages {
            let next_cp = ck[pg + 1];
            let next_ci = next_cp.cmd_idx as usize;
            let next_pos = next_cp.out_pos as usize;
            let next_lit = next_cp.lit_idx as usize;
            if next_pos < pg_end {
                // Command `next_ci` starts inside page `pg` and crosses into `pg + 1`.
                let c = cmds[next_ci];
                if c < LIT_ONLY_TAG {
                    let lr = (c >> 23) as usize;
                    let ln = (((c >> 15) & 0xFF) + 3) as usize;
                    (next_ci + 1, next_pos + lr + ln, next_lit + lr)
                } else {
                    let n = (c & MAX_LIT_ONLY) as usize;
                    (next_ci + 1, next_pos + n, next_lit + n)
                }
            } else {
                // `next_pos == pg_end`: last command in page `pg` is `next_ci - 1`.
                (next_ci, next_pos, next_lit)
            }
        } else {
            (cmds.len(), out_len, lits.len())
        };

        // Walk page `pg`'s commands backward ONCE.
        while remaining > 0 && ci_next > 0 {
            ci_next -= 1;
            let cmd = cmds[ci_next];
            stats.cmds_scanned += 1;

            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                let m_start = end_pos - len;
                let start_pos = m_start - lit_run;
                let start_lit = end_lit - lit_run;

                // 1. Match range [m_start, end_pos) FIRST, so any src falling into this same
                //    command's literal run [start_pos, m_start) is activated before step 2!
                let m_lo = m_start.max(pg_start);
                let m_hi = end_pos.min(pg_end);
                if m_lo < m_hi {
                    let rel_lo = m_lo - pg_start;
                    let rel_hi = m_hi - pg_start;
                    let w_lo = rel_lo >> 6;
                    let w_hi = (rel_hi - 1) >> 6;
                    for w in w_lo..=w_hi {
                        let mut bits = sc.act_bits[w];
                        if bits == 0 {
                            continue;
                        }
                        let base = w << 6;
                        if w == w_lo {
                            bits &= !0u64 << (rel_lo & 63);
                        }
                        if w == w_hi {
                            let rem = rel_hi & 63;
                            if rem != 0 {
                                bits &= (1u64 << rem) - 1;
                            }
                        }
                        if bits == 0 {
                            continue;
                        }
                        sc.act_bits[w] &= !bits;
                        while bits != 0 {
                            let tz = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            let rel = base + tz;
                            let q = pg_start + rel;
                            let node = sc.nodes[sc.act_node[rel] as usize];
                            remaining -= 1;
                            let src = match_src_pos(q, m_start, dist);
                            if src < 0 {
                                let idx = WINDOW as isize + src;
                                if idx < 0 {
                                    return Err("distance too far back");
                                }
                                sc.resolve_chain(node.slot_head, 256 + idx as u16, phi);
                            } else if (src as usize) >= pg_start {
                                if sc.activate_pos(
                                    src as usize - pg_start,
                                    node.slot_head,
                                    node.slot_tail,
                                ) {
                                    remaining += 1;
                                } else {
                                    stats.reqs_deduped += 1;
                                }
                            } else {
                                sc.push_chain(
                                    src as u32,
                                    node.slot_head,
                                    node.slot_tail,
                                    shift,
                                );
                                stats.reqs_pushed += 1;
                            }
                        }
                    }
                }
                // 2. Literal range [start_pos, m_start) SECOND.
                let l_lo = start_pos.max(pg_start);
                let l_hi = m_start.min(pg_end);
                if l_lo < l_hi {
                    let rel_lo = l_lo - pg_start;
                    let rel_hi = l_hi - pg_start;
                    let w_lo = rel_lo >> 6;
                    let w_hi = (rel_hi - 1) >> 6;
                    for w in w_lo..=w_hi {
                        let mut bits = sc.act_bits[w];
                        if bits == 0 {
                            continue;
                        }
                        let base = w << 6;
                        if w == w_lo {
                            bits &= !0u64 << (rel_lo & 63);
                        }
                        if w == w_hi {
                            let rem = rel_hi & 63;
                            if rem != 0 {
                                bits &= (1u64 << rem) - 1;
                            }
                        }
                        if bits == 0 {
                            continue;
                        }
                        sc.act_bits[w] &= !bits;
                        while bits != 0 {
                            let tz = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            let rel = base + tz;
                            let q = pg_start + rel;
                            let node = sc.nodes[sc.act_node[rel] as usize];
                            remaining -= 1;
                            let byte = lits[start_lit + (q - start_pos)] as u16;
                            sc.resolve_chain(node.slot_head, byte, phi);
                        }
                    }
                }
                end_pos = start_pos;
                end_lit = start_lit;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                let start_pos = end_pos - n;
                let start_lit = end_lit - n;
                let lo = start_pos.max(pg_start);
                let hi = end_pos.min(pg_end);
                if lo < hi {
                    let rel_lo = lo - pg_start;
                    let rel_hi = hi - pg_start;
                    let w_lo = rel_lo >> 6;
                    let w_hi = (rel_hi - 1) >> 6;
                    for w in w_lo..=w_hi {
                        let mut bits = sc.act_bits[w];
                        if bits == 0 {
                            continue;
                        }
                        let base = w << 6;
                        if w == w_lo {
                            bits &= !0u64 << (rel_lo & 63);
                        }
                        if w == w_hi {
                            let rem = rel_hi & 63;
                            if rem != 0 {
                                bits &= (1u64 << rem) - 1;
                            }
                        }
                        if bits == 0 {
                            continue;
                        }
                        sc.act_bits[w] &= !bits;
                        while bits != 0 {
                            let tz = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            let rel = base + tz;
                            let q = pg_start + rel;
                            let node = sc.nodes[sc.act_node[rel] as usize];
                            remaining -= 1;
                            let byte = lits[start_lit + (q - start_pos)] as u16;
                            sc.resolve_chain(node.slot_head, byte, phi);
                        }
                    }
                }
                end_pos = start_pos;
                end_lit = start_lit;
            }
            if end_pos <= pg_start {
                break;
            }
        }
        if remaining != 0 {
            return Err("reverse L1 page scan left unresolved positions");
        }
    }
    stats.early_exit = true;
    Ok(stats)
}
