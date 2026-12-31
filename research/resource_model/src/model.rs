//! Executable ticking resource model of published `upigz 0.1.0`.
//!
//! Mirrors `src/decode/{mod,finder,lut,header,tables,tokens,replay,stream,gzip}.rs`
//! and `src/lib.rs` line for line in safe Rust, collecting exact machine-independent
//! resource primitives alongside the decoded output (checked byte-for-byte against
//! the published `upigz 0.1.0` crate).

use crate::schedule::{simulate_pipeline, ChunkWork, ScheduleResult};
use crate::storage_effects::verify_poisoned_replay;

pub const PAD: usize = 16;
pub const WINDOW: usize = 32_768;
pub const LIN_OUT_MARGIN: usize = 258 + 64; // 322
pub const REWIND_AT: usize = WINDOW + 64 * 1024 - LIN_OUT_MARGIN; // 97_982
pub const STRIPE: usize = 65_536;
pub const STORED_AFTER: Option<usize> = Some(64 << 10);
pub const STORED_BLOCK: usize = 65_535 + 5 + 8;
pub const UNSPLIT: usize = 128 << 10;
pub const HEADER_LIMIT: usize = 512;
pub const GROWTH: usize = 4;
pub const SMALL_CHUNKS_FROM: usize = 10;
pub const LONG_MEMBER: usize = 6 << 20;
pub const DEFAULT_CHUNK: usize = 1 << 20;

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;
pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const INVALID: u32 = EXC;

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

