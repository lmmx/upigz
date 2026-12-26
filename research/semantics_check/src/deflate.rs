//! Minimal pure-Rust RFC 1951 DEFLATE encoder/decoder and RFC 1952 gzip multi-member framing.
//!
//! Supports stored (`BTYPE=0`), fixed Huffman (`BTYPE=1`), and dynamic Huffman (`BTYPE=2`)
//! blocks so `semantics_check` exercises real bit-level block boundaries and multi-member
//! concatenation with zero external dependencies.

use crate::{BlockDecoder, BlockStep, BlockType, LZ77Symbol};

pub const DEFLATE_WINDOW: usize = 32768;

// RFC 1951 length code table (codes 257..=285)
const LEN_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

// RFC 1951 distance code table (codes 0..=29)
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

// RFC 1951 code-length code order
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// IEEE CRC-32 (RFC 1952).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// LSB-first bit writer.
#[derive(Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bit_buf: u64,
    bit_count: u8,
}

impl BitWriter {
    pub fn write_bits(&mut self, val: u32, nbits: u8) {
        if nbits == 0 {
            return;
        }
        let mask = if nbits == 32 {
            u32::MAX
        } else {
            (1u32 << nbits) - 1
        };
        self.bit_buf |= ((val & mask) as u64) << self.bit_count;
        self.bit_count += nbits;
        while self.bit_count >= 8 {
            self.bytes.push((self.bit_buf & 0xff) as u8);
            self.bit_buf >>= 8;
            self.bit_count -= 8;
        }
    }

    /// Write a canonical Huffman code MSB-first (as required by RFC 1951 §3.1.1).
    pub fn write_code(&mut self, code: u32, len: u8) {
        let mut rev = 0u32;
        for i in 0..len {
            rev = (rev << 1) | ((code >> i) & 1);
        }
        self.write_bits(rev, len);
    }

    pub fn align_byte(&mut self) {
        if self.bit_count > 0 {
            self.bytes.push((self.bit_buf & 0xff) as u8);
            self.bit_buf = 0;
            self.bit_count = 0;
        }
    }

    pub fn write_bytes_aligned(&mut self, data: &[u8]) {
        self.align_byte();
        self.bytes.extend_from_slice(data);
    }

    pub fn bitpos(&self) -> usize {
        self.bytes.len() * 8 + self.bit_count as usize
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.align_byte();
        self.bytes
    }
}

/// LSB-first bit reader.
pub struct BitReader<'a> {
    data: &'a [u8],
    bitpos: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8], bitpos: usize) -> Self {
        Self { data, bitpos }
    }

    pub fn bitpos(&self) -> usize {
        self.bitpos
    }

    pub fn read_bits(&mut self, nbits: u8) -> Option<u32> {
        let mut val = 0u32;
        for i in 0..nbits {
            let byte_idx = self.bitpos / 8;
            let bit_idx = self.bitpos % 8;
            let b = *self.data.get(byte_idx)?;
            val |= (((b >> bit_idx) & 1) as u32) << i;
            self.bitpos += 1;
        }
        Some(val)
    }

    pub fn align_byte(&mut self) {
        let rem = self.bitpos % 8;
        if rem != 0 {
            self.bitpos += 8 - rem;
        }
    }

    pub fn read_u16_aligned(&mut self) -> Option<u16> {
        self.align_byte();
        let idx = self.bitpos / 8;
        let lo = *self.data.get(idx)?;
        let hi = *self.data.get(idx + 1)?;
        self.bitpos += 16;
        Some(u16::from_le_bytes([lo, hi]))
    }

    pub fn read_bytes_aligned(&mut self, len: usize) -> Option<&'a [u8]> {
        self.align_byte();
        let idx = self.bitpos / 8;
        let end = idx.checked_add(len)?;
        if end > self.data.len() {
            return None;
        }
        self.bitpos += len * 8;
        Some(&self.data[idx..end])
    }
}

