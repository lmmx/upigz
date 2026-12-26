//! Control wrappers around `ca4c8a7`'s unmodified `upigz_integration_candidate::fast_bce::Decoder`,
//! plus parameterized `safe_v2` gzip member wrappers (fresh prealloc & L2-resident ring stream).

use crate::safe_v2;
use crc32fast::Hasher;
use std::io::Write;
use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub fn pad_input(inp: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(inp.len() + IN_PAD);
    v.extend_from_slice(inp);
    v.resize(inp.len() + IN_PAD, 0);
    v
}

/// Exact `ca4c8a7` `fast_bce::Decoder::run::<u8>` + 64 KiB stripe CRC-32 (includes `Vec::resize` zeroing).
pub fn decode_fast_bce_ctrl_as_shipped(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, u32), &'static str> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let mut dec = fast_bce::Decoder::default();
    let mut out = Vec::new();
    let mut off = 0usize;
    let mut last_crc = 0u32;
    while off < data_len {
        let body = parse_header(&padded[..data_len], off)?;
        let o0 = out.len();
        let o = dec.run::<u8>(padded, body as u64 * 8, &mut out, o0, (data_len as u64) * 8)?;
        if !o.finished {
            return Err("truncated deflate stream");
        }
        out.truncate(o.o);
        let member_bytes = &out[o0..o.o];
        let mut h = Hasher::new();
        for chunk in member_bytes.chunks(65536) {
            h.update(chunk);
        }
        let crc = h.finalize();
        let end_byte = (o.end_bitpos / 8) as usize;
        verify_trailer(&padded[..data_len], end_byte, crc, member_bytes.len() as u32)?;
        last_crc = crc;
        off = end_byte + 8;
    }
    Ok((out, last_crc))
}

/// Exact `ca4c8a7` `fast_bce::Decoder::decode` into a caller-owned pre-sized buffer + 64 KiB stripe CRC-32.
/// Eliminates `Vec::resize` `__memset` tax so pure kernel/table/CRC costs are isolated cleanly.
pub fn decode_fast_bce_ctrl_prealloc(
    padded: &[u8],
    data_len: usize,
    out_buf: &mut [u8],
) -> Result<(usize, u32), &'static str> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let mut dec = fast_bce::Decoder::default();
    let mut off = 0usize;
    let mut out_off = 0usize;
    let mut last_crc = 0u32;
    while off < data_len {
        let body = parse_header(&padded[..data_len], off)?;
        let rem = out_buf.len().saturating_sub(out_off);
        let (n, end_byte) = dec.decode(padded, body, &mut out_buf[out_off..], rem)?;
        let member_bytes = &out_buf[out_off..out_off + n];
        let mut h = Hasher::new();
        for chunk in member_bytes.chunks(65536) {
            h.update(chunk);
        }
        let crc = h.finalize();
        verify_trailer(&padded[..data_len], end_byte, crc, n as u32)?;
        last_crc = crc;
        out_off += n;
        off = end_byte + 8;
    }
    Ok((out_off, last_crc))
}

/// Decode all gzip members using parameterized `safe_v2::Decoder<L1, L2, L3>` into a pre-sized buffer.
pub fn decode_safe_v2_prealloc<const L1: bool, const L2: bool, const L3: bool>(
    padded: &[u8],
    data_len: usize,
    out_buf: &mut [u8],
) -> Result<(usize, u32), &'static str> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let mut dec = safe_v2::Decoder::<L1, L2, L3>::default();
    let mut off = 0usize;
    let mut out_off = 0usize;
    let mut last_crc = 0u32;
    while off < data_len {
        let body = parse_header(&padded[..data_len], off)?;
        let rem = out_buf.len().saturating_sub(out_off);
        let (n, end_byte) = dec.decode(padded, body, &mut out_buf[out_off..], rem)?;
        let member_bytes = &out_buf[out_off..out_off + n];
        let mut h = Hasher::new();
        for chunk in member_bytes.chunks(65536) {
            h.update(chunk);
        }
        let crc = h.finalize();
        verify_trailer(&padded[..data_len], end_byte, crc, n as u32)?;
        last_crc = crc;
        out_off += n;
        off = end_byte + 8;
    }
    Ok((out_off, last_crc))
}

/// Decode all gzip members into a fresh `Vec<u8>` via L2-resident ring buffer (comparing fused vs separate CRC).
pub fn decode_safe_v2_ring_stream<const L1: bool, const L2: bool, const L3: bool, W: Write>(
    padded: &[u8],
    data_len: usize,
    ring_cap: usize,
    ring_buf: &mut [u8],
    sink: &mut W,
) -> Result<(u64, u32), &'static str> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let mut dec = safe_v2::Decoder::<L1, L2, L3>::default();
    let mut off = 0usize;
    let mut total = 0u64;
    let mut last_crc = 0u32;
    while off < data_len {
        let body = parse_header(&padded[..data_len], off)?;
        let (end_byte, n, crc) =
            dec.decode_member_ring(padded, body, ring_buf, ring_cap, true, sink)?;
        verify_trailer(&padded[..data_len], end_byte, crc, n as u32)?;
        total += n;
        last_crc = crc;
        off = end_byte + 8;
    }
    Ok((total, last_crc))
}

/// Fresh-mode ring ablation: writes emitted bytes into `out` and hashes either inline (`fuse_crc = true`)
/// while hot in L2, or separately over `out` at the end of each member (`fuse_crc = false`).
pub fn decode_safe_v2_ring_fresh_crc_ablation<const L1: bool, const L2: bool, const L3: bool>(
    padded: &[u8],
    data_len: usize,
    ring_cap: usize,
    ring_buf: &mut [u8],
    fuse_crc: bool,
    out: &mut Vec<u8>,
) -> Result<u32, &'static str> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    let mut dec = safe_v2::Decoder::<L1, L2, L3>::default();
    out.clear();
    let mut off = 0usize;
    let mut last_crc = 0u32;
    while off < data_len {
        let body = parse_header(&padded[..data_len], off)?;
        let o0 = out.len();
        let (end_byte, n, fused_crc) =
            dec.decode_member_ring(padded, body, ring_buf, ring_cap, fuse_crc, out)?;
        let crc = if fuse_crc {
            fused_crc
        } else {
            let mut h = Hasher::new();
            h.update(&out[o0..]);
            h.finalize()
        };
        verify_trailer(&padded[..data_len], end_byte, crc, n as u32)?;
        last_crc = crc;
        off = end_byte + 8;
    }
    Ok(last_crc)
}