/// Fixed heap bytes allocated per `Slot::new()` in `src/decode/stream.rs:20-27`.
pub const SLOT_FIXED_BYTES: u64 =
    ((LIT_ENOUGH + DIST_ENOUGH) * 4 + (REWIND_AT + LIN_OUT_MARGIN) * 2 + WINDOW * 2) as u64;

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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Allow {
    Complete,
    OneBit,
    OneBitOrNone,
    Incomplete,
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

fn codes_complete(lens: &[u8]) -> bool {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for &c in &count[1..] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0
}

fn build_opt<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    allow: Allow,
) -> Result<(), &'static str> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    for &l in lens {
        let lu = l as usize;
        count[lu] += 1;
        if lu != 0 {
            max_len = max_len.max(lu);
            min_len = min_len.min(lu);
        }
    }
    count[0] = 0;
    if max_len == 0 {
        if allow < Allow::OneBitOrNone {
            return Err("empty code");
        }
        table[..(1usize << bits)].fill(INVALID);
        return Ok(());
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 && allow < Allow::Incomplete && (allow < Allow::OneBit || max_len != 1) {
        return Err("incomplete code");
    }
    let main = 1usize << bits;
    table[..main].fill(INVALID);
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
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

// =========================================================================
// Exact Resource Trace Data Structures
// =========================================================================

#[derive(Clone, Debug, Default)]
pub struct ChunkTrace {
    pub seq: usize,
    pub stretch_id: u64,
    pub stretch_found_chunks: usize,
    pub start_bitpos: u64,
    pub end_bitpos: u64,
    pub comp_bytes: u64,
    pub out_len: u64,
    pub blocks_dyn: u64,
    pub blocks_fix: u64,
    pub blocks_sto: u64,
    pub stored_bytes: u64,
    pub literals: u64,
    pub matches: u64,
    pub match_bytes: u64,
    pub cmds_count: u64,
    pub lits_bytes: u64,
    pub lit_sub_hits: u64,
    pub dist_sub_hits: u64,
    pub header_code_entries: u64,
    // Match geometry
    pub mat_d1: u64,
    pub mat_d2_7: u64,
    pub mat_d8_15: u64,
    pub mat_d16_31: u64,
    pub mat_d32p: u64,
    pub mat_overlap: u64,
    pub mat_len_3_8: u64,
    pub mat_len_9_16: u64,
    pub mat_len_17_32: u64,
    pub mat_len_33p: u64,
    // Pass 1 RingLinear costs
    pub ring_rewinds: u64,
    pub ring_reset_bytes_w: u64,
    pub ring_lit_bytes_w: u64,
    pub ring_match_logical_rw: u64,
    pub ring_match_overshoot_rw: u64,
    pub ring_rewind_rw: u64,
    pub ring_finish_phi_rw: u64,
    // Marker survival in outgoing 32 KiB window `phi`
    pub phi_marker_count: u64,
    pub phi_distinct_origins: u64,
    // Handoff (`Carry::pass` + `resolve_phi_valid`)
    pub carry_alloc_zero_bytes: u64,
    pub resolve_phi_reads: u64,
    pub resolve_phi_writes: u64,
    pub resolve_phi_gathers: u64,
    // Pass 2 (`replay` + CRC + zero-fill)
    pub out_first_touch_zero: u64,
    pub out_reused_zero_fill: u64,
    pub p2_zone1_cmds: u64,
    pub p2_zone2_cmds: u64,
    pub p2_zone3_cmds: u64,
    pub p2_lit_wide_overshoot_w: u64,
    pub p2_match_logical_rw: u64,
    pub p2_match_overshoot_rw: u64,
    pub crc_stripes: u64,
    pub is_fp_discarded: bool,
    pub goon_continuations: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ResourceReport {
    pub threads: usize,
    pub chunk_size: usize,
    pub cap: usize,
    pub one_member_scan: bool,
    pub entered_pipeline: bool,

    // Stream invariants (useful work)
    pub compressed_bytes: u64,
    pub decoded_bytes: u64,
    pub members: u64,
    pub stretches: u64,
    pub intervals: u64,
    pub chunks_found: u64,
    pub chunks_kept: u64,
    pub fp_recoveries: u64,
    pub fp_discarded_chunks: u64,
    pub goon_continuations: u64,

    // Finder primitives
    pub header_close_scan_bytes: u64,
    pub another_member_scan_bytes: u64,
    pub lut_init_bytes: u64,
    pub finder_dyn_scan_bytes: u64,
    pub finder_stored_scan_bytes: u64,
    pub finder_lut_hits: u64,
    pub finder_precode_passes: u64,
    pub finder_header_ok_calls: u64,
    pub finder_wasted_table_builds: u64,

    // Aggregated kept-chunk useful primitives
    pub blocks_dyn: u64,
    pub blocks_fix: u64,
    pub blocks_sto: u64,
    pub stored_bytes: u64,
    pub literals: u64,
    pub matches: u64,
    pub match_bytes: u64,
    pub cmds_count: u64,
    pub lits_bytes: u64,
    pub lit_sub_hits: u64,
    pub dist_sub_hits: u64,
    pub header_code_entries: u64,
    pub mat_d1: u64,
    pub mat_d2_7: u64,
    pub mat_d8_15: u64,
    pub mat_d16_31: u64,
    pub mat_d32p: u64,
    pub mat_overlap: u64,
    pub mat_len_3_8: u64,
    pub mat_len_9_16: u64,
    pub mat_len_17_32: u64,
    pub mat_len_33p: u64,

    // Speculative / wasted work on FP discarded chunks
    pub wasted_p1_symbols: u64,
    pub wasted_p1_out_bytes: u64,

    // Pass 1 RingLinear & TokenStream byte traffic (kept + wasted)
    pub ring_rewinds: u64,
    pub ring_reset_bytes_w: u64,
    pub ring_lit_bytes_w: u64,
    pub ring_match_logical_rw: u64,
    pub ring_match_overshoot_rw: u64,
    pub ring_rewind_rw: u64,
    pub ring_finish_phi_rw: u64,
    pub token_stream_write_bytes: u64,
    pub token_stream_read_bytes: u64,

    // Marker survival summary across kept chunks
    pub mean_phi_marker_frac: f64,
    pub mean_phi_distinct_origins: f64,
    pub zero_marker_chunks: u64,
    pub chunk0_out_bytes: u64,

    // Handoff (`Carry::pass` + `resolve_phi_valid`)
    pub carry_window_allocs: u64,
    pub carry_alloc_zero_bytes: u64,
    pub resolve_phi_reads: u64,
    pub resolve_phi_writes: u64,
    pub resolve_phi_gathers: u64,

    // Pass 2 (`replay` + output zero-fill + CRC)
    pub out_first_touch_zero: u64,
    pub out_reused_zero_fill: u64,
    pub p2_zone1_cmds: u64,
    pub p2_zone2_cmds: u64,
    pub p2_zone3_cmds: u64,
    pub p2_lit_wide_overshoot_w: u64,
    pub p2_match_logical_rw: u64,
    pub p2_match_overshoot_rw: u64,
    pub crc_read_bytes: u64,
    pub crc_stripes: u64,

    // Live storage & contract ledger
    pub slots_allocated: usize,
    pub slot_fixed_bytes_total: u64,
    pub peak_token_stream_bytes: u64,
    pub peak_chunk_out_bytes: u64,
    pub stream_peak_live_bytes: u64,
    pub fresh_peak_live_bytes: u64,
    pub fresh_extra_memcpy_rw: u64,
    pub fresh_serial_faults_4k: u64,
    pub cli_input_read_bytes: u64,
    pub cli_input_faults_4k: u64,

    // Mathematical byte-traffic decomposition
    pub useful_min_traffic: u64,
    pub stream_logical_traffic: u64,
    pub stream_physical_traffic: u64,
    pub fresh_physical_traffic: u64,
    pub cli_physical_traffic: u64,

    pub chunks: Vec<ChunkTrace>,
    pub poisoned_replay_checked_chunks: usize,
    pub poisoned_replay_surplus_writes: u64,
}

impl ResourceReport {
    /// Mathematical byte-work schedule (pure byte traffic, ZERO hardware calibration params).
    pub fn schedule_byte_bound(&self, fresh: bool) -> ScheduleResult {
        let chunks: Vec<ChunkWork> = self
            .chunks
            .iter()
            .filter(|c| !c.is_fp_discarded)
            .map(|c| {
                let p1 = c.comp_bytes
                    + c.ring_reset_bytes_w
                    + c.ring_lit_bytes_w
                    + c.ring_match_logical_rw
                    + c.ring_match_overshoot_rw
                    + c.ring_rewind_rw
                    + c.ring_finish_phi_rw
                    + c.lits_bytes
                    + c.cmds_count * 4;
                let handoff = c.carry_alloc_zero_bytes + c.resolve_phi_reads + c.resolve_phi_writes;
                let zero = c.out_first_touch_zero + c.out_reused_zero_fill;
                let replay = c.lits_bytes
                    + c.cmds_count * 4
                    + c.lits_bytes
                    + c.p2_lit_wide_overshoot_w
                    + c.p2_match_logical_rw
                    + c.p2_match_overshoot_rw
                    + c.out_len; // CRC read
                let write = if fresh { 2 * c.out_len } else { 0 };
                ChunkWork {
                    seq: c.seq,
                    out_len: c.out_len as usize,
                    comp_bytes: c.comp_bytes as usize,
                    pass1_work: p1 as f64,
                    handoff_work: handoff as f64,
                    zero_work: zero as f64,
                    replay_work: replay as f64,
                    write_work: write as f64,
                }
            })
            .collect();
        let finder_total = (self.finder_dyn_scan_bytes
            + self.finder_stored_scan_bytes
            + self.another_member_scan_bytes
            + self.header_close_scan_bytes) as f64;
        simulate_pipeline(
            &chunks,
            self.threads,
            finder_total,
            self.intervals as usize,
            self.threads > 1,
        )
    }
}

// =========================================================================
// Exact 0.1.0 Finder Mirror with Ticking
// =========================================================================

struct Lut16Nibble {
    table: Box<[u8; 32_768]>,
}

impl Lut16Nibble {
    fn new() -> Self {
        let mut table = Box::new([0u8; 32_768]);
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
        self.lookup(w & 0xffff) | (self.lookup((w >> 4) & 0xffff) << 4)
    }
}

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
    for &c in &count[1..] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Result<Self, &'static str> {
        let pos = (bitpos / 8) as usize;
        if pos >= inp.len() {
            return Err("input overrun");
        }
        let mut b = Self {
            inp,
            pos,
            bb: 0,
            bc: 0,
        };
        b.refill()?;
        let skip = (bitpos % 8) as u32;
        if skip > 0 {
            b.bb >>= skip;
            b.bc -= skip;
        }
        Ok(b)
    }
    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }
    #[inline(always)]
    fn refill(&mut self) -> Result<(), &'static str> {
        let w = self
            .inp
            .get(self.pos..self.pos + 8)
            .ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }
    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, &'static str> {
        if self.bc < n {
            self.refill()?;
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    #[inline(always)]
    fn align(&mut self) {
        let r = self.bc & 7;
        self.bb >>= r;
        self.bc -= r;
    }
}

