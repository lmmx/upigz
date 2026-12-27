//! Differential semantic twins for:
//! - `Upigz.Huffman` (canonical Huffman validation, prefix-freeness, MSB-first decoding)
//! - `Upigz.BitDecoder` (RFC 1951 stored `00` + fixed `01` + dynamic `10` + RFC 1952 `FHCRC`)
//! - W3/W5 speculative dispatch parity across all 6 dispatch paths with poisoned candidates.

use crate::deflate::{
    crc32, write_dynamic_block, write_fixed_block, write_stored_block, BitWriter, DeflateDecoder,
    DEFLATE_WINDOW,
};
use crate::strengthened::{
    direct_suffix_decode, SplitOutcome, VECTOR_MEMBER_1, VECTOR_MEMBER_2, VECTOR_PAYLOAD_1,
    VECTOR_PAYLOAD_2,
};
use crate::w2::{encode_trailer, parse_trailer, RingLinear};
use crate::{
    decode_until_stop, resolve_lz77, run_chunked, BlockDecoder, BlockStep, BlockType, LZ77Symbol,
};

// =========================================================================
// Exact constants mirroring Upigz.BitDecoder / Upigz.CostSemantics / W5
// =========================================================================

/// RFC 1951 §3.2.7 permutation order for precode code lengths.
pub const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Exact byte literal of `Upigz.BitDecoder.vectorMember3`
/// (`FLG = 0x02`, `FHCRC = 0xC990`, dynamic Huffman `BTYPE = 10`, payload `b"cdcdc"`).
pub const VECTOR_MEMBER_3: &[u8] = &[
    31, 139, 8, 2, 0, 0, 0, 0, 0, 255, 144, 201, 13, 193, 1, 9, 0, 0, 0, 128, 160, 177, 245, 127,
    67, 33, 46, 236, 113, 79, 51, 5, 0, 0, 0,
];

pub const VECTOR_PAYLOAD_3: &[u8] = b"cdcdc";

/// W3 / W5 lowthread ring rewind threshold (`32768 + 65214 = 97982`).
pub const W3_REWIND_AT: usize = DEFLATE_WINDOW + 65214;
/// W5 highthread ring rewind threshold (`32768 + 163518 = 196286`).
pub const W5_HT_REWIND_AT: usize = DEFLATE_WINDOW + 163518;
/// W5 bypass-B2 input threshold (1 MiB).
pub const W5_BYPASS_B2_BYTES: usize = 1048576;
/// W5 minimum chunk threshold (64 KiB).
pub const W5_MIN_CHUNK_BYTES: usize = 65536;

// RFC 1951 §3.2.5 length base / extra-bit table (codes 257..=285).
const LEN_BASE_EXTRA: [(usize, usize); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];

// RFC 1951 §3.2.5 distance base / extra-bit table (codes 0..=29).
const DIST_BASE_EXTRA: [(usize, usize); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// Deterministic xorshift64* PRNG local to `dynamic_rfc`.
pub struct DynRng(pub u64);

impl DynRng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
}

#[derive(Default, Debug, Clone)]
pub struct DynamicRfcReport {
    pub huff_valid_cases: usize,
    pub huff_reject_cases: usize,
    pub huff_roundtrip_entries: usize,
    pub dyn_writer_cases: usize,
    pub dyn_overlap_cases: usize,
    pub dyn_handcrafted_cases: usize,
    pub lean_vector_cases: usize,
    pub rfc1952_header_cases: usize,
    pub malformed_reject_cases: usize,
    pub lean_negative_vector_cases: usize,
    pub dispatch_select_cases: usize,
    pub dispatch_valid_parity_cases: usize,
    pub dispatch_malformed_parity_cases: usize,
    pub dispatch_rewind_events: usize,
}

// =========================================================================
// 1. Upigz.Huffman twin
// =========================================================================

/// Mirror of `Upigz.Huffman.HuffEntry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HuffEntry {
    pub sym: usize,
    pub len: usize,
    pub code: usize,
}

/// Mirror of `Upigz.Huffman.HuffTable`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HuffTable {
    pub max_bits: usize,
    pub entries: Vec<HuffEntry>,
}

/// Mirror of `Upigz.Huffman.TreeKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    Precode,
    LitLen,
    Dist,
}

/// Mirror of `Upigz.Huffman.maxBitsOf`.
pub fn max_bits_of(kind: TreeKind) -> usize {
    match kind {
        TreeKind::Precode => 7,
        TreeKind::LitLen => 15,
        TreeKind::Dist => 15,
    }
}

/// Mirror of `Upigz.Huffman.blCount`.
pub fn bl_count(lens: &[usize], l: usize) -> usize {
    lens.iter().filter(|&&x| x == l).count()
}

/// Mirror of `Upigz.Huffman.countNonZero`.
pub fn count_non_zero(lens: &[usize]) -> usize {
    lens.iter().filter(|&&x| x > 0).count()
}

/// Mirror of `Upigz.Huffman.kraftCheckLoop`.
fn kraft_check_loop(lens: &[usize], cur_max: usize, l: usize, avail: usize) -> Option<usize> {
    if cur_max == 0 {
        return Some(avail);
    }
    let c = bl_count(lens, l);
    let twice = avail.checked_mul(2)?;
    if c <= twice {
        kraft_check_loop(lens, cur_max - 1, l + 1, twice - c)
    } else {
        None
    }
}

/// Mirror of `Upigz.Huffman.kraftCheck`.
pub fn kraft_check(lens: &[usize], max_bits: usize) -> Option<usize> {
    kraft_check_loop(lens, max_bits, 1, 1)
}

/// Mirror of `Upigz.Huffman.validateLens`.
pub fn validate_lens(kind: TreeKind, lens: &[usize]) -> bool {
    match kind {
        TreeKind::Precode => {
            lens.len() == 19
                && lens.iter().all(|&l| l <= 7)
                && kraft_check(lens, 7) == Some(0)
        }
        TreeKind::LitLen => {
            (257..=286).contains(&lens.len())
                && lens.iter().all(|&l| l <= 15)
                && lens.get(256).copied().unwrap_or(0) > 0
                && match kraft_check(lens, 15) {
                    None => false,
                    Some(left) => {
                        left == 0 || (count_non_zero(lens) == 1 && bl_count(lens, 1) == 1)
                    }
                }
        }
        TreeKind::Dist => {
            (1..=30).contains(&lens.len())
                && lens.iter().all(|&l| l <= 15)
                && match kraft_check(lens, 15) {
                    None => false,
                    Some(left) => {
                        count_non_zero(lens) == 0
                            || left == 0
                            || (count_non_zero(lens) == 1 && bl_count(lens, 1) == 1)
                    }
                }
        }
    }
}

/// Mirror of `Upigz.Huffman.assignLevel`.
fn assign_level(l: usize, mut next_code: usize, sym_idx: usize, lens: &[usize]) -> (usize, Vec<HuffEntry>) {
    let mut entries = Vec::new();
    for (offset, &len) in lens.iter().enumerate() {
        if len == l {
            entries.push(HuffEntry {
                sym: sym_idx + offset,
                len: l,
                code: next_code,
            });
            next_code += 1;
        }
    }
    (next_code, entries)
}

/// Mirror of `Upigz.Huffman.buildCanonicalEntriesLoop`.
fn build_canonical_entries_loop(lens: &[usize], rem: usize, l: usize, next_code: usize) -> Vec<HuffEntry> {
    if rem == 0 {
        return Vec::new();
    }
    let (nc_next, mut level_entries) = assign_level(l, next_code, 0, lens);
    let tail = build_canonical_entries_loop(lens, rem - 1, l + 1, nc_next * 2);
    level_entries.extend(tail);
    level_entries
}

/// Mirror of `Upigz.Huffman.buildCanonicalEntries`.
pub fn build_canonical_entries(lens: &[usize], max_bits: usize) -> Vec<HuffEntry> {
    build_canonical_entries_loop(lens, max_bits, 1, 0)
}

/// Mirror of `Upigz.Huffman.buildHuffTable`.
pub fn build_huff_table(kind: TreeKind, lens: &[usize]) -> Option<HuffTable> {
    if validate_lens(kind, lens) {
        let max_bits = max_bits_of(kind);
        Some(HuffTable {
            max_bits,
            entries: build_canonical_entries(lens, max_bits),
        })
    } else {
        None
    }
}

/// Mirror of `Upigz.Huffman.msbBit`.
pub fn msb_bit(code: usize, len: usize, i: usize) -> bool {
    ((code >> (len - 1 - i)) & 1) == 1
}

/// Mirror of `Upigz.Huffman.PrefixFree`.
pub fn prefix_free(entries: &[HuffEntry]) -> bool {
    for e1 in entries {
        for e2 in entries {
            if e1 != e2 && e1.len <= e2.len {
                let shift = e2.len - e1.len;
                if (e2.code >> shift) == e1.code {
                    return false;
                }
            }
        }
    }
    true
}

/// Mirror of `Upigz.Huffman.findExactEntry`.
pub fn find_exact_entry(entries: &[HuffEntry], len: usize, code: usize) -> Option<usize> {
    entries
        .iter()
        .find(|e| e.len == len && e.code == code)
        .map(|e| e.sym)
}

/// Mirror of `Upigz.Huffman.decodeHuffLoop`.
fn decode_huff_loop<F>(
    entries: &[HuffEntry],
    bit_at: &F,
    rem: usize,
    len: usize,
    acc: usize,
    bit_pos: usize,
) -> Option<(usize, usize)>
where
    F: Fn(usize) -> Option<bool>,
{
    if rem == 0 {
        return None;
    }
    let b = bit_at(bit_pos)?;
    let acc_next = acc * 2 + usize::from(b);
    let len_next = len + 1;
    if let Some(sym) = find_exact_entry(entries, len_next, acc_next) {
        Some((sym, bit_pos + 1))
    } else {
        decode_huff_loop(entries, bit_at, rem - 1, len_next, acc_next, bit_pos + 1)
    }
}

/// Mirror of `Upigz.Huffman.decodeHuff`.
pub fn decode_huff<F>(tbl: &HuffTable, bit_at: &F, bit_pos: usize) -> Option<(usize, usize)>
where
    F: Fn(usize) -> Option<bool>,
{
    decode_huff_loop(&tbl.entries, bit_at, tbl.max_bits, 0, 0, bit_pos)
}

/// Mirror of `Upigz.Huffman.fixedLitLenLens` (288 symbols, Kraft-complete).
pub fn fixed_lit_len_lens() -> Vec<usize> {
    let mut v = Vec::with_capacity(288);
    v.resize(144, 8);
    v.resize(144 + 112, 9);
    v.resize(144 + 112 + 24, 7);
    v.resize(288, 8);
    v
}

// =========================================================================
// 2. Upigz.BitDecoder twin (stored 00 + fixed 01 + dynamic 10 + FHCRC)
// =========================================================================

