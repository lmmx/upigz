//! Block start finder and gzip header parser (copied from src/par.rs and src/main.rs).

use crate::fast::Decoder;

pub const IN_PAD: usize = 16;

pub fn gz_body(f: &[u8], at: usize) -> usize {
    assert!(
        f[at] == 0x1f && f[at + 1] == 0x8b && f[at + 2] == 8,
        "not gzip at {at}"
    );
    let flg = f[at + 3];
    let mut p = at + 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2 + xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            while f[p] != 0 {
                p += 1;
            }
            p += 1;
        }
    }
    if flg & 2 != 0 {
        p += 2;
    }
    p
}

#[inline(always)]
fn precheck(inp: &[u8], bitpos: u64) -> bool {
    let p = (bitpos / 8) as usize;
    let w = u64::from_le_bytes(inp[p..p + 8].try_into().unwrap()) >> (bitpos % 8);
    if w & 0b111 != 0b100 {
        return false;
    }
    let hlit = (w >> 3) & 31;
    let hdist = (w >> 8) & 31;
    if hlit > 29 || hdist > 29 {
        return false;
    }
    let hclen = ((w >> 13) & 15) as usize + 4;
    let p2 = ((bitpos + 17) / 8) as usize;
    let w2 = u64::from_le_bytes(inp[p2..p2 + 8].try_into().unwrap()) >> ((bitpos + 17) % 8);
    let mut count = [0u32; 8];
    for i in 0..hclen {
        count[((w2 >> (3 * i)) & 7) as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0
}

pub fn find_block(dec: &mut Decoder, inp: &[u8], from: u64, to: u64) -> Option<u64> {
    let mut b = from;
    while b < to {
        if precheck(inp, b) && dec.header_ok(inp, b) {
            return Some(b);
        }
        b += 1;
    }
    None
}

pub fn find_chunks(inp: &[u8], body: usize, body_end: usize, chunk_bytes: usize) -> Vec<u64> {
    let n0 = ((body_end - body) + chunk_bytes - 1) / chunk_bytes;
    let mut dec = Decoder::default();
    let mut s = vec![body as u64 * 8];
    for k in 1..n0 {
        let from = (body + k * chunk_bytes) as u64 * 8;
        let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
        if let Some(bp) = find_block(&mut dec, inp, from, to) {
            s.push(bp);
        }
    }
    s.push(u64::MAX);
    s
}