/// Canonical Huffman table (simple exact bit-by-bit decode for specification clarity).
#[derive(Clone, Debug)]
struct HuffTable {
    max_len: u8,
    /// For each bit length `l` in `1..=max_len`: list of `(code, symbol)`.
    counts: [u16; 16],
    first_code: [u32; 16],
    first_sym: [usize; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        let mut max_len = 0u8;
        for &l in lengths {
            if l > 15 {
                return None;
            }
            if l > 0 {
                counts[l as usize] += 1;
                max_len = max_len.max(l);
            }
        }
        if max_len == 0 {
            return Some(Self {
                max_len: 0,
                counts,
                first_code: [0; 16],
                first_sym: [0; 16],
                symbols: Vec::new(),
            });
        }
        let mut code = 0u32;
        let mut first_code = [0u32; 16];
        let mut first_sym = [0usize; 16];
        let mut sym_off = 0usize;
        for bits in 1..=15usize {
            code <<= 1;
            first_code[bits] = code;
            first_sym[bits] = sym_off;
            let c = counts[bits] as u32;
            if code + c > (1u32 << bits) {
                return None; // oversubscribed
            }
            code += c;
            sym_off += c as usize;
        }
        let mut symbols = vec![0u16; sym_off];
        let mut next = first_sym;
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = next[l as usize];
                symbols[idx] = sym as u16;
                next[l as usize] += 1;
            }
        }
        Some(Self {
            max_len,
            counts,
            first_code,
            first_sym,
            symbols,
        })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0u32;
        for len in 1..=self.max_len as usize {
            let bit = br.read_bits(1)?;
            code = (code << 1) | bit;
            let c = self.counts[len] as u32;
            let fc = self.first_code[len];
            if code >= fc && code - fc < c {
                let idx = self.first_sym[len] + (code - fc) as usize;
                return Some(self.symbols[idx]);
            }
        }
        None
    }
}

fn canonical_codes(lengths: &[u8]) -> Vec<u32> {
    let mut counts = [0u32; 16];
    for &l in lengths {
        if l > 0 {
            counts[l as usize] += 1;
        }
    }
    let mut code = 0u32;
    let mut next_code = [0u32; 16];
    for bits in 1..=15usize {
        code = (code + counts[bits - 1]) << 1;
        next_code[bits] = code;
    }
    let mut codes = vec![0u32; lengths.len()];
    for (i, &l) in lengths.iter().enumerate() {
        if l > 0 {
            codes[i] = next_code[l as usize];
            next_code[l as usize] += 1;
        }
    }
    codes
}

fn fixed_lit_lengths() -> Vec<u8> {
    let mut v = vec![0u8; 288];
    for b in &mut v[0..=143] {
        *b = 8;
    }
    for b in &mut v[144..=255] {
        *b = 9;
    }
    for b in &mut v[256..=279] {
        *b = 7;
    }
    for b in &mut v[280..=287] {
        *b = 8;
    }
    v
}

fn fixed_dist_lengths() -> Vec<u8> {
    vec![5u8; 32]
}

fn encode_len(len: usize) -> (u16, u32, u8) {
    assert!((3..=258).contains(&len), "DEFLATE length out of range");
    if len == 258 {
        return (285, 0, 0);
    }
    for i in (0..28).rev() {
        if len >= LEN_BASE[i] {
            return (257 + i as u16, (len - LEN_BASE[i]) as u32, LEN_EXTRA[i]);
        }
    }
    unreachable!()
}

fn encode_dist(dist: usize) -> (u16, u32, u8) {
    assert!((1..=DEFLATE_WINDOW).contains(&dist), "DEFLATE dist out of range");
    for i in (0..30).rev() {
        if dist >= DIST_BASE[i] {
            return (i as u16, (dist - DIST_BASE[i]) as u32, DIST_EXTRA[i]);
        }
    }
    unreachable!()
}

