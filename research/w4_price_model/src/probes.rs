//! Synthetic deterministic micro-probes for isolating per-component instruction and
//! cache costs under Valgrind Cachegrind. Completely stream-agnostic calibration probes.

use crate::direct_u8::{self, DirectStreamScratch};
use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
use upigz_integration_candidate::fast_bce::Decoder as BceDecoder;
use upigz_integration_candidate::lut_finder::{find_block_nibble_with_stored_fallback, global_lut16_nib};
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, RewindSize, RingLinear, TokenDecoder, TokenStream, WINDOW,
};

struct CountingSink(u64);
impl std::io::Write for CountingSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn xorshift(seed: &mut u64) -> u64 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    x
}

pub fn build_probe_gz(name: &str) -> Result<(Vec<u8>, u64), &'static str> {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    match name {
        "stored_4m" => {
            let mut raw = Vec::with_capacity(4 << 20);
            for _ in 0..(4 << 20) {
                raw.push((xorshift(&mut seed) & 0xFF) as u8);
            }
            let d = miniz_oxide::deflate::compress_to_vec(&raw, 0);
            Ok((wrap_gzip(&d, &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "lits_only_dyn_1m" => {
            // 1 MiB of high-entropy lowercase/digit chars: virtually zero matches at fixed/dyn Huffman
            let mut raw = Vec::with_capacity(1 << 20);
            for _ in 0..(1 << 20) {
                raw.push((xorshift(&mut seed) & 0xFF) as u8);
            }
            // Emit as explicit dynamic blocks of literals only (32 KiB per block)
            let mut bw = BitWriter::new();
            let total_blocks = 32usize;
            for bi in 0..total_blocks {
                let mut ops = Vec::with_capacity(32768);
                for i in 0..32768 {
                    ops.push(Op::Lit(raw[bi * 32768 + i]));
                }
                // Fixed Huffman guarantees 0 matches (all literal ops)
                bw.fixed_block(bi + 1 == total_blocks, &ops);
            }
            let d = bw.finish();
            Ok((wrap_gzip(&d, &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "match_d1_len16" => {
            let n = 100_000usize;
            let mut ops = Vec::with_capacity(n + 1);
            ops.push(Op::Lit(b'A'));
            for _ in 0..n {
                ops.push(Op::Match(16, 1));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "match_d1_len258" => {
            let n = 20_000usize;
            let mut ops = Vec::with_capacity(n + 1);
            ops.push(Op::Lit(b'B'));
            for _ in 0..n {
                ops.push(Op::Match(258, 1));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "match_d4_len64" => {
            let n = 40_000usize;
            let mut ops = Vec::with_capacity(n + 4);
            for b in b"ABCD" {
                ops.push(Op::Lit(*b));
            }
            for _ in 0..n {
                ops.push(Op::Match(64, 4));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "match_d16_len64" => {
            let n = 40_000usize;
            let mut ops = Vec::with_capacity(n + 16);
            for i in 0..16u8 {
                ops.push(Op::Lit(b'a' + i));
            }
            for _ in 0..n {
                ops.push(Op::Match(64, 16));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "match_d1000_len16" => {
            let n = 100_000usize;
            let mut ops = Vec::with_capacity(n + 1000);
            for _ in 0..1000 {
                ops.push(Op::Lit((xorshift(&mut seed) & 0xFF) as u8));
            }
            for _ in 0..n {
                ops.push(Op::Match(16, 1000));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "match_d1000_len258" => {
            let n = 20_000usize;
            let mut ops = Vec::with_capacity(n + 1000);
            for _ in 0..1000 {
                ops.push(Op::Lit((xorshift(&mut seed) & 0xFF) as u8));
            }
            for _ in 0..n {
                ops.push(Op::Match(258, 1000));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "headers_fixed_4000" => {
            let mut bw = BitWriter::new();
            let mut raw = Vec::new();
            let nb = 4000usize;
            for bi in 0..nb {
                let ops = [Op::Lit(b'x'), Op::Lit(b'y'), Op::Lit(b'z')];
                raw.extend_from_slice(b"xyz");
                bw.fixed_block(bi + 1 == nb, &ops);
            }
            Ok((wrap_gzip(&bw.finish(), &raw, &GzipOpts::default()), raw.len() as u64))
        }
        "headers_dyn_2000" => {
            let mut raw = Vec::new();
            let mut deflate = Vec::new();
            let nb = 2000usize;
            // Concatenate 2000 small dynamic-compressed payloads as separate members? No, keep 1 member via miniz_oxide flush
            // Actually use sync-flushed chunks with dynamic Huffman via small varied blocks
            let mut sample = Vec::with_capacity(512);
            for i in 0..512 {
                sample.push(b'a' + (xorshift(&mut seed) % 26) as u8);
                if i % 7 == 0 {
                    sample.push(b' ');
                }
            }
            for bi in 0..nb {
                let mut d = miniz_oxide::deflate::compress_to_vec(&sample, 6);
                // Clear BFINAL bit if not last? Better: emit multi-member gzip for clean exact dynamic headers
                raw.extend_from_slice(&sample);
                deflate.extend_from_slice(&wrap_gzip(&d, &sample, &GzipOpts::default()));
                let _ = bi;
                d.clear();
            }
            Ok((deflate, raw.len() as u64))
        }
        _ => Err("unknown probe"),
    }
}

pub fn run_probe(name: &str, mode: &str) -> Result<String, &'static str> {
    if name == "crc_only_4m" {
        if mode == "none" {
            return Ok("{\"probe\":\"crc_only_4m\",\"mode\":\"none\"}".into());
        }
        let buf = vec![0x5Au8; 4 << 20];
        let mut h = crc32fast::Hasher::new();
        h.update(&buf);
        let c = h.finalize();
        return Ok(format!("{{\"probe\":\"crc_only_4m\",\"mode\":\"{mode}\",\"crc\":{c},\"bytes\":{}}}", buf.len()));
    }
    if name == "finder_scan_1m" {
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let mut raw = vec![0u8; (1 << 20) + 64];
        for b in raw.iter_mut() {
            *b = (xorshift(&mut seed) & 0xFF) as u8;
        }
        if mode == "none" {
            return Ok("{\"probe\":\"finder_scan_1m\",\"mode\":\"none\"}".into());
        }
        let lut = global_lut16_nib();
        let mut dec = BceDecoder::default();
        let found = find_block_nibble_with_stored_fallback(lut, &mut dec, &raw, 0, ((1 << 20) * 8) as u64, 1 << 20);
        let found_json = match found {
            Some(v) => v.to_string(),
            None => "null".to_string(),
        };
        return Ok(format!("{{\"probe\":\"finder_scan_1m\",\"mode\":\"{mode}\",\"found\":{found_json},\"bytes\":{}}}", 1 << 20));
    }

    let (gz, expected) = build_probe_gz(name)?;
    let padded = pad_input(&gz);
    if mode == "none" {
        return Ok(format!("{{\"probe\":\"{name}\",\"mode\":\"none\",\"gz_bytes\":{},\"raw_bytes\":{expected}}}", gz.len()));
    }
    match mode {
        "direct_u8" => {
            let mut sc = DirectStreamScratch::default();
            let mut sink = CountingSink(0);
            let st = direct_u8::decode_stream_padded(&padded, gz.len(), &mut sink, &mut sc)?;
            assert_eq!(st.out_bytes, expected);
            Ok(format!("{{\"probe\":\"{name}\",\"mode\":\"direct_u8\",\"gz_bytes\":{},\"raw_bytes\":{},\"blocks\":{},\"crc\":{}}}", gz.len(), st.out_bytes, st.blocks, st.crc32_last))
        }
        "m3a_p1_p2" => {
            let body = upigz_integration_candidate::m3a::gzip::parse_header(&gz, 0)?;
            let mut dec = TokenDecoder::default();
            let mut ring = RingLinear::new(RewindSize::R192K);
            let mut tok = TokenStream::default();
            let mut phi = [0u16; WINDOW];
            dec.run_tokens_fused_lin_start_bce(&padded, (body as u64) * 8, u64::MAX, &mut tok, &mut ring, &mut phi)?;
            tok.finalize_cmds();
            let mut out = vec![0u8; tok.out_len];
            let win = [0u8; WINDOW];
            let crc = replay_u8_fast_bce_direct_crc_stripe(&tok, &win, 0, &mut out)?;
            assert_eq!(tok.out_len as u64, expected);
            Ok(format!("{{\"probe\":\"{name}\",\"mode\":\"m3a_p1_p2\",\"gz_bytes\":{},\"raw_bytes\":{},\"tok_bytes\":{},\"cmds\":{},\"lits\":{},\"crc\":{crc}}}", gz.len(), tok.out_len, tok.tok_bytes(), tok.cmds.len(), tok.lits.len()))
        }
        "m3a_p1" => {
            let body = upigz_integration_candidate::m3a::gzip::parse_header(&gz, 0)?;
            let mut dec = TokenDecoder::default();
            let mut ring = RingLinear::new(RewindSize::R192K);
            let mut tok = TokenStream::default();
            let mut phi = [0u16; WINDOW];
            dec.run_tokens_fused_lin_start_bce(&padded, (body as u64) * 8, u64::MAX, &mut tok, &mut ring, &mut phi)?;
            tok.finalize_cmds();
            assert_eq!(tok.out_len as u64, expected);
            Ok(format!("{{\"probe\":\"{name}\",\"mode\":\"m3a_p1\",\"gz_bytes\":{},\"raw_bytes\":{},\"tok_bytes\":{},\"cmds\":{},\"lits\":{}}}", gz.len(), tok.out_len, tok.tok_bytes(), tok.cmds.len(), tok.lits.len()))
        }
        _ => Err("unknown mode"),
    }
}
