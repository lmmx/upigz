//! Standalone `#![forbid(unsafe_code)]` RFC 1952 gzip parser & verifier with strict `data_len` bounds.
//!
//! Guarantees that trailing `IN_PAD` bytes past `data_len` are NEVER inspected during:
//! - gzip header parsing (`FEXTRA`, `FNAME`, `FCOMMENT`, `FHCRC`),
//! - DEFLATE body EOF verification (`member_end_bitpos` rounded up to byte boundary `<= data_len - 8`),
//! - 8-byte trailer CRC-32 and ISIZE mod 2^32 verification.

pub type Err = &'static str;

pub const IN_PAD: usize = 16;

/// Pad compressed bytes with `IN_PAD` trailing zero bytes for safe 64-bit word refills.
pub fn pad_input(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(bytes.len().saturating_add(IN_PAD));
    v.extend_from_slice(bytes);
    v.resize(bytes.len() + IN_PAD, 0);
    v
}

/// Parse a gzip header starting at `at` strictly within `buf[..data_len]`.
/// Rejects `data_len > buf.len()`, bad magic, `CM != 8`, reserved flags (`FLG & 0xe0`),
/// truncated optional fields, unterminated `FNAME`/`FCOMMENT`, and `FHCRC` mismatches.
/// Uses checked arithmetic throughout to prevent wraparound on malicious `XLEN`/`at`.
pub fn parse_header_bounded(buf: &[u8], at: usize, data_len: usize) -> Result<usize, Err> {
    if data_len > buf.len() {
        return Err("data_len exceeds buffer length");
    }
    let raw = &buf[..data_len];
    if raw.len().saturating_sub(at) < 10 {
        return Err("truncated gzip header");
    }
    if raw[at] != 0x1f || raw[at + 1] != 0x8b {
        return Err("bad gzip magic");
    }
    if raw[at + 2] != 8 {
        return Err("unsupported compression method");
    }
    let flg = raw[at + 3];
    if flg & 0xe0 != 0 {
        return Err("reserved gzip header flags set");
    }
    let mut p = at.checked_add(10).ok_or("header offset overflow")?;
    if flg & 4 != 0 {
        if raw.len().saturating_sub(p) < 2 {
            return Err("truncated FEXTRA length");
        }
        let xlen = u16::from_le_bytes([raw[p], raw[p + 1]]) as usize;
        p = p.checked_add(2).ok_or("FEXTRA overflow")?;
        if raw.len().saturating_sub(p) < xlen {
            return Err("truncated FEXTRA payload");
        }
        p += xlen;
    }
    if flg & 8 != 0 {
        while p < raw.len() && raw[p] != 0 {
            p += 1;
        }
        if p >= raw.len() {
            return Err("unterminated FNAME");
        }
        p += 1;
    }
    if flg & 16 != 0 {
        while p < raw.len() && raw[p] != 0 {
            p += 1;
        }
        if p >= raw.len() {
            return Err("unterminated FCOMMENT");
        }
        p += 1;
    }
    if flg & 2 != 0 {
        if raw.len().saturating_sub(p) < 2 {
            return Err("truncated FHCRC");
        }
        let want = u16::from_le_bytes([raw[p], raw[p + 1]]);
        let mut h = crc32fast::Hasher::new();
        h.update(&raw[at..p]);
        let got = (h.finalize() & 0xffff) as u16;
        if want != got {
            return Err("FHCRC mismatch");
        }
        p += 2;
    }
    Ok(p)
}