/// Append a stored block (`BTYPE=00`).
pub fn write_stored_block(bw: &mut BitWriter, bfinal: bool, data: &[u8]) {
    assert!(data.len() <= u16::MAX as usize);
    bw.write_bits(bfinal as u32, 1);
    bw.write_bits(0, 2);
    bw.align_byte();
    let len = data.len() as u16;
    let nlen = !len;
    bw.write_bytes_aligned(&len.to_le_bytes());
    bw.write_bytes_aligned(&nlen.to_le_bytes());
    bw.write_bytes_aligned(data);
}

/// Append a fixed Huffman block (`BTYPE=01`).
pub fn write_fixed_block(bw: &mut BitWriter, bfinal: bool, syms: &[LZ77Symbol]) {
    let lit_lens = fixed_lit_lengths();
    let dist_lens = fixed_dist_lengths();
    let lit_codes = canonical_codes(&lit_lens);
    let dist_codes = canonical_codes(&dist_lens);

    bw.write_bits(bfinal as u32, 1);
    bw.write_bits(1, 2);
    for &s in syms {
        match s {
            LZ77Symbol::Literal(b) => {
                let idx = b as usize;
                bw.write_code(lit_codes[idx], lit_lens[idx]);
            }
            LZ77Symbol::Reference { len, dist } => {
                let (lsym, lextra, lbits) = encode_len(len);
                let (dsym, dextra, dbits) = encode_dist(dist);
                bw.write_code(lit_codes[lsym as usize], lit_lens[lsym as usize]);
                bw.write_bits(lextra, lbits);
                bw.write_code(dist_codes[dsym as usize], dist_lens[dsym as usize]);
                bw.write_bits(dextra, dbits);
            }
            LZ77Symbol::EndOfBlock => break,
        }
    }
    bw.write_code(lit_codes[256], lit_lens[256]);
}

/// Append a dynamic Huffman block (`BTYPE=10`) with flat power-of-two/valid canonical lengths
/// covering all 286 litlen symbols (9 bits for 0..=255? No: 256×9 + 30×? We use 10-bit lengths
/// with explicit valid tree over all 286 litlen and 30 dist symbols).
/// Even simpler: exact complete Kraft-sum-1 canonical lengths:
///   - Litlen (286 symbols): 256 codes of length 8 (`sum = 256/256`? Wait: leave room!)
///     Use 226 codes of length 8 and 60 codes of length 9? Wait: 226/256 + 60/512 = 452+60/512 = 512/512 = 1!
///     EXACTLY 286 symbols, Kraft sum = 1, valid RFC 1951 dynamic table!
///   - Dist (30 symbols): 2 codes of length 4 and 28 codes of length 5: 2/16 + 28/32 = 32/32 = 1!
///     EXACTLY 30 symbols, Kraft sum = 1!
///   - Code-length alphabet: all symbols are in {4, 5, 8, 9}, so emit raw CL lengths with no RLE
///     (or simple 19×3-bit header with length 2 for {4, 5, 8, 9} -> Kraft sum = 4/4 = 1!).
pub fn write_dynamic_block(bw: &mut BitWriter, bfinal: bool, syms: &[LZ77Symbol]) {
    let mut lit_lens = vec![8u8; 286];
    for l in &mut lit_lens[226..286] {
        *l = 9;
    }
    // Check Kraft sum: 226/256 + 60/512 = 512/512 = 1.
    let mut dist_lens = vec![5u8; 30];
    dist_lens[0] = 4;
    dist_lens[1] = 4;
    // Check Kraft sum: 2/16 + 28/32 = 32/32 = 1.

    let lit_codes = canonical_codes(&lit_lens);
    let dist_codes = canonical_codes(&dist_lens);

    let mut cl_lens = [0u8; 19];
    cl_lens[4] = 2;
    cl_lens[5] = 2;
    cl_lens[8] = 2;
    cl_lens[9] = 2;
    let cl_codes = canonical_codes(&cl_lens);

    bw.write_bits(bfinal as u32, 1);
    bw.write_bits(2, 2);
    bw.write_bits(286 - 257, 5); // HLIT
    bw.write_bits(30 - 1, 5); // HDIST
    bw.write_bits(19 - 4, 4); // HCLEN
    for &idx in &CL_ORDER {
        bw.write_bits(cl_lens[idx] as u32, 3);
    }
    for &l in lit_lens.iter().chain(dist_lens.iter()) {
        bw.write_code(cl_codes[l as usize], cl_lens[l as usize]);
    }
    for &s in syms {
        match s {
            LZ77Symbol::Literal(b) => {
                let idx = b as usize;
                bw.write_code(lit_codes[idx], lit_lens[idx]);
            }
            LZ77Symbol::Reference { len, dist } => {
                let (lsym, lextra, lbits) = encode_len(len);
                let (dsym, dextra, dbits) = encode_dist(dist);
                bw.write_code(lit_codes[lsym as usize], lit_lens[lsym as usize]);
                bw.write_bits(lextra, lbits);
                bw.write_code(dist_codes[dsym as usize], dist_lens[dsym as usize]);
                bw.write_bits(dextra, dbits);
            }
            LZ77Symbol::EndOfBlock => break,
        }
    }
    bw.write_code(lit_codes[256], lit_lens[256]);
}

