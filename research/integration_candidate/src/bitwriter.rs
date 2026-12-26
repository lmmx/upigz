//! Deterministic LSB-first DEFLATE and gzip stream builder for adversarial testing.

/// LSB-first bit writer producing raw DEFLATE streams.
#[derive(Default, Clone)]
pub struct BitWriter {
    pub bytes: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit_pos(&self) -> usize {
        self.bytes.len() * 8 + self.bits as usize
    }

    /// Write `nbits` (0..=32) LSB-first.
    pub fn put_bits(&mut self, val: u32, nbits: u32) {
        if nbits == 0 {
            return;
        }
        let mask = if nbits == 32 {
            u32::MAX
        } else {
            (1u32 << nbits) - 1
        };
        self.acc |= ((val & mask) as u64) << self.bits;
        self.bits += nbits;
        while self.bits >= 8 {
            self.bytes.push((self.acc & 0xff) as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    /// Write a Huffman codeword of length `len` MSB-first (RFC 1951 canonical code order).
    pub fn put_huff(&mut self, code: u32, len: u32) {
        let mut rev = 0u32;
        for i in 0..len {
            rev = (rev << 1) | ((code >> i) & 1);
        }
        self.put_bits(rev, len);
    }

    /// Pad to the next byte boundary with zero bits.
    pub fn align_byte(&mut self) {
        if self.bits > 0 {
            self.bytes.push((self.acc & 0xff) as u8);
            self.acc = 0;
            self.bits = 0;
        }
    }

    pub fn put_bytes(&mut self, data: &[u8]) {
        self.align_byte();
        self.bytes.extend_from_slice(data);
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.align_byte();
        self.bytes
    }

    /// Append a stored block (BTYPE=0).
    pub fn stored_block(&mut self, bfinal: bool, payload: &[u8]) {
        assert!(payload.len() <= 65535);
        self.put_bits(bfinal as u32, 1);
        self.put_bits(0, 2);
        self.align_byte();
        let len = payload.len() as u16;
        let nlen = !len;
        self.bytes.extend_from_slice(&len.to_le_bytes());
        self.bytes.extend_from_slice(&nlen.to_le_bytes());
        self.bytes.extend_from_slice(payload);
    }

    /// Append a stored block with an explicit corrupted NLEN field.
    pub fn stored_block_raw(&mut self, bfinal: bool, len: u16, nlen: u16, payload: &[u8]) {
        self.put_bits(bfinal as u32, 1);
        self.put_bits(0, 2);
        self.align_byte();
        self.bytes.extend_from_slice(&len.to_le_bytes());
        self.bytes.extend_from_slice(&nlen.to_le_bytes());
        self.bytes.extend_from_slice(payload);
    }

    /// Encode a single literal/length symbol (0..=285) using RFC 1951 fixed Huffman codes.
    pub fn fixed_lit(&mut self, sym: u16) {
        match sym {
            0..=143 => self.put_huff(0x30 + sym as u32, 8),
            144..=255 => self.put_huff(0x190 + (sym as u32 - 144), 9),
            256..=279 => self.put_huff((sym - 256) as u32, 7),
            280..=287 => self.put_huff(0xc0 + (sym as u32 - 280), 8),
            _ => panic!("invalid fixed litlen symbol {sym}"),
        }
    }

    /// Encode a match (len in 3..=258, dist in 1..=32768) using RFC 1951 fixed Huffman codes.
    pub fn fixed_match(&mut self, len: usize, dist: usize) {
        let (lsym, lextra_bits, lextra_val) = encode_len(len);
        self.fixed_lit(lsym);
        self.put_bits(lextra_val, lextra_bits);
        let (dsym, dextra_bits, dextra_val) = encode_dist(dist);
        self.put_huff(dsym as u32, 5);
        self.put_bits(dextra_val, dextra_bits);
    }

    /// Emit a complete fixed Huffman block header + literals/matches + EOB.
    pub fn fixed_block(&mut self, bfinal: bool, ops: &[Op]) {
        self.put_bits(bfinal as u32, 1);
        self.put_bits(1, 2);
        for &op in ops {
            match op {
                Op::Lit(b) => self.fixed_lit(b as u16),
                Op::Match(len, dist) => self.fixed_match(len, dist),
            }
        }
        self.fixed_lit(256);
    }

    /// Emit a dynamic Huffman block with explicit canonical code lengths for litlen, dist, and
    /// precode. `rle_ops` encodes the combined litlen+dist code-length sequence directly so
    /// tests can exercise precode repeats 16/17/18 and malformed repeat sequences.
    pub fn dynamic_block_explicit(
        &mut self,
        bfinal: bool,
        lit_lens: &[u8],
        dist_lens: &[u8],
        precode_lens: &[u8; 19],
        rle_ops: &[(u8, u32, u32)], // (precode_sym 0..=18, extra_val, extra_bits)
        ops: &[Op],
        emit_eob: bool,
    ) {
        assert!(lit_lens.len() >= 257 && lit_lens.len() <= 286);
        assert!(dist_lens.len() >= 1 && dist_lens.len() <= 30);
        let hlit = (lit_lens.len() - 257) as u32;
        let hdist = (dist_lens.len() - 1) as u32;

        const ORD: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let mut hclen = 19usize;
        while hclen > 4 && precode_lens[ORD[hclen - 1]] == 0 {
            hclen -= 1;
        }

        self.put_bits(bfinal as u32, 1);
        self.put_bits(2, 2);
        self.put_bits(hlit, 5);
        self.put_bits(hdist, 5);
        self.put_bits((hclen - 4) as u32, 4);
        for &idx in &ORD[..hclen] {
            self.put_bits(precode_lens[idx] as u32, 3);
        }

        let pre_codes = canonical_codes(precode_lens);
        for &(sym, extra_val, extra_bits) in rle_ops {
            let l = precode_lens[sym as usize] as u32;
            assert!(l > 0, "rle symbol {sym} has zero precode length");
            self.put_huff(pre_codes[sym as usize], l);
            self.put_bits(extra_val, extra_bits);
        }

        let lit_codes = canonical_codes(lit_lens);
        let dist_codes = canonical_codes(dist_lens);
        for &op in ops {
            match op {
                Op::Lit(b) => {
                    let s = b as usize;
                    let l = lit_lens[s] as u32;
                    assert!(l > 0, "literal {b} has zero code length");
                    self.put_huff(lit_codes[s], l);
                }
                Op::Match(len, dist) => {
                    let (lsym, lxb, lxv) = encode_len(len);
                    let ll = lit_lens[lsym as usize] as u32;
                    assert!(ll > 0, "length sym {lsym} has zero code length");
                    self.put_huff(lit_codes[lsym as usize], ll);
                    self.put_bits(lxv, lxb);
                    let (dsym, dxb, dxv) = encode_dist(dist);
                    let dl = dist_lens[dsym as usize] as u32;
                    assert!(dl > 0, "dist sym {dsym} has zero code length");
                    self.put_huff(dist_codes[dsym as usize], dl);
                    self.put_bits(dxv, dxb);
                }
            }
        }
        if emit_eob {
            let l = lit_lens[256] as u32;
            if l > 0 {
                self.put_huff(lit_codes[256], l);
            }
        }
    }

    /// Emit a dynamic block using simple direct (no-RLE or minimal-RLE) precode encoding.
    pub fn dynamic_block_simple(&mut self, bfinal: bool, lit_lens: &[u8], dist_lens: &[u8], ops: &[Op]) {
        let mut combined = Vec::with_capacity(lit_lens.len() + dist_lens.len());
        combined.extend_from_slice(lit_lens);
        combined.extend_from_slice(dist_lens);
        let mut used = [false; 19];
        for &l in &combined {
            used[l as usize] = true;
        }
        let mut precode_lens = [0u8; 19];
        let syms: Vec<usize> = (0..19).filter(|&i| used[i]).collect();
        assign_complete_lengths(&mut precode_lens, &syms);
        let rle: Vec<(u8, u32, u32)> = combined.iter().map(|&l| (l, 0, 0)).collect();
        self.dynamic_block_explicit(bfinal, lit_lens, dist_lens, &precode_lens, &rle, ops, true);
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Op {
    Lit(u8),
    Match(usize, usize), // (len, dist)
}

/// Apply ops starting from `init` history (returning full bytes, erroring if `dist > len`).
pub fn apply_ops(init: &[u8], ops: &[Op]) -> Result<Vec<u8>, &'static str> {
    let mut out = init.to_vec();
    for &op in ops {
        match op {
            Op::Lit(b) => out.push(b),
            Op::Match(len, dist) => {
                if dist == 0 || dist > out.len() {
                    return Err("distance too far back");
                }
                for _ in 0..len {
                    let b = out[out.len() - dist];
                    out.push(b);
                }
            }
        }
    }
    Ok(out[init.len()..].to_vec())
}

/// Compute canonical RFC 1951 Huffman codes for a slice of lengths.
/// Works for both complete and incomplete codes (ignores over-subscribed checks so tests can
/// also construct malformed streams if desired).
pub fn canonical_codes(lens: &[u8]) -> Vec<u32> {
    let mut count = [0u32; 16];
    for &l in lens {
        if l > 0 && (l as usize) < 16 {
            count[l as usize] += 1;
        }
    }
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for bits in 1..16 {
        code = (code + count[bits - 1]) << 1;
        next[bits] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 || (l as usize) >= 16 {
                0
            } else {
                let c = next[l as usize];
                next[l as usize] += 1;
                c
            }
        })
        .collect()
}

/// Assign a complete prefix code over `syms` (handles 1-symbol case as length 1, incomplete).
pub fn assign_complete_lengths(lens: &mut [u8], syms: &[usize]) {
    let n = syms.len();
    if n == 0 {
        return;
    }
    if n == 1 {
        lens[syms[0]] = 1;
        return;
    }
    let mut depth = 0u8;
    while (1usize << depth) < n {
        depth += 1;
    }
    // `full` leaves at `depth`, some promoted to `depth - 1` so Kraft sum == 1.
    let leaves = 1usize << depth;
    let promoted = leaves - n;
    for (i, &s) in syms.iter().enumerate() {
        lens[s] = if i < promoted { depth - 1 } else { depth };
    }
}

pub const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
pub const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
pub const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
pub const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

pub fn encode_len(len: usize) -> (u16, u32, u32) {
    assert!((3..=258).contains(&len), "invalid len {len}");
    if len == 258 {
        return (285, 0, 0);
    }
    for i in (0..28).rev() {
        let base = LEN_BASE[i] as usize;
        if len >= base {
            return (257 + i as u16, LEN_EXTRA[i] as u32, (len - base) as u32);
        }
    }
    unreachable!()
}

pub fn encode_dist(dist: usize) -> (u16, u32, u32) {
    assert!((1..=32768).contains(&dist), "invalid dist {dist}");
    for i in (0..30).rev() {
        let base = DIST_BASE[i] as usize;
        if dist >= base {
            return (i as u16, DIST_EXTRA[i] as u32, (dist - base) as u32);
        }
    }
    unreachable!()
}

/// Options for wrapping a raw DEFLATE stream in a gzip member.
#[derive(Default, Clone)]
pub struct GzipOpts<'a> {
    pub fextra: Option<&'a [u8]>,
    pub fname: Option<&'a [u8]>,
    pub fcomment: Option<&'a [u8]>,
    pub fhcrc: bool,
    pub corrupt_fhcrc: bool,
    pub crc_override: Option<u32>,
    pub isize_override: Option<u32>,
}

/// Wrap raw DEFLATE bytes + raw uncompressed payload into a gzip member.
pub fn wrap_gzip(deflate: &[u8], raw_out: &[u8], opts: &GzipOpts<'_>) -> Vec<u8> {
    let mut flg = 0u8;
    if opts.fextra.is_some() {
        flg |= 4;
    }
    if opts.fname.is_some() {
        flg |= 8;
    }
    if opts.fcomment.is_some() {
        flg |= 16;
    }
    if opts.fhcrc {
        flg |= 2;
    }
    let mut out = vec![0x1f, 0x8b, 8, flg, 0, 0, 0, 0, 0, 3];
    if let Some(ex) = opts.fextra {
        out.extend_from_slice(&(ex.len() as u16).to_le_bytes());
        out.extend_from_slice(ex);
    }
    if let Some(nm) = opts.fname {
        out.extend_from_slice(nm);
        out.push(0);
    }
    if let Some(cm) = opts.fcomment {
        out.extend_from_slice(cm);
        out.push(0);
    }
    if opts.fhcrc {
        let mut h = crc32fast::Hasher::new();
        h.update(&out);
        let mut hcrc = (h.finalize() & 0xffff) as u16;
        if opts.corrupt_fhcrc {
            hcrc ^= 0x1234;
        }
        out.extend_from_slice(&hcrc.to_le_bytes());
    }
    out.extend_from_slice(deflate);
    let crc = opts.crc_override.unwrap_or_else(|| {
        let mut h = crc32fast::Hasher::new();
        h.update(raw_out);
        h.finalize()
    });
    let isize = opts.isize_override.unwrap_or(raw_out.len() as u32);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&isize.to_le_bytes());
    out
}

/// Build a canonical valid dynamic block header (with `BFINAL=0, BTYPE=2`) for planting inside
/// a stored block payload as a finder false positive!
pub fn make_fake_dynamic_header_bytes() -> Vec<u8> {
    let mut bw = BitWriter::new();
    let mut lit_lens = [0u8; 257];
    lit_lens[0] = 1;
    lit_lens[256] = 1;
    let dist_lens = [1u8; 2]; // complete 2-symbol distance code (Kraft sum == 1)
    // Encode a valid dynamic block (with complete precode, litlen, and dist codes)
    bw.dynamic_block_simple(false, &lit_lens, &dist_lens, &[Op::Lit(0)]);
    bw.finish()
}
