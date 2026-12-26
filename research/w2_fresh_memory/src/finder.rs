//! Dynamic block header finder copied from `src/par.rs` (`7e092a6`).

use crate::fast::Decoder;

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
