#![allow(dead_code)]
//! Faithful `upigz`-specific execution distillate (`dstl 1`) and chunk DAG (`dag 1`) recorder.
//!
//! Derives execution semantics directly from the three reference implementations:
//! - `master` (`7e092a6e`): `fast_u8`, `par_m0`
//! - `w3` (`ca4c8a7c`): `m0_branchless_composed`, `m1_lin_composed`, `m3a_lin_base`, `m3a_lin_composed`
//! - `w5` (`cc8d2643`): `w5_candidate` (selected dispatch; retains W3 `m3a_lin_composed` for fresh `t>=3`),
//!   `direct_1t`, `split_direct_2t`, `split_direct_2t_barrier`, `highthread` (fresh = ablation),
//!   `highthread_barrier`, `decoupled_spsc_2t`, `w3_fast_bce_direct`
//!
//! Every decode is checked byte-exact, CRC-32-exact, and ISIZE-exact against `miniz_oxide`
//! before any `.dstl` / `.dag` / summary JSON is written.

use crate::log::{Log, NONE, STAGES};
use std::path::Path;

const WINDOW: usize = 32_768;
const R192K_CAP: usize = 98_304; // 32768 + 65214 + 322 entries of u16 (192 KiB, stride = 65214)
const LIN_OUT_MARGIN: usize = 322; // matches real tokens.rs / tokens_6a.rs margin
const L4_RING_192K_BYTES: usize = 192 * 1024;
const W5_BYPASS_B2_BYTES: usize = 1024 * 1024;
const LB: u32 = 11;
const DB: u32 = 8;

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

// Non-overlapping virtual address space regions for distillate logs (each 64 KiB-aligned)
const BASE_INP_GZ: u64 = 0x1000_0000;
const BASE_LUT_FINDER: u64 = 0x2000_0000;
const BASE_LIT_TABLE: u64 = 0x2010_0000;
const BASE_DIST_TABLE: u64 = 0x2020_0000;
const BASE_RING_U16: u64 = 0x2100_0000;
const BASE_PHI_U16: u64 = 0x2800_0000;
const BASE_SYM_U16: u64 = 0x3000_0000;
const BASE_TOK_LITS: u64 = 0x5000_0000;
const BASE_TOK_CMDS: u64 = 0x6000_0000;
const BASE_WIN_32K: u64 = 0x7000_0000;
const BASE_OUT_BUF: u64 = 0x8000_0000;
const BASE_SYNC_SLOTS: u64 = 0xB000_0000;
const BASE_STACK: u64 = 0xC000_0000;

// Stage indices matching log::STAGES
const ST_FINDER: u8 = 0;
const ST_HDR: u8 = 1;
const ST_HUFF: u8 = 2;
const ST_TOK: u8 = 3;
const ST_RING: u8 = 4;
const ST_WIN: u8 = 5;
const ST_REPLAY: u8 = 6;
const ST_CRC: u8 = 7;
const ST_ALLOC: u8 = 8;
const ST_SYNC: u8 = 9;
const ST_STORED: u8 = 10;

#[derive(Clone, Copy, Debug, Default)]
struct RegIds {
    inp: u8,
    lut: u8,
    lit: u8,
    dist: u8,
    ring: u8,
    phi: u8,
    sym: u8,
    tok_lits: u8,
    tok_cmds: u8,
    win: u8,
    out: u8,
    sync: u8,
    stack: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CostOps {
    pub members: u64,
    pub chunks: u64,
    pub finder_scan_bytes: u64,
    pub finder_candidates: u64,
    pub finder_false_pos: u64,
    pub finder_fp_probes: u64,
    pub blocks_stored: u64,
    pub blocks_fixed: u64,
    pub blocks_dynamic: u64,
    pub lit_syms: u64,
    pub match_syms: u64,
    pub match_bytes: u64,
    pub stored_bytes: u64,
    pub subtable_lookups: u64,
    pub ring_rewinds: u64,
    pub ring_copy_bytes: u64,
    pub token_cmds: u64,
    pub token_lit_bytes: u64,
    pub sentinel_cmds: u64,
    pub marker_substs: u64,
    pub win_composes: u64,
    pub replay_match_copies: u64,
    pub replay_long_copies: u64,
    pub extinct_6a_chunks: u64,
    pub crc_bytes: u64,
    pub crc_combines: u64,
    pub first_touch_pages_4k: u64,
    pub drop_pages_4k: u64,
    pub handoff_bytes: u64,
    pub aux_bytes_peak: u64,
    pub output_bytes: u64,
    pub input_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ChunkRecord {
    pub id: usize,
    pub member_id: usize,
    pub gz_bytes: u64,
    pub raw_bytes: u64,
    pub finder_scan_bytes: u64,
    pub lit_syms: u64,
    pub match_syms: u64,
    pub match_bytes: u64,
    pub stored_bytes: u64,
    pub blocks_dynamic: u64,
    pub blocks_stored: u64,
    pub subtable_lookups: u64,
    pub token_cmds: u64,
    pub match_cmds: u64,
    pub sentinel_cmds: u64,
    pub token_lit_bytes: u64,
    pub marker_substs: u64,
    pub ring_rewinds: u64,
    pub ring_copy_bytes: u64,
    pub ring_stride: u64,
    pub emitted_before_6a: u64,
    pub uses_ring_linear: bool,
    pub speculative_token_chunk: bool,
    pub extinct_6a: bool,
    pub suffix_token_cmds: u64,
    pub suffix_token_lit_bytes: u64,
    pub suffix_marker_substs: u64,
    pub suffix_replay_copies: u64,
    pub direct: bool,
    pub win_coh_lines: u64,
    pub tok_coh_lines: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImplKind {
    Master,
    W3,
    W5,
    W6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmKind {
    FastU8,
    ParM0,
    M0Branchless,
    M1Lin,
    M3aBase,
    M3aComposed,
    W3FastBceDirect,
    W5Candidate,
    W5Direct1t,
    W5SplitDirect2t,
    W5SplitDirect2tBarrier,
    W5HighThread,
    W5HighThreadBarrier,
    W5DecoupledSpsc2t,
    W6Candidate,
    W6StreamHt,
    W6FreshW3Swar,
}

impl ImplKind {
    pub fn parse(s: &str) -> Result<Self, &'static str> {
        match s {
            "master" => Ok(ImplKind::Master),
            "w3" => Ok(ImplKind::W3),
            "w5" => Ok(ImplKind::W5),
            "w6" => Ok(ImplKind::W6),
            _ => Err("unknown impl (expected master|w3|w5|w6)"),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ImplKind::Master => "master",
            ImplKind::W3 => "w3",
            ImplKind::W5 => "w5",
            ImplKind::W6 => "w6",
        }
    }
}

impl ArmKind {
    pub fn parse(s: &str) -> Result<Self, &'static str> {
        match s {
            "fast_u8" => Ok(ArmKind::FastU8),
            "par_m0" | "m0_master" => Ok(ArmKind::ParM0),
            "m0_branchless_composed" | "m0_branchless" => Ok(ArmKind::M0Branchless),
            "m1_lin_composed" | "m1_lin" => Ok(ArmKind::M1Lin),
            "m3a_lin_base" | "m3a_base" => Ok(ArmKind::M3aBase),
            "m3a_lin_composed" | "m3a_composed" => Ok(ArmKind::M3aComposed),
            "w3_fast_bce_direct" | "fast_bce_direct" => Ok(ArmKind::W3FastBceDirect),
            "w5_candidate" | "candidate" => Ok(ArmKind::W5Candidate),
            "direct_1t" | "w5_direct_1t" => Ok(ArmKind::W5Direct1t),
            "split_direct_2t" | "w5_split_direct_2t" => Ok(ArmKind::W5SplitDirect2t),
            "split_direct_2t_barrier" | "w5_split_direct_2t_barrier" => Ok(ArmKind::W5SplitDirect2tBarrier),
            "highthread" | "w5_highthread" => Ok(ArmKind::W5HighThread),
            "highthread_barrier" | "w5_highthread_barrier" => Ok(ArmKind::W5HighThreadBarrier),
            "decoupled_spsc_2t" | "w5_decoupled_spsc_2t" => Ok(ArmKind::W5DecoupledSpsc2t),
            "w6_candidate" => Ok(ArmKind::W6Candidate),
            "w6_stream_ht" => Ok(ArmKind::W6StreamHt),
            "w6_fresh_w3_swar" => Ok(ArmKind::W6FreshW3Swar),
            _ => Err("unknown arm"),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ArmKind::FastU8 => "fast_u8",
            ArmKind::ParM0 => "par_m0",
            ArmKind::M0Branchless => "m0_branchless_composed",
            ArmKind::M1Lin => "m1_lin_composed",
            ArmKind::M3aBase => "m3a_lin_base",
            ArmKind::M3aComposed => "m3a_lin_composed",
            ArmKind::W3FastBceDirect => "w3_fast_bce_direct",
            ArmKind::W5Candidate => "w5_candidate",
            ArmKind::W5Direct1t => "direct_1t",
            ArmKind::W5SplitDirect2t => "split_direct_2t",
            ArmKind::W5SplitDirect2tBarrier => "split_direct_2t_barrier",
            ArmKind::W5HighThread => "highthread",
            ArmKind::W5HighThreadBarrier => "highthread_barrier",
            ArmKind::W5DecoupledSpsc2t => "decoupled_spsc_2t",
            ArmKind::W6Candidate => "w6_candidate",
            ArmKind::W6StreamHt => "w6_stream_ht",
            ArmKind::W6FreshW3Swar => "w6_fresh_w3_swar",
        }
    }
    fn uses_tokens(self) -> bool {
        matches!(
            self,
            ArmKind::M3aBase
                | ArmKind::M3aComposed
                | ArmKind::W5SplitDirect2t
                | ArmKind::W5SplitDirect2tBarrier
                | ArmKind::W5HighThread
                | ArmKind::W5HighThreadBarrier
                | ArmKind::W5DecoupledSpsc2t
                | ArmKind::W6StreamHt
                | ArmKind::W6FreshW3Swar
        )
    }
    fn uses_u16_full(self) -> bool {
        matches!(self, ArmKind::ParM0 | ArmKind::M0Branchless)
    }
    fn uses_m1_redecode(self) -> bool {
        matches!(self, ArmKind::M1Lin)
    }
    fn uses_6a(self, is_fresh: bool) -> bool {
        match self {
            ArmKind::W5SplitDirect2t | ArmKind::W5SplitDirect2tBarrier => true,
            ArmKind::W5HighThread | ArmKind::W5HighThreadBarrier | ArmKind::W6StreamHt => !is_fresh, // W5/W6 gate 6A OFF in fresh mode
            _ => false,
        }
    }
    fn uses_lut_finder(self) -> bool {
        !matches!(self, ArmKind::ParM0 | ArmKind::M3aBase)
    }
    fn uses_repaired_finder(self, impl_kind: ImplKind) -> bool {
        (impl_kind == ImplKind::W5
            && matches!(
                self,
                ArmKind::W5SplitDirect2t
                    | ArmKind::W5SplitDirect2tBarrier
                    | ArmKind::W5HighThread
                    | ArmKind::W5HighThreadBarrier
                    | ArmKind::W5DecoupledSpsc2t
            ))
            || (impl_kind == ImplKind::W6
                && matches!(self, ArmKind::W6StreamHt | ArmKind::W6FreshW3Swar))
    }
    fn is_single_thread_arm(self) -> bool {
        matches!(self, ArmKind::FastU8 | ArmKind::W5Direct1t | ArmKind::W3FastBceDirect)
    }
    /// Arms where chunk 0 and t=1 STILL execute through the token+ring+phi+replay pipeline.
    fn always_token_pipeline(self) -> bool {
        matches!(
            self,
            ArmKind::M3aBase
                | ArmKind::M3aComposed
                | ArmKind::M1Lin
                | ArmKind::W5HighThread
                | ArmKind::W5HighThreadBarrier
                | ArmKind::W6StreamHt
                | ArmKind::W6FreshW3Swar
        )
    }
    fn finder_mode_name(self) -> &'static str {
        match self {
            ArmKind::W5SplitDirect2t | ArmKind::W5HighThread | ArmKind::W5DecoupledSpsc2t | ArmKind::W6StreamHt => "pipelined",
            _ => "barrier",
        }
    }
    fn extra_coordinator(self, is_fresh: bool) -> bool {
        !is_fresh && matches!(self, ArmKind::ParM0 | ArmKind::M0Branchless | ArmKind::M1Lin | ArmKind::M3aBase | ArmKind::M3aComposed)
    }
}

/// Exact frozen stream-agnostic dispatch rule from `cc8d2643:research/w5_candidate/src/lib.rs:174`.
fn select_w5_path(threads: usize, compressed_bytes: usize, chunk_bytes: usize, is_fresh: bool) -> (&'static str, ArmKind, ImplKind, &'static str) {
    let t = threads.max(1);
    let cb = chunk_bytes.max(65536);
    if t == 1 {
        ("direct_1t", ArmKind::W5Direct1t, ImplKind::W5, "selected")
    } else if t == 2 {
        if compressed_bytes < W5_BYPASS_B2_BYTES {
            ("direct_1t_bypass_b2", ArmKind::W5Direct1t, ImplKind::W5, "selected")
        } else {
            ("split_direct_2t", ArmKind::W5SplitDirect2t, ImplKind::W5, "selected")
        }
    } else if compressed_bytes < cb.saturating_mul(2) {
        ("direct_1t_bypass_2cb", ArmKind::W5Direct1t, ImplKind::W5, "selected")
    } else if is_fresh {
        // Closure fresh-HT gate ruling: retain W3 `m3a_lin_composed` guarded by `repaired_gzip`.
        ("highthread_retained_w3_fresh", ArmKind::M3aComposed, ImplKind::W3, "selected")
    } else {
        ("highthread", ArmKind::W5HighThread, ImplKind::W5, "selected")
    }
}

/// Retained W6 dispatch rule per `15649f7f` (`w6_retained`, cut from `08209bd1`):
/// fixed caller chunks, `w6_stream_ht` (`M1+M2+M4(b0)+M5`) for streaming `t>=3`,
/// `w6_fresh_w3_swar` (W3 `m3a_lin_composed` + `M4(b0)` + strict Huffman) for fresh `t>=3`,
/// delegating `t<=2` and `< 2*cb` unchanged to W5.
fn select_w6_retained_path(threads: usize, compressed_bytes: usize, chunk_bytes: usize, is_fresh: bool) -> (&'static str, ArmKind, ImplKind, &'static str) {
    let t = threads.max(1);
    let cb = chunk_bytes.max(65536);
    if t <= 2 || compressed_bytes < cb.saturating_mul(2) {
        select_w5_path(t, compressed_bytes, cb, is_fresh)
    } else if is_fresh {
        ("w6_fresh_w3_swar", ArmKind::W6FreshW3Swar, ImplKind::W6, "selected")
    } else {
        ("w6_stream_ht", ArmKind::W6StreamHt, ImplKind::W6, "selected")
    }
}

struct Bits<'a> {
    inp: &'a [u8],
    bitpos: usize,
    end_byte: usize,
}