/// Mirror of `Upigz.BitDecoder.readBit`.
pub fn read_bit(bs: &[u8], bit_pos: usize) -> Option<bool> {
    let byte = *bs.get(bit_pos / 8)?;
    Some(((byte >> (bit_pos % 8)) & 1) == 1)
}

/// Mirror of `Upigz.BitDecoder.readBitsLSB`.
pub fn read_bits_lsb(bs: &[u8], bit_pos: usize, k: usize) -> Option<(usize, usize)> {
    if k == 0 {
        return if bit_pos <= bs.len() * 8 {
            Some((0, bit_pos))
        } else {
            None
        };
    }
    let end = bit_pos.checked_add(k)?;
    if end > bs.len() * 8 {
        return None;
    }
    let mut val = 0usize;
    for i in 0..k {
        if read_bit(bs, bit_pos + i)? {
            val |= 1 << i;
        }
    }
    Some((val, end))
}

/// Mirror of `Upigz.BitDecoder.readBitsMSB`.
pub fn read_bits_msb(bs: &[u8], bit_pos: usize, k: usize) -> Option<(usize, usize)> {
    if k == 0 {
        return if bit_pos <= bs.len() * 8 {
            Some((0, bit_pos))
        } else {
            None
        };
    }
    let mut val = 0usize;
    let mut cur = bit_pos;
    for _ in 0..k {
        let b = read_bit(bs, cur)?;
        val = (val << 1) | usize::from(b);
        cur += 1;
    }
    Some((val, cur))
}

/// Mirror of `Upigz.BitDecoder.readU16LE`.
pub fn read_u16_le(bs: &[u8], pos: usize) -> Option<usize> {
    let b0 = *bs.get(pos)? as usize;
    let b1 = *bs.get(pos + 1)? as usize;
    Some(b0 | (b1 << 8))
}

fn skip_null_terminated(bs: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        let b = *bs.get(pos)?;
        pos += 1;
        if b == 0 {
            return Some(pos);
        }
    }
}

/// Mirror of `Upigz.BitDecoder.verifyGzipFHCRC`.
pub fn verify_gzip_fhcrc(bs: &[u8], flg: usize, pos: usize) -> Option<usize> {
    if (flg & 2) != 0 {
        let want = read_u16_le(bs, pos)?;
        let got = (crc32(&bs[..pos]) as usize) & 0xFFFF;
        if want == got {
            Some(pos + 2)
        } else {
            None
        }
    } else {
        Some(pos)
    }
}

/// Mirror of `Upigz.BitDecoder.parseGzipHeader` (with verified `FHCRC`).
pub fn parse_gzip_header(bs: &[u8]) -> Option<usize> {
    if bs.len() < 10 {
        return None;
    }
    let (b0, b1, b2, flg) = (bs[0], bs[1], bs[2], bs[3]);
    if b0 != 0x1F || b1 != 0x8B || b2 != 0x08 || (flg & 0xE0) != 0 {
        return None;
    }
    let mut pos = 10usize;
    if (flg & 0x04) != 0 {
        let xlen = read_u16_le(bs, 10)?;
        pos = 12usize.checked_add(xlen)?;
        if pos > bs.len() {
            return None;
        }
    }
    if (flg & 0x08) != 0 {
        pos = skip_null_terminated(bs, pos)?;
    }
    if (flg & 0x10) != 0 {
        pos = skip_null_terminated(bs, pos)?;
    }
    verify_gzip_fhcrc(bs, flg as usize, pos)
}

/// Mirror of `Upigz.BitDecoder.decodeStoredBlock`.
pub fn decode_stored_block(bs: &[u8], bit_pos: usize) -> Option<(usize, Vec<LZ77Symbol>)> {
    let bp = bit_pos.div_ceil(8);
    let len = read_u16_le(bs, bp)?;
    let nlen = read_u16_le(bs, bp + 2)?;
    if len + nlen != 65535 {
        return None;
    }
    let start = bp + 4;
    if start + len > bs.len() {
        return None;
    }
    let syms = bs[start..start + len]
        .iter()
        .copied()
        .map(LZ77Symbol::Literal)
        .collect();
    Some(((start + len) * 8, syms))
}

/// Mirror of `Upigz.BitDecoder.lengthBaseExtra`.
pub fn length_base_extra(sym: usize) -> Option<(usize, usize)> {
    LEN_BASE_EXTRA.get(sym.checked_sub(257)?).copied()
}

/// Mirror of `Upigz.BitDecoder.distBaseExtra`.
pub fn dist_base_extra(code: usize) -> Option<(usize, usize)> {
    DIST_BASE_EXTRA.get(code).copied()
}

/// Mirror of `Upigz.BitDecoder.decodeFixedLitLen`.
pub fn decode_fixed_lit_len(bs: &[u8], bit_pos: usize) -> Option<(usize, usize)> {
    let (c7, p7) = read_bits_msb(bs, bit_pos, 7)?;
    if c7 <= 23 {
        return Some((p7, 256 + c7));
    }
    let b8 = read_bit(bs, p7)?;
    let c8 = (c7 << 1) | usize::from(b8);
    if (48..=191).contains(&c8) {
        Some((p7 + 1, c8 - 48))
    } else if (192..=197).contains(&c8) {
        Some((p7 + 1, 280 + (c8 - 192)))
    } else if (198..=199).contains(&c8) {
        None
    } else {
        let b9 = read_bit(bs, p7 + 1)?;
        let c9 = (c8 << 1) | usize::from(b9);
        if (400..=511).contains(&c9) {
            Some((p7 + 2, 144 + (c9 - 400)))
        } else {
            None
        }
    }
}

/// Mirror of `Upigz.BitDecoder.decodeFixedDist`.
pub fn decode_fixed_dist(bs: &[u8], bit_pos: usize) -> Option<(usize, usize)> {
    let (code, p5) = read_bits_msb(bs, bit_pos, 5)?;
    let (base, extra_bits) = dist_base_extra(code)?;
    let (extra, next) = read_bits_lsb(bs, p5, extra_bits)?;
    Some((next, base + extra))
}

/// Mirror of `Upigz.BitDecoder.decodeFixedBody`.
pub fn decode_fixed_body(bs: &[u8], mut bit_pos: usize) -> Option<(usize, Vec<LZ77Symbol>)> {
    let mut fuel = bs.len().saturating_mul(8).saturating_sub(bit_pos);
    let mut syms = Vec::new();
    loop {
        if fuel == 0 {
            return None;
        }
        fuel -= 1;
        let (p1, sym) = decode_fixed_lit_len(bs, bit_pos)?;
        if sym < 256 {
            syms.push(LZ77Symbol::Literal(sym as u8));
            bit_pos = p1;
        } else if sym == 256 {
            return Some((p1, syms));
        } else {
            let (base, extra_bits) = length_base_extra(sym)?;
            let (extra, p2) = read_bits_lsb(bs, p1, extra_bits)?;
            let (p3, dist) = decode_fixed_dist(bs, p2)?;
            syms.push(LZ77Symbol::Reference {
                len: base + extra,
                dist,
            });
            bit_pos = p3;
        }
    }
}

/// Mirror of `Upigz.BitDecoder.readPrecodeLens`.
pub fn read_precode_lens(bs: &[u8], mut bit_pos: usize, hclen: usize) -> Option<(usize, Vec<usize>)> {
    let mut acc = vec![0usize; 19];
    for idx in 0..hclen {
        let &sym = CL_ORDER.get(idx)?;
        let (val, next) = read_bits_lsb(bs, bit_pos, 3)?;
        acc[sym] = val;
        bit_pos = next;
    }
    if bit_pos <= bs.len() * 8 {
        Some((bit_pos, acc))
    } else {
        None
    }
}

/// Mirror of `Upigz.BitDecoder.decodeCodeLengths`.
pub fn decode_code_lengths(
    pre_tbl: &HuffTable,
    bs: &[u8],
    mut bit_pos: usize,
    total: usize,
) -> Option<(usize, Vec<usize>)> {
    let mut fuel = total;
    let mut acc = Vec::with_capacity(total);
    let bit_at = |q: usize| read_bit(bs, q);
    loop {
        if acc.len() == total {
            return if bit_pos <= bs.len() * 8 {
                Some((bit_pos, acc))
            } else {
                None
            };
        }
        if acc.len() > total || fuel == 0 {
            return None;
        }
        fuel -= 1;
        let (sym, p1) = decode_huff(pre_tbl, &bit_at, bit_pos)?;
        if sym < 16 {
            acc.push(sym);
            bit_pos = p1;
        } else if sym == 16 {
            let &prev = acc.last()?;
            let (extra, p2) = read_bits_lsb(bs, p1, 2)?;
            let rep = 3 + extra;
            if acc.len() + rep > total {
                return None;
            }
            for _ in 0..rep {
                acc.push(prev);
            }
            bit_pos = p2;
        } else if sym == 17 {
            let (extra, p2) = read_bits_lsb(bs, p1, 3)?;
            let rep = 3 + extra;
            if acc.len() + rep > total {
                return None;
            }
            for _ in 0..rep {
                acc.push(0);
            }
            bit_pos = p2;
        } else if sym == 18 {
            let (extra, p2) = read_bits_lsb(bs, p1, 7)?;
            let rep = 11 + extra;
            if acc.len() + rep > total {
                return None;
            }
            for _ in 0..rep {
                acc.push(0);
            }
            bit_pos = p2;
        } else {
            return None;
        }
    }
}

/// Mirror of `Upigz.BitDecoder.decodeDynamicHeader`.
pub fn decode_dynamic_header(bs: &[u8], bit_pos: usize) -> Option<(usize, HuffTable, HuffTable)> {
    let (hlit_raw, p1) = read_bits_lsb(bs, bit_pos, 5)?;
    let (hdist_raw, p2) = read_bits_lsb(bs, p1, 5)?;
    let (hclen_raw, p3) = read_bits_lsb(bs, p2, 4)?;
    let hlit = hlit_raw + 257;
    let hdist = hdist_raw + 1;
    let hclen = hclen_raw + 4;
    if hlit > 286 || hdist > 30 {
        return None;
    }
    let (p_pre, pre_lens) = read_precode_lens(bs, p3, hclen)?;
    let pre_tbl = build_huff_table(TreeKind::Precode, &pre_lens)?;
    let (p_lens, all_lens) = decode_code_lengths(&pre_tbl, bs, p_pre, hlit + hdist)?;
    let lit_tbl = build_huff_table(TreeKind::LitLen, &all_lens[..hlit])?;
    let dist_tbl = build_huff_table(TreeKind::Dist, &all_lens[hlit..])?;
    Some((p_lens, lit_tbl, dist_tbl))
}

