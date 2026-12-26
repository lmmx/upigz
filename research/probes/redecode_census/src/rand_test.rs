//! Deterministic 500-stream randomized exactness test suite comparing `RingDecoder`
//! against `fast::Decoder::run::<u16>` on stored, fixed, and dynamic DEFLATE blocks,
//! overlapping copies (`dist = 1..=12`, up to `len = 258`), multi-slide streams (`> 128 KiB`),
//! and short chunks (`< 32 KiB`).

use crate::fast::Decoder;
use crate::gz::{IN_PAD, WINDOW};
use crate::ring::RingDecoder;

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn gen_range(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }
}

struct BitWriter {
    bytes: Vec<u8>,
    bb: u64,
    bc: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            bb: 0,
            bc: 0,
        }
    }
    fn bitpos(&self) -> u64 {
        self.bytes.len() as u64 * 8 + self.bc as u64
    }
    fn put_bits(&mut self, val: u64, nbits: u32) {
        self.bb |= (val & ((1u64 << nbits) - 1)) << self.bc;
        self.bc += nbits;
        while self.bc >= 8 {
            self.bytes.push(self.bb as u8);
            self.bb >>= 8;
            self.bc -= 8;
        }
    }
    fn put_huff(&mut self, rev_code: u32, len: u32) {
        self.put_bits(rev_code as u64, len);
    }
    fn align(&mut self) {
        if self.bc > 0 {
            self.bytes.push(self.bb as u8);
            self.bb = 0;
            self.bc = 0;
        }
    }
    fn put_bytes(&mut self, data: &[u8]) {
        self.align();
        self.bytes.extend_from_slice(data);
    }
    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.bytes.resize(self.bytes.len() + IN_PAD, 0);
        self.bytes
    }
}

fn canonical_rev_codes(lens: &[u8]) -> Vec<(u32, u8)> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1]) << 1;
        next[l] = code;
    }
    let mut out = vec![(0u32, 0u8); lens.len()];
    for (s, &l) in lens.iter().enumerate() {
        if l != 0 {
            let c = next[l as usize];
            next[l as usize] += 1;
            let r = c.reverse_bits() >> (32 - l as u32);
            out[s] = (r, l);
        }
    }
    out
}

/// Build a complete prefix code of `n` active symbols (indices `0..n`) with max length `max_bits`.
fn random_complete_lens(rng: &mut Rng, n: usize, max_bits: u8) -> Vec<u8> {
    assert!(n >= 2);
    let mut lens = vec![1u8, 1u8];
    while lens.len() < n {
        // pick a random slot that can split
        let mut idx = rng.gen_range(lens.len());
        while lens[idx] >= max_bits {
            idx = (idx + 1) % lens.len();
        }
        lens[idx] += 1;
        let v = lens[idx];
        lens.push(v);
    }
    // Fisher-Yates shuffle to get subtable hits across symbols
    for i in (1..lens.len()).rev() {
        let j = rng.gen_range(i + 1);
        lens.swap(i, j);
    }
    lens
}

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

fn encode_len(len: usize) -> (usize, u32, u32) {
    for i in (0..29).rev() {
        let base = LEN_BASE[i] as usize;
        if len >= base {
            return (257 + i, (len - base) as u32, LEN_EXTRA[i] as u32);
        }
    }
    unreachable!("bad len {len}");
}

fn encode_dist(dist: usize) -> (usize, u32, u32) {
    for i in (0..30).rev() {
        let base = DIST_BASE[i] as usize;
        if dist >= base {
            return (i, (dist - base) as u32, DIST_EXTRA[i] as u32);
        }
    }
    unreachable!("bad dist {dist}");
}

fn fixed_tables() -> (Vec<(u32, u8)>, Vec<(u32, u8)>) {
    let mut l = vec![0u8; 288];
    l[..144].fill(8);
    l[144..256].fill(9);
    l[256..280].fill(7);
    l[280..288].fill(8);
    let d = vec![5u8; 30];
    (canonical_rev_codes(&l), canonical_rev_codes(&d))
}