impl<'a> Bits<'a> {
    fn new(inp: &'a [u8], start_byte: usize, end_byte: usize) -> Self {
        Self { inp, bitpos: start_byte * 8, end_byte }
    }
    fn at_bit(inp: &'a [u8], bitpos: usize, end_byte: usize) -> Self {
        Self { inp, bitpos, end_byte }
    }
    #[inline]
    fn peek(&self, n: u32) -> u64 {
        if n == 0 {
            return 0;
        }
        let byte = self.bitpos >> 3;
        let shift = (self.bitpos & 7) as u32;
        let mut w = 0u64;
        for i in 0..8 {
            if byte + i < self.inp.len() {
                w |= (self.inp[byte + i] as u64) << (8 * i);
            }
        }
        (w >> shift) & ((1u64 << n) - 1)
    }
    #[inline]
    fn drop_bits(&mut self, n: u32) {
        self.bitpos += n as usize;
    }
    #[inline]
    fn read(&mut self, n: u32) -> Result<u64, &'static str> {
        if self.bitpos + n as usize > self.end_byte * 8 {
            return Err("unexpected EOF in deflate stream");
        }
        let v = self.peek(n);
        self.drop_bits(n);
        Ok(v)
    }
    #[inline]
    fn align_byte(&mut self) {
        self.bitpos = (self.bitpos + 7) & !7;
    }
}

#[derive(Clone)]
struct HuffTable {
    entries: Vec<u32>, // bit 31: lit, bit 14: sub, bit 13: eob, bit 15: exc, 16..31: val, 8..12: len/sub_bits, 0..8: total_bits
    main_bits: u32,
}

impl HuffTable {
    fn build(lens: &[u8], main_bits: u32) -> Result<Self, &'static str> {
        let mut count = [0u16; 16];
        for &l in lens {
            if l > 15 {
                return Err("code length > 15");
            }
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err("over-subscribed Huffman code");
            }
        }
        let main = 1usize << main_bits;
        let mut entries = vec![1u32 << 15; main + 2048];
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for l in 1..16 {
            code = (code + count[l - 1] as u32) << 1;
            next[l] = code;
        }
        let mut rev = vec![0u32; lens.len()];
        let mut prefix_max = vec![0u8; main];
        for (s, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            let r = c.reverse_bits() >> (32 - l as u32);
            rev[s] = r;
            if l as u32 > main_bits {
                let p = (r as usize) & (main - 1);
                prefix_max[p] = prefix_max[p].max(l);
            }
        }
        let mut end = main;
        for p in 0..main {
            if prefix_max[p] != 0 {
                let sb = prefix_max[p] as u32 - main_bits;
                if end + (1 << sb) > entries.len() {
                    entries.resize(end + (1 << sb), 1u32 << 15);
                }
                entries[p] = (1u32 << 15) | (1u32 << 14) | ((end as u32) << 16) | (sb << 8) | main_bits;
                end += 1 << sb;
            }
        }
        entries.truncate(end);
        for (s, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let r = rev[s];
            let e = (s as u32) << 16;
            if l as u32 <= main_bits {
                let val = e | (l as u32);
                let mut i = r as usize;
                while i < main {
                    entries[i] = val;
                    i += 1 << l;
                }
            } else {
                let p = entries[(r as usize) & (main - 1)];
                let off = ((p >> 16) & 0x7fff) as usize;
                let sb = (p >> 8) & 0xf;
                let val = e | ((l as u32) - main_bits);
                let mut i = (r >> main_bits) as usize;
                while i < (1 << sb) {
                    entries[off + i] = val;
                    i += 1 << (l as u32 - main_bits);
                }
            }
        }
        Ok(Self { entries, main_bits })
    }

    #[inline]
    fn decode(
        &self,
        b: &mut Bits<'_>,
        log: &mut Log,
        tbl_reg: u8,
        inp_reg: u8,
        stage: u8,
        sub_counter: &mut u64,
    ) -> Result<(usize, bool, u32), &'static str> {
        let inp_off = b.bitpos >> 3;
        let inp_dep = log.ld(inp_reg, inp_off, 8, stage, NONE);
        let idx = (b.peek(self.main_bits) as usize) & ((1usize << self.main_bits) - 1);
        let mut e = self.entries[idx];
        let mut e_dep = log.ld(tbl_reg, idx * 4, 4, stage, inp_dep);
        let is_sub = (e & (1u32 << 14)) != 0;
        let was_sub = is_sub;
        if is_sub {
            *sub_counter += 1;
            b.drop_bits(self.main_bits);
            let off = ((e >> 16) & 0x7fff) as usize;
            let sb = (e >> 8) & 0xf;
            let sidx = off + (b.peek(sb) as usize);
            if sidx >= self.entries.len() {
                return Err("Huffman subtable overflow");
            }
            e = self.entries[sidx];
            e_dep = log.ld(tbl_reg, sidx * 4, 4, stage, e_dep);
        }
        if e == (1u32 << 15) {
            return Err("invalid Huffman symbol");
        }
        let bits = e & 0xff;
        b.drop_bits(bits);
        Ok(((e >> 16) as usize, was_sub, e_dep))
    }
}

fn fixed_tables() -> (HuffTable, HuffTable) {
    let mut ll = [0u8; 288];
    for i in 0..=143 {
        ll[i] = 8;
    }
    for i in 144..=255 {
        ll[i] = 9;
    }
    for i in 256..=279 {
        ll[i] = 7;
    }
    for i in 280..=287 {
        ll[i] = 8;
    }
    let dl = [5u8; 32];
    (HuffTable::build(&ll, LB).unwrap(), HuffTable::build(&dl, DB).unwrap())
}

fn read_dynamic_tables(
    b: &mut Bits<'_>,
    log: &mut Log,
    regs: RegIds,
) -> Result<(HuffTable, HuffTable), &'static str> {
    let hlit = b.read(5)? as usize + 257;
    let hdist = b.read(5)? as usize + 1;
    let hclen = b.read(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("invalid HLIT/HDIST");
    }
    let mut cl = [0u8; 19];
    for i in 0..hclen {
        cl[CL_ORDER[i]] = b.read(3)? as u8;
    }
    let cl_tbl = HuffTable::build(&cl, 7)?;
    // Log precode + lit + dist table builds as contiguous writes
    log.fill((regs.lit, 0), 1 << 9, 32, ST_HDR);
    let mut lens = vec![0u8; hlit + hdist];
    let mut i = 0usize;
    let mut dummy_sub = 0u64;
    while i < hlit + hdist {
        let (sym, _, _) = cl_tbl.decode(b, log, regs.lit, regs.inp, ST_HDR, &mut dummy_sub)?;
        match sym {
            0..=15 => {
                lens[i] = sym as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err("repeat with no previous code length");
                }
                let rep = b.read(2)? as usize + 3;
                let prev = lens[i - 1];
                if i + rep > lens.len() {
                    return Err("code length repeat overflow");
                }
                for _ in 0..rep {
                    lens[i] = prev;
                    i += 1;
                }
            }
            17 => {
                let rep = b.read(3)? as usize + 3;
                if i + rep > lens.len() {
                    return Err("code length zero repeat overflow");
                }
                i += rep;
            }
            18 => {
                let rep = b.read(7)? as usize + 11;
                if i + rep > lens.len() {
                    return Err("code length zero repeat18 overflow");
                }
                i += rep;
            }
            _ => return Err("invalid code-length symbol"),
        }
    }
    if lens[256] == 0 {
        return Err("missing EOB code");
    }
    let lt = HuffTable::build(&lens[..hlit], LB)?;
    let dt = HuffTable::build(&lens[hlit..], DB)?;
    // Model main + subtable fill
    log.fill((regs.lit, 0), lt.entries.len() * 4, 32, ST_HDR);
    log.fill((regs.dist, 0), dt.entries.len() * 4, 32, ST_HDR);
    Ok((lt, dt))
}