/// Mirror of `Upigz.BitDecoder.decodeDynamicBody`.
pub fn decode_dynamic_body(
    lit_tbl: &HuffTable,
    dist_tbl: &HuffTable,
    bs: &[u8],
    mut bit_pos: usize,
) -> Option<(usize, Vec<LZ77Symbol>)> {
    let mut fuel = bs.len().saturating_mul(8).saturating_sub(bit_pos);
    let mut syms = Vec::new();
    let bit_at = |q: usize| read_bit(bs, q);
    loop {
        if fuel == 0 {
            return None;
        }
        fuel -= 1;
        let (sym, p1) = decode_huff(lit_tbl, &bit_at, bit_pos)?;
        if sym < 256 {
            syms.push(LZ77Symbol::Literal(sym as u8));
            bit_pos = p1;
        } else if sym == 256 {
            return Some((p1, syms));
        } else {
            let (base, extra_bits) = length_base_extra(sym)?;
            let (extra, p2) = read_bits_lsb(bs, p1, extra_bits)?;
            let (dcode, p3) = decode_huff(dist_tbl, &bit_at, p2)?;
            let (dbase, dextra_bits) = dist_base_extra(dcode)?;
            let (dextra, p4) = read_bits_lsb(bs, p3, dextra_bits)?;
            syms.push(LZ77Symbol::Reference {
                len: base + extra,
                dist: dbase + dextra,
            });
            bit_pos = p4;
        }
    }
}

/// Mirror of `Upigz.BitDecoder.decodeDynamicBlock`.
pub fn decode_dynamic_block(bs: &[u8], bit_pos: usize) -> Option<(usize, Vec<LZ77Symbol>)> {
    let (p_body, lit_tbl, dist_tbl) = decode_dynamic_header(bs, bit_pos)?;
    decode_dynamic_body(&lit_tbl, &dist_tbl, bs, p_body)
}

/// Mirror of `Upigz.BitDecoder.decodeDeflateBlockStep`.
pub fn decode_deflate_block_step(bs: &[u8], bit_pos: usize) -> Option<BlockStep> {
    let bfinal = read_bit(bs, bit_pos)?;
    let (btype, p3) = read_bits_lsb(bs, bit_pos + 1, 2)?;
    match btype {
        0 => {
            let (next_bitpos, syms) = decode_stored_block(bs, p3)?;
            Some(BlockStep {
                next_bitpos,
                bfinal,
                btype: BlockType::Stored,
                syms,
            })
        }
        1 => {
            let (next_bitpos, syms) = decode_fixed_body(bs, p3)?;
            Some(BlockStep {
                next_bitpos,
                bfinal,
                btype: BlockType::Fixed,
                syms,
            })
        }
        2 => {
            let (next_bitpos, syms) = decode_dynamic_block(bs, p3)?;
            Some(BlockStep {
                next_bitpos,
                bfinal,
                btype: BlockType::Dynamic,
                syms,
            })
        }
        _ => None,
    }
}

/// Full RFC 1951 `BlockDecoder` supporting stored (`00`), fixed (`01`), and dynamic (`10`).
pub struct DynamicRfc1951Decoder<'a> {
    pub data: &'a [u8],
}

impl<'a> BlockDecoder for DynamicRfc1951Decoder<'a> {
    fn step(&self, bitpos: usize) -> Option<BlockStep> {
        decode_deflate_block_step(self.data, bitpos)
    }
}

/// Mirror of `Upigz.BitDecoder.decodeDeflateStream`.
pub fn decode_deflate_stream(bs: &[u8], mut bit_pos: usize) -> Option<(usize, Vec<LZ77Symbol>)> {
    let mut fuel = bs.len().saturating_mul(8).saturating_sub(bit_pos);
    let mut syms = Vec::new();
    loop {
        if fuel == 0 {
            return None;
        }
        fuel -= 1;
        let st = decode_deflate_block_step(bs, bit_pos)?;
        assert!(st.next_bitpos > bit_pos, "BlockDecoder progress violated");
        syms.extend_from_slice(&st.syms);
        bit_pos = st.next_bitpos;
        if st.bfinal {
            return Some((bit_pos, syms));
        }
    }
}

/// Mirror of `Upigz.BitDecoder.decodeGzipMemberOne`.
pub fn decode_gzip_member_one(bs: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let hdr_end = parse_gzip_header(bs)?;
    let (end_bit, syms) = decode_deflate_stream(bs, hdr_end * 8)?;
    let trailer_pos = end_bit.div_ceil(8);
    if trailer_pos + 8 > bs.len() {
        return None;
    }
    let (want_crc, want_isize) = parse_trailer(&bs[trailer_pos..trailer_pos + 8])?;
    let payload = resolve_lz77(&syms, &[])?;
    if crc32(&payload) != want_crc || (payload.len() as u32) != want_isize {
        return None;
    }
    Some((payload, &bs[trailer_pos + 8..]))
}

/// Mirror of `decodeAllMembers rfc1952MemberDecoder`.
pub fn decode_all_members(mut bs: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    while !bs.is_empty() {
        let (payload, rest) = decode_gzip_member_one(bs)?;
        assert!(rest.len() < bs.len(), "MemberDecoder progress violated");
        out.extend_from_slice(&payload);
        bs = rest;
    }
    Some(out)
}

// =========================================================================
// 3. W3 / W5 speculative dispatch parity twin
// =========================================================================

/// Exact dispatch path enum covering W3/W5 speculative execution modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W5DispatchPath {
    Direct1T,
    W3M3aTokenRing,
    W5HighThreadTokenRing,
    W5HighThread6A,
    W5SplitDirect2T,
    FallbackDirect,
}

pub const ALL_W5_DISPATCH_PATHS: [W5DispatchPath; 6] = [
    W5DispatchPath::Direct1T,
    W5DispatchPath::W3M3aTokenRing,
    W5DispatchPath::W5HighThreadTokenRing,
    W5DispatchPath::W5HighThread6A,
    W5DispatchPath::W5SplitDirect2T,
    W5DispatchPath::FallbackDirect,
];

/// Dispatch selector over threads, input byte length, and 6A / SplitDirect eligibility.
pub fn select_w5_dispatch(
    threads: usize,
    input_len: usize,
    allow_6a: bool,
    split_direct_ok: bool,
) -> W5DispatchPath {
    if threads <= 1 || input_len < W5_MIN_CHUNK_BYTES {
        W5DispatchPath::Direct1T
    } else if threads == 2 && split_direct_ok && input_len >= W5_BYPASS_B2_BYTES {
        W5DispatchPath::W5SplitDirect2T
    } else if threads >= 4 && allow_6a && input_len >= W5_BYPASS_B2_BYTES {
        W5DispatchPath::W5HighThread6A
    } else if threads >= 4 {
        W5DispatchPath::W5HighThreadTokenRing
    } else {
        W5DispatchPath::W3M3aTokenRing
    }
}

/// Replay `syms` through `w2::RingLinear` at the given rewind threshold, returning
/// `None` on any invalid back-reference (`dist == 0` or `dist > emitted`).
fn replay_via_ring_linear(syms: &[LZ77Symbol], rewind_at: usize) -> Option<(Vec<u8>, usize)> {
    let init = vec![None; DEFLATE_WINDOW];
    let mut ring = RingLinear::new(DEFLATE_WINDOW, rewind_at, &init);
    let mut out = Vec::new();
    let mut rewinds = 0usize;
    let mut cursor = DEFLATE_WINDOW;
    for &sym in syms {
        match sym {
            LZ77Symbol::Literal(b) => {
                if cursor >= rewind_at {
                    rewinds += 1;
                    cursor = DEFLATE_WINDOW;
                }
                ring.push_lit(Some(b));
                cursor += 1;
                out.push(b);
            }
            LZ77Symbol::EndOfBlock => return Some((out, rewinds)),
            LZ77Symbol::Reference { len, dist } => {
                if cursor >= rewind_at {
                    rewinds += 1;
                    cursor = DEFLATE_WINDOW;
                }
                if dist == 0 || dist > out.len() || dist > DEFLATE_WINDOW {
                    return None;
                }
                let start = out.len() - dist;
                let mut copied = Vec::with_capacity(len);
                for i in 0..len {
                    copied.push(out[start + (i % dist)]);
                }
                if !ring.push_match(len, dist) {
                    return None;
                }
                cursor += len;
                out.extend_from_slice(&copied);
            }
        }
    }
    let tail_n = out.len().min(DEFLATE_WINDOW);
    let ring_tail = ring.tail();
    let expected_start = out.len() - tail_n;
    for i in 0..tail_n {
        assert_eq!(ring_tail[DEFLATE_WINDOW - tail_n + i], Some(out[expected_start + i]));
    }
    Some((out, rewinds))
}

fn replay_via_6a(syms: &[LZ77Symbol]) -> Option<Vec<u8>> {
    if syms.len() < 2 {
        return resolve_lz77(syms, &[]);
    }
    let mid = syms.len() / 2;
    let prefix_out = resolve_lz77(&syms[..mid], &[])?;
    let win_start = prefix_out.len().saturating_sub(DEFLATE_WINDOW);
    let mid_win = &prefix_out[win_start..];
    let tail_out = direct_suffix_decode(&syms[mid..], mid_win)?;
    let mut full = prefix_out;
    full.extend_from_slice(&tail_out);
    Some(full)
}

fn replay_via_split_direct_2t(syms: &[LZ77Symbol]) -> Option<Vec<u8>> {
    if syms.len() < 3 {
        let full = resolve_lz77(syms, &[])?;
        return Some(SplitOutcome::FallbackDirect(full).bytes());
    }
    let c1 = syms.len() / 3;
    let c2 = (syms.len() * 2) / 3;
    let p = resolve_lz77(&syms[..c1], &[])?;
    let a_full = resolve_lz77(&syms[c1..c2], &p)?;
    let a = a_full[p.len()..].to_vec();
    let b_full = resolve_lz77(&syms[c2..], &a_full)?;
    let b = b_full[a_full.len()..].to_vec();
    Some(SplitOutcome::HitSplit { p, a, b }.bytes())
}

fn decode_member_syms_speculative(
    member_bs: &[u8],
    hdr_end: usize,
    candidates: &[usize],
) -> Option<Vec<LZ77Symbol>> {
    let dec = DynamicRfc1951Decoder { data: member_bs };
    let start_bit = hdr_end * 8;
    let (end_pos, fin, mut syms, _accepted, _rejected) = run_chunked(&dec, start_bit, candidates)?;
    if !fin {
        let (_end2, fin2, rest) = decode_until_stop(&dec, end_pos, usize::MAX)?;
        if !fin2 {
            return None;
        }
        syms.extend_from_slice(&rest);
    }
    Some(syms)
}