fn header_ok_ticked(inp: &[u8], bitpos: u64, report: &mut ResourceReport) -> bool {
    report.finder_header_ok_calls += 1;
    let Ok(mut b) = Bits::at(inp, bitpos) else {
        return false;
    };
    let (Ok(0), Ok(2)) = (b.take(1), b.take(2)) else {
        return false;
    };
    let (Ok(hlit_r), Ok(hdist_r), Ok(hclen_r)) = (b.take(5), b.take(5), b.take(4)) else {
        return false;
    };
    let hlit = hlit_r as usize + 257;
    let hdist = hdist_r as usize + 1;
    let hclen = hclen_r as usize + 4;
    if hlit > 286 || hdist > 30 {
        return false;
    }
    const ORD: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut pl = [0u8; 19];
    for &i in &ORD[..hclen] {
        let Ok(v) = b.take(3) else { return false };
        pl[i] = v as u8;
    }
    if !codes_complete(&pl) {
        return false;
    }
    let mut pt = [INVALID; 128];
    if build_opt(
        &mut pt,
        &pl,
        7,
        |s, l| ((s as u32) << 16) | l,
        Allow::Incomplete,
    )
    .is_err()
    {
        return false;
    }
    let total = hlit + hdist;
    let mut l = [0u8; 320 + 160];
    let mut i = 0;
    'lens: while i < total {
        if b.bc < 56 && b.refill().is_err() {
            return false;
        }
        for _ in 0..4 {
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return false;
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
                    return false;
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
    if i > total || l[256] == 0 {
        return false;
    }
    if !codes_complete(&l[..hlit]) || !codes_complete(&l[hlit..total]) {
        return false;
    }
    // Published 0.1.0 (`src/decode/header.rs:173-186`) builds BOTH `lit` and `dist` tables here
    // even though `codes_complete` already succeeded and the built tables are immediately discarded!
    report.finder_wasted_table_builds += 2;
    true
}

fn lut_find_block_ticked(
    lut: &Lut16Nibble,
    inp: &[u8],
    from: u64,
    to: u64,
    report: &mut ResourceReport,
) -> Option<u64> {
    if from >= to {
        return None;
    }
    let mut p = (from / 8) as usize;
    let first_skip = (from % 8) as u32;
    let end_p = to.div_ceil(8) as usize;
    let last_valid = (to - 1) / 8;
    let last_bits = ((to - 1) % 8) as u32 + 1;
    let start_p = p;

    while p < end_p {
        if p + 4 > inp.len() {
            break;
        }
        let w = u32::from_le_bytes(inp[p..p + 4].try_into().unwrap());
        let mut m = lut.byte_mask(w);
        if p == start_p && first_skip != 0 {
            m &= !((1u8 << first_skip) - 1);
        }
        if p as u64 == last_valid && last_bits < 8 {
            m &= (1u8 << last_bits) - 1;
        }
        while m != 0 {
            let k = m.trailing_zeros();
            m &= m - 1;
            report.finder_lut_hits += 1;
            let bp = p as u64 * 8 + k as u64;
            if precode_complete(inp, bp) {
                report.finder_precode_passes += 1;
                if header_ok_ticked(inp, bp, report) {
                    report.finder_dyn_scan_bytes += (p - start_p + 1) as u64;
                    return Some(bp);
                }
            }
        }
        p += 1;
    }
    report.finder_dyn_scan_bytes += (p - start_p) as u64;
    None
}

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
            return chained >= 1 && btype <= 2;
        }
        let align_p = (bp + 3).div_ceil(8) as usize;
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

fn find_stored_ticked(
    inp: &[u8],
    from: u64,
    to: u64,
    body_end: usize,
    report: &mut ResourceReport,
) -> Option<u64> {
    if from >= to {
        return None;
    }
    let min_align = (from + 3).div_ceil(8) as usize;
    let max_align = (to + 2).div_ceil(8) as usize;
    let mut q = min_align.max(1);
    let start_q = q;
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
                report.finder_stored_scan_bytes += (q - start_q + 1) as u64;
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
                let hdr = (((inp[p + 1] as u16) << 8) | inp[p] as u16) >> shift;
                let pad_bits = (q as u64 * 8) - bp;
                let pad_mask = (1u16 << pad_bits) - 1;
                if (hdr & pad_mask) == 0 && valid_stored_chain(inp, bp, body_end, 2) {
                    report.finder_stored_scan_bytes += (q - start_q + 1) as u64;
                    return Some(bp);
                }
            }
        }
        q += 1;
    }
    report.finder_stored_scan_bytes += q.saturating_sub(start_q) as u64;
    None
}

fn find_block_ticked(
    lut: &Lut16Nibble,
    inp: &[u8],
    from: u64,
    to: u64,
    body_end: usize,
    report: &mut ResourceReport,
) -> Option<u64> {
    let mid = STORED_AFTER.map_or(to, |n| from.saturating_add(n as u64 * 8).min(to));
    if let Some(at) = lut_find_block_ticked(lut, inp, from, mid, report) {
        return Some(at);
    }
    if mid == to {
        return find_stored_ticked(inp, from, to, body_end, report);
    }
    let near = (mid + STORED_BLOCK as u64 * 8).min(to);
    find_stored_ticked(inp, from, near, body_end, report)
        .or_else(|| lut_find_block_ticked(lut, inp, mid, to, report))
        .or_else(|| find_stored_ticked(inp, near, to, body_end, report))
}

fn parse_gzip_header(f: &[u8], at: usize) -> Result<usize, &'static str> {
    if at + 10 > f.len() || f[at] != 0x1f || f[at + 1] != 0x8b || f[at + 2] != 8 {
        return Err("bad gzip header");
    }
    let flg = f[at + 3];
    if flg & 0xe0 != 0 {
        return Err("reserved flags");
    }
    let mut p = at + 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2 + xlen;
    }
    if flg & 8 != 0 {
        while f[p] != 0 {
            p += 1;
        }
        p += 1;
    }
    if flg & 16 != 0 {
        while f[p] != 0 {
            p += 1;
        }
        p += 1;
    }
    if flg & 2 != 0 {
        p += 2;
    }
    Ok(p)
}