/// Real bit-level DEFLATE `BlockDecoder` (independent of prior byte history, per (a)1).
pub struct DeflateDecoder<'a> {
    pub data: &'a [u8],
}

impl<'a> BlockDecoder for DeflateDecoder<'a> {
    fn step(&self, bitpos: usize) -> Option<BlockStep> {
        let mut br = BitReader::new(self.data, bitpos);
        let bfinal = br.read_bits(1)? == 1;
        let btype_bits = br.read_bits(2)?;
        match btype_bits {
            0 => {
                let len = br.read_u16_aligned()?;
                let nlen = br.read_u16_aligned()?;
                if len != !nlen {
                    return None;
                }
                let raw = br.read_bytes_aligned(len as usize)?;
                let syms = raw.iter().map(|&b| LZ77Symbol::Literal(b)).collect();
                Some(BlockStep {
                    next_bitpos: br.bitpos(),
                    bfinal,
                    btype: BlockType::Stored,
                    syms,
                })
            }
            1 => {
                let lit = HuffTable::from_lengths(&fixed_lit_lengths())?;
                let dist = HuffTable::from_lengths(&fixed_dist_lengths())?;
                let syms = decode_huff_symbols(&mut br, &lit, &dist)?;
                Some(BlockStep {
                    next_bitpos: br.bitpos(),
                    bfinal,
                    btype: BlockType::Fixed,
                    syms,
                })
            }
            2 => {
                let hlit = br.read_bits(5)? as usize + 257;
                let hdist = br.read_bits(5)? as usize + 1;
                let hclen = br.read_bits(4)? as usize + 4;
                if hlit > 286 || hdist > 30 {
                    return None;
                }
                let mut cl_lens = [0u8; 19];
                for i in 0..hclen {
                    cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                }
                let cl_tab = HuffTable::from_lengths(&cl_lens)?;
                let total = hlit + hdist;
                let mut lengths = Vec::with_capacity(total);
                while lengths.len() < total {
                    let sym = cl_tab.decode(&mut br)?;
                    match sym {
                        0..=15 => lengths.push(sym as u8),
                        16 => {
                            let rep = br.read_bits(2)? as usize + 3;
                            let prev = *lengths.last()?;
                            for _ in 0..rep {
                                lengths.push(prev);
                            }
                        }
                        17 => {
                            let rep = br.read_bits(3)? as usize + 3;
                            for _ in 0..rep {
                                lengths.push(0);
                            }
                        }
                        18 => {
                            let rep = br.read_bits(7)? as usize + 11;
                            for _ in 0..rep {
                                lengths.push(0);
                            }
                        }
                        _ => return None,
                    }
                }
                if lengths.len() != total {
                    return None;
                }
                let lit = HuffTable::from_lengths(&lengths[..hlit])?;
                let dist = HuffTable::from_lengths(&lengths[hlit..])?;
                let syms = decode_huff_symbols(&mut br, &lit, &dist)?;
                Some(BlockStep {
                    next_bitpos: br.bitpos(),
                    bfinal,
                    btype: BlockType::Dynamic,
                    syms,
                })
            }
            _ => None,
        }
    }
}

