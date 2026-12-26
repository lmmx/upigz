#![forbid(unsafe_code)]
//! Exact safe baseline (`fast_bce + stripe_crc`, 1T) wrapper matching ca4c8a7.
//!
//! Uses `upigz_integration_candidate::fast_bce::Decoder` directly for decode,
//! plus `m3a::gzip` strict RFC 1952 header/trailer checks and `crc32fast` CRC-32.

use upigz_integration_candidate::fast_bce::{Decoder, OUT_MARGIN};
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub fn decode_fast_bce_crc_1t(padded: &[u8], data_len: usize, out: &mut Vec<u8>) -> Result<(usize, u32), &'static str> {
    out.clear();
    let mut dec = Decoder::default();
    let mut pos = 0usize;
    let mut last_crc = 0u32;
    let mut total = 0usize;
    while pos < data_len {
        let hdr_end = parse_header(padded, pos)?;
        // Reserve dynamically or grow in chunks using fast_bce::run or decode.
        // Here decode directly into `out` via `run::<u8>` (exact single-pass fast_bce + OUT_MARGIN).
        let member_start = total;
        let out_res = dec.run::<u8>(padded, (hdr_end as u64) * 8, out, total, (data_len as u64) * 8)?;
        if !out_res.finished {
            return Err("truncated member");
        }
        let member_end = out_res.o;
        let member_len = member_end - member_start;
        let crc = crc32fast::hash(&out[member_start..member_end]);
        last_crc = crc;
        let end_byte = (out_res.end_bitpos / 8) as usize;
        pos = verify_trailer(padded, end_byte, crc, member_len as u32)?;
        total = member_end;
    }
    out.truncate(total);
    let _ = OUT_MARGIN;
    Ok((total, last_crc))
}

/// Same baseline using exact known output capacity (no vector doubling, isolates core loop + CRC).
pub fn decode_fast_bce_crc_prealloc_1t(
    padded: &[u8],
    data_len: usize,
    out: &mut [u8],
) -> Result<(usize, u32), &'static str> {
    if data_len == 0 {
        return Err("empty gzip stream");
    }
    let mut dec = Decoder::default();
    let mut pos = 0usize;
    let mut last_crc = 0u32;
    let mut total = 0usize;
    let limit = out.len().saturating_sub(OUT_MARGIN + 16);
    while pos < data_len {
        let hdr_end = parse_header(&padded[..data_len], pos)?;
        let (n, end_pos) = dec.decode(padded, hdr_end, &mut out[total..], limit.saturating_sub(total))?;
        if end_pos + 8 > data_len {
            return Err("truncated trailer");
        }
        let crc = crc32fast::hash(&out[total..total + n]);
        last_crc = crc;
        pos = verify_trailer(&padded[..data_len], end_pos, crc, n as u32)?;
        total += n;
    }
    Ok((total, last_crc))
}
