#![forbid(unsafe_code)]
//! Wave 6 Unified Dual-IR Safe-Rust Parallel DEFLATE Decoder (`upigz_w6_candidate`).
//!
//! Composes the two adversarial-audit survivors:
//! 1. Hardened In-Band Byte-Palette (`PALETTE-SLAB` + `clean_slice` + reversible `PAL_COLL = 1<<12`
//!    + strictly single-pass `16 KiB` L1-hot `arb_cmp{4,8,16}` / `lut256` + zero-`memset` pool)
//! 2. `SF-TOK` (11-register Ring-Free L1-Slab Token IR + `DirectC0-in-out`, zero `F9` double-write)

pub mod adv_shims;
pub mod base;
pub mod w6;

use std::io::Write;

pub use crate::base::Err;
pub use crate::w6::pipeline::{
    decode_fresh_padded_w6, decode_fresh_w6, decode_stream_padded_w6, decode_stream_w6,
    decode_stream_w6_with_scratch, W6Mode, W6Stats, W6StreamScratch,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// Unified Wave 6 candidate (default):
    /// `stream`: `DirectC0` + Hardened `Palette-Direct` (`BridgePhi`) + `SF-TOK` (`RingFreeTok`)
    /// `fresh`:  `DirectC0-in-out` + `SF-TOK` (zero `F9` double-write)
    W6Candidate,
    /// Ablation: Hardened `Palette-Direct` on ALL speculative chunks (`stream`) / `BridgePhi` (`fresh`)
    W6PaletteOnly,
    /// Ablation: Pure `SF-TOK` (no `Palette-Direct`) in both `stream` and `fresh`
    W6SfTokOnly,
    /// Single-thread `direct_1t` control arm (`192 KiB` L4 ring)
    Direct1t,
}

impl Arm {
    pub fn parse(s: &str) -> Result<Self, Err> {
        match s {
            "w6_candidate" | "w6" | "unified" => Ok(Arm::W6Candidate),
            "w6_palette" | "palette" => Ok(Arm::W6PaletteOnly),
            "w6_sftok" | "sftok" => Ok(Arm::W6SfTokOnly),
            "direct_1t" => Ok(Arm::Direct1t),
            _ => Err("unknown arm (expected w6_candidate|w6_palette|w6_sftok|direct_1t)"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Arm::W6Candidate => "w6_candidate",
            Arm::W6PaletteOnly => "w6_palette",
            Arm::W6SfTokOnly => "w6_sftok",
            Arm::Direct1t => "direct_1t",
        }
    }

    pub fn w6_mode(self) -> W6Mode {
        match self {
            Arm::W6Candidate => W6Mode::Unified,
            Arm::W6PaletteOnly => W6Mode::PaletteOnly,
            Arm::W6SfTokOnly => W6Mode::SfTokOnly,
            Arm::Direct1t => W6Mode::Unified,
        }
    }
}

pub fn decode_stream_padded_arm<W: Write + Send>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    scratch: &mut W6StreamScratch,
    writer: &mut W,
) -> Result<W6Stats, Err> {
    if arm == Arm::Direct1t {
        let (out_b, members, crc) = crate::base::direct_1t::decode_stream_l4_ring_stats::<true, _>(
            padded,
            data_len,
            crate::base::direct_1t::L4_RING_192K,
            writer,
        )?;
        return Ok(W6Stats {
            members,
            chunks_found: members,
            chunks_kept: members,
            direct_c0_chunks: members,
            out_bytes: out_b,
            crc32_last: crc,
            ..Default::default()
        });
    }
    decode_stream_padded_w6(padded, data_len, chunk_bytes, threads, arm.w6_mode(), scratch, writer)
}

pub fn decode_fresh_padded_arm(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
) -> Result<(Vec<u8>, W6Stats), Err> {
    if arm == Arm::Direct1t {
        let (out, members, crc) =
            crate::base::direct_1t::decode_fresh_prealloc_stats::<true>(padded, data_len)?;
        let out_b = out.len() as u64;
        return Ok((
            out,
            W6Stats {
                members,
                chunks_found: members,
                chunks_kept: members,
                direct_c0_chunks: members,
                out_bytes: out_b,
                crc32_last: crc,
                ..Default::default()
            },
        ));
    }
    decode_fresh_padded_w6(padded, data_len, chunk_bytes, threads, arm.w6_mode())
}

pub fn decode_stream_arm<W: Write + Send>(
    arm: Arm,
    data: &[u8],
    chunk_bytes: usize,
    threads: usize,
    scratch: &mut W6StreamScratch,
    writer: &mut W,
) -> Result<W6Stats, Err> {
    let padded = crate::base::pad_input(data);
    decode_stream_padded_arm(arm, &padded, data.len(), chunk_bytes, threads, scratch, writer)
}

pub fn decode_fresh_arm(
    arm: Arm,
    data: &[u8],
    chunk_bytes: usize,
    threads: usize,
) -> Result<(Vec<u8>, W6Stats), Err> {
    let padded = crate::base::pad_input(data);
    decode_fresh_padded_arm(arm, &padded, data.len(), chunk_bytes, threads)
}

#[cfg(test)]
mod tests {
    use crate::base::adversarial_suite::{run_all, Outcome};

    #[test]
    fn adversarial_suite_all_545_zero_gaps() {
        let results = run_all();
        let mut pass = 0usize;
        let mut fail = 0usize;
        let mut panic_cnt = 0usize;
        let mut gap = 0usize;
        for r in &results {
            match r.outcome {
                Outcome::Pass => pass += 1,
                Outcome::Fail => {
                    fail += 1;
                    eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
                }
                Outcome::Panic => {
                    panic_cnt += 1;
                    eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
                }
                Outcome::KnownGap => {
                    gap += 1;
                    eprintln!("GAP [{}] {}: {}", r.category, r.id, r.detail);
                }
            }
        }
        eprintln!(
            "W6_ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
            results.len(),
            pass,
            fail,
            panic_cnt,
            gap
        );
        assert_eq!(results.len(), 545);
        assert_eq!((fail, panic_cnt, gap), (0, 0, 0));
    }
}
