//! Control wrapper around `ca4c8a7`'s unmodified `upigz_integration_candidate::fast_bce::Decoder`.

use crc32fast::Hasher;
use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub fn pad_input(inp: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(inp.len() + IN_PAD);
    v.extend_from_slice(inp);
    v.resize(inp.len() + IN_PAD, 0);
    v
}

/// Exact `ca4c8a7` `fast_bce::Decoder::run::<u8>` + post-member CRC-32 (fresh output).
pub fn decode_fast_bce_ctrl_fresh(padded: &[u8], data_len: usize) -> Result<(Vec<u8>, u32), &'static str> {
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
        // 64 KiB stripe CRC to match baseline accounting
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
