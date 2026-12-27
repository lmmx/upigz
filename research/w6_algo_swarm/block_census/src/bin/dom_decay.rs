#![forbid(unsafe_code)]
//! Measures live distinct marker count |activeDom(W_o)|, concrete-byte alphabet size
//! (unused byte values out of 256), and marker density at offset checkpoints inside
//! real speculative chunks on calibration corpora.

use std::env;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const LEN_BASE: [u16; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LEN_EXTRA: [u8; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DIST_BASE: [u16; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DIST_EXTRA: [u8; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];
const CL_ORDER: [usize; 19] = [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];

struct Br<'a> { d: &'a [u8], bp: usize }
impl<'a> Br<'a> {
    fn read(&mut self, n: u32) -> u32 {
        let mut v = 0u32;
        for i in 0..n { let b = self.bp + i as usize; v |= (((self.d[b>>3]>>(b&7))&1) as u32)<<i; }
        self.bp += n as usize; v
    }
    fn align(&mut self) { let r = self.bp & 7; if r != 0 { self.bp += 8 - r; } }
}
struct Ht { lut: Vec<u32>, mb: u32 }
impl Ht {
    fn build(lens: &[u8]) -> Self {
        let mut bc = [0u32; 16]; let mut mb = 0u32;
        for &l in lens { if l > 0 { bc[l as usize] += 1; mb = mb.max(l as u32); } }
        if mb == 0 { return Self { lut: vec![0; 2], mb: 1 }; }
        let mut nc = [0u32; 16]; let mut c = 0u32;
        for b in 1..=15 { c = (c + bc[b-1]) << 1; nc[b] = c; }
        let sz = 1usize << mb; let mut lut = vec![0u32; sz];
        for (s, &len) in lens.iter().enumerate() {
            if len == 0 { continue; }
            let l = len as u32; let code = nc[l as usize]; nc[l as usize] += 1;
            let rev = code.reverse_bits() >> (32 - l);
            let mut idx = rev as usize;
            while idx < sz { lut[idx] = ((s as u32) << 5) | l; idx += 1 << l; }
        }
        Self { lut, mb }
    }
    fn dec(&self, br: &mut Br<'_>) -> u32 {
        let avail = ((br.d.len()*8) - br.bp).min(self.mb as usize);
        let mut bits = 0u32;
        for i in 0..avail { let b = br.bp + i; bits |= (((br.d[b>>3]>>(b&7))&1) as u32)<<i; }
        let e = self.lut[bits as usize]; br.bp += (e & 31) as usize; e >> 5
    }
}
fn hdr(d: &[u8]) -> usize {
    let f = d[3]; let mut p = 10;
    if f & 4 != 0 { p += 2 + u16::from_le_bytes([d[p], d[p+1]]) as usize; }
    if f & 8 != 0 { while d[p] != 0 { p += 1; } p += 1; }
    if f & 16 != 0 { while d[p] != 0 { p += 1; } p += 1; }
    if f & 2 != 0 { p += 2; }
    p
}
#[derive(Clone)]
enum Op { Lit(u8), Match(u16, u16), Stored(Vec<u8>), BlkEnd }

fn parse_ops(d: &[u8], body: usize) -> (Vec<Op>, Vec<(usize, usize, usize)>) {
    let mut br = Br { d, bp: body * 8 };
    let mut ops = Vec::new();
    let mut blks = Vec::new();
    let mut fl = [0u8; 288];
    for i in 0..=143 { fl[i]=8; } for i in 144..=255 { fl[i]=9; }
    for i in 256..=279 { fl[i]=7; } for i in 280..=287 { fl[i]=8; }
    let flt = Ht::build(&fl); let fdt = Ht::build(&[5u8; 32]);
    loop {
        let bp0 = br.bp; let op0 = ops.len();
        let bf = br.read(1); let bt = br.read(2);
        if bt == 0 {
            br.align();
            let len = br.read(16) as usize; let _nlen = br.read(16);
            let idx = br.bp >> 3; br.bp += len * 8;
            ops.push(Op::Stored(d[idx..idx+len].to_vec()));
        } else {
            let (lt_o, dt_o);
            let (lt, dt) = if bt == 1 { (&flt, &fdt) } else {
                let hl = br.read(5) as usize + 257; let hd = br.read(5) as usize + 1;
                let hc = br.read(4) as usize + 4; let mut cl = [0u8; 19];
                for i in 0..hc { cl[CL_ORDER[i]] = br.read(3) as u8; }
                let clt = Ht::build(&cl); let mut lens = Vec::with_capacity(hl+hd);
                while lens.len() < hl+hd {
                    let s = clt.dec(&mut br);
                    match s {
                        0..=15 => lens.push(s as u8),
                        16 => { let p = *lens.last().unwrap(); let r = br.read(2) as usize + 3; lens.resize(lens.len()+r, p); }
                        17 => { let r = br.read(3) as usize + 3; lens.resize(lens.len()+r, 0); }
                        _ => { let r = br.read(7) as usize + 11; lens.resize(lens.len()+r, 0); }
                    }
                }
                lt_o = Ht::build(&lens[..hl]); dt_o = Ht::build(&lens[hl..hl+hd]);
                (&lt_o, &dt_o)
            };
            loop {
                let s = lt.dec(&mut br);
                if s < 256 { ops.push(Op::Lit(s as u8)); }
                else if s == 256 { break; }
                else {
                    let li = (s - 257) as usize;
                    let len = LEN_BASE[li] as usize + br.read(LEN_EXTRA[li] as u32) as usize;
                    let ds = dt.dec(&mut br) as usize;
                    let dist = DIST_BASE[ds] as usize + br.read(DIST_EXTRA[ds] as u32) as usize;
                    ops.push(Op::Match(len as u16, dist as u16));
                }
            }
        }
        ops.push(Op::BlkEnd);
        blks.push((bp0, op0, ops.len()));
        if bf != 0 { break; }
    }
    (ops, blks)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let p = Path::new(&args[1]);
    let ck: usize = args[2].parse().unwrap();
    let d = fs::read(p).unwrap();
    let body = hdr(&d);
    let (ops, blks) = parse_ops(&d, body);
    let mut cstarts = vec![0usize];
    let mut tgt = body * 8 + ck * 1024 * 8;
    for (bi, &(bp, _, _)) in blks.iter().enumerate().skip(1) {
        if bp >= tgt { cstarts.push(bi); tgt = bp + ck * 1024 * 8; }
    }
    cstarts.push(blks.len());
    println!("=== DOM_DECAY {} (chunk={} KiB, spec_chunks={}) ===", p.file_name().unwrap().to_string_lossy(), ck, cstarts.len().saturating_sub(2));
    let cps = [32768usize, 65536, 98304, 131072, 196608, 262144, 393216, 524288, 1048576, 2097152];
    for c in 1..cstarts.len()-1 {
        let op0 = blks[cstarts[c]].1;
        let op1 = blks[cstarts[c+1]-1].2;
        let mut syms: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
        let mut next_cp = 0usize;
        let mut used_bytes_in_chunk = [false; 256];
        let mut out_parts = Vec::new();
        for op in &ops[op0..op1] {
            match op {
                Op::Lit(b) => { syms.push(*b as u16); used_bytes_in_chunk[*b as usize] = true; }
                Op::Stored(s) => { for &b in s { syms.push(b as u16); used_bytes_in_chunk[b as usize] = true; } }
                Op::Match(len, dist) => {
                    let o = syms.len(); let s0 = o - *dist as usize;
                    for i in 0..*len as usize {
                        let v = syms[s0 + i]; syms.push(v);
                        if v < SYM_BASE { used_bytes_in_chunk[v as usize] = true; }
                    }
                }
                Op::BlkEnd => {}
            }
            let loc = syms.len() - WINDOW;
            while next_cp < cps.len() && loc >= cps[next_cp] {
                let win = &syms[syms.len()-WINDOW..];
                let mut seen = vec![false; WINDOW];
                let mut uniq = 0usize; let mut mcnt = 0usize;
                for &v in win {
                    if v & SYM_BASE != 0 {
                        mcnt += 1;
                        let id = (v & 0x7FFF) as usize;
                        if !seen[id] { seen[id] = true; uniq += 1; }
                    }
                }
                out_parts.push(format!("@{}K:uniq={},m={:.1}%", cps[next_cp]/1024, uniq, 100.0*mcnt as f64/WINDOW as f64));
                next_cp += 1;
            }
        }
        let win = &syms[syms.len()-WINDOW..];
        let mut seen = vec![false; WINDOW];
        let mut uniq = 0usize; let mut mcnt = 0usize;
        for &v in win {
            if v & SYM_BASE != 0 {
                mcnt += 1;
                let id = (v & 0x7FFF) as usize;
                if !seen[id] { seen[id] = true; uniq += 1; }
            }
        }
        let unused_b = used_bytes_in_chunk.iter().filter(|&&u| !u).count();
        println!("  chunk#{} (len={:.2}M, unused_byte_vals={}/256): {} | END:uniq={},m={:.1}%",
            c, (syms.len()-WINDOW) as f64 / 1048576.0, unused_b, out_parts.join(" "), uniq, 100.0*mcnt as f64/WINDOW as f64);
    }
}
