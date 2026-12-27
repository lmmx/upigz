#![forbid(unsafe_code)]
//! Calibration-only exact operation enumerator and byte-exact verifier for
//! Palette-Direct-After-Collapse (PDAC) speculative DEFLATE decoding.
//!
//! Strictly restricted to the 5 calibration corpora; never accesses validation sets.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const REWIND_AT_192K: usize = WINDOW + 65_536; // 98,304 u16 entries = 192 KiB
const MAX_LIT_RUN: u32 = 510;
const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

const CAL_ALLOWLIST: &[&str] = &[
    "cg_wd-16.json.gz",
    "cg_source-8.tar.gz",
    "cg_binary-8.tar.gz",
    "source-small.tar.gz",
    "cal_wd-2.json.gz",
];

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

struct BitReader<'a> {
    data: &'a [u8],
    bitpos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], bitpos: usize) -> Self {
        Self { data, bitpos }
    }
    #[inline]
    fn bits_left(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.bitpos)
    }
    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        if self.bits_left() < n as usize {
            return Err("eof");
        }
        let mut val = 0u32;
        for i in 0..n {
            let bp = self.bitpos + i as usize;
            let bit = (self.data[bp >> 3] >> (bp & 7)) & 1;
            val |= (bit as u32) << i;
        }
        self.bitpos += n as usize;
        Ok(val)
    }
    #[inline]
    fn align_byte(&mut self) {
        let rem = self.bitpos & 7;
        if rem != 0 {
            self.bitpos += 8 - rem;
        }
    }
    #[inline]
    fn read_u16_aligned(&mut self) -> Result<u16, &'static str> {
        let idx = self.bitpos >> 3;
        if idx + 2 > self.data.len() {
            return Err("eof");
        }
        let v = u16::from_le_bytes([self.data[idx], self.data[idx + 1]]);
        self.bitpos += 16;
        Ok(v)
    }
}

struct HuffTable {
    lut: Vec<u32>,
    max_bits: u32,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut bl_count = [0u32; 16];
        let mut max_bits = 0u32;
        for &l in lengths {
            if l > 15 {
                return Err("len > 15");
            }
            if l > 0 {
                bl_count[l as usize] += 1;
                max_bits = max_bits.max(l as u32);
            }
        }
        if max_bits == 0 {
            return Ok(Self {
                lut: vec![0; 2],
                max_bits: 1,
            });
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let size = 1usize << max_bits;
        let mut lut = vec![0u32; size];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let l = len as u32;
            let c = next_code[l as usize];
            next_code[l as usize] += 1;
            let rev = c.reverse_bits() >> (32 - l);
            let step = 1usize << l;
            let entry = ((sym as u32) << 5) | l;
            let mut idx = rev as usize;
            while idx < size {
                lut[idx] = entry;
                idx += step;
            }
        }
        Ok(Self { lut, max_bits })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u32, &'static str> {
        let avail = br.bits_left().min(self.max_bits as usize);
        if avail == 0 {
            return Err("eof");
        }
        let mut bits = 0u32;
        let bp0 = br.bitpos;
        for i in 0..avail {
            let bp = bp0 + i;
            let bit = (br.data[bp >> 3] >> (bp & 7)) & 1;
            bits |= (bit as u32) << i;
        }
        let entry = self.lut[bits as usize];
        let len = entry & 31;
        if len == 0 || (len as usize) > avail {
            return Err("invalid huff");
        }
        br.bitpos += len as usize;
        Ok(entry >> 5)
    }
}

fn parse_gzip_header(data: &[u8]) -> Result<usize, &'static str> {
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err("bad gzip header");
    }
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    if flg & 8 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 16 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 2 != 0 {
        pos += 2;
    }
    Ok(pos)
}

#[derive(Clone)]
enum Op {
    BlockStart { btype: u8, lit_present: [u64; 4] },
    Lit(u8),
    Match { len: u16, dist: u16 },
    Stored(Vec<u8>),
    BlockEnd,
}

struct ParsedStream {
    ops: Vec<Op>,
    block_starts: Vec<(usize, usize, usize)>, // (bitpos, op_start, op_end)
    raw: Vec<u8>,
    body_start: usize,
    _gz_len: usize,
}

fn parse_stream(data: &[u8]) -> Result<ParsedStream, &'static str> {
    let body_start = parse_gzip_header(data)?;
    let mut br = BitReader::new(data, body_start * 8);
    let mut ops = Vec::new();
    let mut block_starts = Vec::new();
    let mut raw = Vec::new();

    let fixed_lit = {
        let mut l = [0u8; 288];
        for i in 0..=143 {
            l[i] = 8;
        }
        for i in 144..=255 {
            l[i] = 9;
        }
        for i in 256..=279 {
            l[i] = 7;
        }
        for i in 280..=287 {
            l[i] = 8;
        }
        HuffTable::build(&l)?
    };
    let fixed_dist = HuffTable::build(&[5u8; 32])?;

    loop {
        let bp0 = br.bitpos;
        let op0 = ops.len();
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)? as u8;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()? as usize;
                let nlen = br.read_u16_aligned()?;
                if (len as u16) != !nlen {
                    return Err("bad stored nlen");
                }
                let idx = br.bitpos >> 3;
                let slice = &data[idx..idx + len];
                br.bitpos += len * 8;
                raw.extend_from_slice(slice);
                ops.push(Op::BlockStart {
                    btype: 0,
                    lit_present: [0; 4],
                });
                ops.push(Op::Stored(slice.to_vec()));
                ops.push(Op::BlockEnd);
            }
            1 | 2 => {
                let (lt_owned, dt_owned);
                let mut lit_present = [0u64; 4];
                let (lt, dt) = if btype == 1 {
                    lit_present = [!0u64; 4];
                    (&fixed_lit, &fixed_dist)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    let mut cl = [0u8; 19];
                    for i in 0..hclen {
                        cl[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let clt = HuffTable::build(&cl)?;
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let s = clt.decode(&mut br)?;
                        match s {
                            0..=15 => lens.push(s as u8),
                            16 => {
                                let p = *lens.last().ok_or("bad rep")?;
                                let r = br.read_bits(2)? as usize + 3;
                                lens.resize(lens.len() + r, p);
                            }
                            17 => {
                                let r = br.read_bits(3)? as usize + 3;
                                lens.resize(lens.len() + r, 0);
                            }
                            18 => {
                                let r = br.read_bits(7)? as usize + 11;
                                lens.resize(lens.len() + r, 0);
                            }
                            _ => return Err("bad cl"),
                        }
                    }
                    for b in 0..256 {
                        if b < hlit && lens[b] > 0 {
                            lit_present[b >> 6] |= 1u64 << (b & 63);
                        }
                    }
                    lt_owned = HuffTable::build(&lens[..hlit])?;
                    dt_owned = HuffTable::build(&lens[hlit..hlit + hdist])?;
                    (&lt_owned, &dt_owned)
                };
                ops.push(Op::BlockStart { btype, lit_present });
                loop {
                    let s = lt.decode(&mut br)?;
                    if s < 256 {
                        let b = s as u8;
                        raw.push(b);
                        ops.push(Op::Lit(b));
                    } else if s == 256 {
                        break;
                    } else {
                        let li = (s - 257) as usize;
                        let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
                        let ds = dt.decode(&mut br)? as usize;
                        let dist = DIST_BASE[ds] as usize + br.read_bits(DIST_EXTRA[ds] as u32)? as usize;
                        let o = raw.len();
                        let s0 = o - dist;
                        for i in 0..len {
                            let b = raw[s0 + i];
                            raw.push(b);
                        }
                        ops.push(Op::Match {
                            len: len as u16,
                            dist: dist as u16,
                        });
                    }
                }
                ops.push(Op::BlockEnd);
            }
            _ => return Err("bad btype"),
        }
        block_starts.push((bp0, op0, ops.len()));
        if bfinal != 0 {
            break;
        }
    }

    // Verify gzip trailer CRC-32 and ISIZE
    let crc = crc32fast::hash(&raw);
    let tr_crc = u32::from_le_bytes(data[data.len() - 8..data.len() - 4].try_into().unwrap());
    let tr_isize = u32::from_le_bytes(data[data.len() - 4..].try_into().unwrap());
    assert_eq!(crc, tr_crc, "parsed ground-truth CRC mismatch");
    assert_eq!(raw.len() as u32, tr_isize, "parsed ground-truth ISIZE mismatch");

    Ok(ParsedStream {
        ops,
        block_starts,
        raw,
        body_start,
        _gz_len: data.len(),
    })
}

#[inline]
fn bitset_get(bs: &[u64; 4], b: u8) -> bool {
    (bs[(b >> 6) as usize] >> (b & 63)) & 1 != 0
}
#[inline]
fn bitset_set(bs: &mut [u64; 4], b: u8) {
    bs[(b >> 6) as usize] |= 1u64 << (b & 63);
}
#[inline]
fn bitset_or(dst: &mut [u64; 4], src: &[u64; 4]) {
    for i in 0..4 {
        dst[i] |= src[i];
    }
}
#[inline]
fn bitset_count(bs: &[u64; 4]) -> usize {
    bs.iter().map(|w| w.count_ones() as usize).sum()
}

