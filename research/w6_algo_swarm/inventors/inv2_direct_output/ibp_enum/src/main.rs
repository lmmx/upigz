#![forbid(unsafe_code)]
//! Exact calibration enumeration and byte-exact verification for:
//!   Mechanism 1: IBP-Direct (In-Band Palette Direct u8 Speculative Decoding)
//!   Mechanism 2: DIOP-IBP   (Direct-Into-Output Placement for Fresh Mode)
//!
//! Strictly inspects ONLY the 5 calibration corpora in /home/antigravity/upigz-perf-corpora/.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const MAX_LIT_RUN: u32 = 510;
const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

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

#[derive(Clone)]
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
        if pos + 2 > data.len() {
            return Err("trunc");
        }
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
    if pos >= data.len() {
        return Err("trunc");
    }
    Ok(pos)
}

#[derive(Clone, Debug)]
enum Op {
    BlockStart { btype: u8, lit_mask: [u64; 4] },
    Lit(u8),
    Match { len: u16, dist: u16 },
    Stored(Vec<u8>),
    BlockEnd { bitpos_after: usize },
}

fn decode_all_blocks(
    data: &[u8],
    body_start: usize,
) -> Result<(Vec<Op>, Vec<(usize, usize, usize)>, Vec<u8>), &'static str> {
    let mut br = BitReader::new(data, body_start * 8);
    let mut ops = Vec::new();
    let mut blocks = Vec::new(); // (start_bitpos, op_start, op_end)
    let mut raw = Vec::new();

    let fixed_lit = {
        let mut l = [0u8; 288];
        for i in 0..=143 { l[i] = 8; }
        for i in 144..=255 { l[i] = 9; }
        for i in 256..=279 { l[i] = 7; }
        for i in 280..=287 { l[i] = 8; }
        HuffTable::build(&l)?
    };
    let fixed_dist = HuffTable::build(&[5u8; 32])?;

    loop {
        let blk_bp = br.bitpos;
        let op_start = ops.len();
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
                if idx + len > data.len() {
                    return Err("stored eof");
                }
                let slice = &data[idx..idx + len];
                br.bitpos += len * 8;
                raw.extend_from_slice(slice);
                ops.push(Op::BlockStart { btype: 0, lit_mask: [u64::MAX; 4] });
                ops.push(Op::Stored(slice.to_vec()));
                ops.push(Op::BlockEnd { bitpos_after: br.bitpos });
            }
            1 | 2 => {
                let (lt_owned, dt_owned);
                let mut lit_mask = [0u64; 4];
                let (lt, dt) = if btype == 1 {
                    lit_mask = [u64::MAX; 4];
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
                                let prev = *lens.last().ok_or("rle16")?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep { lens.push(prev); }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                for _ in 0..rep { lens.push(0); }
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                for _ in 0..rep { lens.push(0); }
                            }
                            _ => return Err("bad cl"),
                        }
                    }
                    for b in 0..256.min(hlit) {
                        if lens[b] > 0 {
                            lit_mask[b >> 6] |= 1u64 << (b & 63);
                        }
                    }
                    lt_owned = HuffTable::build(&lens[..hlit])?;
                    dt_owned = HuffTable::build(&lens[hlit..hlit + hdist])?;
                    (&lt_owned, &dt_owned)
                };
                ops.push(Op::BlockStart { btype, lit_mask });
                loop {
                    let sym = lt.decode(&mut br)?;
                    if sym < 256 {
                        let b = sym as u8;
                        raw.push(b);
                        ops.push(Op::Lit(b));
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let li = (sym - 257) as usize;
                        let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
                        let ds = dt.decode(&mut br)? as usize;
                        if ds >= 30 {
                            return Err("bad dist");
                        }
                        let dist = DIST_BASE[ds] as usize + br.read_bits(DIST_EXTRA[ds] as u32)? as usize;
                        if dist > raw.len() {
                            return Err("dist > raw");
                        }
                        let start = raw.len() - dist;
                        for i in 0..len {
                            let b = raw[start + i];
                            raw.push(b);
                        }
                        ops.push(Op::Match { len: len as u16, dist: dist as u16 });
                    } else {
                        return Err("bad litlen");
                    }
                }
                ops.push(Op::BlockEnd { bitpos_after: br.bitpos });
            }
            _ => return Err("btype 3"),
        }
        blocks.push((blk_bp, op_start, ops.len()));
        if bfinal != 0 {
            break;
        }
    }
    Ok((ops, blocks, raw))
}

#[inline]
fn mask_has(m: &[u64; 4], b: u8) -> bool {
    (m[(b >> 6) as usize] & (1u64 << (b & 63))) != 0
}

#[inline]
fn mask_set(m: &mut [u64; 4], b: u8) {
    m[(b >> 6) as usize] |= 1u64 << (b & 63);
}

#[inline]
fn mask_clear(m: &mut [u64; 4], b: u8) {
    m[(b >> 6) as usize] &= !(1u64 << (b & 63));
}