/// Decode all gzip members through an explicit `W5DispatchPath` with potentially poisoned
/// candidate offsets (empty, unsorted, duplicate, mid-bit, past-EOF).
pub fn decode_all_members_with_dispatch(
    mut bs: &[u8],
    path: W5DispatchPath,
    poisoned_candidates: &[usize],
) -> Option<(Vec<u8>, usize)> {
    let mut full = Vec::new();
    let mut rewinds = 0usize;
    while !bs.is_empty() {
        let hdr_end = parse_gzip_header(bs)?;
        let (end_bit, syms) = match path {
            W5DispatchPath::Direct1T | W5DispatchPath::FallbackDirect => {
                decode_deflate_stream(bs, hdr_end * 8)?
            }
            W5DispatchPath::W3M3aTokenRing
            | W5DispatchPath::W5HighThreadTokenRing
            | W5DispatchPath::W5HighThread6A
            | W5DispatchPath::W5SplitDirect2T => {
                let spec_syms = decode_member_syms_speculative(bs, hdr_end, poisoned_candidates)?;
                let (seq_end, _) = decode_deflate_stream(bs, hdr_end * 8)?;
                (seq_end, spec_syms)
            }
        };
        let payload = match path {
            W5DispatchPath::Direct1T | W5DispatchPath::FallbackDirect => resolve_lz77(&syms, &[])?,
            W5DispatchPath::W3M3aTokenRing => {
                let (out, rw) = replay_via_ring_linear(&syms, W3_REWIND_AT)?;
                rewinds += rw;
                out
            }
            W5DispatchPath::W5HighThreadTokenRing => {
                let (out, rw) = replay_via_ring_linear(&syms, W5_HT_REWIND_AT)?;
                rewinds += rw;
                out
            }
            W5DispatchPath::W5HighThread6A => replay_via_6a(&syms)?,
            W5DispatchPath::W5SplitDirect2T => replay_via_split_direct_2t(&syms)?,
        };
        let trailer_pos = end_bit.div_ceil(8);
        if trailer_pos + 8 > bs.len() {
            return None;
        }
        let (want_crc, want_isize) = parse_trailer(&bs[trailer_pos..trailer_pos + 8])?;
        if crc32(&payload) != want_crc || (payload.len() as u32) != want_isize {
            return None;
        }
        full.extend_from_slice(&payload);
        bs = &bs[trailer_pos + 8..];
    }
    Some((full, rewinds))
}

// =========================================================================
// Encoding helpers for handcrafted dynamic blocks & gzip headers
// =========================================================================

fn canonical_codes_usize(lens: &[usize]) -> Vec<usize> {
    let mut counts = [0usize; 16];
    for &l in lens {
        if l > 0 {
            counts[l] += 1;
        }
    }
    let mut code = 0usize;
    let mut next_code = [0usize; 16];
    for bits in 1..=15 {
        code = (code + counts[bits - 1]) << 1;
        next_code[bits] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                0
            } else {
                let c = next_code[l];
                next_code[l] += 1;
                c
            }
        })
        .collect()
}

fn encode_len_sym(len: usize) -> (usize, u32, u8) {
    assert!((3..=258).contains(&len));
    if len == 258 {
        return (285, 0, 0);
    }
    for i in (0..28).rev() {
        if len >= LEN_BASE_EXTRA[i].0 {
            return (
                257 + i,
                (len - LEN_BASE_EXTRA[i].0) as u32,
                LEN_BASE_EXTRA[i].1 as u8,
            );
        }
    }
    unreachable!()
}

fn encode_dist_sym(dist: usize) -> (usize, u32, u8) {
    assert!((1..=DEFLATE_WINDOW).contains(&dist));
    for i in (0..30).rev() {
        if dist >= DIST_BASE_EXTRA[i].0 {
            return (
                i,
                (dist - DIST_BASE_EXTRA[i].0) as u32,
                DIST_BASE_EXTRA[i].1 as u8,
            );
        }
    }
    unreachable!()
}

/// Code-length RLE token emitted inside a dynamic block header.
#[derive(Clone, Copy, Debug)]
enum ClTok {
    Lit(usize),
    Rep16(usize), // extra in 0..=3 (repeats 3..=6 times)
    Rep17(usize), // extra in 0..=7 (repeats zero 3..=10 times)
    Rep18(usize), // extra in 0..=127 (repeats zero 11..=138 times)
}

impl ClTok {
    fn sym(self) -> usize {
        match self {
            ClTok::Lit(v) => v,
            ClTok::Rep16(_) => 16,
            ClTok::Rep17(_) => 17,
            ClTok::Rep18(_) => 18,
        }
    }
}

fn write_cl_tokens(bw: &mut BitWriter, cl_codes: &[usize], cl_lens: &[usize], toks: &[ClTok]) {
    for &tok in toks {
        let s = tok.sym();
        bw.write_code(cl_codes[s] as u32, cl_lens[s] as u8);
        match tok {
            ClTok::Lit(_) => {}
            ClTok::Rep16(extra) => bw.write_bits(extra as u32, 2),
            ClTok::Rep17(extra) => bw.write_bits(extra as u32, 3),
            ClTok::Rep18(extra) => bw.write_bits(extra as u32, 7),
        }
    }
}

fn write_dynamic_custom(
    bw: &mut BitWriter,
    bfinal: bool,
    hlit: usize,
    hdist: usize,
    hclen: usize,
    cl_lens: &[usize; 19],
    cl_toks: &[ClTok],
    lit_lens: &[usize],
    dist_lens: &[usize],
    syms: &[LZ77Symbol],
) {
    let cl_codes = canonical_codes_usize(cl_lens);
    let lit_codes = canonical_codes_usize(lit_lens);
    let dist_codes = canonical_codes_usize(dist_lens);

    bw.write_bits(bfinal as u32, 1);
    bw.write_bits(2, 2);
    bw.write_bits((hlit - 257) as u32, 5);
    bw.write_bits((hdist - 1) as u32, 5);
    bw.write_bits((hclen - 4) as u32, 4);
    for &sym in &CL_ORDER[..hclen] {
        bw.write_bits(cl_lens[sym] as u32, 3);
    }
    write_cl_tokens(bw, &cl_codes, cl_lens, cl_toks);
    for &s in syms {
        match s {
            LZ77Symbol::Literal(b) => {
                let idx = b as usize;
                bw.write_code(lit_codes[idx] as u32, lit_lens[idx] as u8);
            }
            LZ77Symbol::Reference { len, dist } => {
                let (lsym, lextra, lbits) = encode_len_sym(len);
                let (dsym, dextra, dbits) = encode_dist_sym(dist);
                bw.write_code(lit_codes[lsym] as u32, lit_lens[lsym] as u8);
                bw.write_bits(lextra, lbits);
                bw.write_code(dist_codes[dsym] as u32, dist_lens[dsym] as u8);
                bw.write_bits(dextra, dbits);
            }
            LZ77Symbol::EndOfBlock => break,
        }
    }
    bw.write_code(lit_codes[256] as u32, lit_lens[256] as u8);
}

fn wrap_gzip_custom(
    raw_deflate: &[u8],
    uncompressed: &[u8],
    fextra: Option<&[u8]>,
    fname: Option<&[u8]>,
    fcomment: Option<&[u8]>,
    fhcrc: bool,
) -> Vec<u8> {
    let mut flg = 0u8;
    if fextra.is_some() {
        flg |= 0x04;
    }
    if fname.is_some() {
        flg |= 0x08;
    }
    if fcomment.is_some() {
        flg |= 0x10;
    }
    if fhcrc {
        flg |= 0x02;
    }
    let mut out = vec![0x1F, 0x8B, 0x08, flg, 0, 0, 0, 0, 0x00, 0xFF];
    if let Some(ex) = fextra {
        out.extend_from_slice(&(ex.len() as u16).to_le_bytes());
        out.extend_from_slice(ex);
    }
    if let Some(name) = fname {
        out.extend_from_slice(name);
        out.push(0);
    }
    if let Some(cmt) = fcomment {
        out.extend_from_slice(cmt);
        out.push(0);
    }
    if fhcrc {
        let hcrc = (crc32(&out) & 0xFFFF) as u16;
        out.extend_from_slice(&hcrc.to_le_bytes());
    }
    out.extend_from_slice(raw_deflate);
    out.extend_from_slice(&encode_trailer(crc32(uncompressed), uncompressed.len() as u32));
    out
}

/// Build a valid Kraft-complete code-length vector of `total_syms` symbols reaching max depth `15`
/// by iteratively splitting leaf `0`: `[1, 2, 3, ..., 14, 15, 15]`, padded with zeros.
fn depth15_lens(total_syms: usize, start_sym: usize) -> Vec<usize> {
    let mut lens = vec![0usize; total_syms];
    for d in 1..=14usize {
        lens[start_sym + d - 1] = d;
    }
    lens[start_sym + 14] = 15;
    lens[start_sym + 15] = 15;
    lens
}

fn check_valid_table(kind: TreeKind, lens: &[usize], rep: &mut DynamicRfcReport) -> HuffTable {
    let tbl = build_huff_table(kind, lens).expect("table must be valid");
    assert_eq!(tbl.max_bits, max_bits_of(kind));
    assert!(prefix_free(&tbl.entries));
    for e in &tbl.entries {
        assert!((1..=tbl.max_bits).contains(&e.len));
        assert!(e.code < (1usize << e.len));
        assert!(e.sym < lens.len());
        assert_eq!(lens[e.sym], e.len);

        // Round-trip decodeHuff on exact MSB-first bits of e.code
        let bits: Vec<bool> = (0..e.len).map(|i| msb_bit(e.code, e.len, i)).collect();
        let bit_at = |q: usize| bits.get(q).copied();
        assert_eq!(decode_huff(&tbl, &bit_at, 0), Some((e.sym, e.len)));
        rep.huff_roundtrip_entries += 1;
    }
    rep.huff_valid_cases += 1;
    tbl
}

// =========================================================================
// Verification suites
// =========================================================================

