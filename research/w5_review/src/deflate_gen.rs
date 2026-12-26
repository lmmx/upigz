#![forbid(unsafe_code)]
//! Standalone deterministic DEFLATE / gzip bit-level generator for adversarial testing.

/// Simple deterministic xorshift64* PRNG (zero extra dependencies).
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    pub fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    pub fn fill_bytes(&mut self, dst: &mut [u8]) {
        for b in dst.iter_mut() {
            *b = self.next_u8();
        }
    }
}

/// LSB-first DEFLATE bit writer.
#[derive(Default)]
pub struct BitW {
    buf: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitW {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&mut self, val: u64, n: u32) {
        self.acc |= (val & ((1u64.checked_shl(n).unwrap_or(0)).wrapping_sub(1))) << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.buf.push(self.acc as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    /// Write a canonical Huffman code MSB-first (DEFLATE bit order).
    pub fn put_huff(&mut self, code: u32, len: u32) {
        let mut rev = 0u64;
        for i in 0..len {
            rev = (rev << 1) | (((code >> i) & 1) as u64);
        }
        self.put(rev, len);
    }

    pub fn align_zero(&mut self) {
        if self.bits > 0 {
            self.buf.push(self.acc as u8);
            self.acc = 0;
            self.bits = 0;
        }
    }

    pub fn put_bytes(&mut self, data: &[u8]) {
        debug_assert_eq!(self.bits, 0);
        self.buf.extend_from_slice(data);
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.align_zero();
        self.buf
    }

    pub fn bit_pos(&self) -> u64 {
        self.buf.len() as u64 * 8 + self.bits as u64
    }
}

/// Write a single RFC 1951 stored block (`BTYPE = 0`).
pub fn write_stored_block(bw: &mut BitW, data: &[u8], bfinal: bool) {
    assert!(data.len() <= 65535);
    bw.put(bfinal as u64, 1);
    bw.put(0, 2);
    bw.align_zero();
    let len = data.len() as u16;
    bw.put_bytes(&len.to_le_bytes());
    bw.put_bytes(&(!len).to_le_bytes());
    bw.put_bytes(data);
}

/// Encode fixed Huffman literal/length symbol (`0..=285`) with optional extra bits.
pub fn put_fixed_lit(bw: &mut BitW, sym: u32) {
    match sym {
        0..=143 => bw.put_huff(0x30 + sym, 8),
        144..=255 => bw.put_huff(0x190 + (sym - 144), 9),
        256..=279 => bw.put_huff(sym - 256, 7),
        280..=287 => bw.put_huff(0xC0 + (sym - 280), 8),
        _ => panic!("bad fixed sym {sym}"),
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Emit a fixed-Huffman match `(len, dist)` with `3 <= len <= 258`, `1 <= dist <= 32768`.
pub fn put_fixed_match(bw: &mut BitW, len: usize, dist: usize) {
    assert!((3..=258).contains(&len));
    assert!((1..=32768).contains(&dist));
    let mut li = 28usize;
    if len < 258 {
        for i in 0..28 {
            let base = LEN_BASE[i] as usize;
            let hi = base + ((1usize << LEN_EXTRA[i]) - 1);
            if len >= base && len <= hi {
                li = i;
                break;
            }
        }
    }
    put_fixed_lit(bw, 257 + li as u32);
    if LEN_EXTRA[li] > 0 {
        bw.put((len - LEN_BASE[li] as usize) as u64, LEN_EXTRA[li]);
    }
    let mut di = 0usize;
    for i in 0..30 {
        let base = DIST_BASE[i] as usize;
        let hi = base + ((1usize << DIST_EXTRA[i]) - 1);
        if dist >= base && dist <= hi {
            di = i;
            break;
        }
    }
    bw.put_huff(di as u32, 5);
    if DIST_EXTRA[di] > 0 {
        bw.put((dist - DIST_BASE[di] as usize) as u64, DIST_EXTRA[di]);
    }
}

/// Emit a single gzip member wrapping raw DEFLATE bytes and reference uncompressed bytes.
pub fn wrap_gz(deflate: &[u8], raw_out: &[u8]) -> Vec<u8> {
    wrap_gz_with_flg(deflate, raw_out, 0, false)
}

pub fn wrap_gz_with_flg(deflate: &[u8], raw_out: &[u8], extra_flg: u8, fhcrc: bool) -> Vec<u8> {
    let mut h = crc32fast::Hasher::new();
    h.update(raw_out);
    let crc = h.finalize();
    wrap_gz_custom_trailer(deflate, crc, raw_out.len() as u32, extra_flg, fhcrc)
}

pub fn wrap_gz_custom_trailer(
    deflate: &[u8],
    crc: u32,
    isize_val: u32,
    extra_flg: u8,
    fhcrc: bool,
) -> Vec<u8> {
    let flg = extra_flg | if fhcrc { 0x02 } else { 0x00 };
    let mut out = vec![0x1f, 0x8b, 0x08, flg, 0, 0, 0, 0, 0, 0x03];
    if fhcrc {
        let mut hc = crc32fast::Hasher::new();
        hc.update(&out);
        let hcrc = (hc.finalize() & 0xffff) as u16;
        out.extend_from_slice(&hcrc.to_le_bytes());
    }
    out.extend_from_slice(deflate);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&isize_val.to_le_bytes());
    out
}

/// Build a literal-only dynamic Huffman block with ALL-ZERO distance lengths (RFC 1951 §3.2.7).
pub fn make_literal_only_dynamic_all_zero_dist(lits: &[u8]) -> Vec<u8> {
    // Use HLIT = 257 (syms 0..=256), HDIST = 1 (single distance code with length 0).
    // Give syms 0..=255 uniform 9-bit? No, 256 leaves: use 255 syms len 8? Wait:
    // easiest exact complete prefix code over 257 syms:
    //   sym 0..=254 => len 8 (255 codes), sym 255 => len 9 (1), sym 256 (EOB) => len 9 (1).
    //   Check Kraft sum: 255/256 + 2/512 = 1. Exact!
    // Precode alphabet: only lengths {0, 8, 9} used!
    //   precode order: [16, 17, 18, 0, 8, 7, 9, ...]
    //   HCLEN = 7 (covers up to index 6 -> sym 9).
    //   precode lengths: sym 0 = 2, sym 8 = 2, sym 9 = 1 -> Kraft: 1/4 + 1/4 + 1/2 = 1.
    //   Canonical codes: sym 9 -> 0 (1b), sym 0 -> 10 (2b), sym 8 -> 11 (2b).
    let mut bw = BitW::new();
    bw.put(1, 1); // BFINAL = 1
    bw.put(2, 2); // BTYPE = 2 (dynamic)
    bw.put(0, 5); // HLIT = 257
    bw.put(0, 5); // HDIST = 1
    bw.put(3, 4); // HCLEN = 7
    // order: 16, 17, 18, 0, 8, 7, 9
    for pl in [0u64, 0, 0, 2, 2, 0, 1] {
        bw.put(pl, 3);
    }
    // Emit 255x len 8 (code 11, 2b), 1x len 9 (code 0, 1b), 1x len 9 (EOB, code 0, 1b), 1x len 0 (dist, code 10, 2b)
    for _ in 0..255 {
        bw.put_huff(0b11, 2);
    }
    bw.put_huff(0b0, 1);
    bw.put_huff(0b0, 1);
    bw.put_huff(0b10, 2);

    // Canonical lit/len codes:
    //   0..=254: 8-bit codes 0x00..=0xFE
    //   255: 9-bit code 0x1FE
    //   256 (EOB): 9-bit code 0x1FF
    for &b in lits {
        if b < 255 {
            bw.put_huff(b as u32, 8);
        } else {
            bw.put_huff(0x1FE, 9);
        }
    }
    bw.put_huff(0x1FF, 9);
    bw.finish()
}

/// Build a dynamic block header with an explicit invalid `hlit_raw` / `hdist_raw`
/// (e.g. `hlit_raw = 30` -> `HLIT = 287 > 286`, `hdist_raw = 30` -> `HDIST = 31 > 30`).
pub fn make_bad_dynamic_counts(hlit_raw: u64, hdist_raw: u64) -> Vec<u8> {
    let mut bw = BitW::new();
    bw.put(1, 1);
    bw.put(2, 2);
    bw.put(hlit_raw, 5);
    bw.put(hdist_raw, 5);
    bw.put(0, 4); // HCLEN = 4
    bw.put(0, 12);
    bw.put(0, 32);
    bw.finish()
}

/// Build a dynamic block with an over-subscribed or incomplete precode tree.
pub fn make_bad_precode(oversubscribed: bool) -> Vec<u8> {
    let mut bw = BitW::new();
    bw.put(1, 1);
    bw.put(2, 2);
    bw.put(0, 5); // HLIT = 257
    bw.put(0, 5); // HDIST = 1
    bw.put(0, 4); // HCLEN = 4 (syms 16, 17, 18, 0)
    if oversubscribed {
        // Three 1-bit codes -> Kraft sum = 3/2 > 1.
        for _ in 0..3 {
            bw.put(1, 3);
        }
        bw.put(0, 3);
    } else {
        // Single 2-bit code -> incomplete tree (Kraft sum = 1/4 < 1).
        bw.put(2, 3);
        for _ in 0..3 {
            bw.put(0, 3);
        }
    }
    bw.put(0, 32);
    bw.finish()
}

/// Build a dynamic block with valid precode (all len 8 or 0?) that produces an over-subscribed
/// or incomplete lit/len Huffman tree.
pub fn make_bad_lit_tree(oversubscribed: bool) -> Vec<u8> {
    let mut bw = BitW::new();
    bw.put(1, 1);
    bw.put(2, 2);
    bw.put(0, 5); // HLIT = 257
    bw.put(0, 5); // HDIST = 1
    bw.put(14, 4); // HCLEN = 18
    // order: 16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1
    let mut pl = [0u64; 18];
    pl[3] = 2; // sym 0 -> len 2 (code 10)
    pl[15] = 2; // sym 2 -> len 2 (code 11)
    pl[17] = 1; // sym 1 -> len 1 (code 0)
    for &p in &pl {
        bw.put(p, 3);
    }
    if oversubscribed {
        // Assign sym 0..=2 -> len 1 (3 one-bit codes, Kraft = 3/2 > 1), sym 256 -> len 1, rest 0.
        bw.put_huff(0b0, 1);
        bw.put_huff(0b0, 1);
        bw.put_huff(0b0, 1);
        for _ in 3..256 {
            bw.put_huff(0b10, 2);
        }
        bw.put_huff(0b0, 1); // EOB
        bw.put_huff(0b10, 2); // dist 0
    } else {
        // Incomplete: only sym 256 -> len 2 (Kraft = 1/4 < 1), all others 0.
        for _ in 0..256 {
            bw.put_huff(0b10, 2);
        }
        bw.put_huff(0b11, 2); // sym 256 = len 2
        bw.put_huff(0b10, 2); // dist 0
    }
    bw.finish()
}

/// Build a dynamic block with a 2-symbol incomplete lit/len tree (`sym 0 = len 2, sym 256 = len 2`,
/// Kraft sum = 1/2 < 1, violating RFC 1951 §3.2.7).
pub fn make_incomplete_2sym_lit_tree() -> Vec<u8> {
    let mut bw = BitW::new();
    bw.put(1, 1);
    bw.put(2, 2);
    bw.put(0, 5); // HLIT = 257
    bw.put(0, 5); // HDIST = 1
    bw.put(14, 4); // HCLEN = 18
    let mut pl = [0u64; 18];
    pl[3] = 2; // sym 0 -> len 2 (code 10)
    pl[15] = 2; // sym 2 -> len 2 (code 11)
    pl[17] = 1; // sym 1 -> len 1 (code 0)
    for &p in &pl {
        bw.put(p, 3);
    }
    bw.put_huff(0b11, 2); // sym 0 = len 2
    for _ in 1..256 {
        bw.put_huff(0b10, 2);
    }
    bw.put_huff(0b11, 2); // sym 256 = len 2
    bw.put_huff(0b10, 2); // dist 0
    // Emit code 0b10 (reversed 0b01 -> sym 256 EOB) so any permissive decoder finishes with empty output.
    bw.put_huff(0b01, 2);
    bw.finish()
}