#[inline]
fn mask_count(m: &[u64; 4]) -> usize {
    (m[0].count_ones() + m[1].count_ones() + m[2].count_ones() + m[3].count_ones()) as usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaletteTier {
    Extinct,       // 0 aliases (Phase C: 0 Pass-2 work)
    HiBit8,        // aliases in 0x80..0x87, all concrete < 0x80 (0.5625 Ir/B)
    HiBit16,       // aliases in 0x80..0x8F, all concrete < 0x80 (1.0000 Ir/B)
    HiBit32,       // aliases in 0x80..0x9F, all concrete < 0x80
    HiBit64,       // aliases in 0x80..0xBF, all concrete < 0x80
    HiBit128,      // aliases in 0x80..0xFF, all concrete < 0x80
    General256,    // arbitrary alias subset in 0..=255 (3.1875 Ir/B)
}

#[derive(Clone)]
struct IbpPalette {
    /// M[v]: v (0..=255) for concrete byte, or SYM_BASE | w for marker ref(w)
    map: [u16; 256],
    alias_mask: [u64; 4],
    num_aliases: usize,
    high_bit_clean: bool, // true iff all concrete bytes in segment < 0x80 and aliases == 0x80..0x80+num_aliases
    tier: PaletteTier,
}

impl IbpPalette {
    fn tier_for(num_aliases: usize, high_bit_clean: bool) -> PaletteTier {
        if num_aliases == 0 {
            PaletteTier::Extinct
        } else if high_bit_clean && num_aliases <= 8 {
            PaletteTier::HiBit8
        } else if high_bit_clean && num_aliases <= 16 {
            PaletteTier::HiBit16
        } else if high_bit_clean && num_aliases <= 32 {
            PaletteTier::HiBit32
        } else if high_bit_clean && num_aliases <= 64 {
            PaletteTier::HiBit64
        } else if high_bit_clean && num_aliases <= 128 {
            PaletteTier::HiBit128
        } else {
            PaletteTier::General256
        }
    }

    fn build_from_window(
        win: &[u16],
        block_lit_mask: &[u64; 4],
        max_palette: usize,
    ) -> Option<(Self, Vec<u8>)> {
        debug_assert_eq!(win.len(), WINDOW);
        let mut used_concrete = [0u64; 4];
        let mut marker_seen = vec![0u8; WINDOW];
        let mut dom: Vec<u16> = Vec::new();

        for &s in win {
            if s & SYM_BASE == 0 {
                mask_set(&mut used_concrete, s as u8);
            } else {
                let w = (s & 0x7FFF) as usize;
                if marker_seen[w] == 0 {
                    marker_seen[w] = 1;
                    dom.push(w as u16);
                    if dom.len() > max_palette {
                        return None;
                    }
                }
            }
        }

        let u = dom.len();
        if u == 0 {
            let mut map = [0u16; 256];
            for i in 0..256 { map[i] = i as u16; }
            let mut win_u8 = vec![0u8; WINDOW];
            for i in 0..WINDOW { win_u8[i] = win[i] as u8; }
            return Some((
                IbpPalette {
                    map,
                    alias_mask: [0u64; 4],
                    num_aliases: 0,
                    high_bit_clean: true,
                    tier: PaletteTier::Extinct,
                },
                win_u8,
            ));
        }

        let free_count = 256 - mask_count(&used_concrete);
        if u > free_count {
            return None;
        }

        // Check if we can use contiguous high-bit palette 0x80..0x80+u (requires no >=0x80 in window AND no >=0x80 in block_lit_mask)
        let hi_concrete_in_win = (used_concrete[2] | used_concrete[3]) != 0;
        let hi_lits_in_blk = (block_lit_mask[2] | block_lit_mask[3]) != 0;
        let mut aliases: Vec<u8> = Vec::with_capacity(u);
        let high_bit_clean = if !hi_concrete_in_win && !hi_lits_in_blk && u <= 128 {
            for i in 0..u {
                aliases.push(0x80 + i as u8);
            }
            true
        } else {
            // Prefer bytes unused in BOTH window AND current block, high-bit first
            for b in (0u16..256).rev() {
                let b8 = b as u8;
                if !mask_has(&used_concrete, b8) && !mask_has(block_lit_mask, b8) {
                    aliases.push(b8);
                    if aliases.len() == u { break; }
                }
            }
            if aliases.len() < u {
                // Only transition if enough completely-block-free bytes exist? Let's allow window-free bytes too
                // ONLY if we want to measure collisions — or enforce block-free? Let's test BOTH policies!
                for b in (0u16..256).rev() {
                    let b8 = b as u8;
                    if !mask_has(&used_concrete, b8) && mask_has(block_lit_mask, b8) {
                        aliases.push(b8);
                        if aliases.len() == u { break; }
                    }
                }
            }
            false
        };

        if aliases.len() < u {
            return None;
        }

        let mut map = [0u16; 256];
        for i in 0..256 { map[i] = i as u16; }
        let mut alias_mask = [0u64; 4];
        let mut marker_to_alias = vec![0u8; WINDOW];
        for (idx, &w) in dom.iter().enumerate() {
            let a = aliases[idx];
            map[a as usize] = SYM_BASE | w;
            mask_set(&mut alias_mask, a);
            marker_to_alias[w as usize] = a;
        }

        let mut win_u8 = vec![0u8; WINDOW];
        for i in 0..WINDOW {
            let s = win[i];
            if s & SYM_BASE == 0 {
                win_u8[i] = s as u8;
            } else {
                win_u8[i] = marker_to_alias[(s & 0x7FFF) as usize];
            }
        }

        let tier = Self::tier_for(u, high_bit_clean);
        Some((
            IbpPalette {
                map,
                alias_mask,
                num_aliases: u,
                high_bit_clean,
                tier,
            },
            win_u8,
        ))
    }
}

#[derive(Clone)]
struct Segment {
    start: usize, // offset in chunk output (0-based)
    end: usize,
    palette: IbpPalette,
}

#[derive(Clone, Copy)]
struct IbpConfig {
    ring_stride: usize,      // Phase A rewind/census stride (e.g. 32768, 65536, 163840)
    compact_stride: usize,   // Phase B compaction/extinction check stride (0 = disabled)
    require_blk_free: bool,  // only enter IBP if U <= free_in_W_and_block
    max_palette: usize,      // max allowed aliases (e.g., 128 or 255)
}

#[derive(Default, Clone)]
struct ChunkSimResult {
    chunk_len: usize,
    // Phase A (RingLinear u16 + TokenStream)
    pa_bytes: usize,
    pa_lits: usize,
    pa_matches: usize,
    pa_match_bytes: usize,
    pa_stored_bytes: usize,
    pa_token_cmds: usize,
    pa_sentinels: usize,
    pa_ring_rewinds: usize,
    pa_census_scans: usize,
    pa_census_entries_scanned: usize,
    // Phase B (IBP-Direct u8)
    pb_bytes: usize,
    pb_lits: usize,
    pb_matches: usize,
    pb_match_bytes: usize,
    pb_stored_bytes: usize,
    pb_bytes_by_tier: [usize; 6], // HiBit8, HiBit16, HiBit32, HiBit64, HiBit128, General256
    pb_compact_scans: usize,
    pb_compactions: usize,
    pb_collisions: usize,
    pb_realiases: usize,
    pb_fallbacks_to_pa: usize,
    pb_segments: usize,
    // Phase C (Extinct Direct u8)
    pc_bytes: usize,
    pc_lits: usize,
    pc_matches: usize,
    pc_match_bytes: usize,
    pc_stored_bytes: usize,
    // First transition offsets
    first_ibp_off: Option<usize>,
    first_extinct_off: Option<usize>,
    // Diagnostic: bytes spent in Phase A while 0 < uniq <= 255 but free_W < uniq (where dual-plane could help)
    pa_low_dom_no_free_bytes: usize,
    // Peak aux bytes in Pass 1 (excluding output buffer itself in stream mode)
    peak_aux_bytes: usize,
    // Final symbolic Phi_k for verification
    phi: Vec<u16>,
    // Verified byte-exact against ground truth
    verified_exact: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    PhaseA,
    PhaseB,
    PhaseC,
}

fn simulate_ibp_chunk(
    ops: &[Op],
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    expected_out: &[u8],
    cfg: IbpConfig,
) -> ChunkSimResult {
    let mut res = ChunkSimResult::default();
    let mut mode = Mode::PhaseA;

    // Phase A state: symbolic RingLinear(u16) + TokenStream (lits + cmds)
    let mut ring: Vec<u16> = vec![0u16; WINDOW + cfg.ring_stride + 512];
    for i in 0..WINDOW {
        ring[i] = SYM_BASE | (i as u16);
    }
    let mut ring_o = WINDOW;
    let rewind_at = WINDOW + cfg.ring_stride;

    // For exact Pass-2 verification of Phase A spans (note: fallback to Phase A could create >1 Phase A span!)
    struct PaSpan {
        start: usize,
        end: usize,
        lits: Vec<u8>,
        cmds: Vec<u32>,
    }
    let mut pa_spans: Vec<PaSpan> = Vec::new();
    let mut cur_pa_start = 0usize;
    let mut cur_lits: Vec<u8> = Vec::new();
    let mut cur_cmds: Vec<u32> = Vec::new();
    let mut lit_run: u32 = 0;

    // Unified output u8 buffer for Phase B & Phase C (with WINDOW staging at front of each B/C run)
    // For clean verification, we keep a full chunk `direct_buf` of size `WINDOW + expected_out.len()`
    // indexed by `WINDOW + pos`. Phase A positions aren't written during Pass 1 (filled during Pass 2 verification).
    let mut direct_buf: Vec<u8> = vec![0u8; WINDOW + expected_out.len()];
    let mut segments: Vec<Segment> = Vec::new();
    let mut cur_pal: Option<IbpPalette> = None;
    let mut cur_seg_start = 0usize;
    let mut next_compact_at = usize::MAX;

    let mut pos = 0usize;
    let mut cur_blk_lit_mask = [u64::MAX; 4];

    let flush_lit_run_fn = |cmds: &mut Vec<u32>, lr: &mut u32, sent: &mut usize| {
        while *lr > MAX_LIT_RUN {
            let ch = (*lr).min(MAX_LIT_ONLY);
            cmds.push(0xFF80_0000 | ch);
            *lr -= ch;
            *sent += 1;
        }
    };
    let finalize_pa_fn = |pa_spans: &mut Vec<PaSpan>,
                          cur_pa_start: usize,
                          pos: usize,
                          lits: &mut Vec<u8>,
                          cmds: &mut Vec<u32>,
                          lr: &mut u32,
                          sent: &mut usize| {
        while *lr > 0 {
            let ch = (*lr).min(MAX_LIT_ONLY);
            cmds.push(0xFF80_0000 | ch);
            *lr -= ch;
            *sent += 1;
        }
        pa_spans.push(PaSpan {
            start: cur_pa_start,
            end: pos,
            lits: std::mem::take(lits),
            cmds: std::mem::take(cmds),
        });
    };

    let mut check_phase_a_transition = |ring: &mut Vec<u16>,
                                        ring_o: &mut usize,
                                        pos: usize,
                                        cur_blk_lit_mask: &[u64; 4],
                                        mode: &mut Mode,
                                        pa_spans: &mut Vec<PaSpan>,
                                        cur_pa_start: usize,
                                        cur_lits: &mut Vec<u8>,
                                        cur_cmds: &mut Vec<u32>,
                                        lit_run: &mut u32,
                                        direct_buf: &mut Vec<u8>,
                                        cur_pal: &mut Option<IbpPalette>,
                                        cur_seg_start: &mut usize,
                                        next_compact_at: &mut usize,
                                        res: &mut ChunkSimResult| {
        res.pa_census_scans += 1;
        let win = &ring[*ring_o - WINDOW..*ring_o];

        // O(1) block_lit_mask gate: if require_blk_free and the current block uses all 256 byte values,
        // skip the marker-DOM census completely and ONLY run the fast 8.2K Ir SIMD extinction check!
        let blk_free = 256 - mask_count(cur_blk_lit_mask);
        if !cfg.require_blk_free || blk_free > 0 {
            let mut ee_cseen = [0u8; 256];
            let mut ee_ccnt = 0usize;
            let mut ee_seen = vec![0u8; WINDOW];
            let mut ee_u = 0usize;
            let mut ee_entries = 0usize;
            let max_u = cfg.max_palette.min(if cfg.require_blk_free { blk_free } else { 255 });
            for &s in win {
                ee_entries += 1;
                if s & SYM_BASE == 0 {
                    let b = s as usize;
                    if ee_cseen[b] == 0 {
                        ee_cseen[b] = 1;
                        ee_ccnt += 1;
                        if ee_ccnt + ee_u > 256 {
                            break;
                        }
                    }
                } else {
                    let w = (s & 0x7FFF) as usize;
                    if ee_seen[w] == 0 {
                        ee_seen[w] = 1;
                        ee_u += 1;
                        if ee_u > max_u || ee_ccnt + ee_u > 256 {
                            break;
                        }
                    }
                }
            }
            res.pa_census_entries_scanned += ee_entries;
        }

        // Full diagnostic: uniq & free_W
        let mut used = [0u64; 4];
        let mut seen = vec![0u8; WINDOW];
        let mut uniq = 0usize;
        for &s in win {
            if s & SYM_BASE == 0 {
                mask_set(&mut used, s as u8);
            } else {
                let w = (s & 0x7FFF) as usize;
                if seen[w] == 0 {
                    seen[w] = 1;
                    uniq += 1;
                }
            }
        }
        let free_w = 256 - mask_count(&used);
        let mut free_wb = 0usize;
        for b in 0..256 {
            if !mask_has(&used, b as u8) && !mask_has(cur_blk_lit_mask, b as u8) {
                free_wb += 1;
            }
        }

        // Require pos >= WINDOW so every marker in win was genuinely referenced in Phase A!
        if pos >= WINDOW {
            if uniq == 0 {
                finalize_pa_fn(pa_spans, cur_pa_start, pos, cur_lits, cur_cmds, lit_run, &mut res.pa_sentinels);
                for i in 0..WINDOW {
                    direct_buf[pos + i] = win[i] as u8;
                }
                *mode = Mode::PhaseC;
                *cur_pal = None;
                *cur_seg_start = pos;
                if res.first_extinct_off.is_none() {
                    res.first_extinct_off = Some(pos);
                }
                return;
            }
            let avail = if cfg.require_blk_free { free_wb } else { free_w };
            if uniq <= avail && uniq <= cfg.max_palette {
                if let Some((pal, win_u8)) =
                    IbpPalette::build_from_window(win, cur_blk_lit_mask, cfg.max_palette)
                {
                    finalize_pa_fn(pa_spans, cur_pa_start, pos, cur_lits, cur_cmds, lit_run, &mut res.pa_sentinels);
                    direct_buf[pos..pos + WINDOW].copy_from_slice(&win_u8);
                    *mode = Mode::PhaseB;
                    *cur_pal = Some(pal);
                    *cur_seg_start = pos;
                    *next_compact_at = if cfg.compact_stride > 0 {
                        pos + cfg.compact_stride
                    } else {
                        usize::MAX
                    };
                    if res.first_ibp_off.is_none() {
                        res.first_ibp_off = Some(pos);
                    }
                    return;
                }
            } else if uniq <= 255 && free_w < uniq {
                res.pa_low_dom_no_free_bytes += cfg.ring_stride;
            }
        }

        // Stay in Phase A: rewind ring
        ring.copy_within(*ring_o - WINDOW..*ring_o, 0);
        *ring_o = WINDOW;
        res.pa_ring_rewinds += 1;
    };

    // Helper: handle collision in Phase B (either single literal `b` or stored slice)
    // Returns true if stayed in Phase B, false if fell back to Phase A.
    let handle_collision = |b: u8,
                            pos: usize,
                            cur_blk_lit_mask: &[u64; 4],
                            direct_buf: &mut Vec<u8>,
                            cur_pal: &mut Option<IbpPalette>,
                            cur_seg_start: &mut usize,
                            segments: &mut Vec<Segment>,
                            ring: &mut Vec<u16>,
                            ring_o: &mut usize,
                            cur_pa_start: &mut usize,
                            mode: &mut Mode,
                            res: &mut ChunkSimResult|
     -> bool {
        res.pb_collisions += 1;
        let pal = cur_pal.as_ref().unwrap().clone();
        // Check if alias `b` is still alive in the last 32 KiB window `direct_buf[pos..pos+WINDOW]`
        let win_slice = &direct_buf[pos..pos + WINDOW];
        let mut used_in_win = [0u64; 4];
        for &x in win_slice {
            mask_set(&mut used_in_win, x);
        }

        if !mask_has(&used_in_win, b) {
            // Alias `b` is already dead in the 32 KiB window! Seal [cur_seg_start..pos) and drop `b` from palette.
            if pos > *cur_seg_start {
                segments.push(Segment {
                    start: *cur_seg_start,
                    end: pos,
                    palette: pal.clone(),
                });
                res.pb_segments += 1;
            }
            let mut new_pal = pal;
            new_pal.map[b as usize] = b as u16;
            mask_clear(&mut new_pal.alias_mask, b);
            new_pal.num_aliases -= 1;
            if b >= 0x80 {
                new_pal.high_bit_clean = false;
            }
            new_pal.tier = IbpPalette::tier_for(new_pal.num_aliases, new_pal.high_bit_clean);
            *cur_seg_start = pos;
            res.pb_realiases += 1;
            if new_pal.num_aliases == 0 {
                *mode = Mode::PhaseC;
                *cur_pal = None;
                if res.first_extinct_off.is_none() {
                    res.first_extinct_off = Some(pos);
                }
            } else {
                *cur_pal = Some(new_pal);
            }
            return true;
        }

        // `b` IS alive in the 32 KiB window. Can we split at `pos - WINDOW` and remap `b -> s_free`?
        if pos >= *cur_seg_start + WINDOW {
            // Find a byte `s_free` not in `used_in_win` AND not currently an alias AND preferably not in `cur_blk_lit_mask`
            let mut candidate: Option<u8> = None;
            for x in (0u16..256).rev() {
                let x8 = x as u8;
                if x8 != b && !mask_has(&used_in_win, x8) && !mask_has(&pal.alias_mask, x8) && !mask_has(cur_blk_lit_mask, x8) {
                    candidate = Some(x8);
                    break;
                }
            }
            if candidate.is_none() {
                for x in (0u16..256).rev() {
                    let x8 = x as u8;
                    if x8 != b && !mask_has(&used_in_win, x8) && !mask_has(&pal.alias_mask, x8) {
                        candidate = Some(x8);
                        break;
                    }
                }
            }
            if let Some(s_free) = candidate {
                let split_at = pos - WINDOW;
                if split_at > *cur_seg_start {
                    segments.push(Segment {
                        start: *cur_seg_start,
                        end: split_at,
                        palette: pal.clone(),
                    });
                    res.pb_segments += 1;
                }
                // Remap `b -> s_free` in-place in `direct_buf[pos..pos + WINDOW]` (which corresponds to output `[pos - WINDOW..pos)`)
                for byte in &mut direct_buf[pos..pos + WINDOW] {
                    if *byte == b {
                        *byte = s_free;
                    }
                }
                let mut new_pal = pal;
                let sym = new_pal.map[b as usize];
                new_pal.map[b as usize] = b as u16;
                mask_clear(&mut new_pal.alias_mask, b);
                new_pal.map[s_free as usize] = sym;
                mask_set(&mut new_pal.alias_mask, s_free);
                new_pal.high_bit_clean = false; // conservative after remap
                new_pal.tier = IbpPalette::tier_for(new_pal.num_aliases, false);
                *cur_pal = Some(new_pal);
                *cur_seg_start = split_at;
                res.pb_realiases += 1;
                return true;
            }
        }

        // Otherwise: seal [cur_seg_start..pos) and fall back to Phase A!
        if pos > *cur_seg_start {
            segments.push(Segment {
                start: *cur_seg_start,
                end: pos,
                palette: pal.clone(),
            });
            res.pb_segments += 1;
        }
        // Reconstruct u16 ring from `direct_buf[pos..pos+WINDOW]` via `pal.map`
        for i in 0..WINDOW {
            ring[i] = pal.map[direct_buf[pos + i] as usize];
        }
        *ring_o = WINDOW;
        *cur_pa_start = pos;
        *cur_pal = None;
        *mode = Mode::PhaseA;
        res.pb_fallbacks_to_pa += 1;
        false
    };

    // Helper: periodic compaction / extinction promotion inside Phase B
    let maybe_compact_pb = |pos: usize,
                            cur_blk_lit_mask: &[u64; 4],
                            direct_buf: &mut Vec<u8>,
                            cur_pal: &mut Option<IbpPalette>,
                            cur_seg_start: &mut usize,
                            segments: &mut Vec<Segment>,
                            mode: &mut Mode,
                            next_compact_at: &mut usize,
                            res: &mut ChunkSimResult| {
        if pos < *next_compact_at || pos < *cur_seg_start + WINDOW {
            return;
        }
        *next_compact_at = pos + cfg.compact_stride;
        res.pb_compact_scans += 1;
        let pal = cur_pal.as_ref().unwrap().clone();
        let win_slice = &direct_buf[pos..pos + WINDOW];

        // Fast check: which bytes appear in last 32 KiB?
        let mut used = [0u64; 4];
        for &x in win_slice {
            mask_set(&mut used, x);
        }
        let mut alive_aliases: Vec<u8> = Vec::new();
        for b in 0..256 {
            let b8 = b as u8;
            if mask_has(&pal.alias_mask, b8) && mask_has(&used, b8) {
                alive_aliases.push(b8);
            }
        }
        if alive_aliases.is_empty() {
            // EXTINCT! Seal [cur_seg_start..pos) and promote to Phase C!
            if pos > *cur_seg_start {
                segments.push(Segment {
                    start: *cur_seg_start,
                    end: pos,
                    palette: pal,
                });
                res.pb_segments += 1;
            }
            *cur_pal = None;
            *cur_seg_start = pos;
            *mode = Mode::PhaseC;
            res.pb_compactions += 1;
            if res.first_extinct_off.is_none() {
                res.first_extinct_off = Some(pos);
            }
            return;
        }

        // Check if compacting crosses a real executable SIMD tier boundary (Extinct / HiBit8 / HiBit16 vs Lut256!)
        let new_u = alive_aliases.len();
        let cur_tier_rank = match pal.tier {
            PaletteTier::Extinct => 0,
            PaletteTier::HiBit8 => 1,
            PaletteTier::HiBit16 => 2,
            PaletteTier::HiBit32 | PaletteTier::HiBit64 | PaletteTier::HiBit128 | PaletteTier::General256 => 3,
        };
        let hi_concrete_in_win = ((used[2] & !pal.alias_mask[2]) | (used[3] & !pal.alias_mask[3])) != 0;
        let hi_lits_in_blk = (cur_blk_lit_mask[2] | cur_blk_lit_mask[3]) != 0;
        let can_hi = !hi_concrete_in_win && !hi_lits_in_blk && new_u <= 128;
        let cand_tier = IbpPalette::tier_for(new_u, can_hi);
        let cand_rank = match cand_tier {
            PaletteTier::Extinct => 0,
            PaletteTier::HiBit8 => 1,
            PaletteTier::HiBit16 => 2,
            PaletteTier::HiBit32 | PaletteTier::HiBit64 | PaletteTier::HiBit128 | PaletteTier::General256 => 3,
        };
        if cand_rank < cur_tier_rank {
            // Worth compacting! Split at `pos - WINDOW`, rewrite 32 KiB window in-place!
            let split_at = pos - WINDOW;
            if split_at > *cur_seg_start {
                segments.push(Segment {
                    start: *cur_seg_start,
                    end: split_at,
                    palette: pal.clone(),
                });
                res.pb_segments += 1;
            }
            // Build remap LUT from old byte -> new byte
            let mut remap = [0u8; 256];
            for i in 0..256 { remap[i] = i as u8; }
            let mut new_map = [0u16; 256];
            for i in 0..256 { new_map[i] = i as u16; }
            let mut new_alias_mask = [0u64; 4];
            for (idx, &old_a) in alive_aliases.iter().enumerate() {
                let new_a = 0x80 + idx as u8;
                remap[old_a as usize] = new_a;
                new_map[new_a as usize] = pal.map[old_a as usize];
                mask_set(&mut new_alias_mask, new_a);
            }
            for byte in &mut direct_buf[pos..pos + WINDOW] {
                *byte = remap[*byte as usize];
            }
            *cur_pal = Some(IbpPalette {
                map: new_map,
                alias_mask: new_alias_mask,
                num_aliases: new_u,
                high_bit_clean: true,
                tier: cand_tier,
            });
            *cur_seg_start = split_at;
            res.pb_compactions += 1;
        }
    };

    for op in ops {
        match op {
            Op::BlockStart { lit_mask, .. } => {
                cur_blk_lit_mask = *lit_mask;
                if mode == Mode::PhaseB && cfg.compact_stride > 0 {
                    maybe_compact_pb(
                        pos,
                        &cur_blk_lit_mask,
                        &mut direct_buf,
                        &mut cur_pal,
                        &mut cur_seg_start,
                        &mut segments,
                        &mut mode,
                        &mut next_compact_at,
                        &mut res,
                    );
                }
            }
            Op::BlockEnd { .. } => {}
            Op::Lit(b_ref) => {
                let b = *b_ref;
                if mode == Mode::PhaseA && ring_o >= rewind_at {
                    check_phase_a_transition(
                        &mut ring,
                        &mut ring_o,
                        pos,
                        &cur_blk_lit_mask,
                        &mut mode,
                        &mut pa_spans,
                        cur_pa_start,
                        &mut cur_lits,
                        &mut cur_cmds,
                        &mut lit_run,
                        &mut direct_buf,
                        &mut cur_pal,
                        &mut cur_seg_start,
                        &mut next_compact_at,
                        &mut res,
                    );
                }
                if mode == Mode::PhaseB {
                    let is_alias = mask_has(&cur_pal.as_ref().unwrap().alias_mask, b);
                    if is_alias {
                        let _stayed = handle_collision(
                            b,
                            pos,
                            &cur_blk_lit_mask,
                            &mut direct_buf,
                            &mut cur_pal,
                            &mut cur_seg_start,
                            &mut segments,
                            &mut ring,
                            &mut ring_o,
                            &mut cur_pa_start,
                            &mut mode,
                            &mut res,
                        );
                    } else if b >= 0x80 && cur_pal.as_ref().unwrap().high_bit_clean {
                        // Concrete >=0x80 appeared in a HighBit segment -> downgrade tier cleanly!
                        let p = cur_pal.as_mut().unwrap();
                        p.high_bit_clean = false;
                        p.tier = PaletteTier::General256;
                    }
                }
                match mode {
                    Mode::PhaseA => {
                        ring[ring_o] = b as u16;
                        ring_o += 1;
                        cur_lits.push(b);
                        lit_run += 1;
                        res.pa_lits += 1;
                        res.pa_bytes += 1;
                    }
                    Mode::PhaseB => {
                        direct_buf[WINDOW + pos] = b;
                        res.pb_lits += 1;
                        res.pb_bytes += 1;
                        maybe_compact_pb(
                            pos + 1,
                            &cur_blk_lit_mask,
                            &mut direct_buf,
                            &mut cur_pal,
                            &mut cur_seg_start,
                            &mut segments,
                            &mut mode,
                            &mut next_compact_at,
                            &mut res,
                        );
                    }
                    Mode::PhaseC => {
                        direct_buf[WINDOW + pos] = b;
                        res.pc_lits += 1;
                        res.pc_bytes += 1;
                    }
                }
                pos += 1;
            }
            Op::Match { len: l_ref, dist: d_ref } => {
                let len = *l_ref as usize;
                let dist = *d_ref as usize;
                if mode == Mode::PhaseA && ring_o >= rewind_at {
                    check_phase_a_transition(
                        &mut ring,
                        &mut ring_o,
                        pos,
                        &cur_blk_lit_mask,
                        &mut mode,
                        &mut pa_spans,
                        cur_pa_start,
                        &mut cur_lits,
                        &mut cur_cmds,
                        &mut lit_run,
                        &mut direct_buf,
                        &mut cur_pal,
                        &mut cur_seg_start,
                        &mut next_compact_at,
                        &mut res,
                    );
                }
                match mode {
                    Mode::PhaseA => {
                        let s = ring_o - dist;
                        for i in 0..len {
                            ring[ring_o + i] = ring[s + i];
                        }
                        ring_o += len;
                        flush_lit_run_fn(&mut cur_cmds, &mut lit_run, &mut res.pa_sentinels);
                        cur_cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
                        lit_run = 0;
                        res.pa_matches += 1;
                        res.pa_match_bytes += len;
                        res.pa_bytes += len;
                    }
                    Mode::PhaseB => {
                        let o = WINDOW + pos;
                        let s = o - dist;
                        for i in 0..len {
                            direct_buf[o + i] = direct_buf[s + i];
                        }
                        res.pb_matches += 1;
                        res.pb_match_bytes += len;
                        res.pb_bytes += len;
                        maybe_compact_pb(
                            pos + len,
                            &cur_blk_lit_mask,
                            &mut direct_buf,
                            &mut cur_pal,
                            &mut cur_seg_start,
                            &mut segments,
                            &mut mode,
                            &mut next_compact_at,
                            &mut res,
                        );
                    }
                    Mode::PhaseC => {
                        let o = WINDOW + pos;
                        let s = o - dist;
                        for i in 0..len {
                            direct_buf[o + i] = direct_buf[s + i];
                        }
                        res.pc_matches += 1;
                        res.pc_match_bytes += len;
                        res.pc_bytes += len;
                    }
                }
                pos += len;
            }
            Op::Stored(src) => {
                if src.len() >= WINDOW {
                    // O(1) instant extinction!
                    match mode {
                        Mode::PhaseA => {
                            finalize_pa_fn(&mut pa_spans, cur_pa_start, pos, &mut cur_lits, &mut cur_cmds, &mut lit_run, &mut res.pa_sentinels);
                        }
                        Mode::PhaseB => {
                            if pos > cur_seg_start {
                                segments.push(Segment {
                                    start: cur_seg_start,
                                    end: pos,
                                    palette: cur_pal.take().unwrap(),
                                });
                                res.pb_segments += 1;
                            }
                        }
                        Mode::PhaseC => {}
                    }
                    mode = Mode::PhaseC;
                    cur_seg_start = pos;
                    if res.first_extinct_off.is_none() {
                        res.first_extinct_off = Some(pos);
                    }
                    direct_buf[WINDOW + pos..WINDOW + pos + src.len()].copy_from_slice(src);
                    res.pc_stored_bytes += src.len();
                    res.pc_bytes += src.len();
                    pos += src.len();
                } else {
                    for &b in src {
                        if mode == Mode::PhaseB && mask_has(&cur_pal.as_ref().unwrap().alias_mask, b) {
                            let _ = handle_collision(
                                b,
                                pos,
                                &cur_blk_lit_mask,
                                &mut direct_buf,
                                &mut cur_pal,
                                &mut cur_seg_start,
                                &mut segments,
                                &mut ring,
                                &mut ring_o,
                                &mut cur_pa_start,
                                &mut mode,
                                &mut res,
                            );
                        } else if mode == Mode::PhaseB && b >= 0x80 && cur_pal.as_ref().unwrap().high_bit_clean {
                            let p = cur_pal.as_mut().unwrap();
                            p.high_bit_clean = false;
                            p.tier = PaletteTier::General256;
                        }
                        match mode {
                            Mode::PhaseA => {
                                if ring_o >= rewind_at {
                                    ring.copy_within(ring_o - WINDOW..ring_o, 0);
                                    ring_o = WINDOW;
                                    res.pa_ring_rewinds += 1;
                                }
                                ring[ring_o] = b as u16;
                                ring_o += 1;
                                cur_lits.push(b);
                                lit_run += 1;
                                res.pa_stored_bytes += 1;
                                res.pa_bytes += 1;
                            }
                            Mode::PhaseB => {
                                direct_buf[WINDOW + pos] = b;
                                res.pb_stored_bytes += 1;
                                res.pb_bytes += 1;
                            }
                            Mode::PhaseC => {
                                direct_buf[WINDOW + pos] = b;
                                res.pc_stored_bytes += 1;
                                res.pc_bytes += 1;
                            }
                        }
                        pos += 1;
                    }
                }
            }
        }
    }

    // Finalize trailing state & extract exact Phi_k
    match mode {
        Mode::PhaseA => {
            finalize_pa_fn(&mut pa_spans, cur_pa_start, pos, &mut cur_lits, &mut cur_cmds, &mut lit_run, &mut res.pa_sentinels);
            res.phi = ring[ring_o - WINDOW..ring_o].to_vec();
        }
        Mode::PhaseB => {
            let pal = cur_pal.take().unwrap();
            if pos > cur_seg_start {
                segments.push(Segment {
                    start: cur_seg_start,
                    end: pos,
                    palette: pal.clone(),
                });
                res.pb_segments += 1;
            }
            let mut phi = vec![0u16; WINDOW];
            for i in 0..WINDOW {
                phi[i] = pal.map[direct_buf[pos + i] as usize];
            }
            res.phi = phi;
        }
        Mode::PhaseC => {
            let mut phi = vec![0u16; WINDOW];
            for i in 0..WINDOW {
                phi[i] = direct_buf[pos + i] as u16;
            }
            res.phi = phi;
        }
    }

    // Tally Phase A token counts & Phase B tier bytes
    let mut tot_pa_tok_bytes = 0usize;
    for sp in &pa_spans {
        res.pa_token_cmds += sp.cmds.len();
        tot_pa_tok_bytes += sp.lits.len() + 4 * sp.cmds.len();
    }
    for seg in &segments {
        let len = seg.end - seg.start;
        match seg.palette.tier {
            PaletteTier::HiBit8 => res.pb_bytes_by_tier[0] += len,
            PaletteTier::HiBit16 => res.pb_bytes_by_tier[1] += len,
            PaletteTier::HiBit32 => res.pb_bytes_by_tier[2] += len,
            PaletteTier::HiBit64 => res.pb_bytes_by_tier[3] += len,
            PaletteTier::HiBit128 => res.pb_bytes_by_tier[4] += len,
            PaletteTier::General256 => res.pb_bytes_by_tier[5] += len,
            PaletteTier::Extinct => {}
        }
    }

    res.chunk_len = pos;
    // Peak aux memory per chunk (ring_u16 + pa tokens + segment metadata)
    res.peak_aux_bytes =
        (WINDOW + cfg.ring_stride + 512) * 2 + tot_pa_tok_bytes + segments.len() * 600;

    // ====== FULL PASS-2 RESOLUTION & BYTE-EXACT VERIFICATION ======
    let mut resolved = vec![0u8; pos];
    // Copy Phase B & Phase C raw bytes from direct_buf[WINDOW..WINDOW+pos]
    resolved.copy_from_slice(&direct_buf[WINDOW..WINDOW + pos]);

    // 1. Replay Phase A spans in order (they may depend on prev_win or resolved prefix before fallback!)
    // Actually: if we resolve in chronological order of spans (PA, PB, PC), any PA after a PB fallback
    // needs the ALREADY-RESOLVED bytes before it! Let's resolve chronologically!
    enum SpanKind<'a> {
        Pa(&'a PaSpan),
        Pb(&'a Segment),
    }
    let mut timeline: Vec<(usize, SpanKind<'_>)> = Vec::new();
    for sp in &pa_spans { timeline.push((sp.start, SpanKind::Pa(sp))); }
    for seg in &segments { timeline.push((seg.start, SpanKind::Pb(seg))); }
    timeline.sort_by_key(|x| x.0);

    for (_, kind) in timeline {
        match kind {
            SpanKind::Pa(sp) => {
                let mut o = sp.start;
                let mut lp = 0usize;
                for &cmd in &sp.cmds {
                    if cmd >= 0xFF80_0000 {
                        let n = (cmd & MAX_LIT_ONLY) as usize;
                        resolved[o..o + n].copy_from_slice(&sp.lits[lp..lp + n]);
                        lp += n;
                        o += n;
                    } else {
                        let lr = (cmd >> 23) as usize;
                        let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                        let dist = ((cmd & 0x7FFF) + 1) as usize;
                        if lr > 0 {
                            resolved[o..o + lr].copy_from_slice(&sp.lits[lp..lp + lr]);
                            lp += lr;
                            o += lr;
                        }
                        for i in 0..len {
                            let b = if dist <= o {
                                resolved[o - dist]
                            } else {
                                let from_win = dist - o;
                                assert!(from_win <= hist_len, "invalid dist in verification");
                                prev_win[WINDOW - from_win]
                            };
                            resolved[o] = b;
                            o += 1;
                        }
                    }
                }
                assert_eq!(o, sp.end, "PA span len mismatch");
                assert_eq!(lp, sp.lits.len(), "PA lits mismatch");
            }
            SpanKind::Pb(seg) => {
                let mut lut = [0u8; 256];
                for v in 0..256 {
                    let s = seg.palette.map[v];
                    if s & SYM_BASE == 0 {
                        lut[v] = s as u8;
                    } else {
                        let w = (s & 0x7FFF) as usize;
                        assert!(w >= WINDOW - hist_len, "short-history OOB marker in PB");
                        lut[v] = prev_win[w];
                    }
                }
                for b in &mut resolved[seg.start..seg.end] {
                    *b = lut[*b as usize];
                }
            }
        }
    }

    assert_eq!(resolved.len(), expected_out.len(), "resolved len mismatch");
    let mut mismatch = None;
    for i in 0..expected_out.len() {
        if resolved[i] != expected_out[i] {
            mismatch = Some((i, resolved[i], expected_out[i]));
            break;
        }
    }
    if let Some((idx, got, want)) = mismatch {
        panic!("BYTE MISMATCH at offset {}: got {:02x}, want {:02x}", idx, got, want);
    }
    // Also verify Phi_k resolves to exact final 32 KiB window!
    let final_hist = (hist_len + pos).min(WINDOW);
    for i in (WINDOW - final_hist)..WINDOW {
        let s = res.phi[i];
        let got = if s & SYM_BASE == 0 {
            s as u8
        } else {
            prev_win[(s & 0x7FFF) as usize]
        };
        let want_idx = pos as isize - (WINDOW - i) as isize;
        let want = if want_idx >= 0 {
            expected_out[want_idx as usize]
        } else {
            prev_win[(WINDOW as isize + want_idx) as usize]
        };
        assert_eq!(got, want, "PHI_K mismatch at slot {}", i);
    }
    res.verified_exact = true;
    res
}

/// Simulate DIOP (Direct-Into-`out` Placement) for `fresh` mode across all `N` chunks.
#[derive(Default, Debug)]
struct DiopStats {
    total_raw: usize,
    c0_raw: usize,
    spec_raw: usize,
    // Proportional guess G_k vs exact U_k
    total_placed_in_out: usize,
    total_overflow_spill: usize,
    // Bytes in [U_k..U_k+L_k) that overlap [G_k..G_k+placed_k) (ALREADY IN CACHE!)
    self_overlap_bytes: usize,
    // Total union of bytes written in Pass 1 + Pass 2 in `out` (measure of cold DLmw!)
    // Exact cold bytes touched across `out` + `overflow` + `bridge` (for t=4 parallel shift):
    p1_cold_out_bytes: usize,
    p1_cold_spill_bytes: usize,
    p2_new_cold_out_bytes: usize,
    p2_bridge_bytes_t4: usize,
    max_chunk_disp: usize,
    // Total bytes moved (memmove/resolve-copy)
    bytes_shifted: usize,
}

fn simulate_diop_fresh(
    chunk_comp_bytes: &[usize],
    chunk_raw_lens: &[usize],
    threads: usize,
) -> DiopStats {
    let n = chunk_raw_lens.len();
    let total_raw: usize = chunk_raw_lens.iter().sum();
    let total_comp: usize = chunk_comp_bytes.iter().sum();
    let mut st = DiopStats {
        total_raw,
        c0_raw: chunk_raw_lens[0],
        spec_raw: total_raw - chunk_raw_lens[0],
        ..Default::default()
    };

    // Proportional guesses G_k in [0..total_raw]
    let mut g = vec![0usize; n + 1];
    let mut acc_c = 0usize;
    for k in 0..n {
        g[k] = if k == 0 {
            0
        } else {
            ((acc_c as u128 * total_raw as u128) / total_comp.max(1) as u128) as usize
        };
        acc_c += chunk_comp_bytes[k];
    }
    g[n] = total_raw;

    let mut u = vec![0usize; n + 1];
    for k in 0..n {
        u[k + 1] = u[k] + chunk_raw_lens[k];
    }

    // Track which 64B cache lines of `out` were touched in Pass 1
    let n_lines = (total_raw + 63) / 64;
    let mut touched_p1 = vec![false; n_lines];

    for k in 0..n {
        let cap_k = g[k + 1].saturating_sub(g[k]);
        let placed = chunk_raw_lens[k].min(cap_k);
        let spill = chunk_raw_lens[k].saturating_sub(cap_k);
        st.total_placed_in_out += placed;
        st.total_overflow_spill += spill;
        st.p1_cold_out_bytes += placed;
        st.p1_cold_spill_bytes += spill;
        if placed > 0 {
            let l0 = g[k] / 64;
            let l1 = (g[k] + placed + 63) / 64;
            for l in l0..l1.min(n_lines) {
                touched_p1[l] = true;
            }
        }
        // Self-overlap between [g[k]..g[k]+placed) and [u[k]..u[k]+chunk_raw_lens[k])
        let ov_lo = g[k].max(u[k]);
        let ov_hi = (g[k] + placed).min(u[k] + chunk_raw_lens[k]);
        if ov_hi > ov_lo {
            st.self_overlap_bytes += ov_hi - ov_lo;
        }
        let disp = g[k].abs_diff(u[k]);
        st.max_chunk_disp = st.max_chunk_disp.max(disp);
        if g[k] != u[k] || spill > 0 {
            st.bytes_shifted += chunk_raw_lens[k];
        }
    }

    // Count cache lines in `out` NOT touched in Pass 1 (newly cold in Pass 2)
    let mut untouched_lines = 0usize;
    for &t in &touched_p1 {
        if !t {
            untouched_lines += 1;
        }
    }
    st.p2_new_cold_out_bytes = untouched_lines * 64;

    // Parallel partition bridge bytes for `threads` partitions
    let p_cnt = threads.min(n).max(1);
    let mut bridge = 0usize;
    for p in 1..p_cnt {
        let cut_chunk = (p * n) / p_cnt;
        if cut_chunk < n {
            // Cut point in `out` is u[cut_chunk]; bytes between g[cut_chunk] and u[cut_chunk] cross the cut!
            bridge += g[cut_chunk].abs_diff(u[cut_chunk]);
        }
    }
    st.p2_bridge_bytes_t4 = bridge;
    st
}

fn main() {
    let corpora_dir = Path::new("/home/antigravity/upigz-perf-corpora");
    let corpora: &[(&str, &[usize])] = &[
        ("cg_wd-16.json.gz", &[128, 256, 512, 1024]),
        ("cg_source-8.tar.gz", &[128, 256, 512, 1024]),
        ("cg_binary-8.tar.gz", &[128, 256, 512, 1024]),
        ("source-small.tar.gz", &[64, 128]),
        ("cal_wd-2.json.gz", &[64, 128]),
    ];

    let configs: &[(&str, IbpConfig)] = &[
        ("s64k_c256k_bf", IbpConfig { ring_stride: 65_536, compact_stride: 262_144, require_blk_free: true, max_palette: 128 }),
        ("s64k_c512k_bf", IbpConfig { ring_stride: 65_536, compact_stride: 524_288, require_blk_free: true, max_palette: 128 }),
        ("s32k_c256k_bf", IbpConfig { ring_stride: 32_768, compact_stride: 262_144, require_blk_free: true, max_palette: 128 }),
    ];

    let mut json_rows: Vec<String> = Vec::new();
    let only_primary = env::args().any(|a| a == "--primary-only");

    for &(fname, chunk_sizes) in corpora {
        let path = corpora_dir.join(fname);
        let data = fs::read(&path).expect("read calibration corpus");
        let body_start = parse_gzip_header(&data).expect("gzip header");
        let (ops, blocks, raw) = decode_all_blocks(&data, body_start).expect("decode blocks");
        println!(
            "=== CORPUS: {} (gz={} B, raw={} B, ratio={:.3}x, blocks={}) ===",
            fname,
            data.len(),
            raw.len(),
            raw.len() as f64 / data.len() as f64,
            blocks.len()
        );

        // Compute per-block output byte start offset
        let mut blk_raw_starts = vec![0usize; blocks.len() + 1];
        let mut r_off = 0usize;
        for (bi, &(_, op0, op1)) in blocks.iter().enumerate() {
            blk_raw_starts[bi] = r_off;
            for op in &ops[op0..op1] {
                match op {
                    Op::Lit(_) => r_off += 1,
                    Op::Match { len, .. } => r_off += *len as usize,
                    Op::Stored(s) => r_off += s.len(),
                    _ => {}
                }
            }
        }
        blk_raw_starts[blocks.len()] = r_off;
        assert_eq!(r_off, raw.len());

        for &chunk_kib in chunk_sizes {
            let chunk_bits = chunk_kib * 1024 * 8;
            let mut chunk_blk_starts = vec![0usize];
            let mut target = body_start * 8 + chunk_bits;
            let mut finder_scan_bytes = 0usize;
            for (bi, &(bp, _, _)) in blocks.iter().enumerate().skip(1) {
                if bp >= target {
                    finder_scan_bytes += (bp - target + 7) / 8;
                    chunk_blk_starts.push(bi);
                    target = bp + chunk_bits;
                }
            }
            chunk_blk_starts.push(blocks.len());
            let n_chunks = chunk_blk_starts.len() - 1;
            if n_chunks <= 1 {
                println!("  [chunk={} KiB] only 1 chunk", chunk_kib);
                continue;
            }

            // Collect chunk raw & comp lengths for DIOP
            let mut chunk_comp = Vec::with_capacity(n_chunks);
            let mut chunk_raw = Vec::with_capacity(n_chunks);
            for c in 0..n_chunks {
                let b0 = chunk_blk_starts[c];
                let b1 = chunk_blk_starts[c + 1];
                let bp0 = blocks[b0].0;
                let bp1 = if b1 < blocks.len() { blocks[b1].0 } else { (data.len() - 8) * 8 };
                chunk_comp.push((bp1 - bp0 + 7) / 8);
                chunk_raw.push(blk_raw_starts[b1] - blk_raw_starts[b0]);
            }

            let diop = simulate_diop_fresh(&chunk_comp, &chunk_raw, 4);
            println!(
                "  [chunk={} KiB | n_chunks={} | C0={:.2} MiB ({:.1}%) | spec={:.2} MiB]",
                chunk_kib,
                n_chunks,
                chunk_raw[0] as f64 / 1048576.0,
                100.0 * chunk_raw[0] as f64 / raw.len() as f64,
                (raw.len() - chunk_raw[0]) as f64 / 1048576.0,
            );
            let diop_cold_total = diop.p1_cold_out_bytes + diop.p1_cold_spill_bytes + diop.p2_new_cold_out_bytes + diop.p2_bridge_bytes_t4;
            println!(
                "    DIOP(fresh,4T): in_out={:.1}%, spill={:.1}% ({} B), self_ov={:.1}%, bridge_4t={:.1}% ({} B) | cold_writes={:.3} B/B (vs 1.00 ideal)",
                100.0 * diop.total_placed_in_out as f64 / diop.total_raw as f64,
                100.0 * diop.total_overflow_spill as f64 / diop.total_raw as f64,
                diop.total_overflow_spill,
                100.0 * diop.self_overlap_bytes as f64 / diop.total_raw as f64,
                100.0 * diop.p2_bridge_bytes_t4 as f64 / diop.total_raw as f64,
                diop.p2_bridge_bytes_t4,
                diop_cold_total as f64 / diop.total_raw as f64,
            );

            // Count C0 exact symbols
            let mut c0_lits = 0usize;
            let mut c0_matches = 0usize;
            let mut c0_match_bytes = 0usize;
            let mut c0_stored = 0usize;
            let mut c0_dyn = 0usize;
            let mut c0_fix = 0usize;
            {
                let b0 = chunk_blk_starts[0];
                let b1 = chunk_blk_starts[1];
                let op0 = blocks[b0].1;
                let op1 = blocks[b1 - 1].2;
                for op in &ops[op0..op1] {
                    match op {
                        Op::BlockStart { btype: 2, .. } => c0_dyn += 1,
                        Op::BlockStart { btype: 1, .. } => c0_fix += 1,
                        Op::Lit(_) => c0_lits += 1,
                        Op::Match { len, .. } => { c0_matches += 1; c0_match_bytes += *len as usize; }
                        Op::Stored(s) => c0_stored += s.len(),
                        _ => {}
                    }
                }
            }

            let cfg_slice = if only_primary { &configs[..1] } else { configs };
            for &(cname, cfg) in cfg_slice {
                let mut tot = BTreeMap::<&str, usize>::new();
                let mut tier_sum = [0usize; 6];
                let mut max_aux = 0usize;
                let mut ibp_offs: Vec<Option<usize>> = Vec::new();
                let mut ext_offs: Vec<Option<usize>> = Vec::new();
                let mut spec_dyn = 0usize;
                let mut spec_fix = 0usize;

                for c in 1..n_chunks {
                    let b0 = chunk_blk_starts[c];
                    let b1 = chunk_blk_starts[c + 1];
                    let op0 = blocks[b0].1;
                    let op1 = blocks[b1 - 1].2;
                    for op in &ops[op0..op1] {
                        match op {
                            Op::BlockStart { btype: 2, .. } => spec_dyn += 1,
                            Op::BlockStart { btype: 1, .. } => spec_fix += 1,
                            _ => {}
                        }
                    }
                    let raw_start = blk_raw_starts[b0];
                    let raw_end = blk_raw_starts[b1];
                    let hist_len = raw_start.min(WINDOW);
                    let mut prev_win = [0u8; WINDOW];
                    if hist_len > 0 {
                        prev_win[WINDOW - hist_len..WINDOW]
                            .copy_from_slice(&raw[raw_start - hist_len..raw_start]);
                    }

                    let r = simulate_ibp_chunk(
                        &ops[op0..op1],
                        &prev_win,
                        hist_len,
                        &raw[raw_start..raw_end],
                        cfg,
                    );
                    assert!(r.verified_exact);
                    *tot.entry("spec_bytes").or_default() += r.chunk_len;
                    *tot.entry("pa_bytes").or_default() += r.pa_bytes;
                    *tot.entry("pa_lits").or_default() += r.pa_lits;
                    *tot.entry("pa_matches").or_default() += r.pa_matches;
                    *tot.entry("pa_match_bytes").or_default() += r.pa_match_bytes;
                    *tot.entry("pa_stored").or_default() += r.pa_stored_bytes;
                    *tot.entry("pa_cmds").or_default() += r.pa_token_cmds;
                    *tot.entry("pa_sent").or_default() += r.pa_sentinels;
                    *tot.entry("pa_rewinds").or_default() += r.pa_ring_rewinds;
                    *tot.entry("pa_census").or_default() += r.pa_census_scans;
                    *tot.entry("pa_census_entries").or_default() += r.pa_census_entries_scanned;
                    *tot.entry("pb_bytes").or_default() += r.pb_bytes;
                    *tot.entry("pb_lits").or_default() += r.pb_lits;
                    *tot.entry("pb_matches").or_default() += r.pb_matches;
                    *tot.entry("pb_match_bytes").or_default() += r.pb_match_bytes;
                    *tot.entry("pb_stored").or_default() += r.pb_stored_bytes;
                    *tot.entry("pb_compact_scans").or_default() += r.pb_compact_scans;
                    *tot.entry("pb_compactions").or_default() += r.pb_compactions;
                    *tot.entry("pb_collisions").or_default() += r.pb_collisions;
                    *tot.entry("pb_realiases").or_default() += r.pb_realiases;
                    *tot.entry("pb_fallbacks").or_default() += r.pb_fallbacks_to_pa;
                    *tot.entry("pb_segments").or_default() += r.pb_segments;
                    *tot.entry("pc_bytes").or_default() += r.pc_bytes;
                    *tot.entry("pc_lits").or_default() += r.pc_lits;
                    *tot.entry("pc_matches").or_default() += r.pc_matches;
                    *tot.entry("pc_match_bytes").or_default() += r.pc_match_bytes;
                    *tot.entry("pc_stored").or_default() += r.pc_stored_bytes;
                    *tot.entry("pa_low_dom_no_free").or_default() += r.pa_low_dom_no_free_bytes;
                    for t in 0..6 { tier_sum[t] += r.pb_bytes_by_tier[t]; }
                    max_aux = max_aux.max(r.peak_aux_bytes);
                    ibp_offs.push(r.first_ibp_off);
                    ext_offs.push(r.first_extinct_off);
                }

                let sb = tot["spec_bytes"].max(1) as f64;
                let pa_b = tot["pa_bytes"];
                let pb_b = tot["pb_bytes"];
                let pc_b = tot["pc_bytes"];
                let lut256_b = tier_sum[2] + tier_sum[3] + tier_sum[4] + tier_sum[5];
                println!(
                    "    IBP[{}]: PA={:.1}% PB={:.1}% PC={:.1}% | exec_tiers(<=8/<=16/lut256)={:.1}/{:.1}/{:.1}% | cmds={} rew={} cens={}({:.1}K ent) comp_sc={} comp={} coll={} fb={} segs={} | aux={}K",
                    cname,
                    100.0 * pa_b as f64 / sb,
                    100.0 * pb_b as f64 / sb,
                    100.0 * pc_b as f64 / sb,
                    100.0 * tier_sum[0] as f64 / sb,
                    100.0 * tier_sum[1] as f64 / sb,
                    100.0 * lut256_b as f64 / sb,
                    tot["pa_cmds"],
                    tot["pa_rewinds"],
                    tot["pa_census"],
                    tot["pa_census_entries"] as f64 / 1000.0,
                    tot["pb_compact_scans"],
                    tot["pb_compactions"],
                    tot["pb_collisions"],
                    tot["pb_fallbacks"],
                    tot["pb_segments"],
                    max_aux / 1024,
                );

                let row = format!(
                    concat!(
                        "  {{\n",
                        "    \"corpus\": \"{}\", \"chunk_kib\": {}, \"config\": \"{}\",\n",
                        "    \"gz_bytes\": {}, \"raw_bytes\": {}, \"n_chunks\": {},\n",
                        "    \"c0_bytes\": {}, \"c0_lits\": {}, \"c0_matches\": {}, \"c0_match_bytes\": {}, \"c0_stored\": {}, \"c0_dyn_blk\": {}, \"c0_fix_blk\": {},\n",
                        "    \"spec_bytes\": {}, \"spec_dyn_blk\": {}, \"spec_fix_blk\": {},\n",
                        "    \"pa_bytes\": {}, \"pa_lits\": {}, \"pa_matches\": {}, \"pa_match_bytes\": {}, \"pa_stored\": {}, \"pa_cmds\": {}, \"pa_sentinels\": {}, \"pa_rewinds\": {}, \"pa_census_scans\": {}, \"pa_census_entries\": {},\n",
                        "    \"pb_bytes\": {}, \"pb_lits\": {}, \"pb_matches\": {}, \"pb_match_bytes\": {}, \"pb_stored\": {},\n",
                        "    \"pb_tier8_bytes\": {}, \"pb_tier16_bytes\": {}, \"pb_tier32_bytes\": {}, \"pb_tier64_bytes\": {}, \"pb_tier128_bytes\": {}, \"pb_tier256_bytes\": {},\n",
                        "    \"pb_compact_scans\": {}, \"pb_compactions\": {}, \"pb_collisions\": {}, \"pb_realiases\": {}, \"pb_fallbacks\": {}, \"pb_segments\": {},\n",
                        "    \"pc_bytes\": {}, \"pc_lits\": {}, \"pc_matches\": {}, \"pc_match_bytes\": {}, \"pc_stored\": {},\n",
                        "    \"peak_aux_bytes\": {}, \"pa_low_dom_no_free_bytes\": {}, \"finder_scan_bytes\": {},\n",
                        "    \"diop_in_out_bytes\": {}, \"diop_spill_bytes\": {}, \"diop_self_overlap_bytes\": {}, \"diop_p2_new_cold_bytes\": {}, \"diop_bridge_4t_bytes\": {}, \"diop_bytes_shifted\": {}, \"diop_max_disp\": {}\n",
                        "  }}"
                    ),
                    fname, chunk_kib, cname,
                    data.len(), raw.len(), n_chunks,
                    chunk_raw[0], c0_lits, c0_matches, c0_match_bytes, c0_stored, c0_dyn, c0_fix,
                    tot["spec_bytes"], spec_dyn, spec_fix,
                    pa_b, tot["pa_lits"], tot["pa_matches"], tot["pa_match_bytes"], tot["pa_stored"], tot["pa_cmds"], tot["pa_sent"], tot["pa_rewinds"], tot["pa_census"], tot["pa_census_entries"],
                    pb_b, tot["pb_lits"], tot["pb_matches"], tot["pb_match_bytes"], tot["pb_stored"],
                    tier_sum[0], tier_sum[1], tier_sum[2], tier_sum[3], tier_sum[4], tier_sum[5],
                    tot["pb_compact_scans"], tot["pb_compactions"], tot["pb_collisions"], tot["pb_realiases"], tot["pb_fallbacks"], tot["pb_segments"],
                    pc_b, tot["pc_lits"], tot["pc_matches"], tot["pc_match_bytes"], tot["pc_stored"],
                    max_aux, tot["pa_low_dom_no_free"], finder_scan_bytes,
                    diop.total_placed_in_out, diop.total_overflow_spill, diop.self_overlap_bytes, diop.p2_new_cold_out_bytes, diop.p2_bridge_bytes_t4, diop.bytes_shifted, diop.max_chunk_disp
                );
                json_rows.push(row);
            }
        }
    }

    let out_json = format!("[\n{}\n]\n", json_rows.join(",\n"));
    let json_path = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv2_direct_output/calibration_enum.json";
    fs::write(json_path, out_json).expect("write json");
    println!("\nWrote exact calibration enumeration JSON to {}", json_path);
}
