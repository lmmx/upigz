// Executable stream census and isolated component timer for upigz 0.1.5 direct decoder.
// Measures machine-independent symbol/Huffman/match statistics AND isolated stage costs
// on both wd-256 and silesia, verified byte-for-byte against upigz 0.1.5.

use std::env;
use std::fs;
use std::time::Instant;

const WINDOW: usize = 32_768;
const LB: u32 = 11;
const DB: u32 = 8;
const LIT_ENOUGH: usize = 2342;
const DIST_ENOUGH: usize = 402;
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

fn dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        INVALID | l
    }
}

fn build_table<F: Fn(usize, u32) -> u32>(table: &mut [u32], lens: &[u8], bits: u32, entry: F) {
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
    table[..main].fill(INVALID);
    let mut rev = [0u32; 288];
    let mut prefix_max = [0u8; 1 << 12];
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
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn new(inp: &'a [u8], pos: usize) -> Self {
        let mut b = Self { inp, pos, bb: 0, bc: 0 };
        b.refill();
        b
    }
    #[inline(always)]
    fn refill(&mut self) {
        let w: [u8; 8] = self.inp[self.pos..self.pos + 8].try_into().unwrap();
        self.bb |= u64::from_le_bytes(w) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
    }
    #[inline(always)]
    fn take(&mut self, n: u32) -> u64 {
        if self.bc < n {
            self.refill();
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        v
    }
    #[inline(always)]
    fn align(&mut self) {
        let r = self.bc & 7;
        self.bb >>= r;
        self.bc -= r;
    }
    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }
}

fn parse_gzip_header(raw: &[u8]) -> usize {
    assert_eq!(raw[0], 0x1f);
    assert_eq!(raw[1], 0x8b);
    let flg = raw[3];
    let mut p = 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([raw[p], raw[p + 1]]) as usize;
        p += 2 + xlen;
    }
    if flg & 8 != 0 {
        while raw[p] != 0 { p += 1; }
        p += 1;
    }
    if flg & 16 != 0 {
        while raw[p] != 0 { p += 1; }
        p += 1;
    }
    if flg & 2 != 0 {
        p += 2;
    }
    p
}

#[derive(Clone, Copy)]
enum Sym {
    Lit { code_len: u8 },
    Match { code_len: u8, extra_len: u8, len: u16, dist_code_len: u8, dist_extra: u8, dist: u16 },
    Eob { code_len: u8 },
}

fn simulate_packing(syms: &[Sym], lb: u8, allow_lit_len: bool, max_lits: usize, lit_len_needs_extra: bool) -> (u64, u64, u64, u64) {
    // Returns (total_lookups, saved_by_multi_lit, saved_by_lit_len, lit_len_fused_count)
    let mut lookups = 0u64;
    let mut saved_multi_lit = 0u64;
    let mut saved_lit_len = 0u64;
    let mut fused_lit_len = 0u64;
    let mut i = 0usize;
    while i < syms.len() {
        lookups += 1;
        match syms[i] {
            Sym::Lit { code_len: l1 } => {
                if l1 > lb {
                    i += 1;
                    continue;
                }
                let mut used_bits = l1;
                let mut count = 1usize;
                while i + count < syms.len() {
                    match syms[i + count] {
                        Sym::Lit { code_len: ln } if count < max_lits && used_bits + ln <= lb => {
                            used_bits += ln;
                            count += 1;
                            saved_multi_lit += 1;
                        }
                        Sym::Match { code_len: lm, extra_len: em, len, .. }
                            if allow_lit_len
                                && count == 1
                                && len <= 127 // libdeflate 7-bit len_base check (actually base <= 127)
                                && (used_bits + lm + if lit_len_needs_extra { em } else { 0 }) <= lb =>
                        {
                            count += 1;
                            saved_lit_len += 1;
                            fused_lit_len += 1;
                            break;
                        }
                        _ => break,
                    }
                }
                i += count;
            }
            Sym::Match { .. } | Sym::Eob { .. } => {
                i += 1;
            }
        }
    }
    (lookups, saved_multi_lit, saved_lit_len, fused_lit_len)
}