/// Fast non-CRC header structural check strictly within `buf[..data_len]`.
/// Used only by the member-boundary candidate scanner; never replaces `parse_header_bounded`
/// for validation. Returns `Some(body_offset)` if `buf[at..]` looks like a valid RFC 1952 header.
#[inline]
pub fn probe_header_bounded(buf: &[u8], at: usize, data_len: usize) -> Option<usize> {
    if data_len > buf.len() || data_len.saturating_sub(at) < 10 {
        return None;
    }
    let raw = &buf[..data_len];
    if raw[at] != 0x1f || raw[at + 1] != 0x8b || raw[at + 2] != 8 {
        return None;
    }
    let flg = raw[at + 3];
    if flg & 0xe0 != 0 {
        return None;
    }
    // RFC 1952 XFL is typically 0, 2, or 4 (don't reject others strictly in case of custom encoders,
    // wait: validating FHCRC when set eliminates virtually all false hits).
    let mut p = at.checked_add(10)?;
    if flg & 4 != 0 {
        if raw.len().saturating_sub(p) < 2 {
            return None;
        }
        let xlen = u16::from_le_bytes([raw[p], raw[p + 1]]) as usize;
        p = p.checked_add(2)?;
        if raw.len().saturating_sub(p) < xlen {
            return None;
        }
        p += xlen;
    }
    if flg & 8 != 0 {
        while p < raw.len() && raw[p] != 0 {
            p += 1;
        }
        if p >= raw.len() {
            return None;
        }
        p += 1;
    }
    if flg & 16 != 0 {
        while p < raw.len() && raw[p] != 0 {
            p += 1;
        }
        if p >= raw.len() {
            return None;
        }
        p += 1;
    }
    if flg & 2 != 0 {
        if raw.len().saturating_sub(p) < 2 {
            return None;
        }
        let want = u16::from_le_bytes([raw[p], raw[p + 1]]);
        let mut h = crc32fast::Hasher::new();
        h.update(&raw[at..p]);
        let got = (h.finalize() & 0xffff) as u16;
        if want != got {
            return None;
        }
        p += 2;
    }
    // Must leave room for at least 1 DEFLATE byte + 8-byte trailer.
    if raw.len().saturating_sub(p) < 9 {
        return None;
    }
    Some(p)
}

/// Strictly verify that a member's DEFLATE body ended within `[body_start, data_len - 8]`.
/// Rounds `end_bitpos` up to the next byte boundary so a partially consumed byte inside the
/// trailer or `IN_PAD` is always rejected.
#[inline]
pub fn verify_deflate_end_bounded(
    end_bitpos: u64,
    body_start: usize,
    data_len: usize,
) -> Result<usize, Err> {
    let body_end = data_len
        .checked_sub(8)
        .ok_or("truncated gzip trailer")?;
    if body_start > body_end {
        return Err("truncated gzip trailer");
    }
    let min_bit = (body_start as u64)
        .checked_mul(8)
        .ok_or("bitpos overflow")?;
    if end_bitpos < min_bit {
        return Err("deflate body ended before start");
    }
    let end_byte = end_bitpos
        .checked_add(7)
        .ok_or("bitpos overflow")?
        / 8;
    let end_byte = usize::try_from(end_byte).map_err(|_| "end byte overflow")?;
    if end_byte > body_end {
        return Err("deflate body overran data_len");
    }
    Ok(end_byte)
}

/// Strictly verify the 8-byte RFC 1952 trailer at `end_byte` within `buf[..data_len]`.
/// Refuses to inspect any byte at or past `data_len` (never reads `IN_PAD` zero padding).
/// Returns the byte offset immediately after the trailer (`end_byte + 8`).
#[inline]
pub fn verify_trailer_bounded(
    buf: &[u8],
    end_byte: usize,
    data_len: usize,
    got_crc: u32,
    got_isize: u32,
) -> Result<usize, Err> {
    if data_len > buf.len() {
        return Err("data_len exceeds buffer length");
    }
    let raw = &buf[..data_len];
    let after = end_byte
        .checked_add(8)
        .ok_or("truncated gzip trailer")?;
    if after > raw.len() {
        return Err("truncated gzip trailer");
    }
    let want_crc = u32::from_le_bytes(raw[end_byte..end_byte + 4].try_into().unwrap());
    let want_isize = u32::from_le_bytes(raw[end_byte + 4..end_byte + 8].try_into().unwrap());
    if got_crc != want_crc {
        return Err("CRC-32 mismatch");
    }
    if got_isize != want_isize {
        return Err("ISIZE mismatch");
    }
    Ok(after)
}