fn like_header(h: &[u8]) -> bool {
    h[0] == 0x1f
        && h[1] == 0x8b
        && h[2] == 8
        && h[3] & 0xe0 == 0
        && matches!(h[8], 0 | 2 | 4)
        && (h[9] <= 13 || h[9] == 255)
}

// =========================================================================
// Exact 0.1.0 Pass 1 (TokenDecoder + RingLinear) and Pass 2 (replay) Ticking
// =========================================================================

struct TickedTokenStream {
    lits: Vec<u8>,
    cmds: Vec<u32>,
    out_len: usize,
    end_bitpos: u64,
    finished: bool,
    pending_lit_run: u32,
}

impl TickedTokenStream {
    fn new() -> Self {
        Self {
            lits: Vec::new(),
            cmds: Vec::new(),
            out_len: 0,
            end_bitpos: 0,
            finished: false,
            pending_lit_run: 0,
        }
    }
    fn finalize_cmds(&mut self) {
        let mut r = self.pending_lit_run;
        while r > MAX_LIT_RUN {
            let n = r.min(MAX_LIT_ONLY);
            self.cmds.push(LIT_ONLY_TAG | n);
            r -= n;
        }
        if r > 0 {
            self.cmds.push(LIT_ONLY_TAG | r);
        }
        self.pending_lit_run = 0;
    }
}

struct TickedRing {
    buf: Vec<u16>,
    o: usize,
    total_out: usize,
}

impl TickedRing {
    fn new() -> Self {
        Self {
            buf: vec![0u16; REWIND_AT + LIN_OUT_MARGIN],
            o: WINDOW,
            total_out: 0,
        }
    }
    fn reset(&mut self, ct: &mut ChunkTrace) {
        for (i, v) in self.buf[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        self.o = WINDOW;
        self.total_out = 0;
        ct.ring_reset_bytes_w += (WINDOW * 2) as u64;
    }
    fn push_stored(&mut self, src: &[u8], ct: &mut ChunkTrace) {
        let len = src.len();
        if len >= WINDOW {
            let tail = &src[len - WINDOW..];
            for (d, &x) in self.buf[..WINDOW].iter_mut().zip(tail) {
                *d = x as u16;
            }
            self.o = WINDOW;
            ct.ring_lit_bytes_w += (WINDOW * 2) as u64;
        } else {
            if self.o + len > REWIND_AT {
                self.buf.copy_within(self.o - WINDOW..self.o, 0);
                self.o = WINDOW;
                ct.ring_rewinds += 1;
                ct.ring_rewind_rw += (WINDOW * 4) as u64; // 64 KiB read + 64 KiB write
            }
            for (d, &x) in self.buf[self.o..self.o + len].iter_mut().zip(src) {
                *d = x as u16;
            }
            self.o += len;
            ct.ring_lit_bytes_w += (len * 2) as u64;
        }
        self.total_out += len;
    }
    fn finish(&self, phi: &mut [u16; WINDOW], ct: &mut ChunkTrace) {
        phi.copy_from_slice(&self.buf[self.o - WINDOW..self.o]);
        ct.ring_finish_phi_rw += (WINDOW * 4) as u64; // 64 KiB read + 64 KiB write
    }
}

fn pass1_run_ticked(
    inp: &[u8],
    bitpos: u64,
    stop_bitpos: u64,
    tok: &mut TickedTokenStream,
    ring: &mut TickedRing,
    phi: &mut [u16; WINDOW],
    ct: &mut ChunkTrace,
) -> Result<(), &'static str> {
    let mut lit_tab = vec![INVALID; LIT_ENOUGH];
    let mut dist_tab = vec![INVALID; DIST_ENOUGH];
    let mut b = Bits::at(inp, bitpos)?;
    let mut lit_run = tok.pending_lit_run;
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;