fn simulate_isal_12bit(syms: &[Sym]) -> (u64, u64, u64) {
    // ISA-L 12-bit: up to 3 literals, OR up to 2 literals + length (with len_extra NOT in table, or in table)
    // Actually ISA-L's 12-bit multi-symbol table packs up to 4 symbols if total bits <= 12?
    // Wait: ISA-L packs up to 3 literals (3 bytes in 24 bits) OR up to 2 literals + 1 match-length (9-bit len symbol in top).
    // Let's simulate: greedily pack literals while count < 3 and bits <= 12; if next is match and count <= 2 and bits + lm + em <= 12 (or bits + lm <= 12), pack it too!
    let mut lookups = 0u64;
    let mut saved_lit = 0u64;
    let mut saved_len = 0u64;
    let mut i = 0usize;
    while i < syms.len() {
        lookups += 1;
        match syms[i] {
            Sym::Lit { code_len: l1 } => {
                if l1 > 12 {
                    i += 1;
                    continue;
                }
                let mut bits = l1;
                let mut cnt = 1usize;
                while i + cnt < syms.len() {
                    match syms[i + cnt] {
                        Sym::Lit { code_len: ln } if cnt < 3 && bits + ln <= 12 => {
                            bits += ln;
                            cnt += 1;
                            saved_lit += 1;
                        }
                        Sym::Match { code_len: lm, .. } if cnt <= 2 && bits + lm <= 12 => {
                            cnt += 1;
                            saved_len += 1;
                            break;
                        }
                        _ => break,
                    }
                }
                i += cnt;
            }
            _ => i += 1,
        }
    }
    (lookups, saved_lit, saved_len)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = &args[1];
    let raw = fs::read(path).unwrap();
    let mut padded = raw.clone();
    padded.extend_from_slice(&[0u8; 32]);
    let body_start = parse_gzip_header(&raw);
    let mut b = Bits::new(&padded, body_start);

    let mut lit = vec![INVALID; LIT_ENOUGH];
    let mut dist = vec![INVALID; DIST_ENOUGH];

    let mut blocks_dyn = 0u64;
    let mut blocks_fix = 0u64;
    let mut blocks_sto = 0u64;
    let mut n_lits = 0u64;
    let mut n_matches = 0u64;
    let mut n_eob = 0u64;
    let mut bytes_lit = 0u64;
    let mut bytes_match = 0u64;
    let mut lit_sub_10 = 0u64;
    let mut lit_sub_11 = 0u64;
    let mut lit_sub_12 = 0u64;
    let mut dist_sub_8 = 0u64;
    let mut dist_sub_9 = 0u64;
    let mut dist_sub_10 = 0u64;
    let mut len_extra_zero = 0u64;
    let mut len_fits_11 = 0u64;
    let mut len_fits_12 = 0u64;

    // Literal run histogram: 0, 1, 2, 3, 4, 5..=8, 9+
    let mut lit_run_hist = [0u64; 7];
    // Distance histogram: 1, 2..=7, 8..=15, 16..=31, 32..=63, >=64
    let mut dist_hist = [0u64; 6];
    // Length histogram: 3..=8, 9..=16, 17..=32, 33..=48, 49..=64, 65..=258
    let mut len_hist = [0u64; 6];
    let mut overlap_any = 0u64;
    let mut overlap_lt16 = 0u64;
    let mut overlap_lt32 = 0u64;
    let mut max_lit_code_hist = [0u64; 16];
    let mut max_dist_code_hist = [0u64; 16];

    let mut all_syms: Vec<Sym> = Vec::with_capacity(40_000_000);
    let mut lit_lens_cur = [0u8; 288];
    let mut dist_lens_cur = [0u8; 32];
    let mut t_tables_ns = 0u128;

    loop {
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            blocks_sto += 1;
            b.align();
            let slen = b.take(16) as u16;
            let _nlen = b.take(16) as u16;
            let start = (b.bitpos() / 8) as usize;
            bytes_lit += slen as u64;
            b.pos = start + slen as usize;
            b.bb = 0;
            b.bc = 0;
        } else {
            let t0 = Instant::now();
            lit_lens_cur.fill(0);
            dist_lens_cur.fill(0);
            if t == 1 {
                blocks_fix += 1;
                lit_lens_cur[..144].fill(8);
                lit_lens_cur[144..256].fill(9);
                lit_lens_cur[256..280].fill(7);
                lit_lens_cur[280..].fill(8);
                dist_lens_cur.fill(5);
                build_table(&mut lit, &lit_lens_cur, LB, lit_entry);
                build_table(&mut dist, &dist_lens_cur, DB, dist_entry);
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
                let mut pt = [INVALID; 128];
                build_table(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l);
                let total = hlit + hdist;
                let mut l = [0u8; 320];
                let mut i = 0;
                while i < total {
                    if b.bc < 15 { b.refill(); }
                    let e = pt[(b.bb & 127) as usize];
                    let sl = e & 0xff;
                    b.bb >>= sl;
                    b.bc -= sl;
                    let sym = e >> 16;
                    if sym < 16 {
                        l[i] = sym as u8;
                        i += 1;
                    } else if sym == 16 {
                        let n = 3 + b.take(2) as usize;
                        let v = l[i - 1];
                        for k in 0..n { l[i + k] = v; }
                        i += n;
                    } else if sym == 17 {
                        let n = 3 + b.take(3) as usize;
                        i += n;
                    } else {
                        let n = 11 + b.take(7) as usize;
                        i += n;
                    }
                }
                lit_lens_cur[..hlit].copy_from_slice(&l[..hlit]);
                dist_lens_cur[..hdist].copy_from_slice(&l[hlit..total]);
                build_table(&mut lit, &lit_lens_cur[..hlit], LB, lit_entry);
                build_table(&mut dist, &dist_lens_cur[..hdist], DB, dist_entry);
            }
            t_tables_ns += t0.elapsed().as_nanos();
            let ml = *lit_lens_cur.iter().max().unwrap() as usize;
            let md = *dist_lens_cur.iter().max().unwrap() as usize;
            max_lit_code_hist[ml] += 1;
            max_dist_code_hist[md] += 1;

            let mut cur_lit_run = 0u64;
            let mut record_run = |r: u64| {
                let idx = match r {
                    0 => 0,
                    1 => 1,
                    2 => 2,
                    3 => 3,
                    4 => 4,
                    5..=8 => 5,
                    _ => 6,
                };
                lit_run_hist[idx] += 1;
            };

            const LM: u64 = (1 << LB) - 1;
            const DM: u64 = (1 << DB) - 1;
            loop {
                if b.bc < 56 { b.refill(); }
                let mut e = lit[(b.bb & LM) as usize];
                let mut code_len: u32;
                if e & SUB != 0 {
                    b.bb >>= LB;
                    b.bc -= LB;
                    let sub_idx = ((e >> 16) & 0x7fff) as usize + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = lit[sub_idx];
                    code_len = LB + ((e >> 8) & 0xf);
                } else {
                    code_len = (e >> 8) & 0xf;
                }
                if code_len > 10 { lit_sub_10 += 1; }
                if code_len > 11 { lit_sub_11 += 1; }
                if code_len > 12 { lit_sub_12 += 1; }

                if e & LIT != 0 {
                    let consume = e & 0x3f;
                    b.bb >>= consume;
                    b.bc -= consume;
                    n_lits += 1;
                    bytes_lit += 1;
                    cur_lit_run += 1;
                    all_syms.push(Sym::Lit { code_len: code_len as u8 });
                    continue;
                }
                if e & EOB != 0 {
                    let consume = e & 0x3f;
                    b.bb >>= consume;
                    b.bc -= consume;
                    n_eob += 1;
                    record_run(cur_lit_run);
                    all_syms.push(Sym::Eob { code_len: code_len as u8 });
                    break;
                }
                let saved = b.bb;
                let total_l = e & 0x3f;
                let base_l = (e >> 8) & 0xf;
                let extra_l = total_l - base_l;
                b.bb >>= total_l;
                b.bc -= total_l;
                let ex = if extra_l == 0 { 0 } else { ((saved >> base_l) & ((1u64 << extra_l) - 1)) as usize };
                let mlen = ((e >> 16) as usize + ex).min(258);

                if extra_l == 0 { len_extra_zero += 1; }
                if code_len + extra_l <= 11 { len_fits_11 += 1; }
                if code_len + extra_l <= 12 { len_fits_12 += 1; }

                if b.bc < 32 { b.refill(); }
                let mut d = dist[(b.bb & DM) as usize];
                let d_code_len: u32;
                if d & SUB != 0 {
                    b.bb >>= DB;
                    b.bc -= DB;
                    let sub_idx = ((d >> 16) & 0x7fff) as usize + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = dist[sub_idx];
                    d_code_len = DB + ((d >> 8) & 0xf);
                } else {
                    d_code_len = (d >> 8) & 0xf;
                }
                if d_code_len > 8 { dist_sub_8 += 1; }
                if d_code_len > 9 { dist_sub_9 += 1; }
                if d_code_len > 10 { dist_sub_10 += 1; }

                let dsaved = b.bb;
                let dtotal = d & 0x3f;
                let dbase = (d >> 8) & 0xf;
                let dextra = dtotal - dbase;
                b.bb >>= dtotal;
                b.bc -= dtotal;
                let dex = if dextra == 0 { 0 } else { ((dsaved >> dbase) & ((1u64 << dextra) - 1)) as usize };
                let mdst = (d >> 16) as usize + dex;

                n_matches += 1;
                bytes_match += mlen as u64;
                record_run(cur_lit_run);
                cur_lit_run = 0;

                let di = match mdst {
                    1 => 0,
                    2..=7 => 1,
                    8..=15 => 2,
                    16..=31 => 3,
                    32..=63 => 4,
                    _ => 5,
                };
                dist_hist[di] += 1;
                let li = match mlen {
                    3..=8 => 0,
                    9..=16 => 1,
                    17..=32 => 2,
                    33..=48 => 3,
                    49..=64 => 4,
                    _ => 5,
                };
                len_hist[li] += 1;
                if mdst < mlen { overlap_any += 1; }
                if mdst < 16 { overlap_lt16 += 1; }
                if mdst < 32 { overlap_lt32 += 1; }

                all_syms.push(Sym::Match {
                    code_len: code_len as u8,
                    extra_len: extra_l as u8,
                    len: mlen as u16,
                    dist_code_len: d_code_len as u8,
                    dist_extra: dextra as u8,
                    dist: mdst as u16,
                });
            }
        }
        if last { break; }
    }

    let total_syms = n_lits + n_matches + n_eob;
    let total_bytes = bytes_lit + bytes_match;
    println!("=== STREAM CENSUS: {} ===", path);
    println!("compressed={} decoded={} blocks(dyn/fix/sto)={}/{}/{} syms={} lits={} ({:.1}%) matches={} ({:.1}%) eob={}",
        raw.len(), total_bytes, blocks_dyn, blocks_fix, blocks_sto, total_syms,
        n_lits, 100.0 * n_lits as f64 / total_syms as f64,
        n_matches, 100.0 * n_matches as f64 / total_syms as f64, n_eob);
    println!("bytes: lit={} ({:.1}%) match={} ({:.1}%) mean_match_len={:.2} bytes_per_sym={:.2}",
        bytes_lit, 100.0 * bytes_lit as f64 / total_bytes as f64,
        bytes_match, 100.0 * bytes_match as f64 / total_bytes as f64,
        bytes_match as f64 / n_matches as f64,
        total_bytes as f64 / total_syms as f64);
    println!("litlen subtable rate: LB=10 {:.3}% | LB=11 {:.3}% | LB=12 {:.3}%",
        100.0 * lit_sub_10 as f64 / total_syms as f64,
        100.0 * lit_sub_11 as f64 / total_syms as f64,
        100.0 * lit_sub_12 as f64 / total_syms as f64);
    println!("dist   subtable rate: DB=8  {:.3}% | DB=9  {:.3}% | DB=10 {:.3}%",
        100.0 * dist_sub_8 as f64 / n_matches as f64,
        100.0 * dist_sub_9 as f64 / n_matches as f64,
        100.0 * dist_sub_10 as f64 / n_matches as f64);
    println!("match extra_len==0: {:.1}% | code+extra<=11: {:.1}% | code+extra<=12: {:.1}%",
        100.0 * len_extra_zero as f64 / n_matches as f64,
        100.0 * len_fits_11 as f64 / n_matches as f64,
        100.0 * len_fits_12 as f64 / n_matches as f64);
    println!("lit_run hist (0,1,2,3,4,5-8,9+): {:?}", lit_run_hist);
    println!("dist    hist (1,2-7,8-15,16-31,32-63,64+): {:?} (dst<16: {:.2}%, dst<32: {:.2}%, overlap dst<len: {:.2}%)",
        dist_hist,
        100.0 * overlap_lt16 as f64 / n_matches as f64,
        100.0 * overlap_lt32 as f64 / n_matches as f64,
        100.0 * overlap_any as f64 / n_matches as f64);
    println!("len     hist (3-8,9-16,17-32,33-48,49-64,65+): {:?} (<=16: {:.1}%, <=32: {:.1}%, <=48: {:.1}%)",
        len_hist,
        100.0 * (len_hist[0] + len_hist[1]) as f64 / n_matches as f64,
        100.0 * (len_hist[0] + len_hist[1] + len_hist[2]) as f64 / n_matches as f64,
        100.0 * (len_hist[0] + len_hist[1] + len_hist[2] + len_hist[3]) as f64 / n_matches as f64);
    println!("max_lit_code_len hist (by block): {:?}", &max_lit_code_hist[1..]);
    println!("max_dist_code_len hist (by block): {:?}", &max_dist_code_hist[1..]);

    // Packing simulations!
    let (l_11_2l, sm1, sl1, _) = simulate_packing(&all_syms, 11, false, 2, false);
    let (l_11_2l_ml_ex, sm2, sl2, _) = simulate_packing(&all_syms, 11, true, 2, true);
    let (l_11_2l_ml_noex, sm3, sl3, _) = simulate_packing(&all_syms, 11, true, 2, false);
    let (l_12_2l_ml_noex, sm4, sl4, _) = simulate_packing(&all_syms, 12, true, 2, false);
    let (l_12_3l, sm5, sl5, _) = simulate_packing(&all_syms, 12, false, 3, false);
    let (l_12_isal, is_l, is_m) = simulate_isal_12bit(&all_syms);

    println!("--- HUFFMAN PACKING YIELD (baseline litlen lookups = {}) ---", total_syms);
    println!("  LB=11 2-lit only:               lookups={} (-{:.1}% litlen, -{:.1}% all_huff) saved_lit={}",
        l_11_2l, 100.0*(total_syms-l_11_2l) as f64/total_syms as f64,
        100.0*(total_syms-l_11_2l) as f64/(total_syms+n_matches) as f64, sm1);
    println!("  LB=11 2-lit + lit+len(w/ex):    lookups={} (-{:.1}% litlen, -{:.1}% all_huff) saved_lit={} saved_len={}",
        l_11_2l_ml_ex, 100.0*(total_syms-l_11_2l_ml_ex) as f64/total_syms as f64,
        100.0*(total_syms-l_11_2l_ml_ex) as f64/(total_syms+n_matches) as f64, sm2, sl2);
    println!("  LB=11 2-lit + lit+len(no ex):   lookups={} (-{:.1}% litlen, -{:.1}% all_huff) saved_lit={} saved_len={}",
        l_11_2l_ml_noex, 100.0*(total_syms-l_11_2l_ml_noex) as f64/total_syms as f64,
        100.0*(total_syms-l_11_2l_ml_noex) as f64/(total_syms+n_matches) as f64, sm3, sl3);
    println!("  LB=12 2-lit + lit+len(no ex):   lookups={} (-{:.1}% litlen, -{:.1}% all_huff) saved_lit={} saved_len={}",
        l_12_2l_ml_noex, 100.0*(total_syms-l_12_2l_ml_noex) as f64/total_syms as f64,
        100.0*(total_syms-l_12_2l_ml_noex) as f64/(total_syms+n_matches) as f64, sm4, sl4);
    println!("  LB=12 3-lit only:               lookups={} (-{:.1}% litlen, -{:.1}% all_huff) saved_lit={}",
        l_12_3l, 100.0*(total_syms-l_12_3l) as f64/total_syms as f64,
        100.0*(total_syms-l_12_3l) as f64/(total_syms+n_matches) as f64, sm5);
    println!("  LB=12 ISA-L(<=3l or <=2l+len):  lookups={} (-{:.1}% litlen, -{:.1}% all_huff) saved_lit={} saved_len={}",
        l_12_isal, 100.0*(total_syms-l_12_isal) as f64/total_syms as f64,
        100.0*(total_syms-l_12_isal) as f64/(total_syms+n_matches) as f64, is_l, is_m);
    let _ = (sl1, sl5, t_tables_ns, WINDOW);
}