fn emit_symbols(
    bw: &mut BitWriter,
    rng: &mut Rng,
    lit_codes: &[(u32, u8)],
    dist_codes: &[(u32, u8)],
    num_tokens: usize,
    heavy_overlap: bool,
) {
    for _ in 0..num_tokens {
        let r = rng.gen_range(100);
        if r < 45 {
            let b = rng.gen_range(256);
            let (c, l) = lit_codes[b];
            bw.put_huff(c, l as u32);
        } else {
            let dist = if heavy_overlap && rng.gen_range(4) < 3 {
                1 + rng.gen_range(12)
            } else {
                match rng.gen_range(5) {
                    0 => 1,
                    1 => 2 + rng.gen_range(11),
                    2 => 13 + rng.gen_range(256),
                    3 => 269 + rng.gen_range(4096),
                    _ => 1 + rng.gen_range(32768),
                }
            };
            let len = if heavy_overlap && rng.gen_range(2) == 0 {
                3 + rng.gen_range(256) // up to 258
            } else {
                match rng.gen_range(4) {
                    0 => 3 + rng.gen_range(8),
                    1 => 11 + rng.gen_range(40),
                    2 => 51 + rng.gen_range(120),
                    _ => 258,
                }
            };
            let (lsym, lextra, lnb) = encode_len(len);
            let (lc, ll) = lit_codes[lsym];
            bw.put_huff(lc, ll as u32);
            if lnb > 0 {
                bw.put_bits(lextra as u64, lnb);
            }
            let (dsym, dextra, dnb) = encode_dist(dist);
            let (dc, dl) = dist_codes[dsym];
            bw.put_huff(dc, dl as u32);
            if dnb > 0 {
                bw.put_bits(dextra as u64, dnb);
            }
        }
    }
    let (ec, el) = lit_codes[256];
    bw.put_huff(ec, el as u32);
}

fn emit_dynamic_header(
    bw: &mut BitWriter,
    rng: &mut Rng,
) -> (Vec<(u32, u8)>, Vec<(u32, u8)>) {
    let hlit = 286usize;
    let hdist = 30usize;
    let max_lit_bits = if rng.gen_range(3) == 0 { 15 } else { 11 };
    let max_dist_bits = if rng.gen_range(3) == 0 { 15 } else { 8 };
    let lit_lens = random_complete_lens(rng, hlit, max_lit_bits);
    let dist_lens = random_complete_lens(rng, hdist, max_dist_bits);

    // Build a complete 16-symbol precode covering values 0..=15
    const ORD: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut pre_lens = [0u8; 19];
    for i in 0..16 {
        pre_lens[i] = 4;
    }
    let pre_codes = canonical_rev_codes(&pre_lens);

    bw.put_bits((hlit - 257) as u64, 5);
    bw.put_bits((hdist - 1) as u64, 5);
    bw.put_bits((19 - 4) as u64, 4);
    for &idx in &ORD {
        bw.put_bits(pre_lens[idx] as u64, 3);
    }
    for &l in lit_lens.iter().chain(dist_lens.iter()) {
        let (c, cl) = pre_codes[l as usize];
        bw.put_huff(c, cl as u32);
    }
    (
        canonical_rev_codes(&lit_lens),
        canonical_rev_codes(&dist_lens),
    )
}

