//! Block start finder (safe Rust, bounds-checked on short inputs).

use crate::m3a::fast::Decoder;

pub const IN_PAD: usize = 16;

/// Pad compressed bytes with trailing zero bytes so fast 64-bit refills stay in bounds.
pub fn pad_input(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(bytes.len() + IN_PAD);
    v.extend_from_slice(bytes);
    v.resize(bytes.len() + IN_PAD, 0);
    v
}

/// Cheap prefilter at a bit position: BFINAL=0, BTYPE=2, HLIT <= 29, HDIST <= 29, and the
/// precode lengths form a complete code. Reads 64 bits from `inp` at `bitpos`.
#[inline(always)]
pub fn precheck(inp: &[u8], bitpos: u64) -> bool {
    let p = (bitpos / 8) as usize;
    if p + 8 > inp.len() {
        return false;
    }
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
    if p2 + 8 > inp.len() {
        return false;
    }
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

/// First bit position in `[from, to)` passing both `precheck` and full `header_ok`.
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

/// Find chunk start bit positions in parallel for a single DEFLATE body `[body, body_end)`.
/// Always starts with `body * 8` and ends with sentinel `u64::MAX`.
pub fn find_chunks_parallel(
    inp: &[u8],
    body: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
) -> Vec<u64> {
    if body_end <= body || chunk_bytes == 0 {
        return vec![body as u64 * 8, u64::MAX];
    }
    let n0 = ((body_end - body) + chunk_bytes - 1) / chunk_bytes;
    if n0 <= 1 {
        return vec![body as u64 * 8, u64::MAX];
    }
    if threads <= 1 {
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
        return s;
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut found: Vec<Option<u64>> = vec![None; n0];
    found[0] = Some(body as u64 * 8);
    let slots: Vec<std::sync::Mutex<&mut Option<u64>>> =
        found.iter_mut().map(std::sync::Mutex::new).collect();
    let next = AtomicUsize::new(1);
    std::thread::scope(|sc| {
        for _ in 0..threads.min(n0 - 1) {
            sc.spawn(|| {
                let mut dec = Decoder::default();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n0 {
                        break;
                    }
                    let from = (body + k * chunk_bytes) as u64 * 8;
                    let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
                    **slots[k].lock().unwrap() = find_block(&mut dec, inp, from, to);
                }
            });
        }
    });
    drop(slots);
    let mut s: Vec<u64> = found.into_iter().flatten().collect();
    s.push(u64::MAX);
    s
}