/// Segment of a speculative chunk produced by Pass 1.
#[derive(Clone)]
enum Segment {
    /// Classic TokenStream segment (`[0..len)` replayed against W_in or prev segment window).
    Tokens {
        lits: Vec<u8>,
        cmds: Vec<u32>,
        out_len: usize,
    },
    /// Palette-Direct `u8` segment: `buf` holds raw `u8` symbols; `palette_sym[x]` is either
    /// concrete `x as u16` or marker `SYM_BASE | w`.
    Palette {
        buf: Vec<u8>, // exact output slice (no leading WINDOW)
        palette_sym: [u16; 256],
        k: usize,
        _contiguous_high: bool, // true iff all K codes are 0x80..0x80+K
    },
}

#[derive(Clone, Copy)]
struct PdacConfig {
    k_max: usize,
    slack: usize,
    probe_stride: usize,          // e.g. 65536 (at rewind) or 32768
    compact_stride: Option<usize>, // periodic re-compaction stride in PDAC mode
}

#[derive(Default, Clone, Debug)]
struct PdacStats {
    total_raw: usize,
    c0_bytes: usize,
    spec_chunks: usize,
    spec_bytes: usize,
    // Chunk outcome counts
    chunks_direct_6a: usize,
    chunks_pdac: usize,
    chunks_pdac_then_6a: usize,
    chunks_stay_tok: usize,
    // Byte breakdowns across speculative chunks
    tok_prefix_bytes: usize,
    tok_bailout_bytes: usize,
    pal_bytes_k0: usize,
    pal_bytes_k1_8: usize,
    pal_bytes_k9_16: usize,
    pal_bytes_k17_128: usize,
    pal_bytes_contig_high: usize,
    pal_bytes_non_contig: usize,
    // Symbol counts by phase (for CFAR v2 pricing!)
    c0_lits: usize,
    c0_matches: usize,
    c0_match_bytes: usize,
    c0_stored: usize,
    c0_dyn_blks: usize,
    c0_fix_blks: usize,

    tok_lits: usize,
    tok_matches: usize,
    tok_match_bytes: usize,
    tok_stored: usize,
    tok_cmds: usize,
    tok_rewinds: usize,
    tok_dyn_blks: usize,
    tok_fix_blks: usize,

    pdac_lits: usize,
    pdac_matches: usize,
    pdac_match_bytes: usize,
    pdac_stored: usize,
    pdac_dyn_blks: usize,
    pdac_fix_blks: usize,

    k0_lits: usize,
    k0_matches: usize,
    k0_match_bytes: usize,
    k0_stored: usize,
    k0_dyn_blks: usize,
    k0_fix_blks: usize,

    // Novel PDAC primitive event counts
    probes_total: usize,
    probes_early_exit: usize,
    probes_hit_k0: usize,
    probes_hit_pdac: usize,
    lit_table_patches: usize,
    pal_collisions: usize,
    coll_dead_all_to_k0: usize,
    coll_dead_b_reclaim: usize,
    coll_live_remap_32k: usize,
    coll_bailout_to_tok: usize,
    periodic_compactions: usize,
    periodic_compactions_promoted: usize,
    phi_extracts_from_u8: usize,
    epochs_total: usize,
    // 32-byte early-skip stats on contiguous-high PDAC tails
    skip32_total_blocks: usize,
    skip32_clean_blocks: usize,
    // Effective K after resolving W_in
    sum_k_at_enter: usize,
    max_k_at_enter: usize,
    sum_k_eff_resolved: usize,
    // Peak auxiliary bytes
    peak_tok_bytes_chunk: usize,
    peak_tail_bytes_chunk: usize,
    sum_tok_bytes: usize,
    sum_tail_bytes: usize,
    // Transition offsets
    enter_offsets: Vec<(usize, usize, usize)>, // (chunk_idx, offset, K)
}

/// Probe 32 KiB u16 window: returns (k_opt, markers, win_used_bytes).
/// Returns None if distinct markers > k_max (early exit!).
fn probe_window_u16(
    win: &[u16],
    k_max: usize,
) -> (Option<Vec<u16>>, [u64; 4]) {
    debug_assert_eq!(win.len(), WINDOW);
    // Fast OR check for K == 0 (exact W5 6A check)
    let mut or_all = 0u16;
    for &v in win {
        or_all |= v;
    }
    if or_all & SYM_BASE == 0 {
        return (Some(Vec::new()), [0; 4]);
    }
    // Open-addressed 512-slot hash table (1 KiB in L1!) with early exit at k > k_max
    let mut ht = [0u16; 512]; // 0 = empty; stores (id + 1)
    let mut markers = Vec::with_capacity(k_max + 1);
    let mut win_used = [0u64; 4];
    for &v in win {
        if v & SYM_BASE == 0 {
            bitset_set(&mut win_used, v as u8);
        } else {
            let key = (v & 0x7FFF) + 1;
            let mut idx = ((key ^ (key >> 7)) as usize) & 511;
            loop {
                let slot = ht[idx];
                if slot == key {
                    break;
                }
                if slot == 0 {
                    if markers.len() >= k_max {
                        return (None, win_used);
                    }
                    ht[idx] = key;
                    markers.push(v & 0x7FFF);
                    break;
                }
                idx = (idx + 1) & 511;
            }
        }
    }
    (Some(markers), win_used)
}

/// Allocate K palette u8 codes from free bytes not in `win_used`.
/// Prefers contiguous `[0x80..0x80+K)` when completely unseen & free.
/// Returns `(palette_sym, is_palette, enc_map, contiguous_high)`.
fn allocate_palette(
    markers: &[u16],
    win_used: &[u64; 4],
    seen_prefix: &[u64; 4],
    cur_blk_lits: &[u64; 4],
) -> Option<([u16; 256], [bool; 256], BTreeMap<u16, u8>, bool)> {
    let k = markers.len();
    let free_cnt = 256 - bitset_count(win_used);
    if free_cnt < k {
        return None;
    }
    let mut avoid = *win_used;
    bitset_or(&mut avoid, seen_prefix);
    bitset_or(&mut avoid, cur_blk_lits);

    let mut palette_sym = [0u16; 256];
    for b in 0..256 {
        palette_sym[b] = b as u16;
    }
    let mut is_palette = [false; 256];
    let mut enc = BTreeMap::new();

    // Check if contiguous 0x80..0x80+K are ALL in Tier 0 (not in win_used, seen_prefix, cur_blk_lits)
    let can_contig_high = k <= 128 && (0..k).all(|i| !bitset_get(&avoid, 0x80 + i as u8));
    if can_contig_high {
        for (i, &w) in markers.iter().enumerate() {
            let code = 0x80 + i as u8;
            palette_sym[code as usize] = SYM_BASE | w;
            is_palette[code as usize] = true;
            enc.insert(w, code);
        }
        return Some((palette_sym, is_palette, enc, true));
    }

    // Also check if contiguous 0x80..0x80+K are at least free in win_used & cur_blk_lits
    let mut avoid_now = *win_used;
    bitset_or(&mut avoid_now, cur_blk_lits);
    let can_contig_high_now = k <= 128 && (0..k).all(|i| !bitset_get(&avoid_now, 0x80 + i as u8));
    if can_contig_high_now {
        for (i, &w) in markers.iter().enumerate() {
            let code = 0x80 + i as u8;
            palette_sym[code as usize] = SYM_BASE | w;
            is_palette[code as usize] = true;
            enc.insert(w, code);
        }
        return Some((palette_sym, is_palette, enc, true));
    }

    // General tiered selection:
    // Tier 0: >= 0x80 not in avoid
    // Tier 1: < 0x80 not in avoid
    // Tier 2: >= 0x80 not in avoid_now
    // Tier 3: < 0x80 not in avoid_now
    // Tier 4: any byte not in win_used
    let mut cands = Vec::with_capacity(free_cnt);
    for b in 128u16..256 {
        let bu = b as u8;
        if !bitset_get(&avoid, bu) {
            cands.push(bu);
        }
    }
    for b in 0u16..128 {
        let bu = b as u8;
        if !bitset_get(&avoid, bu) {
            cands.push(bu);
        }
    }
    for b in 128u16..256 {
        let bu = b as u8;
        if bitset_get(&avoid, bu) && !bitset_get(&avoid_now, bu) {
            cands.push(bu);
        }
    }
    for b in 0u16..128 {
        let bu = b as u8;
        if bitset_get(&avoid, bu) && !bitset_get(&avoid_now, bu) {
            cands.push(bu);
        }
    }
    for b in 0u16..256 {
        let bu = b as u8;
        if bitset_get(&avoid_now, bu) && !bitset_get(win_used, bu) {
            cands.push(bu);
        }
    }
    if cands.len() < k {
        return None;
    }
    let mut contig_high = k <= 128;
    for (i, &w) in markers.iter().enumerate() {
        let code = cands[i];
        if code != 0x80u8.wrapping_add(i as u8) {
            contig_high = false;
        }
        palette_sym[code as usize] = SYM_BASE | w;
        is_palette[code as usize] = true;
        enc.insert(w, code);
    }
    Some((palette_sym, is_palette, enc, contig_high))
}

