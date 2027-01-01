// Extended symbol/match/distance/literal-run census on gzip corpora.
// Used to quantify remaining headroom in direct.rs (copy32, literal unroll, DB width, header/table).
use std::env;
use std::fs;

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

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos, bb: 0, bc: 0 }
    }
    fn refill(&mut self) {
        while self.bc <= 56 && self.pos < self.data.len() {
            self.bb |= (self.data[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
    }
    fn take(&mut self, n: u32) -> u64 {
        if self.bc < n {
            self.refill();
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        v
    }
    fn align(&mut self) {
        let r = self.bc & 7;
        self.bb >>= r;
        self.bc -= r;
    }
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize / 8)
    }
}

struct Huff {
    table: Vec<u32>,
    bits: u32,
}

impl Huff {
    fn build(lens: &[u8], bits: u32) -> Self {
        let mut count = [0u16; 16];
        for &l in lens {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for l in 1..16 {
            code = (code + count[l - 1] as u32) << 1;
            next[l] = code;
        }
        let main = 1usize << bits;
        let mut table = vec![0u32; main.max(1 << 15)];
        for (s, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            let r = c.reverse_bits() >> (32 - l as u32);
            let e = ((s as u32) << 8) | (l as u32);
            let step = 1usize << l;
            let mut i = r as usize;
            while i < table.len() {
                table[i] = e;
                i += step;
            }
        }
        Self { table, bits: 15 }
    }
    fn decode(&self, b: &mut BitReader<'_>) -> (usize, u32) {
        if b.bc < self.bits {
            b.refill();
        }
        let e = self.table[(b.bb & ((1u64 << self.bits) - 1)) as usize];
        let l = e & 0xff;
        b.bb >>= l;
        b.bc -= l;
        ((e >> 8) as usize, l)
    }
}

fn parse_header(raw: &[u8], mut pos: usize) -> usize {
    assert_eq!(&raw[pos..pos + 3], &[0x1f, 0x8b, 8]);
    let flg = raw[pos + 3];
    pos += 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([raw[pos], raw[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    if flg & 8 != 0 {
        while raw[pos] != 0 { pos += 1; }
        pos += 1;
    }
    if flg & 16 != 0 {
        while raw[pos] != 0 { pos += 1; }
        pos += 1;
    }
    if flg & 2 != 0 {
        pos += 2;
    }
    pos
}

fn main() {
    let path = env::args().nth(1).unwrap();
    let raw = fs::read(&path).unwrap();
    let mut pos = 0usize;

    let mut blocks_dyn = 0u64;
    let mut blocks_fixed = 0u64;
    let mut blocks_stored = 0u64;
    let mut lits = 0u64;
    let mut matches = 0u64;
    let mut out_bytes = 0u64;

    let mut len_le16 = 0u64;
    let mut len_le32 = 0u64;
    let mut len_le48 = 0u64;
    let mut len_le64 = 0u64;
    let mut len_gt64 = 0u64;

    let mut dst_1 = 0u64;
    let mut dst_2_7 = 0u64;
    let mut dst_8_15 = 0u64;
    let mut dst_16_31 = 0u64;
    let mut dst_ge32 = 0u64;
    let mut dst_ge32_len_le32 = 0u64;
    let mut dst_ge32_len_le64 = 0u64;

    let mut lit_run_hist = [0u64; 10]; // 0, 1, ..., 8, 9+
    let mut cur_lit_run = 0usize;
    let mut dist_sub8 = 0u64;
    let mut dist_sub9 = 0u64;
    let mut lit_sub11 = 0u64;
    let mut match_len_direct11 = 0u64;
    let mut dist_direct8 = 0u64; // code_len + extra <= 8
    let mut dist_direct9 = 0u64;
    let mut short_lit_pairs_11 = 0u64;
    let mut short_lit_len_11 = 0u64;

    // For block-level code stats
    let mut total_lit_bits = 0u64;
    let mut total_dist_bits = 0u64;
    let mut lit_bits_after_match_le11 = 0u64;
    let mut prev_was_short_lit = false;
    let mut prev_lit_len = 0u32;

    while pos < raw.len() {
        let body = parse_header(&raw, pos);
        let mut b = BitReader::new(&raw, body);
        loop {
            let last = b.take(1) == 1;
            let bt = b.take(2);
            if bt == 0 {
                blocks_stored += 1;
                b.align();
                let len = b.take(16) as u16;
                let _nlen = b.take(16) as u16;
                let start = b.byte_pos();
                out_bytes += len as u64;
                b = BitReader::new(&raw, start + len as usize);
                prev_was_short_lit = false;
            } else {
                let (ll_lens, d_lens) = if bt == 1 {
                    blocks_fixed += 1;
                    let mut l = vec![0u8; 288];
                    l[..144].fill(8);
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    l[280..].fill(8);
                    (l, vec![5u8; 32])
                } else {
                    blocks_dyn += 1;
                    let hlit = b.take(5) as usize + 257;
                    let hdist = b.take(5) as usize + 1;
                    let hclen = b.take(4) as usize + 4;
                    const ORD: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                    let mut pl = [0u8; 19];
                    for &i in &ORD[..hclen] {
                        pl[i] = b.take(3) as u8;
                    }
                    let ph = Huff::build(&pl, 7);
                    let mut lens = vec![0u8; hlit + hdist];
                    let mut i = 0;
                    while i < lens.len() {
                        let (sym, _) = ph.decode(&mut b);
                        if sym < 16 {
                            lens[i] = sym as u8;
                            i += 1;
                        } else if sym == 16 {
                            let n = 3 + b.take(2) as usize;
                            let v = lens[i - 1];
                            for _ in 0..n { lens[i] = v; i += 1; }
                        } else if sym == 17 {
                            let n = 3 + b.take(3) as usize;
                            i += n;
                        } else {
                            let n = 11 + b.take(7) as usize;
                            i += n;
                        }
                    }
                    let d = lens.split_off(hlit);
                    (lens, d)
                };
                let lh = Huff::build(&ll_lens, 11);
                let dh = Huff::build(&d_lens, 8);
                prev_was_short_lit = false;
                loop {
                    let (sym, cl) = lh.decode(&mut b);
                    if cl > 11 { lit_sub11 += 1; }
                    total_lit_bits += cl as u64;
                    if sym < 256 {
                        lits += 1;
                        out_bytes += 1;
                        cur_lit_run += 1;
                        if prev_was_short_lit && prev_lit_len + cl <= 11 {
                            short_lit_pairs_11 += 1;
                            prev_was_short_lit = false;
                        } else {
                            prev_was_short_lit = cl <= 10;
                            prev_lit_len = cl;
                        }
                    } else if sym == 256 {
                        break;
                    } else {
                        let li = sym - 257;
                        let ex = LEN_EXTRA[li] as u32;
                        let lval = LEN_BASE[li] as usize + if ex > 0 { b.take(ex) as usize } else { 0 };
                        if cl + ex <= 11 {
                            match_len_direct11 += 1;
                            if prev_was_short_lit && prev_lit_len + cl + ex <= 11 {
                                short_lit_len_11 += 1;
                            }
                        }
                        prev_was_short_lit = false;
                        let (dsym, dcl) = dh.decode(&mut b);
                        let dex = DIST_EXTRA[dsym] as u32;
                        let dval = DIST_BASE[dsym] as usize + if dex > 0 { b.take(dex) as usize } else { 0 };
                        if dcl > 8 { dist_sub8 += 1; }
                        if dcl > 9 { dist_sub9 += 1; }
                        if dcl + dex <= 8 { dist_direct8 += 1; }
                        if dcl + dex <= 9 { dist_direct9 += 1; }
                        total_dist_bits += (dcl + dex) as u64;
                        if cl + ex <= 11 && dcl + dex <= 15 { lit_bits_after_match_le11 += 1; }

                        matches += 1;
                        out_bytes += lval as u64;
                        if cur_lit_run < 9 { lit_run_hist[cur_lit_run] += 1; } else { lit_run_hist[9] += 1; }
                        cur_lit_run = 0;

                        if lval <= 16 { len_le16 += 1; }
                        else if lval <= 32 { len_le32 += 1; }
                        else if lval <= 48 { len_le48 += 1; }
                        else if lval <= 64 { len_le64 += 1; }
                        else { len_gt64 += 1; }

                        if dval == 1 { dst_1 += 1; }
                        else if dval <= 7 { dst_2_7 += 1; }
                        else if dval <= 15 { dst_8_15 += 1; }
                        else if dval <= 31 { dst_16_31 += 1; }
                        else {
                            dst_ge32 += 1;
                            if lval <= 32 { dst_ge32_len_le32 += 1; }
                            if lval <= 64 { dst_ge32_len_le64 += 1; }
                        }
                    }
                }
            }
            if last {
                b.align();
                pos = b.byte_pos() + 8;
                break;
            }
        }
    }

    let pct = |x: u64, d: u64| 100.0 * x as f64 / d.max(1) as f64;
    println!("=== CENSUS: {} ===", path);
    println!("  out_bytes={} blocks=(dyn:{}, fixed:{}, stored:{})", out_bytes, blocks_dyn, blocks_fixed, blocks_stored);
    println!("  lits={} matches={} total_syms={}", lits, matches, lits + matches);
    println!("  match_len: <=16:{:.2}% 17..32:{:.2}% 33..48:{:.2}% 49..64:{:.2}% >64:{:.2}%",
        pct(len_le16, matches), pct(len_le32, matches), pct(len_le48, matches), pct(len_le64, matches), pct(len_gt64, matches));
    println!("  match_dst: 1:{:.2}% 2..7:{:.2}% 8..15:{:.2}% 16..31:{:.2}% >=32:{:.2}%",
        pct(dst_1, matches), pct(dst_2_7, matches), pct(dst_8_15, matches), pct(dst_16_31, matches), pct(dst_ge32, matches));
    println!("  dst>=32 & len<=32: {:.2}% | dst>=32 & len<=64: {:.2}%",
        pct(dst_ge32_len_le32, matches), pct(dst_ge32_len_le64, matches));
    println!("  lit_run hist (0..8, 9+): {}", (0..10).map(|i| format!("{}:{:.1}%", if i==9 {"9+".to_string()} else {i.to_string()}, pct(lit_run_hist[i], matches))).collect::<Vec<_>>().join(" "));
    println!("  subtables: lit>11:{:.3}% dist>8:{:.3}% dist>9:{:.3}%", pct(lit_sub11, lits+matches), pct(dist_sub8, matches), pct(dist_sub9, matches));
    println!("  direct_len(<=11):{:.2}% direct_dist(<=8):{:.2}% direct_dist(<=9):{:.2}%",
        pct(match_len_direct11, matches), pct(dist_direct8, matches), pct(dist_direct9, matches));
    println!("  compound(LB=11): lit+lit={} ({:.2}% syms) lit+len={} ({:.2}% matches) total_saved={:.2}% syms",
        short_lit_pairs_11, pct(short_lit_pairs_11, lits+matches),
        short_lit_len_11, pct(short_lit_len_11, matches),
        pct(short_lit_pairs_11 + short_lit_len_11, lits+matches));
    println!("  avg lit_bits={:.2} avg dist_bits(incl extra)={:.2}", total_lit_bits as f64 / (lits+matches) as f64, total_dist_bits as f64 / matches as f64);
    println!("  len<=11 & dist<=15: {:.2}% matches", pct(lit_bits_after_match_le11, matches));
}