fn decode_huff_symbols(
    br: &mut BitReader<'_>,
    lit: &HuffTable,
    dist: &HuffTable,
) -> Option<Vec<LZ77Symbol>> {
    let mut syms = Vec::new();
    loop {
        let sym = lit.decode(br)?;
        match sym {
            0..=255 => syms.push(LZ77Symbol::Literal(sym as u8)),
            256 => return Some(syms),
            257..=285 => {
                let lidx = (sym - 257) as usize;
                let len = LEN_BASE[lidx] + br.read_bits(LEN_EXTRA[lidx])? as usize;
                let dsym = dist.decode(br)? as usize;
                if dsym >= 30 {
                    return None;
                }
                let d = DIST_BASE[dsym] + br.read_bits(DIST_EXTRA[dsym])? as usize;
                syms.push(LZ77Symbol::Reference { len, dist: d });
            }
            _ => return None,
        }
    }
}

/// Wrap a raw DEFLATE stream in a minimal RFC 1952 gzip member.
pub fn wrap_gzip_member(raw_deflate: &[u8], uncompressed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(10 + raw_deflate.len() + 8);
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xff]);
    out.extend_from_slice(raw_deflate);
    out.extend_from_slice(&crc32(uncompressed).to_le_bytes());
    out.extend_from_slice(&(uncompressed.len() as u32).to_le_bytes());
    out
}

/// Decode one or more concatenated RFC 1952 gzip members, checking CRC-32 and ISIZE for each.
pub fn decode_gzip_concat(stream: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut pos = 0usize;
    let mut full_out = Vec::new();
    let mut members = 0usize;
    while pos < stream.len() {
        if pos + 10 > stream.len() || stream[pos] != 0x1f || stream[pos + 1] != 0x8b || stream[pos + 2] != 0x08 {
            return None;
        }
        let flg = stream[pos + 3];
        pos += 10;
        if flg & 0x04 != 0 {
            let xlen = u16::from_le_bytes([*stream.get(pos)?, *stream.get(pos + 1)?]) as usize;
            pos += 2 + xlen;
        }
        if flg & 0x08 != 0 {
            while *stream.get(pos)? != 0 {
                pos += 1;
            }
            pos += 1;
        }
        if flg & 0x10 != 0 {
            while *stream.get(pos)? != 0 {
                pos += 1;
            }
            pos += 1;
        }
        if flg & 0x02 != 0 {
            pos += 2;
        }
        let dec = DeflateDecoder { data: &stream[pos..] };
        let mut bitpos = 0usize;
        let mut member_out = Vec::new();
        loop {
            let st = dec.step(bitpos)?;
            bitpos = st.next_bitpos;
            let resolved = crate::resolve_lz77(&st.syms, &member_out)?;
            member_out = resolved;
            if st.bfinal {
                break;
            }
        }
        let byte_end = pos + bitpos.div_ceil(8);
        if byte_end + 8 > stream.len() {
            return None;
        }
        let want_crc = u32::from_le_bytes(stream[byte_end..byte_end + 4].try_into().ok()?);
        let want_isize = u32::from_le_bytes(stream[byte_end + 4..byte_end + 8].try_into().ok()?);
        if crc32(&member_out) != want_crc || (member_out.len() as u32) != want_isize {
            return None;
        }
        full_out.extend_from_slice(&member_out);
        pos = byte_end + 8;
        members += 1;
    }
    Some((full_out, members))
}