fn flush_tok_lits(cmds: &mut Vec<u32>, pending: &mut u32) {
    while *pending > MAX_LIT_RUN {
        let c = (*pending).min(MAX_LIT_ONLY);
        cmds.push((511u32 << 23) | c);
        *pending -= c;
    }
}

fn finalize_tok_lits(cmds: &mut Vec<u32>, pending: &mut u32) {
    while *pending > 0 {
        let c = (*pending).min(MAX_LIT_ONLY);
        cmds.push((511u32 << 23) | c);
        *pending -= c;
    }
}

fn replay_tokens_segment(
    lits: &[u8],
    cmds: &[u32],
    win: &[u8; WINDOW],
    hist_len: usize,
    out: &mut Vec<u8>,
) -> Result<(), &'static str> {
    let mut lp = 0usize;
    let base_out = out.len();
    for &cmd in cmds {
        let tag = cmd >> 23;
        if tag == 511 {
            let k = (cmd & MAX_LIT_ONLY) as usize;
            out.extend_from_slice(&lits[lp..lp + k]);
            lp += k;
        } else {
            let k = tag as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            out.extend_from_slice(&lits[lp..lp + k]);
            lp += k;
            let produced = out.len() - base_out;
            if dist > hist_len + produced {
                return Err("distance too far back");
            }
            for _ in 0..len {
                let cur_prod = out.len() - base_out;
                let b = if dist <= cur_prod {
                    out[out.len() - dist]
                } else {
                    let back = dist - cur_prod;
                    win[WINDOW - back]
                };
                out.push(b);
            }
        }
    }
    Ok(())
}