pub fn verify_huffman_twin(rep: &mut DynamicRfcReport) {
    // Valid: RFC 1951 §3.2.6 fixed lit/len Kraft-complete (288 symbols)
    let fixed_ll = fixed_lit_len_lens();
    assert_eq!(kraft_check(&fixed_ll, 15), Some(0));
    let fixed_entries = build_canonical_entries(&fixed_ll, 15);
    assert!(prefix_free(&fixed_entries));
    assert_eq!(fixed_entries.len(), 288);
    // validate_lens(.LitLen) rejects length 288 (> 286)
    assert!(!validate_lens(TreeKind::LitLen, &fixed_ll));
    rep.huff_valid_cases += 1;

    // Valid: 286-symbol Kraft-complete lit/len tree (226×8 + 60×9)
    let mut ll_286 = vec![8usize; 286];
    for l in &mut ll_286[226..286] {
        *l = 9;
    }
    assert_eq!(kraft_check(&ll_286, 15), Some(0));
    check_valid_table(TreeKind::LitLen, &ll_286, rep);

    // Valid: empty dist [0]
    let empty_dist = check_valid_table(TreeKind::Dist, &[0], rep);
    assert!(empty_dist.entries.is_empty());
    let zero_bits = |_: usize| Some(false);
    assert_eq!(decode_huff(&empty_dist, &zero_bits, 0), None);

    // Valid: single-symbol length-1 dist [1]
    let single_dist = check_valid_table(TreeKind::Dist, &[1], rep);
    assert_eq!(
        single_dist.entries,
        vec![HuffEntry {
            sym: 0,
            len: 1,
            code: 0
        }]
    );
    let one_bits = |_: usize| Some(true);
    assert_eq!(decode_huff(&single_dist, &zero_bits, 0), Some((0, 1)));
    assert_eq!(decode_huff(&single_dist, &one_bits, 0), None);

    // Valid: single-symbol length-1 EOB-only lit/len
    let mut eob_only = vec![0usize; 257];
    eob_only[256] = 1;
    let eob_tbl = check_valid_table(TreeKind::LitLen, &eob_only, rep);
    assert_eq!(
        eob_tbl.entries,
        vec![HuffEntry {
            sym: 256,
            len: 1,
            code: 0
        }]
    );
    assert_eq!(decode_huff(&eob_tbl, &zero_bits, 0), Some((256, 1)));
    assert_eq!(decode_huff(&eob_tbl, &one_bits, 0), None);

    // Valid: max code length 15 for both LitLen (EOB at sym 256 has len 15) and Dist
    let ll_d15 = depth15_lens(257, 241);
    assert_eq!(ll_d15[256], 15);
    assert_eq!(kraft_check(&ll_d15, 15), Some(0));
    check_valid_table(TreeKind::LitLen, &ll_d15, rep);

    let dist_d15 = depth15_lens(30, 0);
    assert_eq!(kraft_check(&dist_d15, 15), Some(0));
    check_valid_table(TreeKind::Dist, &dist_d15, rep);

    // Valid: Precode with 4 symbols of length 2 and depth-7 precode
    let mut pre4 = vec![0usize; 19];
    pre4[4] = 2;
    pre4[5] = 2;
    pre4[8] = 2;
    pre4[9] = 2;
    check_valid_table(TreeKind::Precode, &pre4, rep);

    let mut pre_d7 = vec![0usize; 19];
    for d in 1..=6usize {
        pre_d7[d - 1] = d;
    }
    pre_d7[6] = 7;
    pre_d7[7] = 7;
    check_valid_table(TreeKind::Precode, &pre_d7, rep);

    // Malformed trees (all must return None)
    // 1. Oversubscribed precode / litLen / dist
    let mut pre_over = vec![0usize; 19];
    pre_over[0] = 1;
    pre_over[1] = 1;
    pre_over[2] = 1;
    assert_eq!(kraft_check(&pre_over, 7), None);
    assert_eq!(build_huff_table(TreeKind::Precode, &pre_over), None);
    rep.huff_reject_cases += 1;

    let mut ll_over = vec![0usize; 257];
    ll_over[0] = 1;
    ll_over[1] = 1;
    ll_over[256] = 1;
    assert_eq!(kraft_check(&ll_over, 15), None);
    assert_eq!(build_huff_table(TreeKind::LitLen, &ll_over), None);
    rep.huff_reject_cases += 1;

    let dist_over = [1usize, 1, 1];
    assert_eq!(kraft_check(&dist_over, 15), None);
    assert_eq!(build_huff_table(TreeKind::Dist, &dist_over), None);
    rep.huff_reject_cases += 1;

    // 2. Incomplete precode / litLen / dist
    let mut pre_inc = vec![0usize; 19];
    pre_inc[0] = 1;
    assert_eq!(build_huff_table(TreeKind::Precode, &pre_inc), None);
    rep.huff_reject_cases += 1;

    let mut ll_inc = vec![0usize; 257];
    ll_inc[0] = 2;
    ll_inc[256] = 2;
    assert_eq!(build_huff_table(TreeKind::LitLen, &ll_inc), None);
    rep.huff_reject_cases += 1;

    let mut ll_single_len2 = vec![0usize; 257];
    ll_single_len2[256] = 2;
    assert_eq!(build_huff_table(TreeKind::LitLen, &ll_single_len2), None);
    rep.huff_reject_cases += 1;

    assert_eq!(build_huff_table(TreeKind::Dist, &[2, 2]), None);
    assert_eq!(build_huff_table(TreeKind::Dist, &[2]), None);
    rep.huff_reject_cases += 2;

    // 3. Missing EOB 256
    let mut ll_no_eob = ll_286.clone();
    ll_no_eob[256] = 0;
    assert_eq!(build_huff_table(TreeKind::LitLen, &ll_no_eob), None);
    let mut ll_no_eob_complete = vec![0usize; 257];
    ll_no_eob_complete[0] = 1;
    ll_no_eob_complete[1] = 1;
    assert_eq!(build_huff_table(TreeKind::LitLen, &ll_no_eob_complete), None);
    rep.huff_reject_cases += 2;

    // 4. Code length > max_bits
    let mut pre_badlen = pre4.clone();
    pre_badlen[10] = 8;
    assert_eq!(build_huff_table(TreeKind::Precode, &pre_badlen), None);
    let mut ll_badlen = vec![0usize; 257];
    ll_badlen[256] = 1;
    ll_badlen[0] = 16;
    assert_eq!(build_huff_table(TreeKind::LitLen, &ll_badlen), None);
    assert_eq!(build_huff_table(TreeKind::Dist, &[16]), None);
    rep.huff_reject_cases += 3;

    // 5. hlit out of 257..=286, hdist out of 1..=30, precode len != 19
    assert_eq!(build_huff_table(TreeKind::LitLen, &vec![8usize; 256]), None);
    assert_eq!(build_huff_table(TreeKind::LitLen, &vec![8usize; 287]), None);
    assert_eq!(build_huff_table(TreeKind::LitLen, &vec![8usize; 288]), None);
    assert_eq!(build_huff_table(TreeKind::Dist, &[]), None);
    assert_eq!(build_huff_table(TreeKind::Dist, &vec![5usize; 31]), None);
    assert_eq!(build_huff_table(TreeKind::Dist, &vec![5usize; 32]), None);
    assert_eq!(build_huff_table(TreeKind::Precode, &vec![0usize; 18]), None);
    assert_eq!(build_huff_table(TreeKind::Precode, &vec![0usize; 20]), None);
    rep.huff_reject_cases += 8;
}

fn verify_dynamic_roundtrip(raw: &[u8], expected: &[u8], rep: &mut DynamicRfcReport) {
    let dec_dyn = DynamicRfc1951Decoder { data: raw };
    let dec_ref = DeflateDecoder { data: raw };
    let (end_dyn, fin_dyn, syms_dyn) = decode_until_stop(&dec_dyn, 0, usize::MAX).expect("dyn decode");
    let (end_ref, fin_ref, syms_ref) = decode_until_stop(&dec_ref, 0, usize::MAX).expect("ref decode");
    assert!(fin_dyn && fin_ref);
    assert_eq!(end_dyn, end_ref);
    assert_eq!(syms_dyn, syms_ref);
    assert_eq!(resolve_lz77(&syms_dyn, &[]).as_deref(), Some(expected));

    let member = wrap_gzip_custom(raw, expected, None, None, None, true);
    assert_eq!(decode_all_members(&member).as_deref(), Some(expected));
    rep.dyn_writer_cases += 1;
}

