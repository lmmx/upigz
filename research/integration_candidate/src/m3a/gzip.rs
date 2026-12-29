//! Strict RFC 1952 gzip header and trailer parsing (including FHCRC CRC-16 verification).

use crate::m3a::fast::Err;

/// Parse a gzip header starting at `at` inside `f` (unpadded raw slice up to `data_len`).
/// Verifies magic, CM=8, reserved flag bits, FEXTRA/FNAME/FCOMMENT bounds, and FHCRC CRC-16.
pub fn parse_header(f: &[u8], at: usize) -> Result<usize, Err> {
    if at + 10 > f.len() {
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
        if p + 2 > f.len() {
            return Err("truncated FEXTRA length");
        }
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2;
        if p + xlen > f.len() {
            return Err("truncated FEXTRA payload");
        }
        p += xlen;
    }
    if flg & 8 != 0 {
        while p < f.len() && f[p] != 0 {
            p += 1;
        }
        if p >= f.len() {
            return Err("unterminated FNAME");
        }
        p += 1;
    }
    if flg & 16 != 0 {
        while p < f.len() && f[p] != 0 {
            p += 1;
        }
        if p >= f.len() {
            return Err("unterminated FCOMMENT");
        }
        p += 1;
    }
    if flg & 2 != 0 {
        if p + 2 > f.len() {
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

/// Verify the 8-byte RFC 1952 trailer immediately following a member's DEFLATE body at `end`.
/// Returns the byte offset right after the trailer (`end + 8`).
pub fn verify_trailer(f: &[u8], end: usize, got_crc: u32, got_isize: u32) -> Result<usize, Err> {
    if end + 8 > f.len() {
        return Err("truncated gzip trailer");
    }
    let want_crc = u32::from_le_bytes(f[end..end + 4].try_into().unwrap());
    let want_isize = u32::from_le_bytes(f[end + 4..end + 8].try_into().unwrap());
    if got_crc != want_crc {
        return Err("CRC-32 mismatch");
    }
    if got_isize != want_isize {
        return Err("ISIZE mismatch");
    }
    Ok(end + 8)
}
