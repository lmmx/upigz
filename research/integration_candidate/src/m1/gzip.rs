//! Hardened RFC 1952 gzip header/trailer parser and dynamic-block finder.
//!
//! Zero `unsafe`. Verifies `FHCRC` CRC-16, bounds-checks all optional fields
//! (`FEXTRA`, `FNAME`, `FCOMMENT`, `FHCRC`), and rejects reserved flags / bad magic / CM.

use crate::m1::fast::{Decoder, Err};

pub const IN_PAD: usize = 16;

/// Pad compressed bytes with trailing zeros so 64-bit word refills stay in bounds.
pub fn pad_input(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(bytes.len() + IN_PAD);
    v.extend_from_slice(bytes);
    v.resize(bytes.len() + IN_PAD, 0);
    v
}

/// Bounds-checked gzip header parser starting at `at`, verifying `FHCRC` CRC-16 if `FLG & 2`.
/// Returns byte offset of the start of the DEFLATE body.
pub fn parse_gzip_header(f: &[u8], at: usize) -> Result<usize, Err> {
    if f.len().saturating_sub(at) < 10 {
        return Err("truncated gzip header");
    }
    if f[at] != 0x1f || f[at + 1] != 0x8b {
        return Err("bad gzip magic");
    }
    if f[at + 2] != 8 {
        return Err("unsupported compression method");
    }
    let flg = f[at + 3];
    if flg & 0xe0 != 0 {
        return Err("reserved gzip header flags set");
    }
    let mut p = at + 10;
    if flg & 4 != 0 {
        if f.len().saturating_sub(p) < 2 {
            return Err("truncated FEXTRA length");
        }
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2;
        if f.len().saturating_sub(p) < xlen {
            return Err("truncated FEXTRA payload");
        }
        p += xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            while p < f.len() && f[p] != 0 {
                p += 1;
            }
            if p >= f.len() {
                return Err("unterminated gzip header string");
            }
            p += 1;
        }
    }
    if flg & 2 != 0 {
        if f.len().saturating_sub(p) < 2 {
            return Err("truncated FHCRC");
        }
        let want = u16::from_le_bytes([f[p], f[p + 1]]);
        let mut h = crc32fast::Hasher::new();
        h.update(&f[at..p]);
        let got = (h.finalize() & 0xffff) as u16;
        if want != got {
            return Err("FHCRC mismatch");
        }
        p += 2;
    }
    Ok(p)
}

/// Bounds-checked gzip trailer parser starting at `at`.
/// Returns `(crc32, isize_u32, end_offset)`.
pub fn parse_gzip_trailer(f: &[u8], at: usize) -> Result<(u32, u32, usize), Err> {
    if f.len().saturating_sub(at) < 8 {
        return Err("truncated gzip trailer");
    }
    let crc = u32::from_le_bytes([f[at], f[at + 1], f[at + 2], f[at + 3]]);
    let isize = u32::from_le_bytes([f[at + 4], f[at + 5], f[at + 6], f[at + 7]]);
    Ok((crc, isize, at + 8))
}

#[inline(always)]
fn precheck(inp: &[u8], bitpos: u64) -> bool {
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

/// First bit position in `[from, to)` that passes the dynamic-header precheck and strict parse.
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

/// Discover candidate chunk starts across `[body, body_end)` in parallel.
pub fn find_chunks(
    inp: &[u8],
    body: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
) -> Vec<u64> {
    let body_len = body_end.saturating_sub(body);
    if chunk_bytes == 0 || body_len <= chunk_bytes {
        return vec![body as u64 * 8, u64::MAX];
    }
    let n0 = (body_len + chunk_bytes - 1) / chunk_bytes;
    let mut starts: Vec<Option<u64>> = vec![None; n0];
    starts[0] = Some(body as u64 * 8);
    if threads <= 1 || n0 <= 2 {
        let mut dec = Decoder::default();
        for k in 1..n0 {
            let from = (body + k * chunk_bytes) as u64 * 8;
            let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
            starts[k] = find_block(&mut dec, inp, from, to);
        }
    } else {
        let next = std::sync::atomic::AtomicUsize::new(1);
        let slots: Vec<std::sync::Mutex<&mut Option<u64>>> =
            starts.iter_mut().map(std::sync::Mutex::new).collect();
        std::thread::scope(|sc| {
            for _ in 0..threads.min(n0 - 1) {
                sc.spawn(|| {
                    let mut dec = Decoder::default();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    }
    let mut s: Vec<u64> = starts.into_iter().flatten().collect();
    s.push(u64::MAX);
    s
}