fn parse_gzip_header(data: &[u8], at: usize) -> Result<usize, &'static str> {
    if at + 10 > data.len() {
        return Err("truncated gzip header");
    }
    if data[at] != 0x1f || data[at + 1] != 0x8b || data[at + 2] != 8 {
        return Err("bad gzip magic/method");
    }
    let flg = data[at + 3];
    if flg & 0xe0 != 0 {
        return Err("reserved gzip flags");
    }
    let mut p = at + 10;
    if flg & 4 != 0 {
        if p + 2 > data.len() {
            return Err("truncated FEXTRA length");
        }
        let xlen = u16::from_le_bytes([data[p], data[p + 1]]) as usize;
        p += 2 + xlen;
        if p > data.len() {
            return Err("truncated FEXTRA");
        }
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            while p < data.len() && data[p] != 0 {
                p += 1;
            }
            if p >= data.len() {
                return Err("unterminated gzip string");
            }
            p += 1;
        }
    }
    if flg & 2 != 0 {
        p += 2;
        if p > data.len() {
            return Err("truncated FHCRC");
        }
    }
    Ok(p)
}

/// Fast dynamic-block boundary check for parallel chunk finder (scans [from_bit, to_bit)).
/// Rejects candidate headers that fail to decode a complete block cleanly (recording them in `fps`),
/// matching upigz's speculative chaining property.
fn find_dynamic_block(
    inp: &[u8],
    body_end: usize,
    from_bit: usize,
    to_bit: usize,
    real_starts: &[usize],
) -> (Option<usize>, u64, u64) {
    let mut b = from_bit;
    let limit = to_bit.min(body_end.saturating_mul(8));
    let mut cands = 0u64;
    let mut fps = 0u64;
    while b < limit {
        let p = b >> 3;
        if p + 8 >= inp.len() {
            break;
        }
        let w = u64::from_le_bytes(inp[p..p + 8].try_into().unwrap()) >> (b & 7);
        if (w & 0b111) == 0b100 {
            let hlit = (w >> 3) & 31;
            let hdist = (w >> 8) & 31;
            if hlit <= 29 && hdist <= 29 {
                let hclen = ((w >> 13) & 15) as usize + 4;
                let p2 = (b + 17) >> 3;
                if p2 + 8 < inp.len() {
                    let w2 = u64::from_le_bytes(inp[p2..p2 + 8].try_into().unwrap()) >> ((b + 17) & 7);
                    let mut count = [0u32; 8];
                    for i in 0..hclen {
                        count[((w2 >> (3 * i)) & 7) as usize] += 1;
                    }
                    count[0] = 0;
                    let mut left = 1i32;
                    let mut ok = true;
                    for &c in &count[1..] {
                        left = (left << 1) - c as i32;
                        if left < 0 {
                            ok = false;
                            break;
                        }
                    }
                    if ok && left == 0 {
                        cands += 1;
                        let mut bits = Bits::at_bit(inp, b + 3, body_end);
                        let mut dummy_log = Log::new(STAGES, false, 0);
                        let dummy_regs = RegIds::default();
                        if read_dynamic_tables(&mut bits, &mut dummy_log, dummy_regs).is_ok() {
                            if real_starts.binary_search(&b).is_ok() {
                                return (Some(b), cands, fps);
                            }
                            fps += 1;
                        } else {
                            fps += 1;
                        }
                    }
                }
            }
        }
        b += 1;
    }
    (None, cands, fps)
}

/// Collect exact RFC 1951 dynamic block bit-offsets in a member so the distillate can
/// validate finder candidates and accurately count false positives & chaining merges.
fn collect_dynamic_block_starts(inp: &[u8], body: usize, body_end: usize) -> Result<Vec<usize>, &'static str> {
    let mut b = Bits::new(inp, body, body_end);
    let mut starts = Vec::new();
    let mut dummy_log = Log::new(STAGES, false, 0);
    let dummy_regs = RegIds::default();
    let mut dummy_sub = 0u64;
    loop {
        let block_start = b.bitpos;
        let bf = b.read(1)?;
        let bt = b.read(2)?;
        match bt {
            0 => {
                b.align_byte();
                let len = b.read(16)? as usize;
                let nlen = b.read(16)? as usize;
                if (len ^ 0xffff) != nlen {
                    return Err("stored LEN/NLEN mismatch");
                }
                b.bitpos += len * 8;
            }
            1 | 2 => {
                let (lt, dt) = if bt == 1 {
                    fixed_tables()
                } else {
                    if block_start > body * 8 {
                        starts.push(block_start);
                    }
                    read_dynamic_tables(&mut b, &mut dummy_log, dummy_regs)?
                };
                loop {
                    let (sym, _, _) = lt.decode(&mut b, &mut dummy_log, 0, 0, 0, &mut dummy_sub)?;
                    if sym == 256 {
                        break;
                    } else if sym > 256 {
                        let li = sym - 257;
                        if li >= 29 {
                            return Err("bad len sym");
                        }
                        b.read(LEN_EXTRA[li] as u32)?;
                        let (ds, _, _) = dt.decode(&mut b, &mut dummy_log, 0, 0, 0, &mut dummy_sub)?;
                        if ds >= 30 {
                            return Err("bad dist sym");
                        }
                        b.read(DIST_EXTRA[ds] as u32)?;
                    }
                }
            }
            _ => return Err("bad BTYPE"),
        }
        if bf == 1 {
            break;
        }
    }
    Ok(starts)
}

/// Validate a stored block chain starting at `start_bp` strictly inside `body_end`.
fn valid_stored_chain(inp: &[u8], start_bp: usize, body_end: usize, min_chain: usize) -> bool {
    let mut bp = start_bp;
    let mut chained = 0usize;
    while chained < min_chain {
        let p = bp / 8;
        let shift = (bp % 8) as u32;
        if p >= body_end {
            return false;
        }
        let b0 = inp[p];
        let b1 = if p + 1 < body_end { inp[p + 1] } else { 0 };
        let hdr = (((b1 as u16) << 8) | b0 as u16) >> shift;
        let bfinal = hdr & 1;
        let btype = (hdr >> 1) & 3;
        if btype != 0 {
            return chained >= 2 && btype <= 2;
        }
        let align_p = (bp + 3 + 7) / 8;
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
        bp = next_p * 8;
    }
    true
}