pub fn run_random_suite(streams: usize) -> Result<(usize, usize, usize), String> {
    let mut rng = Rng(0xC0FF_EE5E_ED12_3456);
    let mut full_dec = Decoder::default();
    let mut ring_dec = RingDecoder::default();
    let mut out_u16: Vec<u16> = Vec::with_capacity(WINDOW + (1 << 18));
    let mut phi_ring = [0u16; WINDOW];
    let (fx_lit, fx_dist) = fixed_tables();

    let mut total_checks = 0usize;
    let mut short_chunks = 0usize;
    let mut multi_slide_chunks = 0usize;

    for s in 0..streams {
        let mut bw = BitWriter::new();
        let num_blocks = 1 + rng.gen_range(5);
        let mut block_starts: Vec<u64> = Vec::new();
        let heavy_overlap = s % 3 == 0;
        let force_short = s % 5 == 0;
        let force_big_stored = s % 25 == 7;

        for b in 0..num_blocks {
            block_starts.push(bw.bitpos());
            let bfinal = (b + 1 == num_blocks) as u64;
            let btype = if force_big_stored && b == 0 {
                0
            } else {
                match rng.gen_range(3) {
                    0 => 0,
                    1 => 1,
                    _ => 2,
                }
            };
            bw.put_bits(bfinal, 1);
            bw.put_bits(btype, 2);
            match btype {
                0 => {
                    let len = if force_big_stored && b == 0 {
                        40000 + rng.gen_range(25536) // forces slide inside stored block!
                    } else if force_short {
                        rng.gen_range(128)
                    } else if rng.gen_range(6) == 0 {
                        0
                    } else {
                        1 + rng.gen_range(4096)
                    };
                    let mut raw = vec![0u8; len];
                    for x in &mut raw {
                        *x = rng.gen_range(256) as u8;
                    }
                    bw.align();
                    bw.put_bits(len as u64, 16);
                    bw.put_bits((!(len as u16)) as u64, 16);
                    bw.put_bytes(&raw);
                }
                1 => {
                    let ntok = if force_short {
                        rng.gen_range(64)
                    } else if s % 17 == 0 {
                        2000 + rng.gen_range(3000)
                    } else {
                        1 + rng.gen_range(800)
                    };
                    emit_symbols(&mut bw, &mut rng, &fx_lit, &fx_dist, ntok, heavy_overlap);
                }
                _ => {
                    let (dl, dd) = emit_dynamic_header(&mut bw, &mut rng);
                    let ntok = if force_short {
                        rng.gen_range(64)
                    } else if s % 19 == 0 {
                        2000 + rng.gen_range(3000)
                    } else {
                        1 + rng.gen_range(800)
                    };
                    emit_symbols(&mut bw, &mut rng, &dl, &dd, ntok, heavy_overlap);
                }
            }
        }
        let stream = bw.finish();

        // Test decoding from block 0 to end, plus partial stop at an interior block boundary if available
        let mut stops = vec![u64::MAX];
        if block_starts.len() >= 2 {
            stops.push(block_starts[1 + rng.gen_range(block_starts.len() - 1)]);
        }

        for stop in stops {
            // Reference full-buffer u16 speculative decode
            out_u16.clear();
            out_u16.resize(WINDOW, 0);
            for (i, v) in out_u16[..WINDOW].iter_mut().enumerate() {
                *v = 256 + i as u16;
            }
            let r_full = full_dec
                .run::<u16>(&stream, 0, &mut out_u16, WINDOW, stop)
                .map_err(|e| format!("stream {s} stop {stop}: full err: {e}"))?;
            let full_len = r_full.o - WINDOW;
            let full_phi = &out_u16[r_full.o - WINDOW..r_full.o];

            // Ring Pass-1 decode
            let r_ring = ring_dec
                .run(&stream, 0, stop, &mut phi_ring)
                .map_err(|e| format!("stream {s} stop {stop}: ring err: {e}"))?;

            if r_ring.len != full_len {
                return Err(format!(
                    "stream {s} stop {stop}: len mismatch ring={} full={}",
                    r_ring.len, full_len
                ));
            }
            if r_ring.end_bitpos != r_full.end_bitpos {
                return Err(format!(
                    "stream {s} stop {stop}: end_bitpos mismatch ring={} full={}",
                    r_ring.end_bitpos, r_full.end_bitpos
                ));
            }
            if r_ring.finished != r_full.finished {
                return Err(format!(
                    "stream {s} stop {stop}: finished mismatch ring={} full={}",
                    r_ring.finished, r_full.finished
                ));
            }
            if phi_ring[..] != *full_phi {
                let first_diff = phi_ring
                    .iter()
                    .zip(full_phi.iter())
                    .position(|(a, b)| a != b)
                    .unwrap();
                return Err(format!(
                    "stream {s} stop {stop}: phi mismatch at {first_diff}: ring={} full={}",
                    phi_ring[first_diff], full_phi[first_diff]
                ));
            }

            if full_len < WINDOW {
                short_chunks += 1;
            }
            if r_ring.slides >= 2 {
                multi_slide_chunks += 1;
            }
            total_checks += 1;
        }
    }

    Ok((total_checks, short_chunks, multi_slide_chunks))
}