    loop {
        let bp = b.bitpos();
        if bp >= stop_bitpos {
            tok.pending_lit_run = lit_run;
            tok.out_len = ring.total_out;
            tok.end_bitpos = bp;
            tok.finished = false;
            ring.finish(phi, ct);
            return Ok(());
        }
        let last = b.take(1)? == 1;
        let t = b.take(2)?;
        if t == 0 {
            ct.blocks_sto += 1;
            b.align();
            let len = b.take(16)? as u16;
            let nlen = b.take(16)? as u16;
            if len != !nlen {
                return Err("stored length mismatch");
            }
            let n = len as usize;
            let start = (b.bitpos() / 8) as usize;
            let end = start + n;
            if end > inp.len() {
                return Err("input overrun");
            }
            let src = &inp[start..end];
            b.pos = end;
            b.bb = 0;
            b.bc = 0;
            tok.lits.extend_from_slice(src);
            ring.push_stored(src, ct);
            ct.stored_bytes += n as u64;
            lit_run = lit_run.saturating_add(n as u32);
            while lit_run > MAX_LIT_ONLY {
                tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                lit_run -= MAX_LIT_ONLY;
            }
        } else {
            if t == 1 {
                ct.blocks_fix += 1;
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let d = [5u8; 32];
                build_opt(&mut lit_tab, &l, LB, lit_entry, Allow::Incomplete)?;
                build_opt(&mut dist_tab, &d, DB, dist_entry, Allow::Incomplete)?;
            } else if t == 2 {
                ct.blocks_dyn += 1;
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
                build_opt(
                    &mut pt,
                    &pl,
                    7,
                    |s, l| ((s as u32) << 16) | l,
                    Allow::Complete,
                )?;
                let total = hlit + hdist;
                ct.header_code_entries += total as u64;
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
                                return Err("repeat no prev");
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
                if i > total || l[256] == 0 {
                    return Err("bad dynamic header");
                }
                build_opt(&mut lit_tab, &l[..hlit], LB, lit_entry, Allow::OneBit)?;
                build_opt(
                    &mut dist_tab,
                    &l[hlit..total],
                    DB,
                    dist_entry,
                    Allow::OneBitOrNone,
                )?;
            } else {
                return Err("invalid block type");
            }

            // Decode block body with exact RingLinear & overshoot accounting
            loop {
                if ring.o >= REWIND_AT {
                    ring.buf.copy_within(ring.o - WINDOW..ring.o, 0);
                    ring.o = WINDOW;
                    ct.ring_rewinds += 1;
                    ct.ring_rewind_rw += (WINDOW * 4) as u64;
                }
                if b.bc < 56 {
                    b.refill()?;
                }
                let mut e = lit_tab[(b.bb & LM) as usize];
                if e & SUB != 0 {
                    ct.lit_sub_hits += 1;
                    b.bb >>= e & 0x3f;
                    b.bc -= e & 0xff;
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit_tab.get(sub_idx).ok_or("invalid lit/len")?;
                }
                if e & LIT != 0 {
                    b.bb >>= e & 0x3f;
                    b.bc -= e & 0xff;
                    let l = (e >> 16) as u8;
                    tok.lits.push(l);
                    ring.buf[ring.o] = l as u16;
                    ring.o += 1;
                    ring.total_out += 1;
                    lit_run += 1;
                    ct.literals += 1;
                    ct.ring_lit_bytes_w += 2;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        break;
                    }
                    return Err("invalid lit/len");
                }
                let saved = b.bb;
                b.bb >>= e & 0x3f;
                b.bc -= e & 0xff;
                let lo = (e >> 8) & 0xf;
                let n_ex = (e & 0x3f) - lo;
                let ex = if n_ex == 0 {
                    0
                } else {
                    ((saved >> lo) & ((1u64 << n_ex) - 1)) as usize
                };
                let len = ((e >> 16) as usize + ex).min(258);

                let mut d = dist_tab[(b.bb & DM) as usize];
                if d & SUB != 0 {
                    ct.dist_sub_hits += 1;
                    b.bb >>= d & 0x3f;
                    b.bc -= d & 0xff;
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist_tab.get(sub_idx).ok_or("invalid dist")?;
                }
                if d & EXC != 0 {
                    return Err("invalid dist");
                }
                let saved = b.bb;
                b.bb >>= d & 0x3f;
                b.bc -= d & 0xff;
                let lo = (d >> 8) & 0xf;
                let n_ex = (d & 0x3f) - lo;
                let ex = if n_ex == 0 {
                    0
                } else {
                    ((saved >> lo) & ((1u64 << n_ex) - 1)) as usize
                };
                let dst = (d >> 16) as usize + ex;
                if dst == 0 || dst > ring.o {
                    return Err("distance too far back");
                }

                // Exact RingLinear copy + physical overshoot accounting (`src/decode/tokens.rs:570-640`)
                ct.matches += 1;
                ct.match_bytes += len as u64;
                if dst == 1 {
                    ct.mat_d1 += 1;
                } else if dst <= 7 {
                    ct.mat_d2_7 += 1;
                } else if dst <= 15 {
                    ct.mat_d8_15 += 1;
                } else if dst <= 31 {
                    ct.mat_d16_31 += 1;
                } else {
                    ct.mat_d32p += 1;
                }
                if dst < len {
                    ct.mat_overlap += 1;
                }
                if len <= 8 {
                    ct.mat_len_3_8 += 1;
                } else if len <= 16 {
                    ct.mat_len_9_16 += 1;
                } else if len <= 32 {
                    ct.mat_len_17_32 += 1;
                } else {
                    ct.mat_len_33p += 1;
                }

                // Logical u16 read + write = 4 * len bytes
                ct.ring_match_logical_rw += (len * 4) as u64;
                // Physical wide-copy overshoot in `tokens.rs:570-629`
                if dst >= 16 {
                    let rounded = (len + 15) & !15;
                    let extra_syms = rounded - len;
                    ct.ring_match_overshoot_rw += (extra_syms * 4) as u64; // 2B read + 2B write per overshoot u16
                } else if dst == 1 {
                    let rounded = (len + 15) & !15;
                    let extra_syms = rounded - len;
                    // dist==1 splat reads 1 u16 and writes `rounded` u16s
                    ct.ring_match_overshoot_rw += (extra_syms * 2) as u64;
                }

                for k in 0..len {
                    ring.buf[ring.o + k] = ring.buf[ring.o + k - dst];
                }
                ring.o += len;
                ring.total_out += len;

                while lit_run > MAX_LIT_RUN {
                    let n = lit_run.min(MAX_LIT_ONLY);
                    tok.cmds.push(LIT_ONLY_TAG | n);
                    lit_run -= n;
                }
                tok.cmds
                    .push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
            }
        }
        if last {
            b.align();
            tok.pending_lit_run = lit_run;
            tok.out_len = ring.total_out;
            tok.end_bitpos = b.bitpos();
            tok.finished = true;
            ring.finish(phi, ct);
            return Ok(());
        }
    }
}

fn replay_ticked(
    tok: &TickedTokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
    ct: &mut ChunkTrace,
) -> Result<u32, &'static str> {
    let out_len = tok.out_len;
    let lits = &tok.lits;
    let cmds = &tok.cmds;
    let mut o = 0usize;
    let mut lp = 0usize;
    let mut ci = 0usize;
    let mut hashed = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Zone 1: o < WINDOW
    while ci < cmds.len() && o < WINDOW {
        ct.p2_zone1_cmds += 1;
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist == 0 || dist > o + hist_len {
                return Err("distance too far back");
            }
            if dist <= o {
                for i in 0..len {
                    out[o + i] = out[o - dist + i];
                }
            } else {
                let from_win = (dist - o).min(len);
                let win_start = WINDOW - (dist - o);
                out[o..o + from_win].copy_from_slice(&window[win_start..win_start + from_win]);
                for i in 0..(len - from_win) {
                    out[o + from_win + i] = out[i];
                }
            }
            ct.p2_match_logical_rw += (len * 2) as u64;
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
            ct.crc_stripes += 1;
        }
    }

    // Zone 2: BCE fast loop
    if out_len > LIN_OUT_MARGIN && lits.len() >= 8 {
        let out_safe = out_len - LIN_OUT_MARGIN;
        let lits_safe = lits.len() - 8;
        while ci < cmds.len() && o <= out_safe && lp <= lits_safe {
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run <= 8 {
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                    ct.p2_lit_wide_overshoot_w += (8 - lit_run) as u64;
                } else {
                    if o + lit_run > out_safe || lp + lit_run > lits.len() {
                        ci -= 1;
                        break;
                    }
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                }
                ct.p2_zone2_cmds += 1;
                lp += lit_run;
                o += lit_run;
                for i in 0..len {
                    out[o + i] = out[o - dist + i];
                }
                ct.p2_match_logical_rw += (len * 2) as u64;
                if dist >= 32 {
                    let rounded = (len + 31) & !31;
                    ct.p2_match_overshoot_rw += ((rounded - len) * 2) as u64;
                } else if dist >= 8 {
                    let rounded = (len + 7) & !7;
                    ct.p2_match_overshoot_rw += ((rounded - len) * 2) as u64;
                } else if dist == 1 {
                    let rounded = (len + 31) & !31;
                    ct.p2_match_overshoot_rw += (rounded - len) as u64;
                }
                o += len;
            } else {
                ct.p2_zone2_cmds += 1;
                let n = (cmd & MAX_LIT_ONLY) as usize;
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
            }
            if o - hashed >= STRIPE {
                h.update(&out[hashed..o]);
                hashed = o;
                ct.crc_stripes += 1;
            }
        }
    }

    // Zone 3: exact tail
    while ci < cmds.len() {
        ct.p2_zone3_cmds += 1;
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist <= o {
                for i in 0..len {
                    out[o + i] = out[o - dist + i];
                }
            } else {
                let from_win = (dist - o).min(len);
                let win_start = WINDOW - (dist - o);
                out[o..o + from_win].copy_from_slice(&window[win_start..win_start + from_win]);
                for i in 0..(len - from_win) {
                    out[o + from_win + i] = out[i];
                }
            }
            ct.p2_match_logical_rw += (len * 2) as u64;
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
            ct.crc_stripes += 1;
        }
    }

    if hashed < o {
        h.update(&out[hashed..o]);
        ct.crc_stripes += 1;
    }
    Ok(h.finalize())
}