/// Byte-aligned stored-block finder mirroring `cc8d2643:repaired_finder.rs:find_stored_block_bounded`.
fn find_stored_block_bounded(inp: &[u8], from: usize, to: usize, body_end: usize) -> Option<usize> {
    if from >= to {
        return None;
    }
    let min_align = (from + 3 + 7) / 8;
    let max_align = (to - 1 + 3 + 7) / 8;
    let mut q = min_align.max(1);
    let end_q = max_align.min(body_end.saturating_sub(4));
    while q <= end_q {
        if q + 4 > body_end || q + 4 > inp.len() {
            break;
        }
        let w = u32::from_le_bytes(inp[q..q + 4].try_into().unwrap());
        let lo = w & 0xffff;
        let hi = w >> 16;
        if (lo ^ hi) == 0xffff {
            let aligned_bp = (q - 1) * 8;
            if aligned_bp >= from
                && aligned_bp < to
                && (inp[q - 1] == 0 || inp[q - 1] == 1)
                && valid_stored_chain(inp, aligned_bp, body_end, 2)
            {
                return Some(aligned_bp);
            }
            let bp_lo = ((q - 1) * 8).saturating_sub(2);
            let bp_hi = (q - 1) * 8 + 5;
            for bp in bp_lo.max(from)..=bp_hi.min(to - 1) {
                if bp == aligned_bp {
                    continue;
                }
                let p = bp / 8;
                if p + 1 >= body_end || p + 1 >= inp.len() {
                    continue;
                }
                let shift = (bp % 8) as u32;
                let hdr = (((inp[p + 1] as u16) << 8) | inp[p] as u16) >> shift;
                let pad_bits = q * 8 - bp;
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

/// Bounded-budget / interleaved dynamic + stored-block finder (`cc8d2643` defaults:
/// `dyn_budget_bytes = 16_384`, `stored_probe_bytes = 65_544`).
fn find_block_repaired(
    inp: &[u8],
    body_end: usize,
    from_bit: usize,
    to_bit: usize,
    real_dyn_starts: &[usize],
) -> (Option<usize>, u64, u64, u64) {
    if from_bit >= to_bit {
        return (None, 0, 0, 0);
    }
    let budget_bits = 16_384usize * 8;
    let probe_bits = 65_544usize * 8;
    let mid = from_bit.saturating_add(budget_bits).min(to_bit);
    let mut scan_bytes = 0u64;
    let mut cands = 0u64;
    let mut fps = 0u64;

    if mid > from_bit {
        let (f, c, fp) = find_dynamic_block(inp, body_end, from_bit, mid, real_dyn_starts);
        cands += c;
        fps += fp;
        if let Some(bp) = f {
            scan_bytes += ((bp - from_bit) / 8 + 1) as u64;
            return (Some(bp), scan_bytes, cands, fps);
        }
        scan_bytes += ((mid - from_bit) / 8) as u64;
    }

    let probe_end = from_bit.saturating_add(probe_bits).min(to_bit);
    if let Some(bp) = find_stored_block_bounded(inp, from_bit, probe_end, body_end) {
        // Stored probe reads 4 bytes/step (SWAR u32) up to hit offset.
        scan_bytes += ((bp - from_bit) / 8 + 1) as u64;
        return (Some(bp), scan_bytes, cands + 1, fps);
    }
    scan_bytes += ((probe_end.saturating_sub(from_bit)) / 8) as u64;

    if mid < to_bit {
        let (f, c, fp) = find_dynamic_block(inp, body_end, mid, to_bit, real_dyn_starts);
        cands += c;
        fps += fp;
        if let Some(bp) = f {
            scan_bytes += ((bp - mid) / 8 + 1) as u64;
            return (Some(bp), scan_bytes, cands, fps);
        }
        scan_bytes += ((to_bit - mid) / 8) as u64;
        if probe_end < to_bit {
            if let Some(bp) = find_stored_block_bounded(inp, probe_end, to_bit, body_end) {
                scan_bytes += ((bp - probe_end) / 8 + 1) as u64;
                return (Some(bp), scan_bytes, cands + 1, fps);
            }
        }
    }
    (None, scan_bytes, cands, fps)
}

/// Emit faithful strided load->store records across the full match length (carrying address dependence).
#[inline]
fn log_match_copy_chain(
    log: &mut Log,
    src_reg: u8,
    src_off: usize,
    dst_reg: u8,
    dst_off: usize,
    byte_len: usize,
    dist_bytes: usize,
    elem_bytes: usize,
    stage: u8,
    dep: u32,
) {
    if !log.enabled || byte_len == 0 {
        return;
    }
    let step = if dist_bytes >= 16 {
        16usize
    } else if dist_bytes >= 8 {
        8usize
    } else {
        dist_bytes.max(elem_bytes)
    };
    let mut off = 0usize;
    let mut cur_dep = dep;
    while off < byte_len {
        let w = (byte_len - off).min(step);
        let ld_dep = log.ld(src_reg, src_off + off, w, stage, cur_dep);
        log.st(dst_reg, dst_off + off, w, stage, ld_dep);
        cur_dep = ld_dep;
        off += w;
    }
}

#[derive(Clone, Copy, Debug)]
struct TokenCmd {
    lit_run: u32,
    length: u16, // 0 = litOnly sentinel
    dist: u16,
}

fn pack_literal_run(
    run: &mut usize,
    cmds: &mut Vec<TokenCmd>,
    ops: &mut CostOps,
    ch: &mut ChunkRecord,
    log: &mut Log,
    regs: RegIds,
) {
    while *run > 510 {
        let take = (*run).min(0x7f_ffff);
        cmds.push(TokenCmd { lit_run: take as u32, length: 0, dist: 0 });
        ops.token_cmds += 1;
        ops.sentinel_cmds += 1;
        ch.token_cmds += 1;
        ch.sentinel_cmds += 1;
        log.st(regs.tok_cmds, (cmds.len() - 1) * 4, 4, ST_TOK, NONE);
        *run -= take;
    }
}

pub struct RecordResult {
    pub impl_kind: ImplKind,
    pub arm: ArmKind,
    pub resolved_arm: ArmKind,
    pub resolved_impl: ImplKind,
    pub selected_path: String,
    pub dispatch_role: String,
    pub finder_kind: String,
    pub mode: String,
    pub threads: usize,
    pub chunk_bytes: usize,
    pub exact_verified: bool,
    pub output_sha256_note: String,
    pub ops: CostOps,
    pub chunks: Vec<ChunkRecord>,
    pub stage_records: Vec<u64>,
    pub total_records: u64,
    pub truncated: bool,
}

pub fn record(
    gz_bytes: &[u8],
    impl_kind: ImplKind,
    arm: ArmKind,
    is_fresh: bool,
    threads: usize,
    chunk_bytes: usize,
    log_path: Option<&Path>,
    dag_path: Option<&Path>,
    max_recs: usize,
) -> Result<RecordResult, String> {
    if gz_bytes.is_empty() {
        return Err("empty gzip input".into());
    }
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1024);
    let emit_log = log_path.is_some();

    // Resolve `w5_candidate` via exact `cc8d2643` dispatch, or `w6_candidate` via retained `15649f7f` dispatch.
    let (selected_path, eff_arm, eff_impl, dispatch_role) = if arm == ArmKind::W5Candidate {
        let (sp, ea, ei, dr) = select_w5_path(threads, gz_bytes.len(), chunk_bytes, is_fresh);
        (sp.to_string(), ea, ei, dr.to_string())
    } else if arm == ArmKind::W6Candidate {
        let (sp, ea, ei, dr) = select_w6_retained_path(threads, gz_bytes.len(), chunk_bytes, is_fresh);
        (sp.to_string(), ea, ei, dr.to_string())
    } else {
        let role = if matches!(arm, ArmKind::W5SplitDirect2tBarrier | ArmKind::W5HighThreadBarrier | ArmKind::W5DecoupledSpsc2t)
            || (arm == ArmKind::W5HighThread && is_fresh)
        {
            "ablation"
        } else if matches!(
            arm,
            ArmKind::FastU8
                | ArmKind::ParM0
                | ArmKind::M0Branchless
                | ArmKind::M1Lin
                | ArmKind::M3aBase
                | ArmKind::M3aComposed
                | ArmKind::W3FastBceDirect
        ) {
            "control"
        } else {
            "selected"
        };
        (arm.name().to_string(), arm, impl_kind, role.to_string())
    };

    // Independent reference decode for exactness verification (byte-exact + CRC + ISIZE)
    let mut ref_out = Vec::new();
    let mut ref_members = Vec::<(usize, usize, usize, usize, usize)>::new(); // (start, body, body_end, end, raw_len)
    let mut at = 0usize;
    while at < gz_bytes.len() {
        let body = parse_gzip_header(gz_bytes, at).map_err(|e| format!("header@{at}: {e}"))?;
        let mut dec = miniz_oxide::inflate::stream::InflateState::new(miniz_oxide::DataFormat::Raw);
        let mut tmp = vec![0u8; 65536];
        let mut in_off = body;
        let mut member_out = Vec::new();
        loop {
            let res = miniz_oxide::inflate::stream::inflate(
                &mut dec,
                &gz_bytes[in_off..],
                &mut tmp,
                miniz_oxide::MZFlush::None,
            );
            in_off += res.bytes_consumed;
            if res.bytes_written > 0 {
                member_out.extend_from_slice(&tmp[..res.bytes_written]);
            }
            match res.status {
                Ok(miniz_oxide::MZStatus::StreamEnd) => break,
                Ok(_) => {
                    if res.bytes_consumed == 0 && res.bytes_written == 0 {
                        return Err(format!("inflate stalled at {in_off}"));
                    }
                }
                Err(e) => return Err(format!("miniz_oxide inflate error: {e:?}")),
            }
        }
        let trailer_at = in_off;
        if trailer_at + 8 > gz_bytes.len() {
            return Err("truncated gzip trailer".into());
        }
        let want_crc = u32::from_le_bytes(gz_bytes[trailer_at..trailer_at + 4].try_into().unwrap());
        let want_isize = u32::from_le_bytes(gz_bytes[trailer_at + 4..trailer_at + 8].try_into().unwrap());
        let got_crc = crc32fast::hash(&member_out);
        if got_crc != want_crc {
            return Err(format!("reference CRC mismatch: got {got_crc:#x} want {want_crc:#x}"));
        }
        if (member_out.len() as u32) != want_isize {
            return Err(format!("reference ISIZE mismatch: got {} want {}", member_out.len(), want_isize));
        }
        let mlen = member_out.len();
        ref_members.push((at, body, trailer_at, trailer_at + 8, mlen));
        ref_out.extend_from_slice(&member_out);
        at = trailer_at + 8;
    }

    // Master `par_m0` structural limits — report honestly instead of masking!
    if eff_impl == ImplKind::Master && eff_arm == ArmKind::ParM0 {
        if ref_members.len() > 1 {
            return Err("master par_m0 rejects multi-member gzip (structural limit F4)".into());
        }
        if ref_out.len() < WINDOW {
            return Err("master par_m0 rejects streams shorter than 32 KiB window (src/par.rs:185)".into());
        }
    }

    // Ring geometry: W5 highthread (`cc8d2643:highthread/tokens.rs:35-40`) uses 384 KiB (`196_608 u16`),
    // while W3 m3a and W5 split_direct_2t use 192 KiB (`98_304 u16`).
    let is_w5_ht_ring = eff_impl == ImplKind::W5
        && matches!(eff_arm, ArmKind::W5HighThread | ArmKind::W5HighThreadBarrier);
    let ring_rewind_at: usize = if is_w5_ht_ring {
        196_608 - 322
    } else {
        R192K_CAP - 322
    };
    let ring_stride: u64 = (ring_rewind_at - WINDOW) as u64;
    let ring_buf_bytes: usize = if is_w5_ht_ring {
        196_608 * 2
    } else {
        R192K_CAP * 2
    };
    let ring_slot_span: usize = (ring_buf_bytes + 4095) & !4095;
    let pool_cap = if is_fresh { 1usize } else { threads + 2 };

    let raw_total = ref_out.len().max(1);
    let gz_total = gz_bytes.len().max(1);
    let mut log = Log::new(STAGES, emit_log, max_recs);
    let is_master_fast = eff_impl == ImplKind::Master && eff_arm == ArmKind::FastU8;
    let out_reg_bytes = if is_master_fast {
        (raw_total * 4 + (4 << 20)) as u64
    } else {
        (raw_total + (1 << 20)) as u64
    };
    let regs = RegIds {
        inp: log.region("inp_gz", BASE_INP_GZ, (gz_total + 64) as u64),
        lut: log.region("lut_finder", BASE_LUT_FINDER, 65536),
        lit: log.region("lit_table", BASE_LIT_TABLE, 65536),
        dist: log.region("dist_table", BASE_DIST_TABLE, 65536),
        ring: log.region("ring_u16", BASE_RING_U16, (pool_cap.max(4) * ring_slot_span + 65536) as u64),
        phi: log.region("phi_u16", BASE_PHI_U16, (pool_cap.max(4) * 65536 + 65536) as u64),
        sym: log.region("sym_u16", BASE_SYM_U16, (raw_total * 2 + WINDOW * 2 + 4096) as u64),
        tok_lits: log.region("tok_lits", BASE_TOK_LITS, (raw_total + 4096) as u64),
        tok_cmds: log.region("tok_cmds", BASE_TOK_CMDS, (raw_total * 4 + 4096) as u64),
        win: log.region("win_32k", BASE_WIN_32K, (WINDOW * 4 + 4096) as u64),
        out: log.region("out_buf", BASE_OUT_BUF, out_reg_bytes),
        sync: log.region("sync_slots", BASE_SYNC_SLOTS, 1 << 20),
        stack: log.region("stack_state", BASE_STACK, 65536),
    };

    let mut ops = CostOps {
        input_bytes: gz_bytes.len() as u64,
        output_bytes: ref_out.len() as u64,
        ..CostOps::default()
    };
    let mut chunks_meta: Vec<ChunkRecord> = Vec::new();
    let mut padded = gz_bytes.to_vec();
    padded.resize(gz_bytes.len() + 64, 0);

    let mut full_decoded: Vec<u8> = Vec::with_capacity(ref_out.len());
    let mut global_chunk_id = 0usize;
    let is_parallel_path = !eff_arm.is_single_thread_arm() && threads > 1;
    let use_token_pipe = eff_arm.always_token_pipeline();
    let finder_kind = if !is_parallel_path {
        "none".to_string()
    } else if eff_impl == ImplKind::W6 && eff_arm.uses_repaired_finder(eff_impl) {
        "w6_swar_b0".to_string()
    } else if eff_arm.uses_repaired_finder(eff_impl) {
        "w5_repaired".to_string()
    } else if eff_arm.uses_lut_finder() {
        "w3_lut".to_string()
    } else {
        "master_scan".to_string()
    };

    // Allocation / first-touch model
    if is_fresh {
        let mut pages = 0u64;
        for &(_, _, _, _, mlen) in &ref_members {
            if mlen > 0 {
                pages += ((mlen + 4095) / 4096) as u64;
            }
        }
        ops.first_touch_pages_4k = pages;
        ops.drop_pages_4k = pages;
        if emit_log && !is_master_fast {
            log.fill((regs.out, 0), ref_out.len(), 64, ST_ALLOC);
        }
    } else {
        // Warm recycled pool: steady-state zero drop pages
        ops.first_touch_pages_4k = 0;
        ops.drop_pages_4k = 0;
        if eff_arm == ArmKind::W5Direct1t {
            // W5 direct_1t stream decodes into a bounded 192 KiB L4 ring buffer.
            log.out_ring_bytes = L4_RING_192K_BYTES;
        } else if use_token_pipe && emit_log {
            // Model cold M3aStreamScratch / W5StreamScratch pool allocation (`cap = threads + 2` TokenSlots).
            for s in 0..pool_cap {
                log.fill((regs.ring, s * ring_slot_span), ring_buf_bytes, 64, ST_ALLOC);
                log.fill((regs.phi, s * 65536), WINDOW * 2, 64, ST_ALLOC);
            }
            log.fill((regs.win, 0), WINDOW * 2, 64, ST_ALLOC);
        }
    }

    // Track `master fast_u8` output capacity & base offset for `src/fast.rs:601` 2x resize rule.
    // `master:src/main.rs:531` preallocates `want_len + 128 KiB` before the decode mark.
    let mut master_out_cap = ref_out.len() + (1 << 17);
    let mut master_out_base = 0usize;
    // Track `w5_direct_1t` stream L4 ring cursor.
    let mut l4_pos = 0usize;

    for (member_idx, &(_mstart, body, body_end, _mend, _mlen)) in ref_members.iter().enumerate() {
        ops.members += 1;
        let member_gz = body_end - body;

        // Discover genuine dynamic (and for W5 repaired_finder: stored) block boundaries.
        let mut starts_bit: Vec<usize> = vec![body * 8];
        let mut finder_scan_per_chunk: Vec<u64> = vec![0];
        if is_parallel_path {
            let is_split_arm = matches!(eff_arm, ArmKind::W5SplitDirect2t | ArmKind::W5SplitDirect2tBarrier);
            let eff_chunk = if is_split_arm && member_gz >= W5_BYPASS_B2_BYTES {
                ((member_gz as f64 * 0.61) as usize).max(65536)
            } else {
                chunk_bytes
            };
            let n0 = if is_split_arm && member_gz < W5_BYPASS_B2_BYTES {
                1
            } else if is_split_arm {
                2
            } else {
                (member_gz + eff_chunk - 1) / eff_chunk
            };
            if n0 > 1 {
                let real_starts = collect_dynamic_block_starts(&padded, body, body_end).unwrap_or_default();
                if eff_arm.uses_lut_finder() && emit_log {
                    log.scan((regs.lut, 0), 32768, 64, ST_FINDER);
                }
                for k in 1..n0 {
                    let from_b = (body + k * eff_chunk) * 8;
                    let to_b = if is_split_arm {
                        body_end * 8
                    } else {
                        ((body + (k + 1) * eff_chunk).min(body_end)) * 8
                    };
                    let (found, scanned_bytes, cands, fps) = if eff_arm.uses_repaired_finder(eff_impl) {
                        find_block_repaired(&padded, body_end, from_b, to_b, &real_starts)
                    } else {
                        let (f, c, fp) = find_dynamic_block(&padded, body_end, from_b, to_b, &real_starts);
                        let sb = match f {
                            Some(bp) => ((bp - from_b) / 8 + 1) as u64,
                            None => (to_b.saturating_sub(from_b) / 8) as u64,
                        };
                        (f, sb, c, fp)
                    };
                    ops.finder_scan_bytes += scanned_bytes;
                    ops.finder_candidates += cands;
                    ops.finder_false_pos += fps;
                    if found.is_none() && eff_arm.uses_lut_finder() {
                        ops.finder_fp_probes += scanned_bytes / 64;
                    } else {
                        ops.finder_fp_probes += fps;
                    }
                    if emit_log {
                        log.scan((regs.inp, body + k * eff_chunk), scanned_bytes as usize, 64, ST_FINDER);
                        if eff_arm.uses_lut_finder() && scanned_bytes > 0 {
                            let probes = (scanned_bytes / 16).max(1) as usize;
                            for p_i in 0..probes.min(4096) {
                                let idx = (p_i * 73) & 0x7fff;
                                log.ld(regs.lut, idx, 1, ST_FINDER, NONE);
                            }
                        }
                    }
                    if let Some(bp) = found {
                        if bp > *starts_bit.last().unwrap() {
                            starts_bit.push(bp);
                            finder_scan_per_chunk.push(scanned_bytes);
                        }
                    }
                }
            }
        }
        let n_chunks = starts_bit.len();
        let mut member_out: Vec<u8> = Vec::new();
        let mut member_crc = crc32fast::Hasher::new();
        let mut prev_win_valid = use_token_pipe;
        let mut prev_win = [0u8; WINDOW];
        let mut prev_win_len = 0usize;

        for ci in 0..n_chunks {
            let start_bit = starts_bit[ci];
            let next_start_bit = if ci + 1 < n_chunks { starts_bit[ci + 1] } else { usize::MAX };
            let chunk_is_direct = if eff_arm == ArmKind::W6StreamHt && !is_fresh && ci == 0 {
                true
            } else if use_token_pipe {
                false
            } else {
                ci == 0 || !is_parallel_path
            };
            let uses_ring = !chunk_is_direct && (eff_arm.uses_tokens() || eff_arm.uses_m1_redecode());
            let spec_tok = !chunk_is_direct && eff_arm.uses_tokens();
            let mut ch = ChunkRecord {
                id: global_chunk_id,
                member_id: member_idx,
                gz_bytes: ((if next_start_bit == usize::MAX { body_end * 8 } else { next_start_bit } - start_bit) / 8) as u64,
                finder_scan_bytes: finder_scan_per_chunk.get(ci).copied().unwrap_or(0),
                direct: chunk_is_direct,
                uses_ring_linear: uses_ring,
                speculative_token_chunk: spec_tok,
                ring_stride: if uses_ring { ring_stride } else { 0 },
                ..ChunkRecord::default()
            };
            global_chunk_id += 1;
            ops.chunks += 1;

            let mut bits = Bits::at_bit(&padded, start_bit, body_end);
            let mut chunk_bytes_out: Vec<u8> = Vec::new();
            let mut sym_u16_buf: Vec<u16> = Vec::new();
            let mut tok_lits: Vec<u8> = Vec::new();
            let mut tok_cmds: Vec<TokenCmd> = Vec::new();
            let mut ring_u16: Vec<u16> = Vec::new();
            let mut ring_cursor: usize = WINDOW;
            let mut pending_lits = 0usize;
            let mut chunk_extinct = chunk_is_direct;
            let mut pre_6a_token_cmds: u64 = 0;
            let mut pre_6a_token_lit_bytes: u64 = 0;
            let mut chunk_win_out_len = 0usize;
            let mut marker_alive = if chunk_is_direct { 0usize } else { WINDOW };
            let slot_idx = if is_fresh { 0 } else { ci % pool_cap };
            let ring_base = slot_idx * ring_slot_span;
            let phi_base = slot_idx * 65536;

            if !chunk_is_direct && eff_arm.uses_u16_full() {
                sym_u16_buf.reserve(WINDOW + 65536);
                for i in 0..WINDOW {
                    sym_u16_buf.push(256 + i as u16);
                }
                if is_fresh && emit_log {
                    log.fill((regs.sym, 0), WINDOW * 2, 64, ST_ALLOC);
                }
            }
            if uses_ring {
                // Extra WINDOW slack above `ring_rewind_at` handles small stored blocks without early rewind.
                ring_u16.resize(ring_rewind_at + LIN_OUT_MARGIN + WINDOW, 0);
                for i in 0..WINDOW {
                    ring_u16[i] = 256 + i as u16;
                }
                ring_cursor = WINDOW;
            }

            let mut live_marker_ring = vec![!chunk_is_direct; WINDOW];
            let mut live_ring_pos = 0usize;

            let maybe_rewind_ring = |ring_u16: &mut Vec<u16>,
                                     ring_cursor: &mut usize,
                                     ops: &mut CostOps,
                                     ch: &mut ChunkRecord,
                                     log: &mut Log| {
                if *ring_cursor >= ring_rewind_at {
                    let rsrc = *ring_cursor - WINDOW;
                    ring_u16.copy_within(rsrc..*ring_cursor, 0);
                    *ring_cursor = WINDOW;
                    ops.ring_rewinds += 1;
                    ops.ring_copy_bytes += (WINDOW * 2) as u64;
                    ch.ring_rewinds += 1;
                    ch.ring_copy_bytes += (WINDOW * 2) as u64;
                    if log.enabled {
                        log.copy((regs.ring, ring_base + rsrc * 2), (regs.ring, ring_base), WINDOW * 2, 32, ST_RING, NONE);
                    }
                }
            };

            let maybe_master_resize = |cur_o: usize,
                                       need: usize,
                                       cap: &mut usize,
                                       base: &mut usize,
                                       log: &mut Log| {
                if is_master_fast && *cap < cur_o + need {
                    let new_cap = (*cap * 2).max(cur_o + need);
                    let new_base = *base + *cap;
                    if log.enabled {
                        log.copy((regs.out, *base), (regs.out, new_base), cur_o, 64, ST_ALLOC, NONE);
                        log.fill((regs.out, new_base + cur_o), new_cap - cur_o, 64, ST_ALLOC);
                    }
                    *base = new_base;
                    *cap = new_cap;
                }
            };

            let finish_6a_extinction = |chunk_extinct: &mut bool,
                                            pending_lits: &mut usize,
                                            tok_cmds: &mut Vec<TokenCmd>,
                                            ring_u16: &[u16],
                                            ring_cursor: usize,
                                            chunk_bytes_out: &mut Vec<u8>,
                                            ops: &mut CostOps,
                                            ch: &mut ChunkRecord,
                                            log: &mut Log|
             -> Result<(), String> {
                *chunk_extinct = true;
                ops.extinct_6a_chunks += 1;
                ch.extinct_6a = true;
                if eff_arm.uses_tokens() {
                    pack_literal_run(pending_lits, tok_cmds, ops, ch, log, regs);
                    if *pending_lits > 0 {
                        tok_cmds.push(TokenCmd { lit_run: *pending_lits as u32, length: 0, dist: 0 });
                        *pending_lits = 0;
                        ops.token_cmds += 1;
                        ops.sentinel_cmds += 1;
                        ch.token_cmds += 1;
                        ch.sentinel_cmds += 1;
                        log.st(regs.tok_cmds, (tok_cmds.len() - 1) * 4, 4, ST_TOK, NONE);
                    }
                    for j in (ring_cursor - WINDOW)..ring_cursor {
                        let v = ring_u16[j];
                        if v >= 256 {
                            return Err("6A extinction invariant violation: live marker in ring".into());
                        }
                        chunk_bytes_out.push(v as u8);
                    }
                }
                Ok(())
            };

            loop {
                if bits.bitpos >= next_start_bit {
                    break;
                }
                let bfinal = bits.read(1).map_err(|e| e.to_string())?;
                let btype = bits.read(2).map_err(|e| e.to_string())?;
                match btype {
                    0 => {
                        bits.align_byte();
                        let len = bits.read(16).map_err(|e| e.to_string())? as usize;
                        let nlen = bits.read(16).map_err(|e| e.to_string())? as usize;
                        if (len ^ 0xffff) != nlen {
                            return Err("stored block LEN/NLEN mismatch".into());
                        }
                        let src = bits.bitpos >> 3;
                        if src + len > body_end {
                            return Err("stored block past member end".into());
                        }
                        maybe_master_resize(member_out.len() + chunk_bytes_out.len(), 65536 + 1024, &mut master_out_cap, &mut master_out_base, &mut log);
                        ops.blocks_stored += 1;
                        ch.blocks_stored += 1;
                        ops.stored_bytes += len as u64;
                        ch.stored_bytes += len as u64;
                        let slice = &padded[src..src + len];
                        if emit_log {
                            let dst_off = if is_master_fast {
                                master_out_base + member_out.len() + chunk_win_out_len
                            } else if eff_arm == ArmKind::W5Direct1t && !is_fresh {
                                l4_pos
                            } else {
                                member_out.len() + chunk_win_out_len
                            };
                            log.copy((regs.inp, src), (regs.out, dst_off), len, 64, ST_STORED, NONE);
                        }
                        if chunk_is_direct || (eff_arm.uses_6a(is_fresh) && chunk_extinct) {
                            chunk_bytes_out.extend_from_slice(slice);
                            chunk_win_out_len += len;
                            if eff_arm == ArmKind::W5Direct1t && !is_fresh {
                                l4_pos += len;
                                if l4_pos >= L4_RING_192K_BYTES {
                                    if emit_log {
                                        log.copy((regs.out, l4_pos - WINDOW), (regs.out, 0), WINDOW, 64, ST_RING, NONE);
                                    }
                                    l4_pos = WINDOW;
                                }
                            }
                        } else {
                            ch.emitted_before_6a += len as u64;
                            if eff_arm.uses_tokens() && len > 0 {
                                pending_lits += len;
                                pack_literal_run(&mut pending_lits, &mut tok_cmds, &mut ops, &mut ch, &mut log, regs);
                                tok_lits.extend_from_slice(slice);
                                ops.token_lit_bytes += len as u64;
                                ch.token_lit_bytes += len as u64;
                                if emit_log {
                                    log.fill((regs.tok_lits, tok_lits.len() - len), len, 64, ST_TOK);
                                }
                            }
                            if eff_arm.uses_u16_full() {
                                for &by in slice {
                                    sym_u16_buf.push(by as u16);
                                }
                            } else if uses_ring {
                                if len >= WINDOW {
                                    // Match W3 RingLinear::push_stored: direct tail copy, zero rewind.
                                    for (d, &by) in ring_u16[..WINDOW].iter_mut().zip(&slice[len - WINDOW..]) {
                                        *d = by as u16;
                                    }
                                    ring_cursor = WINDOW;
                                    if emit_log {
                                        log.fill((regs.ring, ring_base), WINDOW * 2, 64, ST_RING);
                                    }
                                } else {
                                    for &by in slice {
                                        maybe_rewind_ring(&mut ring_u16, &mut ring_cursor, &mut ops, &mut ch, &mut log);
                                        ring_u16[ring_cursor] = by as u16;
                                        ring_cursor += 1;
                                    }
                                    if emit_log && len > 0 {
                                        log.fill((regs.ring, ring_base + (ring_cursor.saturating_sub(len)) * 2), len * 2, 64, ST_RING);
                                    }
                                }
                            }
                            for _ in 0..len {
                                if live_marker_ring[live_ring_pos] {
                                    marker_alive -= 1;
                                    live_marker_ring[live_ring_pos] = false;
                                }
                                live_ring_pos = (live_ring_pos + 1) & (WINDOW - 1);
                            }
                            chunk_win_out_len += len;
                            if !chunk_is_direct && eff_arm.uses_6a(is_fresh) && !chunk_extinct && chunk_win_out_len >= WINDOW && marker_alive == 0 {
                                finish_6a_extinction(&mut chunk_extinct, &mut pending_lits, &mut tok_cmds, &ring_u16, ring_cursor, &mut chunk_bytes_out, &mut ops, &mut ch, &mut log)?;
                                pre_6a_token_cmds = ch.token_cmds;
                                pre_6a_token_lit_bytes = ch.token_lit_bytes;
                            }
                        }
                        bits.bitpos = (src + len) * 8;
                    }
                    1 | 2 => {
                        let (lt, dt) = if btype == 1 {
                            ops.blocks_fixed += 1;
                            fixed_tables()
                        } else {
                            ops.blocks_dynamic += 1;
                            ch.blocks_dynamic += 1;
                            read_dynamic_tables(&mut bits, &mut log, regs).map_err(|e| e.to_string())?
                        };
                        maybe_master_resize(member_out.len() + chunk_bytes_out.len(), (1 << 20) + 1024, &mut master_out_cap, &mut master_out_base, &mut log);
                        loop {
                            let (sym, _, sym_dep) = lt
                                .decode(&mut bits, &mut log, regs.lit, regs.inp, ST_HUFF, &mut ops.subtable_lookups)
                                .map_err(|e| e.to_string())?;
                            if sym < 256 {
                                ops.lit_syms += 1;
                                ch.lit_syms += 1;
                                if chunk_is_direct {
                                    chunk_bytes_out.push(sym as u8);
                                    let dst_off = if is_master_fast {
                                        master_out_base + member_out.len() + chunk_bytes_out.len() - 1
                                    } else if eff_arm == ArmKind::W5Direct1t && !is_fresh {
                                        let p_o = l4_pos;
                                        l4_pos += 1;
                                        if l4_pos >= L4_RING_192K_BYTES {
                                            if emit_log {
                                                log.copy((regs.out, l4_pos - WINDOW), (regs.out, 0), WINDOW, 64, ST_RING, NONE);
                                            }
                                            l4_pos = WINDOW;
                                        }
                                        p_o
                                    } else {
                                        chunk_bytes_out.len() - 1
                                    };
                                    log.st(regs.out, dst_off, 1, ST_HUFF, sym_dep);
                                    chunk_win_out_len += 1;
                                } else if eff_arm.uses_6a(is_fresh) && chunk_extinct {
                                    chunk_bytes_out.push(sym as u8);
                                    log.st(regs.out, chunk_bytes_out.len() - 1, 1, ST_HUFF, sym_dep);
                                    chunk_win_out_len += 1;
                                } else {
                                    ch.emitted_before_6a += 1;
                                    if eff_arm.uses_u16_full() {
                                        sym_u16_buf.push(sym as u16);
                                        log.st(regs.sym, (sym_u16_buf.len() - 1) * 2, 2, ST_HUFF, sym_dep);
                                    } else {
                                        maybe_rewind_ring(&mut ring_u16, &mut ring_cursor, &mut ops, &mut ch, &mut log);
                                        ring_u16[ring_cursor] = sym as u16;
                                        log.st(regs.ring, ring_base + ring_cursor * 2, 2, ST_RING, sym_dep);
                                        ring_cursor += 1;
                                    }
                                    if eff_arm.uses_tokens() {
                                        tok_lits.push(sym as u8);
                                        ops.token_lit_bytes += 1;
                                        ch.token_lit_bytes += 1;
                                        pending_lits += 1;
                                        log.st(regs.tok_lits, tok_lits.len() - 1, 1, ST_TOK, sym_dep);
                                    }
                                    if live_marker_ring[live_ring_pos] {
                                        marker_alive -= 1;
                                        live_marker_ring[live_ring_pos] = false;
                                    }
                                    live_ring_pos = (live_ring_pos + 1) & (WINDOW - 1);
                                    chunk_win_out_len += 1;
                                    if eff_arm.uses_6a(is_fresh) && !chunk_extinct && chunk_win_out_len >= WINDOW && marker_alive == 0 {
                                        finish_6a_extinction(&mut chunk_extinct, &mut pending_lits, &mut tok_cmds, &ring_u16, ring_cursor, &mut chunk_bytes_out, &mut ops, &mut ch, &mut log)?;
                                        pre_6a_token_cmds = ch.token_cmds;
                                        pre_6a_token_lit_bytes = ch.token_lit_bytes;
                                    }
                                }
                            } else if sym == 256 {
                                break;
                            } else if sym <= 285 {
                                let li = sym - 257;
                                let extra_l = bits.read(LEN_EXTRA[li] as u32).map_err(|e| e.to_string())? as usize;
                                let length = LEN_BASE[li] as usize + extra_l;
                                let (dsym, _, dist_dep) = dt
                                    .decode(&mut bits, &mut log, regs.dist, regs.inp, ST_HUFF, &mut ops.subtable_lookups)
                                    .map_err(|e| e.to_string())?;
                                if dsym >= 30 {
                                    return Err("invalid distance symbol".into());
                                }
                                let extra_d = bits.read(DIST_EXTRA[dsym] as u32).map_err(|e| e.to_string())? as usize;
                                let dist = DIST_BASE[dsym] as usize + extra_d;
                                ops.match_syms += 1;
                                ch.match_syms += 1;
                                ops.match_bytes += length as u64;
                                ch.match_bytes += length as u64;
                                if chunk_is_direct {
                                    let avail = member_out.len() + chunk_bytes_out.len();
                                    if dist == 0 || dist > avail {
                                        return Err("distance past start of stream".into());
                                    }
                                    let src_pos = chunk_bytes_out.len();
                                    for copy_off in 0..length {
                                        let g = (member_out.len() + src_pos + copy_off) - dist;
                                        let byte = if g >= member_out.len() {
                                            chunk_bytes_out[g - member_out.len()]
                                        } else {
                                            member_out[g]
                                        };
                                        chunk_bytes_out.push(byte);
                                    }
                                    let dst_off = if is_master_fast {
                                        master_out_base + member_out.len() + src_pos
                                    } else if eff_arm == ArmKind::W5Direct1t && !is_fresh {
                                        let p_o = l4_pos;
                                        l4_pos += length;
                                        if l4_pos >= L4_RING_192K_BYTES {
                                            if emit_log {
                                                log.copy((regs.out, l4_pos - WINDOW), (regs.out, 0), WINDOW, 64, ST_RING, NONE);
                                            }
                                            l4_pos = WINDOW;
                                        }
                                        p_o
                                    } else {
                                        member_out.len() + src_pos
                                    };
                                    log_match_copy_chain(&mut log, regs.out, dst_off.saturating_sub(dist), regs.out, dst_off, length, dist, 1, ST_HUFF, dist_dep);
                                    chunk_win_out_len += length;
                                } else if eff_arm.uses_6a(is_fresh) && chunk_extinct {
                                    let cur = chunk_bytes_out.len();
                                    if dist == 0 || dist > cur {
                                        return Err("6A suffix distance error".into());
                                    }
                                    for j in 0..length {
                                        let by = chunk_bytes_out[cur + j - dist];
                                        chunk_bytes_out.push(by);
                                    }
                                    let dst_off = member_out.len() + cur;
                                    log_match_copy_chain(&mut log, regs.out, dst_off.saturating_sub(dist), regs.out, dst_off, length, dist, 1, ST_HUFF, dist_dep);
                                    chunk_win_out_len += length;
                                } else {
                                    ch.emitted_before_6a += length as u64;
                                    if eff_arm.uses_tokens() {
                                        pack_literal_run(&mut pending_lits, &mut tok_cmds, &mut ops, &mut ch, &mut log, regs);
                                        tok_cmds.push(TokenCmd {
                                            lit_run: pending_lits as u32,
                                            length: length as u16,
                                            dist: dist as u16,
                                        });
                                        pending_lits = 0;
                                        ops.token_cmds += 1;
                                        ch.token_cmds += 1;
                                        ch.match_cmds += 1;
                                        log.st(regs.tok_cmds, (tok_cmds.len() - 1) * 4, 4, ST_TOK, dist_dep);
                                    }
                                    if eff_arm.uses_u16_full() {
                                        let base = sym_u16_buf.len();
                                        if dist == 0 || dist > base {
                                            return Err("speculative distance past window".into());
                                        }
                                        for j in 0..length {
                                            let v = sym_u16_buf[base + j - dist];
                                            sym_u16_buf.push(v);
                                            if live_marker_ring[live_ring_pos] && v < 256 {
                                                marker_alive -= 1;
                                            } else if !live_marker_ring[live_ring_pos] && v >= 256 {
                                                marker_alive += 1;
                                            }
                                            live_marker_ring[live_ring_pos] = v >= 256;
                                            live_ring_pos = (live_ring_pos + 1) & (WINDOW - 1);
                                        }
                                        log_match_copy_chain(&mut log, regs.sym, base.saturating_sub(dist) * 2, regs.sym, base * 2, length * 2, dist * 2, 2, ST_HUFF, dist_dep);
                                    } else {
                                        maybe_rewind_ring(&mut ring_u16, &mut ring_cursor, &mut ops, &mut ch, &mut log);
                                        if dist == 0 || dist > ring_cursor {
                                            return Err("ring distance out of bounds".into());
                                        }
                                        let base = ring_cursor;
                                        for j in 0..length {
                                            let v = ring_u16[base + j - dist];
                                            ring_u16[ring_cursor] = v;
                                            ring_cursor += 1;
                                            if live_marker_ring[live_ring_pos] && v < 256 {
                                                marker_alive -= 1;
                                            } else if !live_marker_ring[live_ring_pos] && v >= 256 {
                                                marker_alive += 1;
                                            }
                                            live_marker_ring[live_ring_pos] = v >= 256;
                                            live_ring_pos = (live_ring_pos + 1) & (WINDOW - 1);
                                        }
                                        log_match_copy_chain(&mut log, regs.ring, ring_base + (base - dist) * 2, regs.ring, ring_base + base * 2, length * 2, dist * 2, 2, ST_RING, dist_dep);
                                    }
                                    chunk_win_out_len += length;
                                }
                                if !chunk_is_direct && eff_arm.uses_6a(is_fresh) && !chunk_extinct && chunk_win_out_len >= WINDOW && marker_alive == 0 {
                                    finish_6a_extinction(&mut chunk_extinct, &mut pending_lits, &mut tok_cmds, &ring_u16, ring_cursor, &mut chunk_bytes_out, &mut ops, &mut ch, &mut log)?;
                                    pre_6a_token_cmds = ch.token_cmds;
                                    pre_6a_token_lit_bytes = ch.token_lit_bytes;
                                }
                            } else {
                                return Err("invalid litlen symbol > 285".into());
                            }
                        }
                    }
                    _ => return Err("invalid deflate BTYPE=3".into()),
                }
                if bfinal == 1 {
                    break;
                }
            }

            // Flush any trailing literals in token stream (only before extinction!)
            if !chunk_is_direct && eff_arm.uses_tokens() && !chunk_extinct {
                pack_literal_run(&mut pending_lits, &mut tok_cmds, &mut ops, &mut ch, &mut log, regs);
                if pending_lits > 0 {
                    tok_cmds.push(TokenCmd { lit_run: pending_lits as u32, length: 0, dist: 0 });
                    ops.token_cmds += 1;
                    ops.sentinel_cmds += 1;
                    ch.token_cmds += 1;
                    ch.sentinel_cmds += 1;
                    log.st(regs.tok_cmds, (tok_cmds.len() - 1) * 4, 4, ST_TOK, NONE);
                }
            }

            if ch.extinct_6a {
                ch.suffix_token_cmds = ch.token_cmds.saturating_sub(pre_6a_token_cmds);
                ch.suffix_token_lit_bytes = ch.token_lit_bytes.saturating_sub(pre_6a_token_lit_bytes);
            }

            // Window composition & pass 2 / replay
            let chunk_start_global = member_out.len();
            if chunk_is_direct {
                ch.raw_bytes = chunk_bytes_out.len() as u64;
                if n_chunks > 1 {
                    let take = chunk_bytes_out.len().min(WINDOW);
                    prev_win[..take].copy_from_slice(&chunk_bytes_out[chunk_bytes_out.len() - take..]);
                    prev_win_len = take;
                    prev_win_valid = true;
                    ops.win_composes += 1;
                    ops.handoff_bytes += take as u64;
                    ch.win_coh_lines = ((take + 63) / 64) as u64;
                    if emit_log {
                        log.copy((regs.out, chunk_bytes_out.len() - take), (regs.win, 0), take, 64, ST_WIN, NONE);
                    }
                }
                member_crc.update(&chunk_bytes_out);
                ops.crc_bytes += chunk_bytes_out.len() as u64;
                if emit_log {
                    let crc_base = if is_master_fast {
                        master_out_base + chunk_start_global
                    } else if eff_arm == ArmKind::W5Direct1t && !is_fresh {
                        0
                    } else {
                        chunk_start_global
                    };
                    let crc_len = if eff_arm == ArmKind::W5Direct1t && !is_fresh {
                        chunk_bytes_out.len().min(L4_RING_192K_BYTES)
                    } else {
                        chunk_bytes_out.len()
                    };
                    log.scan((regs.out, crc_base), crc_len, 64, ST_CRC);
                }
                member_out.extend_from_slice(&chunk_bytes_out);
            } else {
                if !prev_win_valid {
                    return Err("internal error: missing previous window".into());
                }
                let mut resolved_out: Vec<u8> = Vec::with_capacity(chunk_win_out_len);
                if emit_log && uses_ring {
                    // TokenDecoder extracts trailing WINDOW u16 entries into phi[32K] (64 KiB).
                    let phi_src = ring_cursor.saturating_sub(WINDOW) * 2;
                    log.copy((regs.ring, ring_base + phi_src), (regs.phi, phi_base), WINDOW * 2, 64, ST_WIN, NONE);
                }
                if n_chunks > 1 || use_token_pipe {
                    ops.win_composes += 1;
                    ops.handoff_bytes += WINDOW as u64;
                    ch.win_coh_lines = (WINDOW / 64) as u64;
                    if emit_log {
                        log.scan((regs.win, 0), WINDOW, 64, ST_WIN);
                        log.st(regs.sync, ci * 64, 8, ST_SYNC, NONE);
                    }
                }
                if !is_fresh && use_token_pipe && emit_log {
                    // Stream out_buf.resize(len, 0) touches chunk output buffer on first use.
                    log.fill((regs.out, chunk_start_global), chunk_win_out_len, 64, ST_ALLOC);
                }
                if eff_arm.uses_u16_full() {
                    let syms = &sym_u16_buf[WINDOW..];
                    for (i, &v) in syms.iter().enumerate() {
                        let sdep = log.ld(regs.sym, (WINDOW + i) * 2, 2, ST_REPLAY, NONE);
                        let byte = if v < 256 {
                            v as u8
                        } else {
                            let wi = (v - 256) as usize;
                            if wi >= WINDOW || (WINDOW - wi) > prev_win_len {
                                return Err("marker references before start of stream".into());
                            }
                            let adj = prev_win_len - (WINDOW - wi);
                            let _ = log.ld(regs.win, adj, 1, ST_REPLAY, sdep);
                            ops.marker_substs += 1;
                            ch.marker_substs += 1;
                            if ch.extinct_6a && (i as u64) >= ch.emitted_before_6a {
                                ch.suffix_marker_substs += 1;
                            }
                            prev_win[adj]
                        };
                        resolved_out.push(byte);
                        log.st(regs.out, chunk_start_global + i, 1, ST_REPLAY, sdep);
                    }
                    let tok_bytes = syms.len() * 2;
                    ops.handoff_bytes += tok_bytes as u64;
                    ch.tok_coh_lines = ((tok_bytes + 63) / 64) as u64;
                    ops.aux_bytes_peak = ops.aux_bytes_peak.max(tok_bytes as u64);
                } else if eff_arm.uses_m1_redecode() {
                    let mut b2 = Bits::at_bit(&padded, start_bit, body_end);
                    let mut local_out: Vec<u8> = Vec::with_capacity(chunk_win_out_len);
                    loop {
                        if b2.bitpos >= next_start_bit {
                            break;
                        }
                        let bf = b2.read(1).map_err(|e| e.to_string())?;
                        let bt = b2.read(2).map_err(|e| e.to_string())?;
                        match bt {
                            0 => {
                                b2.align_byte();
                                let ln = b2.read(16).map_err(|e| e.to_string())? as usize;
                                let _ = b2.read(16).map_err(|e| e.to_string())?;
                                let s = b2.bitpos >> 3;
                                local_out.extend_from_slice(&padded[s..s + ln]);
                                b2.bitpos = (s + ln) * 8;
                            }
                            1 | 2 => {
                                let (lt, dt) = if bt == 1 {
                                    fixed_tables()
                                } else {
                                    read_dynamic_tables(&mut b2, &mut log, regs).map_err(|e| e.to_string())?
                                };
                                loop {
                                    let (sym, _, sym_dep) = lt
                                        .decode(&mut b2, &mut log, regs.lit, regs.inp, ST_REPLAY, &mut ops.subtable_lookups)
                                        .map_err(|e| e.to_string())?;
                                    if sym < 256 {
                                        local_out.push(sym as u8);
                                        log.st(regs.out, chunk_start_global + local_out.len() - 1, 1, ST_REPLAY, sym_dep);
                                    } else if sym == 256 {
                                        break;
                                    } else {
                                        let li = sym - 257;
                                        let length = LEN_BASE[li] as usize + b2.read(LEN_EXTRA[li] as u32).map_err(|e| e.to_string())? as usize;
                                        let (dsym, _, dist_dep) = dt
                                            .decode(&mut b2, &mut log, regs.dist, regs.inp, ST_REPLAY, &mut ops.subtable_lookups)
                                            .map_err(|e| e.to_string())?;
                                        let dist = DIST_BASE[dsym] as usize + b2.read(DIST_EXTRA[dsym] as u32).map_err(|e| e.to_string())? as usize;
                                        ops.replay_match_copies += 1;
                                        if ch.extinct_6a && (local_out.len() as u64) >= ch.emitted_before_6a {
                                            ch.suffix_replay_copies += 1;
                                        }
                                        if length >= 32 {
                                            ops.replay_long_copies += 1;
                                        }
                                        let base = local_out.len();
                                        for j in 0..length {
                                            let g = (member_out.len() + base + j) - dist;
                                            let by = if g >= member_out.len() { local_out[g - member_out.len()] } else { member_out[g] };
                                            local_out.push(by);
                                        }
                                        let dst_off = member_out.len() + base;
                                        log_match_copy_chain(&mut log, regs.out, dst_off.saturating_sub(dist), regs.out, dst_off, length, dist, 1, ST_REPLAY, dist_dep);
                                    }
                                }
                            }
                            _ => return Err("bad BTYPE in M1 pass 2".into()),
                        }
                        if bf == 1 {
                            break;
                        }
                    }
                    resolved_out = local_out;
                    ops.aux_bytes_peak = ops.aux_bytes_peak.max(ring_buf_bytes as u64);
                } else {
                    // Token replay (W3 M3a / W5 HighThread / W5 Split / W5 SPSC)
                    let mut lit_pos = 0usize;
                    let mut hist = prev_win[..prev_win_len].to_vec();
                    let tok_bytes = tok_lits.len() + tok_cmds.len() * 4;
                    ops.handoff_bytes += tok_bytes as u64;
                    ch.tok_coh_lines = ((tok_bytes + 63) / 64) as u64;
                    ops.aux_bytes_peak = ops.aux_bytes_peak.max(tok_bytes as u64);
                    for (ti, cmd) in tok_cmds.iter().enumerate() {
                        let cdep = log.ld(regs.tok_cmds, ti * 4, 4, ST_REPLAY, NONE);
                        let lr = cmd.lit_run as usize;
                        if lr > 0 {
                            if lit_pos + lr > tok_lits.len() {
                                return Err("token lits underrun in replay".into());
                            }
                            let slice = &tok_lits[lit_pos..lit_pos + lr];
                            if emit_log {
                                log.copy((regs.tok_lits, lit_pos), (regs.out, chunk_start_global + resolved_out.len()), lr, 32, ST_REPLAY, cdep);
                            }
                            resolved_out.extend_from_slice(slice);
                            hist.extend_from_slice(slice);
                            lit_pos += lr;
                        }
                        if cmd.length > 0 {
                            let len = cmd.length as usize;
                            let dist = cmd.dist as usize;
                            if dist == 0 || dist > hist.len() {
                                return Err("token replay distance out of bounds".into());
                            }
                            ops.replay_match_copies += 1;
                            if ch.extinct_6a && (resolved_out.len() as u64) >= ch.emitted_before_6a {
                                ch.suffix_replay_copies += 1;
                            }
                            if len >= 32 {
                                ops.replay_long_copies += 1;
                            }
                            let dst_off = chunk_start_global + resolved_out.len();
                            let hbase = hist.len();
                            for j in 0..len {
                                let by = hist[hbase + j - dist];
                                resolved_out.push(by);
                                hist.push(by);
                            }
                            if emit_log {
                                if dist > hbase.saturating_sub(prev_win_len) {
                                    log_match_copy_chain(&mut log, regs.win, (hbase - dist).min(WINDOW - 1), regs.out, dst_off, len, dist, 1, ST_REPLAY, cdep);
                                } else {
                                    log_match_copy_chain(&mut log, regs.out, dst_off.saturating_sub(dist), regs.out, dst_off, len, dist, 1, ST_REPLAY, cdep);
                                }
                            }
                        }
                    }
                    // Append any 6A concrete suffix already decoded straight to bytes (skipping WINDOW seed)
                    if chunk_bytes_out.len() > WINDOW {
                        resolved_out.extend_from_slice(&chunk_bytes_out[WINDOW..]);
                    }
                }

                ch.raw_bytes = resolved_out.len() as u64;
                if resolved_out.len() >= WINDOW {
                    prev_win.copy_from_slice(&resolved_out[resolved_out.len() - WINDOW..]);
                    prev_win_len = WINDOW;
                } else {
                    let keep = prev_win_len.min(WINDOW - resolved_out.len());
                    prev_win.copy_within(prev_win_len - keep..prev_win_len, 0);
                    prev_win[keep..keep + resolved_out.len()].copy_from_slice(&resolved_out);
                    prev_win_len = keep + resolved_out.len();
                }
                member_crc.update(&resolved_out);
                ops.crc_bytes += resolved_out.len() as u64;
                if n_chunks > 1 {
                    ops.crc_combines += 1;
                }
                if emit_log {
                    log.scan((regs.out, chunk_start_global), resolved_out.len(), 64, ST_CRC);
                }
                member_out.extend_from_slice(&resolved_out);
            }
            if eff_impl == ImplKind::Master && eff_arm == ArmKind::ParM0 && ch.raw_bytes < WINDOW as u64 {
                return Err("master par_m0 rejects chunk shorter than 32 KiB window (src/par.rs:185,196)".into());
            }
            chunks_meta.push(ch);
        }
        full_decoded.extend_from_slice(&member_out);
    }

    // Strict byte-exactness gate against independent miniz_oxide reference
    if full_decoded != ref_out {
        return Err(format!(
            "EXACTNESS FAILURE ({} {}): decoded {} bytes != reference {} bytes",
            eff_impl.name(),
            eff_arm.name(),
            full_decoded.len(),
            ref_out.len()
        ));
    }

    // Count per-stage records
    let mut stage_records = vec![0u64; STAGES.len()];
    for r in &log.recs {
        stage_records[usize::from(r.stage)] += 1;
    }

    // Populate header metadata and write `.dstl`
    let mode_str = if is_fresh { "fresh" } else { "stream" };
    if let Some(lp) = log_path {
        log.meta("impl", impl_kind.name());
        log.meta("arm", arm.name());
        log.meta("resolved_impl", eff_impl.name());
        log.meta("resolved_arm", eff_arm.name());
        log.meta("selected_path", &selected_path);
        log.meta("dispatch_role", &dispatch_role);
        log.meta("finder_kind", &finder_kind);
        log.meta("mode", mode_str);
        log.meta("threads", threads);
        log.meta("chunk_bytes", chunk_bytes);
        log.meta("exact_verified", "true (vs miniz_oxide + CRC-32 + ISIZE)");
        log.meta("drop_pages_4k", ops.drop_pages_4k);
        log.meta("first_touch_pages_4k", ops.first_touch_pages_4k);
        log.meta("lit_syms", ops.lit_syms);
        log.meta("match_syms", ops.match_syms);
        log.meta("token_cmds", ops.token_cmds);
        log.meta("token_lit_bytes", ops.token_lit_bytes);
        log.write(lp).map_err(|e| format!("write dstl: {e}"))?;
    }

    // Write companion `dag 1` file (including 12th column `member_id` and true `finder_mode`).
    if let Some(dp) = dag_path {
        use std::io::Write;
        let mut f = std::fs::File::create(dp).map_err(|e| format!("create dag: {e}"))?;
        let extra_coord = if eff_arm.extra_coordinator(is_fresh) { 1 } else { 0 };
        let cap = if is_fresh { chunks_meta.len().max(1) } else { threads + 2 };
        writeln!(f, "dag 1").unwrap();
        writeln!(f, "name {}_{}_{}_{}_t{}", eff_impl.name(), eff_arm.name(), mode_str, chunk_bytes, threads).unwrap();
        writeln!(f, "workers {threads}").unwrap();
        writeln!(f, "extra_coordinator {extra_coord}").unwrap();
        writeln!(f, "cap {cap}").unwrap();
        writeln!(f, "finder_mode {}", eff_arm.finder_mode_name()).unwrap();
        writeln!(f, "total_raw_bytes {}", ops.output_bytes).unwrap();
        writeln!(f, "total_gz_bytes {}", ops.input_bytes).unwrap();
        writeln!(f, "spawn_us 20.0").unwrap();
        writeln!(f, "chunks").unwrap();
        for c in &chunks_meta {
            let f_us = c.finder_scan_bytes as f64 * 0.009;
            let p1_us = (c.lit_syms as f64 * 2.0 + c.match_syms as f64 * 5.0 + c.blocks_dynamic as f64 * 5000.0 + c.stored_bytes as f64 * 0.25) / 1000.0;
            let w_us = if chunks_meta.len() > 1 { 12.0 } else { 0.0 };
            let p2_us = if c.direct { 0.0 } else { (c.raw_bytes as f64 * 0.65 + c.marker_substs as f64 * 1.2) / 1000.0 };
            let crc_us = c.raw_bytes as f64 * 0.06 / 1000.0;
            writeln!(
                f,
                "{} {} {} {:.3} {:.3} {:.3} {:.3} {:.3} {} {} {} {}",
                c.id,
                c.gz_bytes,
                c.raw_bytes,
                f_us,
                p1_us,
                w_us,
                p2_us,
                crc_us,
                c.win_coh_lines,
                c.tok_coh_lines,
                usize::from(c.direct),
                c.member_id
            ).unwrap();
        }
        writeln!(f, "end").unwrap();
    }

    Ok(RecordResult {
        impl_kind,
        arm,
        resolved_arm: eff_arm,
        resolved_impl: eff_impl,
        selected_path,
        dispatch_role,
        finder_kind,
        mode: mode_str.to_string(),
        threads,
        chunk_bytes,
        exact_verified: true,
        output_sha256_note: format!("bytes={}", full_decoded.len()),
        ops,
        chunks: chunks_meta,
        stage_records,
        total_records: log.recs.len() as u64,
        truncated: log.truncated,
    })
}

pub fn format_summary_json(r: &RecordResult) -> String {
    let o = &r.ops;
    let stage_pairs: Vec<String> = STAGES
        .iter()
        .enumerate()
        .map(|(i, s)| format!("\"{s}\":{}", r.stage_records[i]))
        .collect();
    let chunks_json: Vec<String> = r
        .chunks
        .iter()
        .map(|c| {
            format!(
                "{{\"id\":{},\"member_id\":{},\"gz_bytes\":{},\"raw_bytes\":{},\"finder_scan_bytes\":{},\"lit_syms\":{},\"match_syms\":{},\"match_bytes\":{},\"stored_bytes\":{},\"blocks_dynamic\":{},\"blocks_stored\":{},\"subtable_lookups\":{},\"token_cmds\":{},\"match_cmds\":{},\"sentinel_cmds\":{},\"token_lit_bytes\":{},\"marker_substs\":{},\"ring_rewinds\":{},\"ring_copy_bytes\":{},\"ring_stride\":{},\"emitted_before_6a\":{},\"uses_ring_linear\":{},\"speculative_token_chunk\":{},\"extinct_6a\":{},\"suffix_token_cmds\":{},\"suffix_token_lit_bytes\":{},\"suffix_marker_substs\":{},\"suffix_replay_copies\":{},\"direct\":{},\"win_coh_lines\":{},\"tok_coh_lines\":{}}}",
                c.id, c.member_id, c.gz_bytes, c.raw_bytes, c.finder_scan_bytes, c.lit_syms, c.match_syms,
                c.match_bytes, c.stored_bytes, c.blocks_dynamic, c.blocks_stored, c.subtable_lookups,
                c.token_cmds, c.match_cmds, c.sentinel_cmds, c.token_lit_bytes, c.marker_substs,
                c.ring_rewinds, c.ring_copy_bytes, c.ring_stride, c.emitted_before_6a,
                c.uses_ring_linear, c.speculative_token_chunk, c.extinct_6a, c.suffix_token_cmds,
                c.suffix_token_lit_bytes, c.suffix_marker_substs, c.suffix_replay_copies,
                c.direct, c.win_coh_lines, c.tok_coh_lines
            )
        })
        .collect();
    format!(
        "{{\"impl\":\"{}\",\"arm\":\"{}\",\"resolved_impl\":\"{}\",\"resolved_arm\":\"{}\",\"selected_path\":\"{}\",\"dispatch_role\":\"{}\",\"finder_kind\":\"{}\",\"mode\":\"{}\",\"threads\":{},\"chunk_bytes\":{},\"exact_verified\":{},\"total_records\":{},\"truncated\":{},\"cost_ops\":{{\"members\":{},\"chunks\":{},\"finder_scan_bytes\":{},\"finder_candidates\":{},\"finder_false_pos\":{},\"finder_fp_probes\":{},\"blocks_stored\":{},\"blocks_fixed\":{},\"blocks_dynamic\":{},\"lit_syms\":{},\"match_syms\":{},\"match_bytes\":{},\"stored_bytes\":{},\"subtable_lookups\":{},\"ring_rewinds\":{},\"ring_copy_bytes\":{},\"token_cmds\":{},\"token_lit_bytes\":{},\"sentinel_cmds\":{},\"marker_substs\":{},\"win_composes\":{},\"replay_match_copies\":{},\"replay_long_copies\":{},\"extinct_6a_chunks\":{},\"crc_bytes\":{},\"crc_combines\":{},\"first_touch_pages_4k\":{},\"drop_pages_4k\":{},\"handoff_bytes\":{},\"aux_bytes_peak\":{},\"output_bytes\":{},\"input_bytes\":{}}},\"stage_records\":{{{}}},\"chunks\":[{}]}}\n",
        r.impl_kind.name(),
        r.arm.name(),
        r.resolved_impl.name(),
        r.resolved_arm.name(),
        r.selected_path,
        r.dispatch_role,
        r.finder_kind,
        r.mode,
        r.threads,
        r.chunk_bytes,
        r.exact_verified,
        r.total_records,
        r.truncated,
        o.members,
        o.chunks,
        o.finder_scan_bytes,
        o.finder_candidates,
        o.finder_false_pos,
        o.finder_fp_probes,
        o.blocks_stored,
        o.blocks_fixed,
        o.blocks_dynamic,
        o.lit_syms,
        o.match_syms,
        o.match_bytes,
        o.stored_bytes,
        o.subtable_lookups,
        o.ring_rewinds,
        o.ring_copy_bytes,
        o.token_cmds,
        o.token_lit_bytes,
        o.sentinel_cmds,
        o.marker_substs,
        o.win_composes,
        o.replay_match_copies,
        o.replay_long_copies,
        o.extinct_6a_chunks,
        o.crc_bytes,
        o.crc_combines,
        o.first_touch_pages_4k,
        o.drop_pages_4k,
        o.handoff_bytes,
        o.aux_bytes_peak,
        o.output_bytes,
        o.input_bytes,
        stage_pairs.join(","),
        chunks_json.join(","),
    )
}
