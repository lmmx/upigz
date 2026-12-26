//! Deterministic extinction census and token-distribution profiler for Wave 4 CP1.
//!
//! Measures exact rewind-time extinction trigger rates, concrete-tail byte fractions,
//! stored-block>=32K shortcuts, block-boundary checks, oracle earliest-extinction ceiling,
//! and split-lane token command distributions across corpora and chunk sizes.

use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::parse_header;

pub const WINDOW: usize = 32768;
pub const LIN_OUT_MARGIN: usize = 258 + 64;
pub const REWIND_192K: usize = WINDOW + 64 * 1024 - LIN_OUT_MARGIN;
pub const REWIND_160K: usize = WINDOW + 48 * 1024 - LIN_OUT_MARGIN;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;
const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const SUB: u32 = 1 << 14;
const EOB: u32 = 1 << 13;
const INVALID: u32 = EXC;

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

type Err = &'static str;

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

fn build<F: Fn(usize, u32) -> u32>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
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

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Result<Self, Err> {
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
    fn refill(&mut self) -> Result<(), Err> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, Err> {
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

#[derive(Clone, Debug, Default)]
pub struct PackingStats {
    pub name: &'static str,
    pub max_lit: u32,
    pub max_len: u32,
    pub max_dist: u32,
    pub fits: u64,
    pub total_cmds: u64,
    pub transitions: u64,
    pub prev_fit: bool,
    pub has_prev: bool,
}

impl PackingStats {
    fn new(name: &'static str, max_lit: u32, max_len: u32, max_dist: u32) -> Self {
        Self {
            name,
            max_lit,
            max_len,
            max_dist,
            ..Self::default()
        }
    }

    #[inline(always)]
    fn record(&mut self, lit_run: u32, len: u32, dist: u32) {
        let fit = lit_run <= self.max_lit && len <= self.max_len && dist <= self.max_dist;
        self.total_cmds += 1;
        if fit {
            self.fits += 1;
        }
        if self.has_prev && fit != self.prev_fit {
            self.transitions += 1;
        }
        self.prev_fit = fit;
        self.has_prev = true;
    }

    #[inline(always)]
    fn record_escape(&mut self) {
        self.total_cmds += 1;
        if self.has_prev && self.prev_fit {
            self.transitions += 1;
        }
        self.prev_fit = false;
        self.has_prev = true;
    }
}

#[derive(Clone, Debug, Default)]
pub struct CensusStats {
    pub corpus: String,
    pub chunk_bytes: usize,
    pub gz_bytes: usize,
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub chunks_lt_32k: usize,
    pub chunks_lt_64k: usize,
    pub total_out: u64,
    pub total_blocks: u64,
    pub stored_blocks: u64,
    pub stored_bytes: u64,
    pub stored_ge32k_blocks: u64,

    // Rewind-only (R192K)
    pub rw192_extinct_chunks: usize,
    pub rw192_tail_bytes: u64,
    pub rw192_tail_lits: u64,
    pub rw192_tail_matches: u64,
    pub rw192_tail_cmds: u64,
    pub rw192_tail_blocks: u64,
    pub rw192_checks_extinct: u64,
    pub rw192_checks_alive: u64,

    // Rewind + stored >= 32K (R192K)
    pub rws192_extinct_chunks: usize,
    pub rws192_tail_bytes: u64,
    pub rws192_tail_lits: u64,
    pub rws192_tail_matches: u64,
    pub rws192_tail_cmds: u64,

    // Rewind-only (R160K)
    pub rw160_extinct_chunks: usize,
    pub rw160_tail_bytes: u64,
    pub rw160_checks_extinct: u64,
    pub rw160_checks_alive: u64,

    // Block-boundary + rewind (R192K)
    pub blk_extinct_chunks: usize,
    pub blk_tail_bytes: u64,
    pub blk_checks_alive: u64,

    // Exact earliest extinction (oracle upper bound)
    pub oracle_extinct_chunks: usize,
    pub oracle_tail_bytes: u64,

    // Token stream totals
    pub total_lits: u64,
    pub total_matches: u64,
    pub total_cmds: u64,
    pub lit_only_flushes: u64,
    pub total_rewinds_192k: u64,
    pub total_rewinds_160k: u64,
    pub lit_run_sum_on_match: u64,
    pub lit_run_gt8_on_match: u64,
    pub lit_run_gt510_flushes: u64,

    // Distance/length histograms for 6C
    pub dist_le_128: u64,
    pub dist_le_512: u64,
    pub dist_le_1024: u64,
    pub dist_le_2048: u64,
    pub dist_le_4096: u64,
    pub dist_le_8192: u64,
    pub dist_le_16384: u64,
    pub len_le_6: u64,
    pub len_le_10: u64,
    pub len_le_18: u64,
    pub len_le_34: u64,
    pub lit_run_eq_0: u64,
    pub lit_run_le_1: u64,
    pub lit_run_le_3: u64,
    pub lit_run_le_7: u64,

    // Match packing candidates (1-bit tag in u16 -> 15 payload bits)
    pub packings: Vec<PackingStats>,
}

#[inline(always)]
fn window_is_concrete(slice: &[u16]) -> bool {
    // Fast fold mirroring the vectorized bitwise-OR scan `(or_all & 0xFF00) == 0`.
    let mut acc = 0u64;
    let chunks = slice.chunks_exact(4);
    for c in chunks {
        acc |= (c[0] as u64) | ((c[1] as u64) << 16) | ((c[2] as u64) << 32) | ((c[3] as u64) << 48);
    }
    (acc & 0xFF00_FF00_FF00_FF00) == 0
}

struct ChunkSim {
    buf: Vec<u16>,
    o: usize,
    total_out: usize,
    markers_live: usize, // exact oracle live marker count (only for census!)
    // Also track R160K rewind cursor independently
    o_160: usize,
    rw192_extinct: bool,
    rw192_extinct_at: Option<usize>,
    rw192_tail_lits: u64,
    rw192_tail_matches: u64,
    rw192_tail_cmds: u64,
    rw192_tail_blocks: u64,
    rw192_checks_extinct: u64,
    rw192_checks_alive: u64,

    rws192_extinct: bool,
    rws192_extinct_at: Option<usize>,
    rws192_tail_lits: u64,
    rws192_tail_matches: u64,
    rws192_tail_cmds: u64,

    rw160_extinct: bool,
    rw160_extinct_at: Option<usize>,
    rw160_checks_extinct: u64,
    rw160_checks_alive: u64,

    blk_extinct: bool,
    blk_extinct_at: Option<usize>,
    blk_checks_alive: u64,

    oracle_extinct: bool,
    oracle_extinct_at: Option<usize>,

    blocks: u64,
    stored_blocks: u64,
    stored_bytes: u64,
    stored_ge32k: u64,
    lits: u64,
    matches: u64,
    cmds: u64,
    lit_only_flushes: u64,
    rewinds_192k: u64,
    rewinds_160k: u64,
    lit_run_sum: u64,
    lit_run_gt8: u64,
    lit_run_gt510: u64,

    pending_lit_run: u32,
    end_bitpos: u64,
    finished: bool,

    // Per-chunk distance/len/lit_run counters
    dist_le_128: u64,
    dist_le_512: u64,
    dist_le_1024: u64,
    dist_le_2048: u64,
    dist_le_4096: u64,
    dist_le_8192: u64,
    dist_le_16384: u64,
    len_le_6: u64,
    len_le_10: u64,
    len_le_18: u64,
    len_le_34: u64,
    lit_run_eq_0: u64,
    lit_run_le_1: u64,
    lit_run_le_3: u64,
    lit_run_le_7: u64,
    packings: Vec<PackingStats>,
}

impl ChunkSim {
    fn new() -> Self {
        let mut buf = vec![0u16; REWIND_192K + LIN_OUT_MARGIN];
        for (i, v) in buf[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        Self {
            buf,
            o: WINDOW,
            total_out: 0,
            markers_live: WINDOW,
            o_160: WINDOW,
            rw192_extinct: false,
            rw192_extinct_at: None,
            rw192_tail_lits: 0,
            rw192_tail_matches: 0,
            rw192_tail_cmds: 0,
            rw192_tail_blocks: 0,
            rw192_checks_extinct: 0,
            rw192_checks_alive: 0,
            rws192_extinct: false,
            rws192_extinct_at: None,
            rws192_tail_lits: 0,
            rws192_tail_matches: 0,
            rws192_tail_cmds: 0,
            rw160_extinct: false,
            rw160_extinct_at: None,
            rw160_checks_extinct: 0,
            rw160_checks_alive: 0,
            blk_extinct: false,
            blk_extinct_at: None,
            blk_checks_alive: 0,
            oracle_extinct: false,
            oracle_extinct_at: None,
            blocks: 0,
            stored_blocks: 0,
            stored_bytes: 0,
            stored_ge32k: 0,
            lits: 0,
            matches: 0,
            cmds: 0,
            lit_only_flushes: 0,
            rewinds_192k: 0,
            rewinds_160k: 0,
            lit_run_sum: 0,
            lit_run_gt8: 0,
            lit_run_gt510: 0,
            pending_lit_run: 0,
            end_bitpos: 0,
            finished: false,
            dist_le_128: 0,
            dist_le_512: 0,
            dist_le_1024: 0,
            dist_le_2048: 0,
            dist_le_4096: 0,
            dist_le_8192: 0,
            dist_le_16384: 0,
            len_le_6: 0,
            len_le_10: 0,
            len_le_18: 0,
            len_le_34: 0,
            lit_run_eq_0: 0,
            lit_run_le_1: 0,
            lit_run_le_3: 0,
            lit_run_le_7: 0,
            packings: vec![
                PackingStats::new("2L+3M+10D (l<=3,len<=10,d<=1024)", 3, 10, 1024),
                PackingStats::new("2L+2M+11D (l<=3,len<=6,d<=2048)", 3, 6, 2048),
                PackingStats::new("1L+3M+11D (l<=1,len<=10,d<=2048)", 1, 10, 2048),
                PackingStats::new("2L+4M+9D  (l<=3,len<=18,d<=512)", 3, 18, 512),
                PackingStats::new("0L+3M+12D (l==0,len<=10,d<=4096)", 0, 10, 4096),
                PackingStats::new("1L+2M+12D (l<=1,len<=6,d<=4096)", 1, 6, 4096),
                PackingStats::new("2L+3M+9D  (l<=3,len<=10,d<=512)", 3, 10, 512),
            ],
        }
    }

    #[inline(always)]
    fn check_oracle(&mut self) {
        if !self.oracle_extinct && self.markers_live == 0 {
            self.oracle_extinct = true;
            self.oracle_extinct_at = Some(self.total_out);
        }
    }

    #[inline(always)]
    fn maybe_rewind_192k(&mut self) {
        if self.o >= REWIND_192K {
            self.rewinds_192k += 1;
            if !self.rw192_extinct {
                if window_is_concrete(&self.buf[self.o - WINDOW..self.o]) {
                    self.rw192_extinct = true;
                    self.rw192_extinct_at = Some(self.total_out);
                    self.rw192_checks_extinct += 1;
                } else {
                    self.rw192_checks_alive += 1;
                }
            }
            if !self.rws192_extinct && window_is_concrete(&self.buf[self.o - WINDOW..self.o]) {
                self.rws192_extinct = true;
                self.rws192_extinct_at = Some(self.total_out);
            }
            self.buf.copy_within(self.o - WINDOW..self.o, 0);
            self.o = WINDOW;
        }
    }

    #[inline(always)]
    fn maybe_advance_160k(&mut self, delta: usize) {
        self.o_160 += delta;
        while self.o_160 >= REWIND_160K {
            self.rewinds_160k += 1;
            if !self.rw160_extinct {
                // Note: self.buf[self.o - WINDOW .. self.o] holds the exact window at current total_out.
                // Checking at the 160K cadence accurately measures the rewind-time trigger point.
                if window_is_concrete(&self.buf[self.o - WINDOW..self.o]) {
                    self.rw160_extinct = true;
                    self.rw160_extinct_at = Some(self.total_out);
                    self.rw160_checks_extinct += 1;
                } else {
                    self.rw160_checks_alive += 1;
                }
            }
            self.o_160 -= REWIND_160K - WINDOW;
        }
    }

    #[inline(always)]
    fn emit_lit(&mut self, byte: u8) {
        self.maybe_rewind_192k();
        let evicted = self.buf[self.o - WINDOW];
        if evicted >= 256 {
            self.markers_live -= 1;
        }
        self.buf[self.o] = byte as u16;
        self.o += 1;
        self.total_out += 1;
        self.lits += 1;
        if self.rw192_extinct {
            self.rw192_tail_lits += 1;
        }
        if self.rws192_extinct {
            self.rws192_tail_lits += 1;
        }
        self.pending_lit_run += 1;
        self.check_oracle();
        self.maybe_advance_160k(1);
    }

    #[inline(always)]
    fn emit_match(&mut self, len: usize, dst: usize) {
        self.maybe_rewind_192k();
        for _ in 0..len {
            let evicted = self.buf[self.o - WINDOW];
            if evicted >= 256 {
                self.markers_live -= 1;
            }
            let v = self.buf[self.o - dst];
            if v >= 256 {
                self.markers_live += 1;
            }
            self.buf[self.o] = v;
            self.o += 1;
            self.total_out += 1;
            self.check_oracle();
        }
        self.maybe_advance_160k(len);
        self.matches += 1;
        if self.rw192_extinct {
            self.rw192_tail_matches += 1;
        }
        if self.rws192_extinct {
            self.rws192_tail_matches += 1;
        }

        let mut lr = self.pending_lit_run;
        self.lit_run_sum += lr as u64;
        if lr > 8 {
            self.lit_run_gt8 += 1;
        }
        while lr > MAX_LIT_RUN {
            let n = lr.min(MAX_LIT_ONLY);
            lr -= n;
            self.cmds += 1;
            self.lit_only_flushes += 1;
            self.lit_run_gt510 += 1;
            if self.rw192_extinct {
                self.rw192_tail_cmds += 1;
            }
            if self.rws192_extinct {
                self.rws192_tail_cmds += 1;
            }
            for p in &mut self.packings {
                p.record_escape();
            }
        }
        self.cmds += 1;
        if self.rw192_extinct {
            self.rw192_tail_cmds += 1;
        }
        if self.rws192_extinct {
            self.rws192_tail_cmds += 1;
        }

        let du = dst as u32;
        let lu = len as u32;
        if du <= 128 {
            self.dist_le_128 += 1;
        }
        if du <= 512 {
            self.dist_le_512 += 1;
        }
        if du <= 1024 {
            self.dist_le_1024 += 1;
        }
        if du <= 2048 {
            self.dist_le_2048 += 1;
        }
        if du <= 4096 {
            self.dist_le_4096 += 1;
        }
        if du <= 8192 {
            self.dist_le_8192 += 1;
        }
        if du <= 16384 {
            self.dist_le_16384 += 1;
        }
        if lu <= 6 {
            self.len_le_6 += 1;
        }
        if lu <= 10 {
            self.len_le_10 += 1;
        }
        if lu <= 18 {
            self.len_le_18 += 1;
        }
        if lu <= 34 {
            self.len_le_34 += 1;
        }
        if lr == 0 {
            self.lit_run_eq_0 += 1;
        }
        if lr <= 1 {
            self.lit_run_le_1 += 1;
        }
        if lr <= 3 {
            self.lit_run_le_3 += 1;
        }
        if lr <= 7 {
            self.lit_run_le_7 += 1;
        }
        for p in &mut self.packings {
            p.record(lr, lu, du);
        }
        self.pending_lit_run = 0;
    }

    fn emit_stored(&mut self, src: &[u8]) {
        self.stored_blocks += 1;
        self.stored_bytes += src.len() as u64;
        self.lits += src.len() as u64;
        if self.rw192_extinct {
            self.rw192_tail_lits += src.len() as u64;
        }
        if self.rws192_extinct {
            self.rws192_tail_lits += src.len() as u64;
        }
        if src.len() >= WINDOW {
            self.stored_ge32k += 1;
            let tail = &src[src.len() - WINDOW..];
            for (d, &x) in self.buf[..WINDOW].iter_mut().zip(tail) {
                *d = x as u16;
            }
            self.o = WINDOW;
            self.markers_live = 0;
            self.total_out += src.len();
            self.check_oracle();
            if !self.rws192_extinct {
                self.rws192_extinct = true;
                self.rws192_extinct_at = Some(self.total_out);
            }
            if !self.blk_extinct {
                self.blk_extinct = true;
                self.blk_extinct_at = Some(self.total_out);
            }
            self.maybe_advance_160k(src.len());
        } else {
            for &x in src {
                self.maybe_rewind_192k();
                let evicted = self.buf[self.o - WINDOW];
                if evicted >= 256 {
                    self.markers_live -= 1;
                }
                self.buf[self.o] = x as u16;
                self.o += 1;
                self.total_out += 1;
                self.check_oracle();
                self.maybe_advance_160k(1);
            }
        }
        let mut lr = self.pending_lit_run.saturating_add(src.len() as u32);
        while lr > MAX_LIT_ONLY {
            lr -= MAX_LIT_ONLY;
            self.cmds += 1;
            self.lit_only_flushes += 1;
            if self.rw192_extinct {
                self.rw192_tail_cmds += 1;
            }
            if self.rws192_extinct {
                self.rws192_tail_cmds += 1;
            }
        }
        self.pending_lit_run = lr;
    }

    fn finish_block(&mut self) {
        if !self.blk_extinct {
            if window_is_concrete(&self.buf[self.o - WINDOW..self.o]) {
                self.blk_extinct = true;
                self.blk_extinct_at = Some(self.total_out);
            } else {
                self.blk_checks_alive += 1;
            }
        }
    }

    fn finalize_cmds(&mut self) {
        let mut lr = self.pending_lit_run;
        if lr > 0 {
            while lr > MAX_LIT_RUN {
                let n = lr.min(MAX_LIT_ONLY);
                lr -= n;
                self.cmds += 1;
                self.lit_only_flushes += 1;
                if self.rw192_extinct {
                    self.rw192_tail_cmds += 1;
                }
                if self.rws192_extinct {
                    self.rws192_tail_cmds += 1;
                }
            }
            if lr > 0 {
                self.cmds += 1;
                self.lit_only_flushes += 1;
                if self.rw192_extinct {
                    self.rw192_tail_cmds += 1;
                }
                if self.rws192_extinct {
                    self.rws192_tail_cmds += 1;
                }
            }
            self.pending_lit_run = 0;
        }
    }

    fn accumulate_into(&self, dst: &mut CensusStats) {
        dst.chunks_kept += 1;
        if self.total_out < WINDOW {
            dst.chunks_lt_32k += 1;
        }
        if self.total_out < 65536 {
            dst.chunks_lt_64k += 1;
        }
        dst.total_out += self.total_out as u64;
        dst.total_blocks += self.blocks;
        dst.stored_blocks += self.stored_blocks;
        dst.stored_bytes += self.stored_bytes;
        dst.stored_ge32k_blocks += self.stored_ge32k;

        if self.rw192_extinct {
            dst.rw192_extinct_chunks += 1;
            dst.rw192_tail_bytes += (self.total_out - self.rw192_extinct_at.unwrap()) as u64;
        }
        dst.rw192_tail_lits += self.rw192_tail_lits;
        dst.rw192_tail_matches += self.rw192_tail_matches;
        dst.rw192_tail_cmds += self.rw192_tail_cmds;
        dst.rw192_tail_blocks += self.rw192_tail_blocks;
        dst.rw192_checks_extinct += self.rw192_checks_extinct;
        dst.rw192_checks_alive += self.rw192_checks_alive;

        if self.rws192_extinct {
            dst.rws192_extinct_chunks += 1;
            dst.rws192_tail_bytes += (self.total_out - self.rws192_extinct_at.unwrap()) as u64;
        }
        dst.rws192_tail_lits += self.rws192_tail_lits;
        dst.rws192_tail_matches += self.rws192_tail_matches;
        dst.rws192_tail_cmds += self.rws192_tail_cmds;

        if self.rw160_extinct {
            dst.rw160_extinct_chunks += 1;
            dst.rw160_tail_bytes += (self.total_out - self.rw160_extinct_at.unwrap()) as u64;
        }
        dst.rw160_checks_extinct += self.rw160_checks_extinct;
        dst.rw160_checks_alive += self.rw160_checks_alive;

        if self.blk_extinct {
            dst.blk_extinct_chunks += 1;
            dst.blk_tail_bytes += (self.total_out - self.blk_extinct_at.unwrap()) as u64;
        }
        dst.blk_checks_alive += self.blk_checks_alive;

        if self.oracle_extinct {
            dst.oracle_extinct_chunks += 1;
            dst.oracle_tail_bytes += (self.total_out - self.oracle_extinct_at.unwrap()) as u64;
        }

        dst.total_lits += self.lits;
        dst.total_matches += self.matches;
        dst.total_cmds += self.cmds;
        dst.lit_only_flushes += self.lit_only_flushes;
        dst.total_rewinds_192k += self.rewinds_192k;
        dst.total_rewinds_160k += self.rewinds_160k;
        dst.lit_run_sum_on_match += self.lit_run_sum;
        dst.lit_run_gt8_on_match += self.lit_run_gt8;
        dst.lit_run_gt510_flushes += self.lit_run_gt510;

        dst.dist_le_128 += self.dist_le_128;
        dst.dist_le_512 += self.dist_le_512;
        dst.dist_le_1024 += self.dist_le_1024;
        dst.dist_le_2048 += self.dist_le_2048;
        dst.dist_le_4096 += self.dist_le_4096;
        dst.dist_le_8192 += self.dist_le_8192;
        dst.dist_le_16384 += self.dist_le_16384;
        dst.len_le_6 += self.len_le_6;
        dst.len_le_10 += self.len_le_10;
        dst.len_le_18 += self.len_le_18;
        dst.len_le_34 += self.len_le_34;
        dst.lit_run_eq_0 += self.lit_run_eq_0;
        dst.lit_run_le_1 += self.lit_run_le_1;
        dst.lit_run_le_3 += self.lit_run_le_3;
        dst.lit_run_le_7 += self.lit_run_le_7;

        if dst.packings.is_empty() {
            dst.packings = self.packings.clone();
        } else {
            for (dp, sp) in dst.packings.iter_mut().zip(self.packings.iter()) {
                dp.fits += sp.fits;
                dp.total_cmds += sp.total_cmds;
                dp.transitions += sp.transitions;
            }
        }
    }
}

struct SimDec {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for SimDec {
    fn default() -> Self {
        Self {
            lit: vec![INVALID; LIT_ENOUGH].try_into().unwrap(),
            dist: vec![INVALID; DIST_ENOUGH].try_into().unwrap(),
        }
    }
}

impl SimDec {
    fn tables(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 288];
                l[0..=143].fill(8);
                l[144..=255].fill(9);
                l[256..=279].fill(7);
                l[280..=287].fill(8);
                let d = [5u8; 32];
                build(&mut self.lit[..], &l, LB, lit_entry)?;
                build(&mut self.dist[..], &d, DB, dist_entry)?;
                Ok(())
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
            return Err("too many symbols");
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
        let mut i = 0usize;
        while i < total {
            if b.bc < 7 {
                b.refill()?;
            }
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            let sl = e & 0xff;
            b.bb >>= sl;
            b.bc -= sl;
            let sym = (e >> 16) as u8;
            if sym < 16 {
                l[i] = sym;
                i += 1;
            } else {
                let (val, rep) = match sym {
                    16 => {
                        if i == 0 {
                            return Err("repeat before first length");
                        }
                        (l[i - 1], 3 + b.take(2)? as usize)
                    }
                    17 => (0u8, 3 + b.take(3)? as usize),
                    18 => (0u8, 11 + b.take(7)? as usize),
                    _ => unreachable!(),
                };
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                for _ in 0..rep {
                    l[i] = val;
                    i += 1;
                }
            }
        }
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    fn run_chunk(
        &mut self,
        inp: &[u8],
        start_bp: u64,
        stop_bp: u64,
        sim: &mut ChunkSim,
    ) -> Result<(), Err> {
        let mut b = Bits::at(inp, start_bp)?;
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bp {
                sim.end_bitpos = bp;
                sim.finished = false;
                return Ok(());
            }
            sim.blocks += 1;
            if sim.rw192_extinct {
                sim.rw192_tail_blocks += 1;
            }
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let len = b.take(16)? as u16;
                let nlen = b.take(16)? as u16;
                if len != !nlen {
                    return Err("stored length mismatch");
                }
                let n = len as usize;
                let s0 = (b.bitpos() / 8) as usize;
                let s1 = s0.checked_add(n).ok_or("input overrun")?;
                if s1 > b.inp.len() {
                    return Err("input overrun");
                }
                sim.emit_stored(&b.inp[s0..s1]);
                b.pos = s1;
                b.bb = 0;
                b.bc = 0;
            } else {
                self.tables(&mut b, t)?;
                loop {
                    if b.bc < 56 {
                        let w = b.inp.get(b.pos..b.pos + 8).ok_or("input overrun")?;
                        b.bb |= u64::from_le_bytes(w.try_into().unwrap()) << b.bc;
                        b.pos += (7 - ((b.bc >> 3) & 7)) as usize;
                        b.bc |= 56;
                    }
                    let mut e = self.lit[(b.bb & LM) as usize];
                    if e & SUB != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        let idx = ((e >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                        e = *self.lit.get(idx).ok_or("invalid lit code")?;
                    }
                    if e & LIT != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        sim.emit_lit((e >> 16) as u8);
                        continue;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            b.bb >>= e & 0x3f;
                            b.bc -= e & 0xff;
                            break;
                        }
                        return Err("invalid lit code");
                    }
                    let saved = b.bb;
                    b.bb >>= e & 0x3f;
                    b.bc -= e & 0xff;
                    let lo = (e >> 8) & 0xf;
                    let n = (e & 0x3f) - lo;
                    let extra_len = if n == 0 {
                        0
                    } else {
                        ((saved >> lo) & ((1u64 << n) - 1)) as usize
                    };
                    let len = (e >> 16) as usize + extra_len;

                    let mut d = self.dist[(b.bb & DM) as usize];
                    if d & SUB != 0 {
                        b.bb >>= d & 0x3f;
                        b.bc -= d & 0xff;
                        let idx = ((d >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                        d = *self.dist.get(idx).ok_or("invalid dist code")?;
                    }
                    if d & EXC != 0 {
                        return Err("invalid dist code");
                    }
                    let saved = b.bb;
                    b.bb >>= d & 0x3f;
                    b.bc -= d & 0xff;
                    let lo = (d >> 8) & 0xf;
                    let n = (d & 0x3f) - lo;
                    let extra_dst = if n == 0 {
                        0
                    } else {
                        ((saved >> lo) & ((1u64 << n) - 1)) as usize
                    };
                    let dst = (d >> 16) as usize + extra_dst;
                    if dst == 0 || dst > sim.o {
                        return Err("distance too far back");
                    }
                    sim.emit_match(len, dst);
                }
            }
            sim.finish_block();
            if last {
                b.align();
                sim.end_bitpos = b.bitpos();
                sim.finished = true;
                return Ok(());
            }
        }
    }
}

pub fn run_census(
    corpus_name: &str,
    raw: &[u8],
    chunk_bytes: usize,
    threads: usize,
) -> Result<CensusStats, Err> {
    let mut padded = Vec::with_capacity(raw.len() + IN_PAD);
    padded.extend_from_slice(raw);
    padded.resize(raw.len() + IN_PAD, 0);

    let mut stats = CensusStats {
        corpus: corpus_name.to_string(),
        chunk_bytes,
        gz_bytes: raw.len(),
        ..CensusStats::default()
    };

    let mut dec = SimDec::default();
    let mut pos = 0usize;
    while pos < raw.len() {
        let body = parse_header(raw, pos)?;
        let body_end = raw.len() - 8;
        let s = find_chunks_parallel_nibble(&padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.chunks_found += n;

        let mut k = 0usize;
        let mut end_byte: usize = 0;
        loop {
            let mut sim = ChunkSim::new();
            dec.run_chunk(&padded, s[k], s[k + 1], &mut sim)?;
            loop {
                if sim.finished {
                    sim.finalize_cmds();
                    end_byte = (sim.end_bitpos / 8) as usize;
                    sim.accumulate_into(&mut stats);
                    break;
                }
                let mut j = k + 1;
                while j < n && s[j] < sim.end_bitpos {
                    stats.fp_recoveries += 1;
                    j += 1;
                }
                if j < n && sim.end_bitpos == s[j] {
                    sim.finalize_cmds();
                    sim.accumulate_into(&mut stats);
                    k = j;
                    break;
                }
                let stop_bp = if j < n { s[j] } else { u64::MAX };
                dec.run_chunk(&padded, sim.end_bitpos, stop_bp, &mut sim)?;
            }
            if sim.finished {
                break;
            }
        }
        stats.members += 1;
        pos = end_byte + 8;
    }
    Ok(stats)
}