/// Execute the exact published `upigz 0.1.0` resource model on `gz` for `(threads, chunk_override)`.
/// If `verify_poisoned` is true, runs the poisoned-buffer storage-effect verifier on the first 4 kept
/// chunks and the final chunk to prove zero stale reads.
pub fn analyze_published_0_1_0(
    gz: &[u8],
    threads: usize,
    chunk_override: Option<usize>,
    verify_poisoned: bool,
) -> Result<(ResourceReport, Vec<u8>), &'static str> {
    let threads = threads.max(1);
    let cap = threads + 2;
    let one_member =
        chunk_override.is_none() && threads >= SMALL_CHUNKS_FROM && gz.len() >= LONG_MEMBER;
    let chunk_size = match chunk_override {
        Some(c) => c.max(1),
        None if one_member => 256 << 10,
        None => DEFAULT_CHUNK,
    };

    let mut padded = Vec::with_capacity(gz.len() + PAD);
    padded.extend_from_slice(gz);
    padded.extend_from_slice(&[0u8; PAD]);

    let mut report = ResourceReport {
        threads,
        chunk_size,
        cap,
        one_member_scan: one_member,
        compressed_bytes: gz.len() as u64,
        slots_allocated: cap, // `stream.rs:212` ALWAYS allocates `cap` slots before checking `s.len() == 2`!
        slot_fixed_bytes_total: cap as u64 * SLOT_FIXED_BYTES,
        ..Default::default()
    };

    let lut = Lut16Nibble::new();
    let mut lut_used = false;
    let mut full_out = Vec::new();

    // Track `cap` recycled output buffer high-water marks (simulating `scratch.outs` in `stream.rs`)
    let mut out_caps = vec![0usize; cap];
    let mut out_rr = 0usize;

    let mut pos = 0usize;
    let mut last_member_len: Option<usize> = None;
    let unsplit = chunk_size.max(UNSPLIT);

    while pos < gz.len() {
        let body = parse_gzip_header(gz, pos)?;
        if body + 8 > gz.len() {
            return Err("truncated trailer");
        }
        let mut at = body as u64 * 8;
        let mut finished = false;
        let mut window = Box::new([0u8; WINDOW]);
        let mut hist = 0usize;
        let mut crc = crc32fast::Hasher::new();
        let mut member_out_bytes = 0u64;

        // Horizon::member
        let mut span: Option<usize> = match last_member_len {
            Some(n) => Some(unsplit.max(n.saturating_add(n / 4))),
            None if gz.len() - body > unsplit => {
                let scan_len = (gz.len() - body).min(UNSPLIT + 10);
                report.header_close_scan_bytes += scan_len as u64;
                if gz[body..body + scan_len].windows(10).any(like_header) {
                    Some(unsplit)
                } else {
                    None
                }
            }
            None => None,
        };

        loop {
            let from_b = (at / 8) as usize;
            let body_end = gz.len() - 8;
            let (end, stretch_chunk) = match span {
                None => (body_end, chunk_size),
                Some(n) => (
                    from_b.saturating_add(n).min(body_end),
                    if n / 5 > unsplit / 2 { chunk_size } else { n },
                ),
            };
            let stop = if end >= body_end {
                u64::MAX
            } else {
                end as u64 * 8
            };
            let n_int = end.saturating_sub(from_b).div_ceil(stretch_chunk).max(1);
            report.stretches += 1;
            report.intervals += n_int as u64;

            if one_member && report.stretches == 1 {
                report.another_member_scan_bytes += (end.saturating_sub(from_b)) as u64;
            }

            let mut starts = vec![at];
            if n_int > 1 {
                if !lut_used {
                    lut_used = true;
                    report.lut_init_bytes = 32_768;
                }
                for k in 1..n_int {
                    let f = (from_b + k * stretch_chunk) as u64 * 8;
                    let t = (from_b + (k + 1) * stretch_chunk).min(end) as u64 * 8;
                    if let Some(bp) = find_block_ticked(&lut, &padded, f, t, body_end, &mut report)
                    {
                        starts.push(bp);
                    }
                }
            }
            starts.push(stop);
            report.chunks_found += (starts.len() - 1) as u64;

            let is_pipeline = starts.len() > 2;
            if is_pipeline {
                report.entered_pipeline = true;
            }

            // Simulate exact chunk chaining (matching `stream.rs:drain` + `Start`/`GoOn`)
            let n_found = starts.len() - 1;
            let mut idx = 0usize;
            let mut ring = TickedRing::new();
            let mut phi = [0u16; WINDOW];
            let mut seq_in_stretch = 0usize;

            while idx < n_found {
                let c_start = starts[idx];
                let mut c_stop = starts[idx + 1];
                let mut tok = TickedTokenStream::new();
                let mut ct = ChunkTrace {
                    seq: report.chunks.len(),
                    stretch_id: report.stretches,
                    stretch_found_chunks: n_found,
                    start_bitpos: c_start,
                    ..Default::default()
                };
                ring.reset(&mut ct);
                pass1_run_ticked(
                    &padded, c_start, c_stop, &mut tok, &mut ring, &mut phi, &mut ct,
                )?;

                // Advance idx past false starts before `tok.end_bitpos` and continue via `GoOn` if needed
                let mut next_idx = idx + 1;
                loop {
                    let c_end = tok.end_bitpos;
                    if tok.finished {
                        break;
                    }
                    while next_idx < n_found && starts[next_idx] < c_end {
                        // In `pipeline()`, worker may have already speculatively decoded this false start!
                        report.fp_recoveries += 1;
                        report.fp_discarded_chunks += 1;
                        next_idx += 1;
                    }
                    let next_bp = starts[next_idx];
                    let last_in_stretch = next_idx == n_found && c_end >= next_bp;
                    if c_end == next_bp && !last_in_stretch {
                        break;
                    }
                    if last_in_stretch {
                        break;
                    }
                    // Continue (`Work::GoOn`)
                    c_stop = next_bp;
                    ct.goon_continuations += 1;
                    report.goon_continuations += 1;
                    pass1_run_ticked(
                        &padded, c_end, c_stop, &mut tok, &mut ring, &mut phi, &mut ct,
                    )?;
                }

                tok.finalize_cmds();
                ct.end_bitpos = tok.end_bitpos;
                ct.comp_bytes = (tok.end_bitpos - c_start).div_ceil(8);
                ct.out_len = tok.out_len as u64;
                ct.lits_bytes = tok.lits.len() as u64;
                ct.cmds_count = tok.cmds.len() as u64;

                // Measure marker survival & outgoing rank `r(phi)` on the valid suffix
                let new_hist = (hist + tok.out_len).min(WINDOW);
                let valid_start = WINDOW - new_hist;
                let mut marker_cnt = 0u64;
                let mut seen = vec![false; WINDOW];
                let mut distinct = 0u64;
                for &v in &phi[valid_start..WINDOW] {
                    if v >= 256 {
                        marker_cnt += 1;
                        let origin = (v - 256) as usize;
                        if !seen[origin] {
                            seen[origin] = true;
                            distinct += 1;
                        }
                    }
                }
                ct.phi_marker_count = marker_cnt;
                ct.phi_distinct_origins = distinct;

                // Handoff (`Carry::pass` + `resolve_phi_valid`)
                let prev_window = window.clone();
                let prev_hist = hist;
                report.carry_window_allocs += 1;
                ct.carry_alloc_zero_bytes = WINDOW as u64; // Box::new / vec![0; WINDOW] or clone
                if !tok.finished {
                    let mut next_win = Box::new([0u8; WINDOW]);
                    for i in valid_start..WINDOW {
                        let v = phi[i];
                        if v < 256 {
                            next_win[i] = v as u8;
                        } else {
                            next_win[i] = window[(v - 256) as usize];
                            ct.resolve_phi_gathers += 1;
                        }
                    }
                    ct.resolve_phi_reads = (new_hist * 2) as u64 + ct.resolve_phi_gathers;
                    ct.resolve_phi_writes = new_hist as u64;
                    window = next_win;
                    hist = new_hist;
                }

                // Output buffer sizing & zero-fill accounting (`stream.rs:359-361, 421`)
                let buf_slot = out_rr % cap;
                out_rr += 1;
                let len = tok.out_len;
                let prev_cap = out_caps[buf_slot];
                if len > prev_cap {
                    // First-time growth to `len`: first-touch zeroing of newly allocated pages
                    // PLUS in `pipeline()` (`job.out.clear()` at line 421), the existing `prev_cap`
                    // bytes are ALSO re-zeroed!
                    ct.out_first_touch_zero = (len - prev_cap) as u64;
                    if is_pipeline && prev_cap > 0 {
                        ct.out_reused_zero_fill = prev_cap as u64;
                    }
                    out_caps[buf_slot] = len;
                } else if is_pipeline {
                    // `job.out.clear()` wiped `len` to 0 -> `out.resize(len, 0)` re-zeroes ALL `len` bytes!
                    ct.out_reused_zero_fill = len as u64;
                }

                // Pass 2: replay + CRC-32
                let mut chunk_out = vec![0u8; len];
                let chunk_crc =
                    replay_ticked(&tok, &prev_window, prev_hist, &mut chunk_out, &mut ct)?;

                if verify_poisoned && (seq_in_stretch < 4 || tok.finished) {
                    let sw = verify_poisoned_replay(
                        &tok.lits,
                        &tok.cmds,
                        &prev_window,
                        prev_hist,
                        len,
                        &chunk_out,
                    )
                    .map_err(|_| "poisoned replay failed")?;
                    report.poisoned_replay_checked_chunks += 1;
                    report.poisoned_replay_surplus_writes += sw as u64;
                }

                crc.combine(&crc32fast::Hasher::new_with_initial_len(
                    chunk_crc, len as u64,
                ));
                member_out_bytes += len as u64;
                full_out.extend_from_slice(&chunk_out);

                let ts_bytes = tok.lits.len() as u64 + tok.cmds.len() as u64 * 4;
                report.peak_token_stream_bytes = report.peak_token_stream_bytes.max(ts_bytes);
                report.peak_chunk_out_bytes = report.peak_chunk_out_bytes.max(len as u64);
                if seq_in_stretch == 0 && report.members == 0 {
                    report.chunk0_out_bytes = len as u64;
                }

                report.chunks_kept += 1;
                report.chunks.push(ct);
                seq_in_stretch += 1;

                at = tok.end_bitpos;
                if tok.finished {
                    finished = true;
                    break;
                }
                idx = next_idx;
            }

            if finished {
                break;
            }
            span = span.map(|n| n.saturating_mul(GROWTH));
        }

        // Verify RFC 1952 trailer
        let end = (at / 8) as usize;
        if end + 8 > gz.len() {
            return Err("truncated trailer");
        }
        let want_crc = u32::from_le_bytes(gz[end..end + 4].try_into().unwrap());
        let want_isize = u32::from_le_bytes(gz[end + 4..end + 8].try_into().unwrap());
        if crc.finalize() != want_crc {
            return Err("CRC mismatch");
        }
        if member_out_bytes as u32 != want_isize {
            return Err("ISIZE mismatch");
        }
        last_member_len = Some(end - body);
        pos = end + 8;
        report.members += 1;
        report.decoded_bytes += member_out_bytes;
    }

    // Aggregate totals from chunks
    let mut sum_phi_frac = 0.0f64;
    let mut sum_phi_rank = 0.0f64;
    for c in &report.chunks {
        if c.is_fp_discarded {
            report.wasted_p1_symbols += c.literals + c.matches;
            report.wasted_p1_out_bytes += c.out_len;
        } else {
            report.blocks_dyn += c.blocks_dyn;
            report.blocks_fix += c.blocks_fix;
            report.blocks_sto += c.blocks_sto;
            report.stored_bytes += c.stored_bytes;
            report.literals += c.literals;
            report.matches += c.matches;
            report.match_bytes += c.match_bytes;
            report.cmds_count += c.cmds_count;
            report.lits_bytes += c.lits_bytes;
            report.lit_sub_hits += c.lit_sub_hits;
            report.dist_sub_hits += c.dist_sub_hits;
            report.header_code_entries += c.header_code_entries;
            report.mat_d1 += c.mat_d1;
            report.mat_d2_7 += c.mat_d2_7;
            report.mat_d8_15 += c.mat_d8_15;
            report.mat_d16_31 += c.mat_d16_31;
            report.mat_d32p += c.mat_d32p;
            report.mat_overlap += c.mat_overlap;
            report.mat_len_3_8 += c.mat_len_3_8;
            report.mat_len_9_16 += c.mat_len_9_16;
            report.mat_len_17_32 += c.mat_len_17_32;
            report.mat_len_33p += c.mat_len_33p;
            sum_phi_frac += c.phi_marker_count as f64 / WINDOW as f64;
            sum_phi_rank += c.phi_distinct_origins as f64;
            if c.phi_marker_count == 0 {
                report.zero_marker_chunks += 1;
            }
        }
        report.ring_rewinds += c.ring_rewinds;
        report.ring_reset_bytes_w += c.ring_reset_bytes_w;
        report.ring_lit_bytes_w += c.ring_lit_bytes_w;
        report.ring_match_logical_rw += c.ring_match_logical_rw;
        report.ring_match_overshoot_rw += c.ring_match_overshoot_rw;
        report.ring_rewind_rw += c.ring_rewind_rw;
        report.ring_finish_phi_rw += c.ring_finish_phi_rw;
        report.carry_alloc_zero_bytes += c.carry_alloc_zero_bytes;
        report.resolve_phi_reads += c.resolve_phi_reads;
        report.resolve_phi_writes += c.resolve_phi_writes;
        report.resolve_phi_gathers += c.resolve_phi_gathers;
        report.out_first_touch_zero += c.out_first_touch_zero;
        report.out_reused_zero_fill += c.out_reused_zero_fill;
        report.p2_zone1_cmds += c.p2_zone1_cmds;
        report.p2_zone2_cmds += c.p2_zone2_cmds;
        report.p2_zone3_cmds += c.p2_zone3_cmds;
        report.p2_lit_wide_overshoot_w += c.p2_lit_wide_overshoot_w;
        report.p2_match_logical_rw += c.p2_match_logical_rw;
        report.p2_match_overshoot_rw += c.p2_match_overshoot_rw;
        report.crc_stripes += c.crc_stripes;
    }

    if report.chunks_kept > 0 {
        report.mean_phi_marker_frac = sum_phi_frac / report.chunks_kept as f64;
        report.mean_phi_distinct_origins = sum_phi_rank / report.chunks_kept as f64;
    }
    report.token_stream_write_bytes = report.lits_bytes + report.cmds_count * 4;
    report.token_stream_read_bytes = report.token_stream_write_bytes;
    report.crc_read_bytes = report.decoded_bytes;

    // Peak live storage ledger
    let sum_out_caps: u64 = out_caps.iter().map(|&c| c as u64).sum();
    report.stream_peak_live_bytes = report.compressed_bytes
        + report.slot_fixed_bytes_total
        + (cap as u64 * report.peak_token_stream_bytes)
        + sum_out_caps
        + (cap as u64 * WINDOW as u64);
    report.fresh_peak_live_bytes = report.stream_peak_live_bytes + report.decoded_bytes;
    report.fresh_extra_memcpy_rw = 2 * report.decoded_bytes;
    report.fresh_serial_faults_4k = report.decoded_bytes.div_ceil(4096);
    report.cli_input_read_bytes = report.compressed_bytes;
    report.cli_input_faults_4k = report.compressed_bytes.div_ceil(4096);

    // Byte-traffic totals (mathematical bounds, zero hardware parameters)
    // Minimum irreducible byte traffic of any single-pass verified gzip decoder:
    // read C + write U + read B_mat + read U (CRC)
    report.useful_min_traffic =
        report.compressed_bytes + 2 * report.decoded_bytes + report.match_bytes;

    let finder_traffic = report.header_close_scan_bytes
        + report.another_member_scan_bytes
        + report.lut_init_bytes
        + report.finder_dyn_scan_bytes
        + report.finder_stored_scan_bytes;
    let p1_logical = report.compressed_bytes
        + report.ring_reset_bytes_w
        + report.ring_lit_bytes_w
        + report.ring_match_logical_rw
        + report.ring_rewind_rw
        + report.ring_finish_phi_rw
        + report.token_stream_write_bytes;
    let handoff_traffic =
        report.carry_alloc_zero_bytes + report.resolve_phi_reads + report.resolve_phi_writes;
    let p2_logical = report.out_first_touch_zero
        + report.out_reused_zero_fill
        + report.token_stream_read_bytes
        + report.lits_bytes
        + report.p2_match_logical_rw
        + report.crc_read_bytes;

    report.stream_logical_traffic = finder_traffic + p1_logical + handoff_traffic + p2_logical;
    report.stream_physical_traffic = report.stream_logical_traffic
        + report.ring_match_overshoot_rw
        + report.p2_lit_wide_overshoot_w
        + report.p2_match_overshoot_rw;
    report.fresh_physical_traffic = report.stream_physical_traffic + report.fresh_extra_memcpy_rw;
    report.cli_physical_traffic = report.stream_physical_traffic + report.cli_input_read_bytes;

    Ok((report, full_out))
}