pub fn verify_dynamic_valid_suite(rng: &mut DynRng, rep: &mut DynamicRfcReport) {
    // 1. Real dynamic blocks emitted by deflate.rs::write_dynamic_block
    let ascii: Vec<u8> = b"The quick brown fox jumps over the lazy dog. Dynamic Huffman test 0123456789!".to_vec();
    let json: Vec<u8> = br#"{"id":"Q42","type":"item","labels":{"en":"Douglas Adams","fr":"Douglas Adams"},"arr":[1,2,3,4,5]}"#.to_vec();
    let binary: Vec<u8> = (0..512).map(|i| ((i * 73 + 19) ^ (i >> 2)) as u8).collect();
    for payload in [&ascii[..], &json[..], &binary[..]] {
        let syms: Vec<LZ77Symbol> = payload.iter().copied().map(LZ77Symbol::Literal).collect();
        let mut bw = BitWriter::default();
        write_dynamic_block(&mut bw, true, &syms);
        verify_dynamic_roundtrip(&bw.finish(), payload, rep);
    }

    // Randomized dynamic blocks with ASCII/JSON/binary seeds
    for _ in 0..24 {
        let mut syms = Vec::new();
        let mut expected = Vec::new();
        let nsyms = 1 + rng.range(64);
        for _ in 0..nsyms {
            let avail = expected.len().min(DEFLATE_WINDOW);
            if avail > 0 && rng.bool() {
                let dist = 1 + rng.range(avail.min(32));
                let len = 3 + rng.range(64);
                let s = LZ77Symbol::Reference { len, dist };
                expected = resolve_lz77(&[s], &expected).unwrap();
                syms.push(s);
            } else {
                let b = rng.byte();
                expected.push(b);
                syms.push(LZ77Symbol::Literal(b));
            }
        }
        let mut bw = BitWriter::default();
        write_dynamic_block(&mut bw, true, &syms);
        verify_dynamic_roundtrip(&bw.finish(), &expected, rep);
    }

    // Repetitive overlapping matches across dist=1..=32, len=3..=258
    for dist in 1..=32usize {
        let mut syms: Vec<LZ77Symbol> = (0..32).map(|i| LZ77Symbol::Literal(b'A' + (i % 26))).collect();
        for len in [3usize, dist, dist + 1, dist * 2 + 3, 64, 128, 258] {
            if len >= 3 {
                syms.push(LZ77Symbol::Reference { len, dist });
            }
        }
        let expected = resolve_lz77(&syms, &[]).unwrap();
        let mut bw = BitWriter::default();
        write_dynamic_block(&mut bw, true, &syms);
        verify_dynamic_roundtrip(&bw.finish(), &expected, rep);
        rep.dyn_overlap_cases += 1;
    }

    // 2. Handcrafted dynamic blocks exercising RLE 16, 17, 18, cross-boundary, EOB-only,
    //    empty dist, single-symbol len-1 dist, and max code length 15.

    // 2a. Repeat code 16 (repeating length 8 across 226 symbols) + cross-boundary 16/17/18
    {
        // Use hlit = 286, hdist = 30 (total 316):
        //   lit[0..226] = 8  (226×8)
        //   lit[226..286] = 9 (60×9)  -> Kraft sum = 226/256 + 60/512 = 1
        //   Wait: to make a repeat-16 CROSS the hlit|hdist boundary (285 -> 286),
        //   give dist[0..=2] = 9 and adjust! Better: use hlit = 257, hdist = 30 (total 287):
        //     lit[0..=256] all non-zero? Wait: 256×8 + 1×9 overflows; use 128×7? No:
        //     lit[0..255]: 0, lit[255] = 2, lit[256] = 2, dist[0] = 2, dist[1] = 2, dist[2] = 2?
        //     Let's make it exact and tiny:
        //     hlit = 257, hdist = 4 (total = 261):
        //       lit[0..255] = 0 (encoded with 2× Rep18: 128 + 127 = 255 zeros)
        //       lit[255] = 2, lit[256] = 2? Need lit Kraft=1:
        //       lit[254] = 2, lit[255] = 2, lit[256] = 2? Need 4×2 = 1 -> lit[253..257] = 2 (4 symbols of len 2!)
        //       AND dist[0..4] = 2 (4 symbols of len 2)!
        //     So indices 253..261 are ALL length 2!
        //     Put Lit(2) at 253, Rep16(extra=3 => 6 copies) covering 254..260 (CROSSES boundary 257!), Lit(2) at 260!
        let mut lit_lens = vec![0usize; 257];
        for l in &mut lit_lens[253..257] {
            *l = 2;
        }
        let dist_lens = vec![2usize; 4];
        // Precode alphabet uses {0, 2, 16, 18} -> 4 symbols of length 2 -> Kraft-complete!
        let mut cl_lens = [0usize; 19];
        cl_lens[0] = 2;
        cl_lens[2] = 2;
        cl_lens[16] = 2;
        cl_lens[18] = 2;
        // Order: 16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2 -> need hclen = 16
        let cl_toks = [
            ClTok::Rep18(128 - 11), // 128 zeros (0..128)
            ClTok::Rep18(125 - 11), // 125 zeros (128..253)
            ClTok::Lit(2),          // index 253 = 2
            ClTok::Rep16(3),        // indices 254..260 = 2 (6 copies, crosses 257!)
            ClTok::Lit(2),          // index 260 = 2
        ];
        let syms = [
            LZ77Symbol::Literal(253),
            LZ77Symbol::Literal(254),
            LZ77Symbol::Literal(255),
            LZ77Symbol::Literal(253),
            LZ77Symbol::Literal(255),
        ];
        let expected = resolve_lz77(&syms, &[]).unwrap();
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 257, 4, 16, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &syms);
        verify_dynamic_roundtrip(&bw.finish(), &expected, rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 2b. Repeat code 17 crossing hlit | hdist boundary (trailing zeros of lit + leading zeros of dist)
    {
        // hlit = 259, hdist = 3 (total = 262):
        //   lit[0] = 2, lit[1] = 2, lit[256] = 2, lit[255] = 2 -> Kraft-complete (4×2)
        //   Wait: put zeros at 257, 258 (end of lit) and dist[0] = 0, dist[1] = 0, dist[2] = 1?
        //   Better: hlit = 259, hdist = 4: dist = [0, 0, 0, 1] (single symbol len 1 -> dist code 3 = 4 bytes back!).
        //   Indices 257..262 are FIVE zeros -> single Rep17(extra=2 => 5 zeros) crossing 259!
        let mut lit_lens = vec![0usize; 259];
        lit_lens[0] = 2;
        lit_lens[1] = 2;
        lit_lens[2] = 2;
        lit_lens[256] = 2;
        let dist_lens = vec![0usize, 0, 0, 1];
        let mut cl_lens = [0usize; 19];
        cl_lens[1] = 2;
        cl_lens[2] = 2;
        cl_lens[17] = 2;
        cl_lens[18] = 2;
        // 18 covers 3..256 = 253 zeros = 128 + 125
        // 17 covers 257..262 = 5 zeros (crosses boundary 259!)
        let cl_toks = [
            ClTok::Lit(2),          // 0
            ClTok::Lit(2),          // 1
            ClTok::Lit(2),          // 2
            ClTok::Rep18(128 - 11), // 3..131
            ClTok::Rep18(125 - 11), // 131..256
            ClTok::Lit(2),          // 256 (EOB)
            ClTok::Rep17(5 - 3),    // 257..262 (5 zeros crossing 259!)
            ClTok::Lit(1),          // 262 (dist[3] = 1)
        ];
        let syms = [
            LZ77Symbol::Literal(0),
            LZ77Symbol::Literal(1),
            LZ77Symbol::Literal(2),
            LZ77Symbol::Literal(0),
        ];
        let expected = resolve_lz77(&syms, &[]).unwrap();
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 259, 4, 18, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &syms);
        verify_dynamic_roundtrip(&bw.finish(), &expected, rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 2c. Repeat code 18 crossing hlit | hdist boundary (trailing zeros of lit + leading zeros of dist)
    {
        // hlit = 265, hdist = 8 (total = 273):
        //   lit[256] = 1 (EOB-only!), dist = [0; 8] (empty dist!)
        //   Indices 257..273 are 16 zeros -> Rep18(16 - 11) crosses boundary 265!
        let mut lit_lens = vec![0usize; 265];
        lit_lens[256] = 1;
        let dist_lens = vec![0usize; 8];
        let mut cl_lens = [0usize; 19];
        cl_lens[1] = 1;
        cl_lens[18] = 1;
        // cl_order has 18 at idx 2, 1 at idx 17 -> hclen = 18
        let cl_toks = [
            ClTok::Rep18(128 - 11), // 0..128
            ClTok::Rep18(128 - 11), // 128..256
            ClTok::Lit(1),          // 256 (EOB)
            ClTok::Rep18(16 - 11),  // 257..273 (16 zeros crossing 265!)
        ];
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 265, 8, 18, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &[]);
        verify_dynamic_roundtrip(&bw.finish(), &[], rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 2d. Single-symbol EOB-only lit/len tree + empty distance tree [0]
    {
        let mut lit_lens = vec![0usize; 257];
        lit_lens[256] = 1;
        let dist_lens = vec![0usize; 1];
        let mut cl_lens = [0usize; 19];
        cl_lens[0] = 2;
        cl_lens[1] = 2;
        cl_lens[18] = 1;
        // 18 at idx 2, 0 at idx 3, 1 at idx 17 -> hclen = 18
        let cl_toks = [
            ClTok::Rep18(128 - 11),
            ClTok::Rep18(128 - 11),
            ClTok::Lit(1),
            ClTok::Lit(0),
        ];
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 257, 1, 18, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &[]);
        verify_dynamic_roundtrip(&bw.finish(), &[], rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 2e. Literals-only dynamic block with empty distance tree [0]
    {
        let mut lit_lens = vec![0usize; 257];
        lit_lens[b'X' as usize] = 2;
        lit_lens[b'Y' as usize] = 2;
        lit_lens[b'Z' as usize] = 2;
        lit_lens[256] = 2;
        let dist_lens = vec![0usize; 1];
        let mut cl_lens = [0usize; 19];
        cl_lens[0] = 2;
        cl_lens[2] = 2;
        cl_lens[17] = 2;
        cl_lens[18] = 2;
        let cl_toks = [
            ClTok::Rep18(88 - 11),  // 0..88 ('X' = 88)
            ClTok::Lit(2),          // 'X'
            ClTok::Lit(2),          // 'Y'
            ClTok::Lit(2),          // 'Z'
            ClTok::Rep18(128 - 11), // 91..219
            ClTok::Rep18(37 - 11),  // 219..256
            ClTok::Lit(2),          // 256 (EOB)
            ClTok::Lit(0),          // dist[0] = 0
        ];
        let syms = [
            LZ77Symbol::Literal(b'X'),
            LZ77Symbol::Literal(b'Y'),
            LZ77Symbol::Literal(b'Z'),
            LZ77Symbol::Literal(b'X'),
        ];
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 257, 1, 16, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &syms);
        verify_dynamic_roundtrip(&bw.finish(), b"XYZX", rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 2f. Single-symbol length-1 distance tree [1] with overlapping dist=1 match
    {
        let mut lit_lens = vec![0usize; 258];
        lit_lens[b'A' as usize] = 2;
        lit_lens[b'B' as usize] = 2;
        lit_lens[256] = 2;
        lit_lens[257] = 2; // len 3
        let dist_lens = vec![1usize];
        let mut cl_lens = [0usize; 19];
        cl_lens[1] = 2;
        cl_lens[2] = 2;
        cl_lens[17] = 2;
        cl_lens[18] = 2;
        let cl_toks = [
            ClTok::Rep18(65 - 11),  // 0..65 ('A' = 65)
            ClTok::Lit(2),          // 'A'
            ClTok::Lit(2),          // 'B'
            ClTok::Rep18(128 - 11), // 67..195
            ClTok::Rep18(61 - 11),  // 195..256
            ClTok::Lit(2),          // 256 (EOB)
            ClTok::Lit(2),          // 257 (len 3)
            ClTok::Lit(1),          // dist[0] = 1
        ];
        let syms = [
            LZ77Symbol::Literal(b'A'),
            LZ77Symbol::Reference { len: 3, dist: 1 },
            LZ77Symbol::Literal(b'B'),
            LZ77Symbol::Reference { len: 3, dist: 1 },
        ];
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 258, 1, 18, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &syms);
        verify_dynamic_roundtrip(&bw.finish(), b"AAAABBBB", rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 2g. Max code length 15 in BOTH lit/len and dist trees (using depth-15 codes!)
    {
        // lit[242..=257]: 242..=255 get lengths 1..=14, 256 (EOB) and 257 (len 3) get length 15!
        let lit_lens = depth15_lens(258, 242);
        // dist[0..=15]: 0..=13 get lengths 1..=14, 14 and 15 get length 15!
        let dist_lens = depth15_lens(16, 0);
        // Precode uses {1..=15, 18} = 16 symbols, all length 4 -> Kraft sum = 16/16 = 1!
        let mut cl_lens = [0usize; 19];
        for i in 1..=15 {
            cl_lens[i] = 4;
        }
        cl_lens[18] = 4;
        let mut cl_toks = vec![
            ClTok::Rep18(128 - 11),
            ClTok::Rep18(114 - 11), // 242 zeros
        ];
        for d in 1..=14 {
            cl_toks.push(ClTok::Lit(d));
        }
        cl_toks.push(ClTok::Lit(15));
        cl_toks.push(ClTok::Lit(15));
        for d in 1..=14 {
            cl_toks.push(ClTok::Lit(d));
        }
        cl_toks.push(ClTok::Lit(15));
        cl_toks.push(ClTok::Lit(15));
        let mut syms: Vec<LZ77Symbol> = (242u8..=255).map(LZ77Symbol::Literal).collect();
        // Reference dist=129 (dist code 14, length 15!) -> pad literals to reach 129 bytes first
        while syms.len() < 129 {
            syms.push(LZ77Symbol::Literal(242));
        }
        syms.push(LZ77Symbol::Reference { len: 3, dist: 129 }); // uses 15-bit lit code 257 AND 15-bit dist code 14!
        let expected = resolve_lz77(&syms, &[]).unwrap();
        let mut bw = BitWriter::default();
        write_dynamic_custom(&mut bw, true, 258, 16, 19, &cl_lens, &cl_toks, &lit_lens, &dist_lens, &syms);
        verify_dynamic_roundtrip(&bw.finish(), &expected, rep);
        rep.dyn_handcrafted_cases += 1;
    }

    // 3. Exact byte-level verification of BitDecoder.lean vectors (m1, m2, m3, m1 ++ m2 ++ m3)
    let (p1, r1) = decode_gzip_member_one(VECTOR_MEMBER_1).expect("vectorMember1");
    assert_eq!(p1.as_slice(), VECTOR_PAYLOAD_1);
    assert!(r1.is_empty());
    rep.lean_vector_cases += 1;

    let (p2, r2) = decode_gzip_member_one(VECTOR_MEMBER_2).expect("vectorMember2");
    assert_eq!(p2.as_slice(), VECTOR_PAYLOAD_2);
    assert!(r2.is_empty());
    rep.lean_vector_cases += 1;

    assert_eq!(read_u16_le(VECTOR_MEMBER_3, 10), Some(0xC990));
    let (p3, r3) = decode_gzip_member_one(VECTOR_MEMBER_3).expect("vectorMember3");
    assert_eq!(p3.as_slice(), VECTOR_PAYLOAD_3);
    assert!(r3.is_empty());
    rep.lean_vector_cases += 1;

    let mut m123 = Vec::new();
    m123.extend_from_slice(VECTOR_MEMBER_1);
    m123.extend_from_slice(VECTOR_MEMBER_2);
    m123.extend_from_slice(VECTOR_MEMBER_3);
    assert_eq!(decode_all_members(&m123).as_deref(), Some(&b"Hiababacdcdc"[..]));
    assert_eq!(crate::deflate::decode_gzip_concat(&m123), Some((b"Hiababacdcdc".to_vec(), 3)));
    rep.lean_vector_cases += 1;

    // 4. Multi-member gzip with FEXTRA / FNAME / FCOMMENT / FHCRC all enabled across all 3 block types
    let mut concat = Vec::new();
    let mut want = Vec::new();
    let payloads: [&[u8]; 3] = [b"stored-hdr!", b"fixed-hdr-ababa", b"dynamic-hdr-zzzzz"];
    for (i, &pl) in payloads.iter().enumerate() {
        let mut bw = BitWriter::default();
        let syms: Vec<LZ77Symbol> = pl.iter().copied().map(LZ77Symbol::Literal).collect();
        match i {
            0 => write_stored_block(&mut bw, true, pl),
            1 => write_fixed_block(&mut bw, true, &syms),
            _ => write_dynamic_block(&mut bw, true, &syms),
        }
        let m = wrap_gzip_custom(
            &bw.finish(),
            pl,
            Some(b"EX"),
            Some(b"test.bin"),
            Some(b"rfc1952-comment"),
            true,
        );
        concat.extend_from_slice(&m);
        want.extend_from_slice(pl);
        rep.rfc1952_header_cases += 1;
    }
    assert_eq!(decode_all_members(&concat).as_deref(), Some(want.as_slice()));
    rep.rfc1952_header_cases += 1;
}

pub fn verify_malformed_suite(rep: &mut DynamicRfcReport) {
    // 1. Exact Lean negative vectors
    let mut bad_m3 = VECTOR_MEMBER_3.to_vec();
    bad_m3[10] = 145;
    assert_eq!(decode_gzip_member_one(&bad_m3), None);
    assert_eq!(decode_all_members(&bad_m3), None);
    rep.lean_negative_vector_cases += 1;

    assert_eq!(decode_deflate_block_step(&[7], 0), None);
    assert_eq!(decode_deflate_block_step(&[5, 0, 2, 36], 0), None);
    assert_eq!(decode_deflate_block_step(&[5, 0, 146, 0], 0), None);
    assert_eq!(decode_deflate_block_step(&[5, 0, 2, 0], 0), None);
    rep.lean_negative_vector_cases += 4;

    // Helper for raw dynamic header with given (hlit_raw, hdist_raw, hclen_raw, cl_lens, toks)
    let make_dyn = |hlit_raw: u32, hdist_raw: u32, cl_lens: &[usize; 19], hclen: usize, toks: &[ClTok]| -> Vec<u8> {
        let cl_codes = canonical_codes_usize(cl_lens);
        let mut bw = BitWriter::default();
        bw.write_bits(1, 1); // bfinal
        bw.write_bits(2, 2); // btype = 10
        bw.write_bits(hlit_raw, 5);
        bw.write_bits(hdist_raw, 5);
        bw.write_bits((hclen - 4) as u32, 4);
        for &sym in &CL_ORDER[..hclen] {
            bw.write_bits(cl_lens[sym] as u32, 3);
        }
        write_cl_tokens(&mut bw, &cl_codes, cl_lens, toks);
        bw.finish()
    };

    let mut cl_basic = [0usize; 19];
    cl_basic[0] = 2;
    cl_basic[2] = 2;
    cl_basic[16] = 2;
    cl_basic[18] = 2;

    // 2. Oversubscribed precode / litLen / dist inside dynamic blocks
    {
        let mut cl_over = [0usize; 19];
        cl_over[0] = 1;
        cl_over[1] = 1;
        cl_over[2] = 1;
        let bad = make_dyn(0, 0, &cl_over, 19, &[]);
        assert_eq!(decode_deflate_block_step(&bad, 0), None);
        rep.malformed_reject_cases += 1;

        // Oversubscribed litLen (5 symbols of length 2)
        let toks = [ClTok::Rep18(128 - 11), ClTok::Rep18(124 - 11), ClTok::Lit(2), ClTok::Rep16(1), ClTok::Lit(2), ClTok::Lit(0)];
        let bad_ll = make_dyn(0, 0, &cl_basic, 16, &toks);
        assert_eq!(decode_deflate_block_step(&bad_ll, 0), None);
        rep.malformed_reject_cases += 1;

        // Oversubscribed dist (5 symbols of length 2)
        let toks_d = [
            ClTok::Rep18(128 - 11), ClTok::Rep18(125 - 11),
            ClTok::Lit(2), ClTok::Rep16(0), // 4×2 for lit[253..257]
            ClTok::Lit(2), ClTok::Rep16(1), // 5×2 for dist[0..5]
        ];
        let bad_d = make_dyn(0, 4, &cl_basic, 16, &toks_d);
        assert_eq!(decode_deflate_block_step(&bad_d, 0), None);
        rep.malformed_reject_cases += 1;
    }

    // 3. Incomplete precode / litLen / dist inside dynamic blocks
    {
        let mut cl_inc = [0usize; 19];
        cl_inc[0] = 1;
        let bad = make_dyn(0, 0, &cl_inc, 19, &[]);
        assert_eq!(decode_deflate_block_step(&bad, 0), None);
        rep.malformed_reject_cases += 1;

        // Incomplete litLen (only 3 symbols of len 2, including EOB)
        let toks_ll = [ClTok::Rep18(128 - 11), ClTok::Rep18(126 - 11), ClTok::Lit(2), ClTok::Lit(2), ClTok::Lit(2), ClTok::Lit(0)];
        let bad_ll = make_dyn(0, 0, &cl_basic, 16, &toks_ll);
        assert_eq!(decode_deflate_block_step(&bad_ll, 0), None);
        rep.malformed_reject_cases += 1;

        // Incomplete dist (2 symbols of len 2)
        let toks_d = [ClTok::Rep18(128 - 11), ClTok::Rep18(125 - 11), ClTok::Lit(2), ClTok::Rep16(0), ClTok::Lit(2), ClTok::Lit(2)];
        let bad_d = make_dyn(0, 1, &cl_basic, 16, &toks_d);
        assert_eq!(decode_deflate_block_step(&bad_d, 0), None);
        rep.malformed_reject_cases += 1;
    }

    // 4. Missing EOB 256 inside dynamic block
    {
        let toks = [ClTok::Rep18(128 - 11), ClTok::Rep18(124 - 11), ClTok::Lit(2), ClTok::Rep16(0), ClTok::Lit(0), ClTok::Lit(0)];
        let bad = make_dyn(0, 0, &cl_basic, 16, &toks);
        assert_eq!(decode_deflate_block_step(&bad, 0), None);
        rep.malformed_reject_cases += 1;
    }

    // 5. HLIT > 286 (287, 288) and HDIST > 30 (31, 32)
    for bad_hlit in [30u32, 31] {
        let bad = make_dyn(bad_hlit, 0, &cl_basic, 16, &[]);
        assert_eq!(decode_deflate_block_step(&bad, 0), None);
        rep.malformed_reject_cases += 1;
    }
    for bad_hdist in [30u32, 31] {
        let bad = make_dyn(0, bad_hdist, &cl_basic, 16, &[]);
        assert_eq!(decode_deflate_block_step(&bad, 0), None);
        rep.malformed_reject_cases += 1;
    }

    // 6. Repeat overflow (16, 17, 18 pushing past hlit + hdist = 258)
    {
        let mut cl_rep = [0usize; 19];
        cl_rep[2] = 2;
        cl_rep[16] = 2;
        cl_rep[17] = 2;
        cl_rep[18] = 2;
        let t16 = [ClTok::Rep18(128 - 11), ClTok::Rep18(128 - 11), ClTok::Lit(2), ClTok::Rep16(0)]; // 257 + 3 = 260 > 258
        let t17 = [ClTok::Rep18(128 - 11), ClTok::Rep18(128 - 11), ClTok::Rep17(0)]; // 256 + 3 = 259 > 258
        let t18 = [ClTok::Rep18(128 - 11), ClTok::Rep18(128 - 11), ClTok::Rep18(0)]; // 256 + 11 = 267 > 258
        for toks in [&t16[..], &t17[..], &t18[..]] {
            let bad = make_dyn(0, 0, &cl_rep, 16, toks);
            assert_eq!(decode_deflate_block_step(&bad, 0), None);
            rep.malformed_reject_cases += 1;
        }
    }

    // 7. Reserved lit/len 286/287 and dist 30/31 (fixed blocks + forged dynamic tables)
    for reserved_c8 in [198u32, 199u32] {
        let mut bw = BitWriter::default();
        bw.write_bits(1, 1);
        bw.write_bits(1, 2);
        bw.write_code(reserved_c8, 8);
        assert_eq!(decode_deflate_block_step(&bw.finish(), 0), None);
        rep.malformed_reject_cases += 1;
    }
    for reserved_lit in [286usize, 287] {
        let forged_ll = HuffTable {
            max_bits: 1,
            entries: vec![HuffEntry { sym: reserved_lit, len: 1, code: 0 }],
        };
        let forged_d = HuffTable { max_bits: 1, entries: vec![] };
        assert_eq!(decode_dynamic_body(&forged_ll, &forged_d, &[0], 0), None);
        rep.malformed_reject_cases += 1;
    }
    for reserved_dist in [30u32, 31u32] {
        let mut bw = BitWriter::default();
        bw.write_bits(1, 1);
        bw.write_bits(1, 2);
        bw.write_code(48 + b'a' as u32, 8);
        bw.write_code(1, 7); // sym 257 (len 3)
        bw.write_code(reserved_dist, 5);
        assert_eq!(decode_deflate_block_step(&bw.finish(), 0), None);
        rep.malformed_reject_cases += 1;

        let forged_ll = HuffTable {
            max_bits: 2,
            entries: vec![HuffEntry { sym: 257, len: 1, code: 0 }],
        };
        let forged_d = HuffTable {
            max_bits: 1,
            entries: vec![HuffEntry { sym: reserved_dist as usize, len: 1, code: 0 }],
        };
        assert_eq!(decode_dynamic_body(&forged_ll, &forged_d, &[0], 0), None);
        rep.malformed_reject_cases += 1;
    }

    // 8. BTYPE = 11, bad FHCRC (both bytes + truncated), bad CRC32, bad ISIZE,
    //    truncated trailer, trailing garbage
    for bit_flip_idx in [10usize, 11] {
        let mut bad = VECTOR_MEMBER_3.to_vec();
        bad[bit_flip_idx] ^= 0x01;
        assert_eq!(parse_gzip_header(&bad), None);
        assert_eq!(decode_gzip_member_one(&bad), None);
        rep.malformed_reject_cases += 1;
    }
    // Truncated FHCRC
    assert_eq!(parse_gzip_header(&VECTOR_MEMBER_3[..11]), None);
    rep.malformed_reject_cases += 1;

    // Bad CRC32 & ISIZE
    {
        let mut bad_crc = VECTOR_MEMBER_3.to_vec();
        let n = bad_crc.len();
        bad_crc[n - 8] ^= 0x80;
        assert_eq!(decode_all_members(&bad_crc), None);
        let mut bad_isize = VECTOR_MEMBER_3.to_vec();
        bad_isize[n - 1] ^= 0x01;
        assert_eq!(decode_all_members(&bad_isize), None);
        rep.malformed_reject_cases += 2;
    }
    // Truncated trailer (1..=8 bytes)
    for drop_n in 1..=8usize {
        assert_eq!(decode_all_members(&VECTOR_MEMBER_3[..VECTOR_MEMBER_3.len() - drop_n]), None);
        rep.malformed_reject_cases += 1;
    }
    // Trailing garbage
    for junk in [&[0u8][..], b"junk", &[0x1F, 0x8B], &[0x1F, 0x8B, 0x08, 0x00]] {
        let mut bad = VECTOR_MEMBER_3.to_vec();
        bad.extend_from_slice(junk);
        assert_eq!(decode_all_members(&bad), None);
        rep.malformed_reject_cases += 1;
    }

    // 9. Embedded fake 0x1F 0x8B 0x08 header inside payload (stored, fixed, dynamic)
    let mut fake_payload = Vec::new();
    fake_payload.extend_from_slice(b"before:");
    fake_payload.extend_from_slice(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF]);
    fake_payload.extend_from_slice(VECTOR_MEMBER_1);
    fake_payload.extend_from_slice(b":after");
    let fake_syms: Vec<LZ77Symbol> = fake_payload.iter().copied().map(LZ77Symbol::Literal).collect();
    for mode in 0..3 {
        let mut bw = BitWriter::default();
        match mode {
            0 => write_stored_block(&mut bw, true, &fake_payload),
            1 => write_fixed_block(&mut bw, true, &fake_syms),
            _ => write_dynamic_block(&mut bw, true, &fake_syms),
        }
        let m = wrap_gzip_custom(&bw.finish(), &fake_payload, None, None, None, true);
        assert_eq!(decode_all_members(&m).as_deref(), Some(fake_payload.as_slice()));
        // Also ensure truncating inside the embedded fake header fails cleanly
        assert_eq!(decode_all_members(&m[..m.len() - 4]), None);
        rep.malformed_reject_cases += 1;
    }
}

pub fn verify_w5_dispatch_parity(rng: &mut DynRng, rep: &mut DynamicRfcReport) {
    // 1. Threshold constants and select_w5_dispatch decision matrix
    assert_eq!(W3_REWIND_AT, 97982);
    assert_eq!(W5_HT_REWIND_AT, 196286);
    assert_eq!(W5_BYPASS_B2_BYTES, 1048576);
    assert_eq!(W5_MIN_CHUNK_BYTES, 65536);

    assert_eq!(select_w5_dispatch(1, 2_000_000, true, true), W5DispatchPath::Direct1T);
    assert_eq!(select_w5_dispatch(8, W5_MIN_CHUNK_BYTES - 1, true, true), W5DispatchPath::Direct1T);
    assert_eq!(select_w5_dispatch(2, W5_MIN_CHUNK_BYTES, false, false), W5DispatchPath::W3M3aTokenRing);
    assert_eq!(select_w5_dispatch(3, W5_BYPASS_B2_BYTES, true, true), W5DispatchPath::W3M3aTokenRing);
    assert_eq!(select_w5_dispatch(2, W5_BYPASS_B2_BYTES, false, true), W5DispatchPath::W5SplitDirect2T);
    assert_eq!(select_w5_dispatch(4, W5_MIN_CHUNK_BYTES, true, false), W5DispatchPath::W5HighThreadTokenRing);
    assert_eq!(select_w5_dispatch(8, W5_BYPASS_B2_BYTES, false, false), W5DispatchPath::W5HighThreadTokenRing);
    assert_eq!(select_w5_dispatch(4, W5_BYPASS_B2_BYTES, true, false), W5DispatchPath::W5HighThread6A);
    rep.dispatch_select_cases += 8;

    // 2. Build valid test streams: stored, fixed, dynamic, m1++m2++m3, and a >200 KiB stream
    //    that triggers real rewinds at BOTH W3_REWIND_AT (97982) and W5_HT_REWIND_AT (196286).
    let stored_m = VECTOR_MEMBER_1.to_vec();
    let fixed_m = VECTOR_MEMBER_2.to_vec();
    let dynamic_m = VECTOR_MEMBER_3.to_vec();
    let mut m123 = Vec::new();
    m123.extend_from_slice(VECTOR_MEMBER_1);
    m123.extend_from_slice(VECTOR_MEMBER_2);
    m123.extend_from_slice(VECTOR_MEMBER_3);

    // Multi-block mixed stored + fixed + dynamic stream
    let mixed_m = {
        let mut bw = BitWriter::default();
        let mut plain = Vec::new();
        let raw0 = b"stored-prefix-block";
        write_stored_block(&mut bw, false, raw0);
        plain.extend_from_slice(raw0);
        let syms1 = [
            LZ77Symbol::Literal(b'x'),
            LZ77Symbol::Literal(b'y'),
            LZ77Symbol::Reference { len: 10, dist: 2 },
        ];
        write_fixed_block(&mut bw, false, &syms1);
        plain = resolve_lz77(&syms1, &plain).unwrap();
        let syms2 = [
            LZ77Symbol::Literal(b'z'),
            LZ77Symbol::Reference { len: 20, dist: 1 },
        ];
        write_dynamic_block(&mut bw, true, &syms2);
        plain = resolve_lz77(&syms2, &plain).unwrap();
        wrap_gzip_custom(&bw.finish(), &plain, Some(b"W5"), Some(b"mix"), None, true)
    };

    // Large >200 KiB stream to force real ring rewinds at 97982 and 196286
    let large_m = {
        let mut bw = BitWriter::default();
        let mut plain = Vec::new();
        for blk in 0..4usize {
            let bfinal = blk == 3;
            let mut syms = vec![
                LZ77Symbol::Literal((blk as u8).wrapping_add(b'A')),
                LZ77Symbol::Literal(rng.byte()),
            ];
            for _ in 0..220 {
                syms.push(LZ77Symbol::Reference { len: 250, dist: 1 + (blk % 2) });
            }
            plain = resolve_lz77(&syms, &plain).unwrap();
            write_dynamic_block(&mut bw, bfinal, &syms);
        }
        assert!(plain.len() > W5_HT_REWIND_AT);
        wrap_gzip_custom(&bw.finish(), &plain, None, None, None, true)
    };

    let valid_streams: [&[u8]; 6] = [
        &stored_m, &fixed_m, &dynamic_m, &m123, &mixed_m, &large_m,
    ];

    for &stream in &valid_streams {
        let want = decode_all_members(stream).expect("reference decode_all_members");
        let nbits = stream.len() * 8;
        let cand_sets: [&[usize]; 5] = [
            &[],                                              // empty
            &[nbits / 2 + 3, 17, nbits / 4 + 1, 9],           // unsorted
            &[81, 81, 81, 97, 97],                            // duplicate
            &[1, 3, 7, 11, 81, 83, 85, 87, 99, 105],          // mid-bit
            &[nbits + 1, nbits + 1024, usize::MAX / 2],       // past-EOF
        ];
        for &path in &ALL_W5_DISPATCH_PATHS {
            for &cands in &cand_sets {
                let (got, rw) = decode_all_members_with_dispatch(stream, path, cands)
                    .expect("dispatch must match valid stream");
                assert_eq!(got, want);
                rep.dispatch_rewind_events += rw;
                rep.dispatch_valid_parity_cases += 1;
            }
        }
    }
    assert!(rep.dispatch_rewind_events > 0, "expected real W3/W5 ring rewinds");

    // 3. Malformed streams must return None across ALL 6 dispatch modes and poisoned candidates
    let mut bad_fhcrc = VECTOR_MEMBER_3.to_vec();
    bad_fhcrc[10] = 145;
    let mut bad_crc = VECTOR_MEMBER_3.to_vec();
    let len = bad_crc.len();
    bad_crc[len - 8] ^= 1;
    let bad_trunc = VECTOR_MEMBER_3[..VECTOR_MEMBER_3.len() - 3].to_vec();
    let mut bad_junk = VECTOR_MEMBER_3.to_vec();
    bad_junk.extend_from_slice(b"junk");
    let malformed: [&[u8]; 5] = [
        &bad_fhcrc,
        &bad_crc,
        &bad_trunc,
        &bad_junk,
        &[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF, 7], // BTYPE = 11
    ];
    let poison = [100usize, 81, 81, 10000];
    for &bad in &malformed {
        assert_eq!(decode_all_members(bad), None);
        for &path in &ALL_W5_DISPATCH_PATHS {
            assert_eq!(decode_all_members_with_dispatch(bad, path, &poison), None);
            assert_eq!(decode_all_members_with_dispatch(bad, path, &[]), None);
            rep.dispatch_malformed_parity_cases += 2;
        }
    }
}

pub fn verify_all() -> DynamicRfcReport {
    let mut rng = DynRng(0xF00D_CAFE_BABE_5EED);
    let mut rep = DynamicRfcReport::default();
    verify_huffman_twin(&mut rep);
    verify_dynamic_valid_suite(&mut rng, &mut rep);
    verify_malformed_suite(&mut rep);
    verify_w5_dispatch_parity(&mut rng, &mut rep);
    rep
}