/// Simulate PDAC on a full parsed stream with a given chunk size and configuration,
/// AND verify exact byte-for-byte + CRC-32 equivalence against `stream.raw`!
fn simulate_pdac(
    stream: &ParsedStream,
    chunk_kib: usize,
    cfg: PdacConfig,
) -> PdacStats {
    let mut stats = PdacStats {
        total_raw: stream.raw.len(),
        ..Default::default()
    };

    // Exact chunk plan matching CALIBRATION_BLOCK_CENSUS / dom_decay
    let mut cstarts = vec![0usize];
    let mut tgt = stream.body_start * 8 + chunk_kib * 1024 * 8;
    for (bi, &(bp, _, _)) in stream.block_starts.iter().enumerate().skip(1) {
        if bp >= tgt {
            cstarts.push(bi);
            tgt = bp + chunk_kib * 1024 * 8;
        }
    }
    cstarts.push(stream.block_starts.len());

    let mut reconstructed = Vec::with_capacity(stream.raw.len());
    let mut prev_win = [0u8; WINDOW];
    let mut cur_hist = 0usize;

    for c in 0..cstarts.len() - 1 {
        let op0 = stream.block_starts[cstarts[c]].1;
        let op1 = stream.block_starts[cstarts[c + 1] - 1].2;

        if c == 0 {
            // Chunk 0: DIRECT_C0 (1-pass u8, zero ring/tokens)
            let start_len = reconstructed.len();
            for op in &stream.ops[op0..op1] {
                match op {
                    Op::BlockStart { btype, .. } => match btype {
                        2 => stats.c0_dyn_blks += 1,
                        1 => stats.c0_fix_blks += 1,
                        _ => {}
                    },
                    Op::Lit(b) => {
                        reconstructed.push(*b);
                        stats.c0_lits += 1;
                    }
                    Op::Stored(s) => {
                        reconstructed.extend_from_slice(s);
                        stats.c0_stored += s.len();
                    }
                    Op::Match { len, dist } => {
                        let o = reconstructed.len();
                        let s0 = o - *dist as usize;
                        for i in 0..*len as usize {
                            let b = reconstructed[s0 + i];
                            reconstructed.push(b);
                        }
                        stats.c0_matches += 1;
                        stats.c0_match_bytes += *len as usize;
                    }
                    Op::BlockEnd => {}
                }
            }
            let c0_len = reconstructed.len() - start_len;
            stats.c0_bytes = c0_len;
            let copy_n = c0_len.min(WINDOW);
            prev_win[WINDOW - copy_n..WINDOW]
                .copy_from_slice(&reconstructed[reconstructed.len() - copy_n..]);
            cur_hist = copy_n;
            continue;
        }

        // Speculative chunk c >= 1
        stats.spec_chunks += 1;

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
        let mut pending_lit: u32 = 0;
        let mut cur_tok_bytes_out: usize = 0;
        let mut seen_prefix = [0u64; 4];
        let mut cur_blk_lits = [0u64; 4];
        let mut total_emitted: usize = 0;
        let mut next_probe_at: usize = cfg.probe_stride.max(WINDOW);
        let mut had_pdac = false;
        let mut had_k0 = false;

        // Palette / K=0 tail buffer (starts with leading WINDOW entries of current window!)
        let mut tail_buf: Vec<u8> = Vec::new();
        let mut palette_sym = [0u16; 256];
        let mut is_palette = [false; 256];
        let mut cur_k: usize = 0;
        let mut cur_contig_high = false;
        let mut epoch_start_in_tail: usize = WINDOW; // index in tail_buf where current epoch begins
        let mut last_compact_o: usize = WINDOW;
        let mut last_remap_o: usize = 0;

        let mut segments: Vec<Segment> = Vec::new();
        let mut chunk_tok_bytes = 0usize;
        let mut chunk_tail_bytes = 0usize;
        let mut is_after_bailout = false;

        // Helper closure to close a palette/K0 epoch in tail_buf up to `end_idx`
        let close_palette_epoch =
            |tail_buf: &[u8],
             epoch_start: &mut usize,
             end_idx: usize,
             pal_sym: &[u16; 256],
             k: usize,
             contig_high: bool,
             segments: &mut Vec<Segment>,
             stats: &mut PdacStats,
             chunk_tail_bytes: &mut usize| {
                if end_idx > *epoch_start {
                    let slice = tail_buf[*epoch_start..end_idx].to_vec();
                    let n = slice.len();
                    *chunk_tail_bytes += n;
                    stats.epochs_total += 1;
                    match k {
                        0 => stats.pal_bytes_k0 += n,
                        1..=8 => stats.pal_bytes_k1_8 += n,
                        9..=16 => stats.pal_bytes_k9_16 += n,
                        _ => stats.pal_bytes_k17_128 += n,
                    }
                    if k > 0 {
                        if contig_high {
                            stats.pal_bytes_contig_high += n;
                            // Count 32-byte clean (marker-free) blocks!
                            for ch in slice.chunks_exact(32) {
                                stats.skip32_total_blocks += 1;
                                let mut or_b = 0u8;
                                for &x in ch {
                                    or_b |= x;
                                }
                                if or_b & 0x80 == 0 {
                                    stats.skip32_clean_blocks += 1;
                                }
                            }
                        } else {
                            stats.pal_bytes_non_contig += n;
                        }
                    }
                    segments.push(Segment::Palette {
                        buf: slice,
                        palette_sym: *pal_sym,
                        k,
                        _contiguous_high: contig_high,
                    });
                    *epoch_start = end_idx;
                }
            };

        for op in &stream.ops[op0..op1] {
            match op {
                Op::BlockStart { btype, lit_present } => {
                    cur_blk_lits = *lit_present;
                    bitset_or(&mut seen_prefix, lit_present);
                    match mode {
                        Mode::Tokens => match btype {
                            2 => stats.tok_dyn_blks += 1,
                            1 => stats.tok_fix_blks += 1,
                            _ => {}
                        },
                        Mode::Palette => match btype {
                            2 => stats.pdac_dyn_blks += 1,
                            1 => stats.pdac_fix_blks += 1,
                            _ => {}
                        },
                        Mode::ExtinctK0 => match btype {
                            2 => stats.k0_dyn_blks += 1,
                            1 => stats.k0_fix_blks += 1,
                            _ => {}
                        },
                    }
                }
                Op::Lit(b) => {
                    let b = *b;
                    match mode {
                        Mode::Tokens => {
                            if ring.len() >= REWIND_AT_192K {
                                let o = ring.len();
                                ring.copy_within(o - WINDOW..o, 0);
                                ring.truncate(WINDOW);
                                stats.tok_rewinds += 1;
                            }
                            ring.push(b as u16);
                            cur_lits.push(b);
                            pending_lit += 1;
                            cur_tok_bytes_out += 1;
                            total_emitted += 1;
                            stats.tok_lits += 1;
                        }
                        Mode::ExtinctK0 => {
                            tail_buf.push(b);
                            total_emitted += 1;
                            stats.k0_lits += 1;
                        }
                        Mode::Palette => {
                            if !is_palette[b as usize] {
                                tail_buf.push(b);
                                total_emitted += 1;
                                stats.pdac_lits += 1;
                            } else {
                                // COLLISION TRAPPED BY HUFFMAN `EXC | PAL_COLL`!
                                stats.pal_collisions += 1;
                                let o = tail_buf.len();
                                // Scan live 32 KiB window [o - WINDOW .. o)
                                let mut used_in_win = [0u64; 4];
                                for &x in &tail_buf[o - WINDOW..o] {
                                    bitset_set(&mut used_in_win, x);
                                }
                                // Check how many palette codes are still live in W_o
                                let mut live_p_cnt = 0usize;
                                let b_is_live = bitset_get(&used_in_win, b);
                                for code in 0..256 {
                                    if is_palette[code] && bitset_get(&used_in_win, code as u8) {
                                        live_p_cnt += 1;
                                    }
                                }
                                if live_p_cnt == 0 {
                                    // ALL palette markers died! Instant promotion to K = 0!
                                    stats.coll_dead_all_to_k0 += 1;
                                    close_palette_epoch(
                                        &tail_buf,
                                        &mut epoch_start_in_tail,
                                        o,
                                        &palette_sym,
                                        cur_k,
                                        cur_contig_high,
                                        &mut segments,
                                        &mut stats,
                                        &mut chunk_tail_bytes,
                                    );
                                    for x in 0..256 {
                                        palette_sym[x] = x as u16;
                                        is_palette[x] = false;
                                    }
                                    cur_k = 0;
                                    cur_contig_high = false;
                                    mode = Mode::ExtinctK0;
                                    had_k0 = true;
                                    stats.lit_table_patches += 1;
                                    tail_buf.push(b);
                                    total_emitted += 1;
                                    stats.k0_lits += 1;
                                } else if !b_is_live {
                                    // `b` is dead in W_o! Reclaim `b` (and any other dead codes) with ZERO window mutation!
                                    stats.coll_dead_b_reclaim += 1;
                                    close_palette_epoch(
                                        &tail_buf,
                                        &mut epoch_start_in_tail,
                                        o,
                                        &palette_sym,
                                        cur_k,
                                        cur_contig_high,
                                        &mut segments,
                                        &mut stats,
                                        &mut chunk_tail_bytes,
                                    );
                                    for code in 0..256 {
                                        if is_palette[code] && !bitset_get(&used_in_win, code as u8) {
                                            is_palette[code] = false;
                                            palette_sym[code] = code as u16;
                                        }
                                    }
                                    cur_k = live_p_cnt;
                                    cur_contig_high = cur_k <= 128
                                        && (0..256).all(|c| {
                                            is_palette[c] == (c >= 0x80 && c < 0x80 + cur_k)
                                        });
                                    stats.lit_table_patches += 1;
                                    tail_buf.push(b);
                                    total_emitted += 1;
                                    stats.pdac_lits += 1;
                                } else {
                                    // `b` IS live in W_o. Can we remap `b -> u` in [o - WINDOW .. o)?
                                    // Requires o - WINDOW >= epoch_start_in_tail, thrash guard (o - last_remap_o >= WINDOW),
                                    // AND a free byte u not in used_in_win & not in palette!
                                    let mut free_u = None;
                                    if o - WINDOW >= epoch_start_in_tail && o.saturating_sub(last_remap_o) >= WINDOW {
                                        // Prefer unseen/not-in-blk free byte first
                                        for pass in 0..2 {
                                            for cand in (128u16..256).chain(0u16..128) {
                                                let cu = cand as u8;
                                                if !is_palette[cu as usize]
                                                    && !bitset_get(&used_in_win, cu)
                                                    && (pass == 1 || !bitset_get(&cur_blk_lits, cu))
                                                {
                                                    free_u = Some(cu);
                                                    break;
                                                }
                                            }
                                            if free_u.is_some() {
                                                break;
                                            }
                                        }
                                    }
                                    if let Some(u) = free_u {
                                        stats.coll_live_remap_32k += 1;
                                        last_remap_o = o;
                                        // Close old epoch strictly BEFORE the remapped window [o - WINDOW .. o)!
                                        close_palette_epoch(
                                            &tail_buf,
                                            &mut epoch_start_in_tail,
                                            o - WINDOW,
                                            &palette_sym,
                                            cur_k,
                                            cur_contig_high,
                                            &mut segments,
                                            &mut stats,
                                            &mut chunk_tail_bytes,
                                        );
                                        // Rewrite b -> u in [o - WINDOW .. o)
                                        for x in &mut tail_buf[o - WINDOW..o] {
                                            if *x == b {
                                                *x = u;
                                            }
                                        }
                                        let w_sym = palette_sym[b as usize];
                                        palette_sym[b as usize] = b as u16;
                                        is_palette[b as usize] = false;
                                        palette_sym[u as usize] = w_sym;
                                        is_palette[u as usize] = true;
                                        cur_contig_high = cur_k <= 128
                                            && (0..256).all(|c| {
                                                is_palette[c] == (c >= 0x80 && c < 0x80 + cur_k)
                                            });
                                        stats.lit_table_patches += 1;
                                        tail_buf.push(b);
                                        total_emitted += 1;
                                        stats.pdac_lits += 1;
                                    } else {
                                        // Clean bailout back to u16 RingLinear + TokenStream!
                                        stats.coll_bailout_to_tok += 1;
                                        close_palette_epoch(
                                            &tail_buf,
                                            &mut epoch_start_in_tail,
                                            o,
                                            &palette_sym,
                                            cur_k,
                                            cur_contig_high,
                                            &mut segments,
                                            &mut stats,
                                            &mut chunk_tail_bytes,
                                        );
                                        // Lift tail_buf[o - WINDOW .. o) back into ring
                                        ring.clear();
                                        for &x in &tail_buf[o - WINDOW..o] {
                                            ring.push(palette_sym[x as usize]);
                                        }
                                        cur_lits.clear();
                                        cur_cmds.clear();
                                        pending_lit = 0;
                                        cur_tok_bytes_out = 0;
                                        mode = Mode::Tokens;
                                        is_after_bailout = true;
                                        next_probe_at = total_emitted + cfg.probe_stride;
                                        stats.lit_table_patches += 1;
                                        // Emit b in Token mode
                                        ring.push(b as u16);
                                        cur_lits.push(b);
                                        pending_lit += 1;
                                        cur_tok_bytes_out += 1;
                                        total_emitted += 1;
                                        stats.tok_lits += 1;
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
                    if src.len() >= WINDOW && mode != Mode::ExtinctK0 {
                        // O(1) instant extinction!
                        match mode {
                            Mode::Tokens => {
                                finalize_tok_lits(&mut cur_cmds, &mut pending_lit);
                                chunk_tok_bytes += cur_lits.len() + cur_cmds.len() * 4;
                                if is_after_bailout {
                                    stats.tok_bailout_bytes += cur_tok_bytes_out;
                                } else {
                                    stats.tok_prefix_bytes += cur_tok_bytes_out;
                                }
                                segments.push(Segment::Tokens {
                                    lits: std::mem::take(&mut cur_lits),
                                    cmds: std::mem::take(&mut cur_cmds),
                                    out_len: cur_tok_bytes_out,
                                });
                                cur_tok_bytes_out = 0;
                                tail_buf.clear();
                                tail_buf.resize(WINDOW, 0);
                                epoch_start_in_tail = WINDOW;
                            }
                            Mode::Palette => {
                                let o = tail_buf.len();
                                close_palette_epoch(
                                    &tail_buf,
                                    &mut epoch_start_in_tail,
                                    o,
                                    &palette_sym,
                                    cur_k,
                                    cur_contig_high,
                                    &mut segments,
                                    &mut stats,
                                    &mut chunk_tail_bytes,
                                );
                            }
                            Mode::ExtinctK0 => unreachable!(),
                        }
                        for x in 0..256 {
                            palette_sym[x] = x as u16;
                            is_palette[x] = false;
                        }
                        cur_k = 0;
                        cur_contig_high = false;
                        mode = Mode::ExtinctK0;
                        had_k0 = true;
                        tail_buf.extend_from_slice(src);
                        total_emitted += src.len();
                        stats.k0_stored += src.len();
                    } else {
                        match mode {
                            Mode::Tokens => {
                                if ring.len() + src.len() > REWIND_AT_192K {
                                    let o = ring.len();
                                    ring.copy_within(o - WINDOW..o, 0);
                                    ring.truncate(WINDOW);
                                    stats.tok_rewinds += 1;
                                }
                                for &b in src {
                                    ring.push(b as u16);
                                }
                                cur_lits.extend_from_slice(src);
                                pending_lit += src.len() as u32;
                                flush_tok_lits(&mut cur_cmds, &mut pending_lit);
                                cur_tok_bytes_out += src.len();
                                total_emitted += src.len();
                                stats.tok_stored += src.len();
                            }
                            Mode::ExtinctK0 => {
                                tail_buf.extend_from_slice(src);
                                total_emitted += src.len();
                                stats.k0_stored += src.len();
                            }
                            Mode::Palette => {
                                // Check for collisions in stored block
                                let has_coll = src.iter().any(|&b| is_palette[b as usize]);
                                if !has_coll {
                                    tail_buf.extend_from_slice(src);
                                    total_emitted += src.len();
                                    stats.pdac_stored += src.len();
                                } else {
                                    // Bail out cleanly before colliding stored bytes (conservative exact)
                                    let o = tail_buf.len();
                                    stats.pal_collisions += 1;
                                    stats.coll_bailout_to_tok += 1;
                                    close_palette_epoch(
                                        &tail_buf,
                                        &mut epoch_start_in_tail,
                                        o,
                                        &palette_sym,
                                        cur_k,
                                        cur_contig_high,
                                        &mut segments,
                                        &mut stats,
                                        &mut chunk_tail_bytes,
                                    );
                                    ring.clear();
                                    for &x in &tail_buf[o - WINDOW..o] {
                                        ring.push(palette_sym[x as usize]);
                                    }
                                    cur_lits.clear();
                                    cur_cmds.clear();
                                    pending_lit = 0;
                                    cur_tok_bytes_out = 0;
                                    mode = Mode::Tokens;
                                    is_after_bailout = true;
                                    next_probe_at = total_emitted + cfg.probe_stride;
                                    for &b in src {
                                        ring.push(b as u16);
                                    }
                                    cur_lits.extend_from_slice(src);
                                    pending_lit += src.len() as u32;
                                    flush_tok_lits(&mut cur_cmds, &mut pending_lit);
                                    cur_tok_bytes_out += src.len();
                                    total_emitted += src.len();
                                    stats.tok_stored += src.len();
                                }
                            }
                        }
                    }
                }
                Op::Match { len, dist } => {
                    let len = *len as usize;
                    let dist = *dist as usize;
                    match mode {
                        Mode::Tokens => {
                            if ring.len() >= REWIND_AT_192K {
                                let o = ring.len();
                                ring.copy_within(o - WINDOW..o, 0);
                                ring.truncate(WINDOW);
                                stats.tok_rewinds += 1;
                            }
                            let o = ring.len();
                            let s0 = o - dist;
                            for i in 0..len {
                                let v = ring[s0 + i];
                                ring.push(v);
                            }
                            flush_tok_lits(&mut cur_cmds, &mut pending_lit);
                            let cmd = (pending_lit << 23)
                                | (((len - 3) as u32) << 15)
                                | ((dist - 1) as u32);
                            cur_cmds.push(cmd);
                            pending_lit = 0;
                            cur_tok_bytes_out += len;
                            total_emitted += len;
                            stats.tok_matches += 1;
                            stats.tok_match_bytes += len;
                        }
                        Mode::Palette => {
                            let o = tail_buf.len();
                            let s0 = o - dist;
                            for i in 0..len {
                                let v = tail_buf[s0 + i];
                                tail_buf.push(v);
                            }
                            total_emitted += len;
                            stats.pdac_matches += 1;
                            stats.pdac_match_bytes += len;
                        }
                        Mode::ExtinctK0 => {
                            let o = tail_buf.len();
                            let s0 = o - dist;
                            for i in 0..len {
                                let v = tail_buf[s0 + i];
                                tail_buf.push(v);
                            }
                            total_emitted += len;
                            stats.k0_matches += 1;
                            stats.k0_match_bytes += len;
                        }
                    }
                }
                Op::BlockEnd => {}
            }

            // Probe for transition in Token mode when total_emitted >= next_probe_at
            if mode == Mode::Tokens && total_emitted >= next_probe_at && total_emitted >= WINDOW {
                next_probe_at = total_emitted + cfg.probe_stride;
                stats.probes_total += 1;
                let o = ring.len();
                let win = &ring[o - WINDOW..o];
                let (markers_opt, win_used) = probe_window_u16(win, cfg.k_max);
                match markers_opt {
                    None => {
                        stats.probes_early_exit += 1;
                    }
                    Some(markers) if markers.is_empty() => {
                        // K == 0 -> Exact W5 6A!
                        stats.probes_hit_k0 += 1;
                        finalize_tok_lits(&mut cur_cmds, &mut pending_lit);
                        chunk_tok_bytes += cur_lits.len() + cur_cmds.len() * 4;
                        stats.tok_cmds += cur_cmds.len();
                        if is_after_bailout {
                            stats.tok_bailout_bytes += cur_tok_bytes_out;
                        } else {
                            stats.tok_prefix_bytes += cur_tok_bytes_out;
                        }
                        segments.push(Segment::Tokens {
                            lits: std::mem::take(&mut cur_lits),
                            cmds: std::mem::take(&mut cur_cmds),
                            out_len: cur_tok_bytes_out,
                        });
                        cur_tok_bytes_out = 0;

                        tail_buf.clear();
                        tail_buf.reserve(WINDOW + 256 * 1024);
                        for &v in win {
                            tail_buf.push(v as u8);
                        }
                        epoch_start_in_tail = WINDOW;
                        for x in 0..256 {
                            palette_sym[x] = x as u16;
                            is_palette[x] = false;
                        }
                        cur_k = 0;
                        cur_contig_high = false;
                        mode = Mode::ExtinctK0;
                        had_k0 = true;
                        stats.enter_offsets.push((c, total_emitted, 0));
                    }
                    Some(markers) => {
                        let k = markers.len();
                        let free_cnt = 256 - bitset_count(&win_used);
                        if free_cnt >= k + cfg.slack {
                            if let Some((psym, is_pal, enc, contig_high)) =
                                allocate_palette(&markers, &win_used, &seen_prefix, &cur_blk_lits)
                            {
                                stats.probes_hit_pdac += 1;
                                stats.lit_table_patches += 1;
                                stats.sum_k_at_enter += k;
                                stats.max_k_at_enter = stats.max_k_at_enter.max(k);
                                stats.enter_offsets.push((c, total_emitted, k));

                                finalize_tok_lits(&mut cur_cmds, &mut pending_lit);
                                chunk_tok_bytes += cur_lits.len() + cur_cmds.len() * 4;
                                stats.tok_cmds += cur_cmds.len();
                                if is_after_bailout {
                                    stats.tok_bailout_bytes += cur_tok_bytes_out;
                                } else {
                                    stats.tok_prefix_bytes += cur_tok_bytes_out;
                                }
                                segments.push(Segment::Tokens {
                                    lits: std::mem::take(&mut cur_lits),
                                    cmds: std::mem::take(&mut cur_cmds),
                                    out_len: cur_tok_bytes_out,
                                });
                                cur_tok_bytes_out = 0;

                                // Encode 32 KiB window into tail_buf[0..WINDOW]
                                tail_buf.clear();
                                tail_buf.reserve(WINDOW + 256 * 1024);
                                for &v in win {
                                    if v & SYM_BASE == 0 {
                                        tail_buf.push(v as u8);
                                    } else {
                                        tail_buf.push(*enc.get(&(v & 0x7FFF)).unwrap());
                                    }
                                }
                                epoch_start_in_tail = WINDOW;
                                last_compact_o = WINDOW;
                                last_remap_o = 0;
                                palette_sym = psym;
                                is_palette = is_pal;
                                cur_k = k;
                                cur_contig_high = contig_high;
                                mode = Mode::Palette;
                                had_pdac = true;
                            }
                        }
                    }
                }
            }

            // Optional periodic palette re-compaction in Palette mode
            if mode == Mode::Palette {
                if let Some(cstride) = cfg.compact_stride {
                    let o = tail_buf.len();
                    if cur_k > 8
                        && o - last_compact_o >= cstride
                        && o - WINDOW >= epoch_start_in_tail
                    {
                        last_compact_o = o;
                        stats.periodic_compactions += 1;
                        let mut used_in_win = [0u64; 4];
                        for &x in &tail_buf[o - WINDOW..o] {
                            bitset_set(&mut used_in_win, x);
                        }
                        let mut live_markers = Vec::new();
                        let mut win_concrete = [0u64; 4];
                        for code in 0..256 {
                            if bitset_get(&used_in_win, code as u8) {
                                if is_palette[code] {
                                    live_markers.push(palette_sym[code] & 0x7FFF);
                                } else {
                                    bitset_set(&mut win_concrete, code as u8);
                                }
                            }
                        }
                        let new_k = live_markers.len();
                        let cur_tier = if cur_k == 0 {
                            0
                        } else if cur_k <= 8 {
                            1
                        } else if cur_k <= 16 {
                            2
                        } else {
                            3
                        };
                        let new_tier = if new_k == 0 {
                            0
                        } else if new_k <= 8 {
                            1
                        } else if new_k <= 16 {
                            2
                        } else {
                            3
                        };
                        if new_k == 0 {
                            stats.periodic_compactions_promoted += 1;
                            close_palette_epoch(
                                &tail_buf,
                                &mut epoch_start_in_tail,
                                o,
                                &palette_sym,
                                cur_k,
                                cur_contig_high,
                                &mut segments,
                                &mut stats,
                                &mut chunk_tail_bytes,
                            );
                            for x in 0..256 {
                                palette_sym[x] = x as u16;
                                is_palette[x] = false;
                            }
                            cur_k = 0;
                            cur_contig_high = false;
                            mode = Mode::ExtinctK0;
                            had_k0 = true;
                            stats.lit_table_patches += 1;
                        } else if new_tier < cur_tier {
                            if let Some((psym2, is_pal2, enc2, ch2)) = allocate_palette(
                                &live_markers,
                                &win_concrete,
                                &seen_prefix,
                                &cur_blk_lits,
                            ) {
                                stats.periodic_compactions_promoted += 1;
                                // Close previous epoch at o - WINDOW and remap window [o - WINDOW .. o)!
                                close_palette_epoch(
                                    &tail_buf,
                                    &mut epoch_start_in_tail,
                                    o - WINDOW,
                                    &palette_sym,
                                    cur_k,
                                    cur_contig_high,
                                    &mut segments,
                                    &mut stats,
                                    &mut chunk_tail_bytes,
                                );
                                // Build 256B remap old_code -> new_code
                                let mut remap = [0u8; 256];
                                for code in 0..256 {
                                    if is_palette[code] {
                                        if let Some(&nc) = enc2.get(&(palette_sym[code] & 0x7FFF)) {
                                            remap[code] = nc;
                                        }
                                    } else {
                                        remap[code] = code as u8;
                                    }
                                }
                                for x in &mut tail_buf[o - WINDOW..o] {
                                    *x = remap[*x as usize];
                                }
                                palette_sym = psym2;
                                is_palette = is_pal2;
                                cur_k = new_k;
                                cur_contig_high = ch2;
                                stats.lit_table_patches += 1;
                            }
                        }
                    }
                }
            }
        }

        // Finalize chunk at end of Pass 1 and extract Phi_k!
        let mut phi = [0u16; WINDOW];
        match mode {
            Mode::Tokens => {
                finalize_tok_lits(&mut cur_cmds, &mut pending_lit);
                chunk_tok_bytes += cur_lits.len() + cur_cmds.len() * 4;
                stats.tok_cmds += cur_cmds.len();
                if is_after_bailout {
                    stats.tok_bailout_bytes += cur_tok_bytes_out;
                } else {
                    stats.tok_prefix_bytes += cur_tok_bytes_out;
                }
                segments.push(Segment::Tokens {
                    lits: std::mem::take(&mut cur_lits),
                    cmds: std::mem::take(&mut cur_cmds),
                    out_len: cur_tok_bytes_out,
                });
                let o = ring.len();
                phi.copy_from_slice(&ring[o - WINDOW..o]);
            }
            Mode::Palette | Mode::ExtinctK0 => {
                let o = tail_buf.len();
                close_palette_epoch(
                    &tail_buf,
                    &mut epoch_start_in_tail,
                    o,
                    &palette_sym,
                    cur_k,
                    cur_contig_high,
                    &mut segments,
                    &mut stats,
                    &mut chunk_tail_bytes,
                );
                stats.phi_extracts_from_u8 += 1;
                for (j, &x) in tail_buf[o - WINDOW..o].iter().enumerate() {
                    phi[j] = palette_sym[x as usize];
                }
            }
        }

        if had_pdac && had_k0 {
            stats.chunks_pdac_then_6a += 1;
        } else if had_pdac {
            stats.chunks_pdac += 1;
        } else if had_k0 {
            stats.chunks_direct_6a += 1;
        } else {
            stats.chunks_stay_tok += 1;
        }

        stats.spec_bytes += total_emitted;
        stats.peak_tok_bytes_chunk = stats.peak_tok_bytes_chunk.max(chunk_tok_bytes);
        stats.peak_tail_bytes_chunk = stats.peak_tail_bytes_chunk.max(chunk_tail_bytes);
        stats.sum_tok_bytes += chunk_tok_bytes;
        stats.sum_tail_bytes += chunk_tail_bytes;

        // ===== PASS 2: Resolve segments against `prev_win` & verify byte-exact! =====
        let chunk_out_start = reconstructed.len();
        let mut seg_win = prev_win;
        let mut seg_hist = cur_hist;
        let mut counted_keff = false;

        for seg in &segments {
            match seg {
                Segment::Tokens { lits, cmds, out_len } => {
                    let b0 = reconstructed.len();
                    replay_tokens_segment(lits, cmds, &seg_win, seg_hist, &mut reconstructed)
                        .expect("Pass 2 token replay failed on valid stream");
                    assert_eq!(reconstructed.len() - b0, *out_len);
                    let got = reconstructed.len() - b0;
                    if got >= WINDOW {
                        seg_win.copy_from_slice(&reconstructed[reconstructed.len() - WINDOW..]);
                    } else if got > 0 {
                        seg_win.copy_within(got..WINDOW, 0);
                        seg_win[WINDOW - got..WINDOW]
                            .copy_from_slice(&reconstructed[reconstructed.len() - got..]);
                    }
                    seg_hist = (seg_hist + got).min(WINDOW);
                }
                Segment::Palette {
                    buf,
                    palette_sym,
                    k,
                    ..
                } => {
                    // Build 256B xlate from chunk-start `prev_win` (NOT seg_win! Markers reference chunk's W_in!)
                    let mut xlate = [0u8; 256];
                    let mut distinct_vals = [0u64; 4];
                    for c_idx in 0..256 {
                        let s = palette_sym[c_idx];
                        if s & SYM_BASE == 0 {
                            xlate[c_idx] = s as u8;
                        } else {
                            let w = (s & 0x7FFF) as usize;
                            assert!(
                                w >= WINDOW - cur_hist,
                                "PDAC short_history violation: w={} < WINDOW - cur_hist={}",
                                w,
                                WINDOW - cur_hist
                            );
                            let val = prev_win[w];
                            xlate[c_idx] = val;
                            bitset_set(&mut distinct_vals, val);
                        }
                    }
                    if *k > 0 && !counted_keff {
                        stats.sum_k_eff_resolved += bitset_count(&distinct_vals);
                        counted_keff = true;
                    }
                    let b0 = reconstructed.len();
                    if *k == 0 {
                        reconstructed.extend_from_slice(buf);
                    } else {
                        reconstructed.reserve(buf.len());
                        for &x in buf {
                            reconstructed.push(xlate[x as usize]);
                        }
                    }
                    let got = reconstructed.len() - b0;
                    if got >= WINDOW {
                        seg_win.copy_from_slice(&reconstructed[reconstructed.len() - WINDOW..]);
                    } else if got > 0 {
                        seg_win.copy_within(got..WINDOW, 0);
                        seg_win[WINDOW - got..WINDOW]
                            .copy_from_slice(&reconstructed[reconstructed.len() - got..]);
                    }
                    seg_hist = (seg_hist + got).min(WINDOW);
                }
            }
        }

        // Verify chunk output matches ground-truth slice AND Phi_k resolves to exact next window!
        let chunk_got = &reconstructed[chunk_out_start..];
        assert_eq!(chunk_got.len(), total_emitted);
        assert_eq!(
            chunk_got,
            &stream.raw[chunk_out_start..chunk_out_start + total_emitted],
            "BYTE MISMATCH in chunk {}!",
            c
        );

        let mut next_win = [0u8; WINDOW];
        for j in 0..WINDOW {
            let s = phi[j];
            if s & SYM_BASE == 0 {
                next_win[j] = s as u8;
            } else {
                let w = (s & 0x7FFF) as usize;
                next_win[j] = if w >= WINDOW - cur_hist { prev_win[w] } else { 0 };
            }
        }
        cur_hist = (cur_hist + total_emitted).min(WINDOW);
        // Verify Phi_k-resolved window matches exact concrete window of stream.raw!
        let check_n = cur_hist.min(WINDOW);
        let end_off = chunk_out_start + total_emitted;
        assert_eq!(
            &next_win[WINDOW - check_n..WINDOW],
            &stream.raw[end_off - check_n..end_off],
            "PHI_K WINDOW MISMATCH in chunk {}!",
            c
        );
        prev_win = next_win;
    }

    assert_eq!(reconstructed.len(), stream.raw.len());
    assert_eq!(crc32fast::hash(&reconstructed), crc32fast::hash(&stream.raw));
    stats
}

/// Measure window-local unused byte counts |U_free(W_o)| alongside |activeDom(W_o)| at checkpoints!
fn window_free_census(name: &str, stream: &ParsedStream, chunk_kib: usize) {
    let mut cstarts = vec![0usize];
    let mut tgt = stream.body_start * 8 + chunk_kib * 1024 * 8;
    for (bi, &(bp, _, _)) in stream.block_starts.iter().enumerate().skip(1) {
        if bp >= tgt {
            cstarts.push(bi);
            tgt = bp + chunk_kib * 1024 * 8;
        }
    }
    cstarts.push(stream.block_starts.len());
    let cps = [32768usize, 65536, 98304, 131072, 196608, 262144, 393216, 524288];
    println!(
        "=== WINDOW_FREE_CENSUS {} (chunk={}K, spec_chunks={}) ===",
        name,
        chunk_kib,
        cstarts.len().saturating_sub(2)
    );
    for c in 1..cstarts.len() - 1 {
        let op0 = stream.block_starts[cstarts[c]].1;
        let op1 = stream.block_starts[cstarts[c + 1] - 1].2;
        let mut syms: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
        let mut next_cp = 0usize;
        let mut parts = Vec::new();
        for op in &stream.ops[op0..op1] {
            match op {
                Op::Lit(b) => syms.push(*b as u16),
                Op::Stored(s) => {
                    for &b in s {
                        syms.push(b as u16);
                    }
                }
                Op::Match { len, dist } => {
                    let o = syms.len();
                    let s0 = o - *dist as usize;
                    for i in 0..*len as usize {
                        let v = syms[s0 + i];
                        syms.push(v);
                    }
                }
                _ => {}
            }
            let loc = syms.len() - WINDOW;
            while next_cp < cps.len() && loc >= cps[next_cp] {
                let win = &syms[syms.len() - WINDOW..];
                let mut seen_m = vec![false; WINDOW];
                let mut uniq = 0usize;
                let mut used_b = [0u64; 4];
                for &v in win {
                    if v & SYM_BASE != 0 {
                        let id = (v & 0x7FFF) as usize;
                        if !seen_m[id] {
                            seen_m[id] = true;
                            uniq += 1;
                        }
                    } else {
                        bitset_set(&mut used_b, v as u8);
                    }
                }
                let ufree = 256 - bitset_count(&used_b);
                parts.push(format!("@{}K:K={}/F={}", cps[next_cp] / 1024, uniq, ufree));
                next_cp += 1;
            }
        }
        println!(
            "  c#{} ({:.2}M): {}",
            c,
            (syms.len() - WINDOW) as f64 / 1048576.0,
            parts.join(" ")
        );
    }
}

fn main() {
    let corpora_dir = Path::new("/home/antigravity/upigz-perf-corpora");
    let mut parsed: Vec<(String, ParsedStream)> = Vec::new();

    for &fname in CAL_ALLOWLIST {
        let p = corpora_dir.join(fname);
        let data = fs::read(&p).unwrap_or_else(|e| panic!("failed reading {}: {}", p.display(), e));
        let st = parse_stream(&data).unwrap_or_else(|e| panic!("parse {} failed: {}", fname, e));
        parsed.push((fname.to_string(), st));
    }

    // 1. Window-local free byte census on all 5 calibration corpora
    let census_chunks: &[(&str, usize)] = &[
        ("cg_wd-16.json.gz", 256),
        ("cg_wd-16.json.gz", 1024),
        ("cg_source-8.tar.gz", 256),
        ("cg_source-8.tar.gz", 512),
        ("cg_binary-8.tar.gz", 256),
        ("cg_binary-8.tar.gz", 512),
        ("source-small.tar.gz", 64),
        ("cal_wd-2.json.gz", 64),
    ];
    for &(fname, ck) in census_chunks {
        let (_, st) = parsed.iter().find(|(n, _)| n == fname).unwrap();
        window_free_census(fname, st, ck);
    }

    // 2. Full PDAC exact operation enumeration + byte-exact verification across configs
    let configs: &[(&str, PdacConfig)] = &[
        (
            "pdac_k128_s16_p64k_nocomp",
            PdacConfig {
                k_max: 128,
                slack: 16,
                probe_stride: 65536,
                compact_stride: None,
            },
        ),
        (
            "pdac_k128_s16_p32k_comp256k",
            PdacConfig {
                k_max: 128,
                slack: 16,
                probe_stride: 32768,
                compact_stride: Some(262_144),
            },
        ),
        (
            "pdac_k64_s16_p32k_comp256k",
            PdacConfig {
                k_max: 64,
                slack: 16,
                probe_stride: 32768,
                compact_stride: Some(262_144),
            },
        ),
        (
            "pdac_k16_s16_p32k_nocomp",
            PdacConfig {
                k_max: 16,
                slack: 16,
                probe_stride: 32768,
                compact_stride: None,
            },
        ),
        (
            "baseline_6a_k0_p64k",
            PdacConfig {
                k_max: 0,
                slack: 0,
                probe_stride: 65536,
                compact_stride: None,
            },
        ),
    ];

    // Standard CFAR v2 chunk sizes (128K, 256K, 512K, 1024K) + 64K for small corpora
    let eval_grid: &[(&str, &[usize])] = &[
        ("cg_wd-16.json.gz", &[128, 256, 512, 1024]),
        ("cg_source-8.tar.gz", &[128, 256, 512, 1024]),
        ("cg_binary-8.tar.gz", &[128, 256, 512, 1024]),
        ("source-small.tar.gz", &[64, 128]),
        ("cal_wd-2.json.gz", &[64, 128]),
    ];

    let mut json_rows = Vec::new();
    println!("\n=== FULL PDAC CALIBRATION ENUMERATION (ALL BYTE-EXACT + CRC-32 VERIFIED) ===");

    for (cfg_name, cfg) in configs {
        println!("\n--- CONFIG: {} ---", cfg_name);
        for &(fname, cks) in eval_grid {
            let (_, st) = parsed.iter().find(|(n, _)| n == fname).unwrap();
            for &ck in cks {
                let s = simulate_pdac(st, ck, *cfg);
                let sb = s.spec_bytes.max(1) as f64;
                let pal_tot = s.pal_bytes_k1_8 + s.pal_bytes_k9_16 + s.pal_bytes_k17_128;
                let direct_pct = 100.0 * (pal_tot + s.pal_bytes_k0) as f64 / sb;
                let k0_pct = 100.0 * s.pal_bytes_k0 as f64 / sb;
                let k8_pct = 100.0 * s.pal_bytes_k1_8 as f64 / sb;
                let k16_pct = 100.0 * s.pal_bytes_k9_16 as f64 / sb;
                let k128_pct = 100.0 * s.pal_bytes_k17_128 as f64 / sb;
                println!(
                    "  {:18} ck={:4}K | sc={:2} | dir={:5.1}% (K0={:4.1} K1..8={:4.1} K9..16={:4.1} K17..128={:4.1}) | coll={:2} remap={:2} bail={:2} comp={:2}/{:2} | tok={:.3}B/B rewinds={}",
                    fname,
                    ck,
                    s.spec_chunks,
                    direct_pct,
                    k0_pct,
                    k8_pct,
                    k16_pct,
                    k128_pct,
                    s.pal_collisions,
                    s.coll_live_remap_32k,
                    s.coll_bailout_to_tok,
                    s.periodic_compactions_promoted,
                    s.periodic_compactions,
                    s.sum_tok_bytes as f64 / sb,
                    s.tok_rewinds
                );

                // Format JSON row
                let row = format!(
                    concat!(
                        "  {{\n",
                        "    \"config\": \"{}\", \"corpus\": \"{}\", \"chunk_kib\": {},\n",
                        "    \"total_raw\": {}, \"c0_bytes\": {}, \"spec_chunks\": {}, \"spec_bytes\": {},\n",
                        "    \"chunks_direct_6a\": {}, \"chunks_pdac\": {}, \"chunks_pdac_then_6a\": {}, \"chunks_stay_tok\": {},\n",
                        "    \"tok_prefix_bytes\": {}, \"tok_bailout_bytes\": {},\n",
                        "    \"pal_bytes_k0\": {}, \"pal_bytes_k1_8\": {}, \"pal_bytes_k9_16\": {}, \"pal_bytes_k17_128\": {},\n",
                        "    \"pal_bytes_contig_high\": {}, \"pal_bytes_non_contig\": {},\n",
                        "    \"c0_lits\": {}, \"c0_matches\": {}, \"c0_match_bytes\": {}, \"c0_stored\": {}, \"c0_dyn_blks\": {}, \"c0_fix_blks\": {},\n",
                        "    \"tok_lits\": {}, \"tok_matches\": {}, \"tok_match_bytes\": {}, \"tok_stored\": {}, \"tok_cmds\": {}, \"tok_rewinds\": {}, \"tok_dyn_blks\": {}, \"tok_fix_blks\": {},\n",
                        "    \"pdac_lits\": {}, \"pdac_matches\": {}, \"pdac_match_bytes\": {}, \"pdac_stored\": {}, \"pdac_dyn_blks\": {}, \"pdac_fix_blks\": {},\n",
                        "    \"k0_lits\": {}, \"k0_matches\": {}, \"k0_match_bytes\": {}, \"k0_stored\": {}, \"k0_dyn_blks\": {}, \"k0_fix_blks\": {},\n",
                        "    \"probes_total\": {}, \"probes_early_exit\": {}, \"probes_hit_k0\": {}, \"probes_hit_pdac\": {},\n",
                        "    \"lit_table_patches\": {}, \"pal_collisions\": {}, \"coll_dead_all_to_k0\": {}, \"coll_dead_b_reclaim\": {}, \"coll_live_remap_32k\": {}, \"coll_bailout_to_tok\": {},\n",
                        "    \"periodic_compactions\": {}, \"periodic_compactions_promoted\": {}, \"phi_extracts_from_u8\": {}, \"epochs_total\": {},\n",
                        "    \"skip32_total_blocks\": {}, \"skip32_clean_blocks\": {},\n",
                        "    \"sum_k_at_enter\": {}, \"max_k_at_enter\": {}, \"sum_k_eff_resolved\": {},\n",
                        "    \"peak_tok_bytes_chunk\": {}, \"peak_tail_bytes_chunk\": {}, \"sum_tok_bytes\": {}, \"sum_tail_bytes\": {}\n",
                        "  }}"
                    ),
                    cfg_name, fname, ck,
                    s.total_raw, s.c0_bytes, s.spec_chunks, s.spec_bytes,
                    s.chunks_direct_6a, s.chunks_pdac, s.chunks_pdac_then_6a, s.chunks_stay_tok,
                    s.tok_prefix_bytes, s.tok_bailout_bytes,
                    s.pal_bytes_k0, s.pal_bytes_k1_8, s.pal_bytes_k9_16, s.pal_bytes_k17_128,
                    s.pal_bytes_contig_high, s.pal_bytes_non_contig,
                    s.c0_lits, s.c0_matches, s.c0_match_bytes, s.c0_stored, s.c0_dyn_blks, s.c0_fix_blks,
                    s.tok_lits, s.tok_matches, s.tok_match_bytes, s.tok_stored, s.tok_cmds, s.tok_rewinds, s.tok_dyn_blks, s.tok_fix_blks,
                    s.pdac_lits, s.pdac_matches, s.pdac_match_bytes, s.pdac_stored, s.pdac_dyn_blks, s.pdac_fix_blks,
                    s.k0_lits, s.k0_matches, s.k0_match_bytes, s.k0_stored, s.k0_dyn_blks, s.k0_fix_blks,
                    s.probes_total, s.probes_early_exit, s.probes_hit_k0, s.probes_hit_pdac,
                    s.lit_table_patches, s.pal_collisions, s.coll_dead_all_to_k0, s.coll_dead_b_reclaim, s.coll_live_remap_32k, s.coll_bailout_to_tok,
                    s.periodic_compactions, s.periodic_compactions_promoted, s.phi_extracts_from_u8, s.epochs_total,
                    s.skip32_total_blocks, s.skip32_clean_blocks,
                    s.sum_k_at_enter, s.max_k_at_enter, s.sum_k_eff_resolved,
                    s.peak_tok_bytes_chunk, s.peak_tail_bytes_chunk, s.sum_tok_bytes, s.sum_tail_bytes,
                );
                json_rows.push(row);
            }
        }
    }

    run_adversarial_edge_tests();

    let out_json = format!("[\n{}\n]\n", json_rows.join(",\n"));
    let out_path = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv1_palette_u8/calibration_enum.json";
    fs::write(out_path, out_json).unwrap();
    println!("\nWrote exact calibration enumeration JSON to {}", out_path);
}

/// Synthetic edge-case verification for PDAC formal invariants:
/// (1) Short history (`o_k = 500 < 32768`) valid & malformed (`dist = o_k + pos + 1`);
/// (2) Short chunk (`out_len = 4096 < 32768`);
/// (3) Overlapping copies (`dist = 1`, `dist = 3 < len = 40`) in Palette Mode;
/// (4) Stored block `< 32 KiB` colliding & `>= 32 KiB` instant K=0 extinction;
/// (5) Rapid collisions within `< 32 KiB` triggering remap -> bailout -> re-entry.
fn run_adversarial_edge_tests() {
    // Test 1: Short history o_k = 500, malformed reference dist = 501 at pos = 0
    // Prefix replay MUST reject even if later bytes collapse to K = 1!
    {
        let mut lits = Vec::new();
        let mut cmds = Vec::new();
        // Reference dist = 501 at pos = 0 with hist_len = 500
        cmds.push((0u32 << 23) | ((3 - 3) << 15) | (501 - 1));
        let win = [b'X'; WINDOW];
        let mut out = Vec::new();
        let res = replay_tokens_segment(&lits, &cmds, &win, 500, &mut out);
        assert!(res.is_err(), "short_history malformed dist=501 > 500 must fail!");
        // Valid dist = 500 succeeds
        cmds[0] = (0u32 << 23) | ((3 - 3) << 15) | (500 - 1);
        out.clear();
        let res_ok = replay_tokens_segment(&lits, &cmds, &win, 500, &mut out);
        assert!(res_ok.is_ok() && out == b"XXX");
        lits.clear();
    }

    // Test 2..5: Synthetic multi-edge-case chunk with overlapping copies, live collision remap,
    // repeated collision bailout (< 32 KiB), re-entry, and >= 32 KiB stored extinction!
    {
        let mut raw_c0 = vec![b'A'; 500]; // short history o_k = 500!
        for i in 0..500 {
            raw_c0[i] = b'a' + (i % 26) as u8;
        }
        // Build Chunk 1 ops:
        // - 0..32768: reference slot WINDOW-10 (valid, dist = 10 at pos 0 -> 10 <= 500!) repeated + ASCII literals -> K = 1 surviving marker!
        let mut ops: Vec<Op> = Vec::new();
        // Chunk 0 stored block (500 bytes)
        ops.push(Op::BlockStart { btype: 0, lit_present: [0; 4] });
        ops.push(Op::Stored(raw_c0.clone()));
        ops.push(Op::BlockEnd);
        let c1_op0 = ops.len();
        // Chunk 1 dynamic block
        ops.push(Op::BlockStart { btype: 2, lit_present: [0; 4] });
        // Reference 4 bytes from dist=10 (valid since hist=500), then 40000 ASCII 'z' interspersed with copies of that marker
        ops.push(Op::Match { len: 4, dist: 10 });
        for _ in 0..170 {
            for _ in 0..200 {
                ops.push(Op::Lit(b'z'));
            }
            // Copy marker from 204 bytes back (keeps K <= 4 markers alive past 32 KiB!)
            ops.push(Op::Match { len: 4, dist: 204 });
        }
        // Now total_emitted = 4 + 170*204 = 34684 > 32768 -> PDAC enters with K=4, codes 0x80..0x83!
        // Emit overlapping copies inside Palette Mode: dist=1 (len=30) and dist=3 (len=37) copying markers!
        ops.push(Op::Match { len: 4, dist: 4 }); // copies all 4 markers (0x80..0x83)
        ops.push(Op::Match { len: 30, dist: 1 });
        ops.push(Op::Match { len: 37, dist: 3 });
        // Now push 4 markers again from just before the overlap (dist = 37+30+4 = 71)
        ops.push(Op::Match { len: 4, dist: 71 });
        // Advance > 32 KiB keeping all 4 markers (0x80..0x83) alive every 194 bytes!
        for _ in 0..200 {
            for _ in 0..190 {
                ops.push(Op::Lit(b'y'));
            }
            ops.push(Op::Match { len: 4, dist: 194 });
        }
        // Trigger LIVE collision on 0x80 (remaps 0x80 -> free byte!), then IMMEDIATELY trigger a second
        // LIVE collision on 0x81 within < 32 KiB (hits thrash guard -> clean bailout to TokenStream!)
        ops.push(Op::Lit(0x80));
        ops.push(Op::Lit(0x81));
        // Emit 40 KiB of ASCII keeping markers alive (dist = 204 after 200 'q' + 2 colliding bytes -> copy from 206 first)
        for _ in 0..200 {
            ops.push(Op::Lit(b'q'));
        }
        ops.push(Op::Match { len: 4, dist: 206 });
        for _ in 0..210 {
            for _ in 0..200 {
                ops.push(Op::Lit(b'q'));
            }
            ops.push(Op::Match { len: 4, dist: 204 });
        }
        // Emit stored block >= 32 KiB -> instant K=0 extinction!
        ops.push(Op::BlockEnd);
        ops.push(Op::BlockStart { btype: 0, lit_present: [0; 4] });
        ops.push(Op::Stored(vec![0xFFu8; 33_000]));
        ops.push(Op::BlockEnd);

        // Compute exact sequential ground truth
        let mut raw = Vec::new();
        for op in &ops {
            match op {
                Op::Lit(b) => raw.push(*b),
                Op::Stored(s) => raw.extend_from_slice(s),
                Op::Match { len, dist } => {
                    let o = raw.len();
                    let s0 = o - *dist as usize;
                    for i in 0..*len as usize {
                        let b = raw[s0 + i];
                        raw.push(b);
                    }
                }
                _ => {}
            }
        }
        let synth = ParsedStream {
            ops: ops.clone(),
            block_starts: vec![(0, 0, c1_op0), (1024 * 1024, c1_op0, ops.len())],
            raw,
            body_start: 0,
            _gz_len: 1024 * 1024,
        };
        let cfg = PdacConfig {
            k_max: 128,
            slack: 16,
            probe_stride: 32768,
            compact_stride: Some(65536),
        };
        let st = simulate_pdac(&synth, 64, cfg);
        assert!(st.probes_hit_pdac >= 2, "expected PDAC entry + post-bailout re-entry, got {}", st.probes_hit_pdac);
        assert!(st.coll_live_remap_32k >= 1, "expected live 32 KiB remap on first collision, got {}", st.coll_live_remap_32k);
        assert!(st.coll_bailout_to_tok >= 1, "expected clean bailout on second collision within 32 KiB, got {}", st.coll_bailout_to_tok);
        assert!(st.pal_bytes_k0 >= 33_000, "expected >=32K stored block instant K=0 promotion, got {}", st.pal_bytes_k0);
    }
    println!("\nALL ADVERSARIAL EDGE-CASE VERIFICATIONS PASSED (short_history, malformed dist, overlap, live remap, <32K bailout, re-entry, >=32K stored K=0)!");
}
