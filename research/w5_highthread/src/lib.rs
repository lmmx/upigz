#![forbid(unsafe_code)]

//! Wave 5 High-Thread Composition:
//! `M3a-lin (R192K)` + `6A Direct-After-Death` + `L2` two-tier copy
//! + inline `build_opt` + 3-step-preserving `L983` refill cleanup
//! + 8-byte zero-padded `TokenStream.lits` fix (`lp <= lits_len`)
//! + strict `data_len` trailer guard + strict `t`-thread `pipelined_t` scheduler
//! + optional `+direct_c0` inside shared `Condvar`.

pub mod controls;
pub mod fast_tables;
pub mod l2_copy;
pub mod pipeline;
pub mod sha256;
pub mod tokens;

use std::io::Write;

use controls::{
    decode_ctrl_fresh, decode_ctrl_stream_pipelined, M0BranchlessArm, M1LinArm, W3RefArm,
};
use fast_tables::Err;
use pipeline::{
    decode_fresh_w5, decode_stream_barrier_w5, decode_stream_pipelined_w5, RunStats, W5StreamScratch,
};
use tokens::RewindSize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// W3 semantics (no 6A, no L2, no L983 fix, no pad fix, no direct_c0) under matched scheduler.
    M3aW3Matched,
    /// +L2 alone (with shared hygiene: inline build_opt, L983 fix, padded lits).
    M3aPlusL2,
    /// +6A alone (with shared hygiene: inline build_opt, L983 fix, padded lits).
    M3aPlus6a,
    /// +L2 + 6A joined (factorial cell for interaction residual).
    M3aL26a,
    /// +L2 + 6A + direct_c0 inside shared Condvar.
    M3aL26aC0,
    /// Exact reference calling `upigz_integration_candidate::m3a` directly under matched scheduler.
    W3ExactRef,
    /// Matched `m1_lin` control.
    M1LinMatched,
    /// Matched `m0_branchless` control.
    M0BranchlessMatched,
    /// Pure `+L2` (`L983_FIX=false`, `PAD_LITS=true`) for confound-free factorial.
    M3aPlusL2NoL983,
    /// Pure `+6A` (`L983_FIX=false`, `PAD_LITS=true`) for confound-free factorial.
    M3aPlus6aNoL983,
    /// Pure `+L2 + 6A` (`L983_FIX=false`, `PAD_LITS=true`) for confound-free factorial.
    M3aL26aNoL983,
}

impl Arm {
    pub fn name(self) -> &'static str {
        match self {
            Arm::M3aW3Matched => "m3a_w3_matched",
            Arm::M3aPlusL2 => "m3a_plus_l2",
            Arm::M3aPlus6a => "m3a_plus_6a",
            Arm::M3aL26a => "m3a_l2_6a",
            Arm::M3aL26aC0 => "m3a_l2_6a_c0",
            Arm::W3ExactRef => "w3_exact_ref",
            Arm::M1LinMatched => "m1_lin_matched",
            Arm::M0BranchlessMatched => "m0_branchless_matched",
            Arm::M3aPlusL2NoL983 => "m3a_plus_l2_nol983",
            Arm::M3aPlus6aNoL983 => "m3a_plus_6a_nol983",
            Arm::M3aL26aNoL983 => "m3a_l2_6a_nol983",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "m3a_w3_matched" => Some(Arm::M3aW3Matched),
            "m3a_plus_l2" => Some(Arm::M3aPlusL2),
            "m3a_plus_6a" => Some(Arm::M3aPlus6a),
            "m3a_l2_6a" => Some(Arm::M3aL26a),
            "m3a_l2_6a_c0" => Some(Arm::M3aL26aC0),
            "w3_exact_ref" => Some(Arm::W3ExactRef),
            "m1_lin_matched" => Some(Arm::M1LinMatched),
            "m0_branchless_matched" => Some(Arm::M0BranchlessMatched),
            "m3a_plus_l2_nol983" => Some(Arm::M3aPlusL2NoL983),
            "m3a_plus_6a_nol983" => Some(Arm::M3aPlus6aNoL983),
            "m3a_l2_6a_nol983" => Some(Arm::M3aL26aNoL983),
            _ => None,
        }
    }
}

pub fn decode_stream_arm(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    barrier: bool,
    sink: impl Write,
    scratch: &mut W5StreamScratch,
) -> Result<RunStats, Err> {
    let rw = RewindSize::R192K;
    match (arm, barrier) {
        (Arm::M3aW3Matched, false) => decode_stream_pipelined_w5::<false, false, false, false, false>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aW3Matched, true) => decode_stream_barrier_w5::<false, false, false, false, false>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlusL2, false) => decode_stream_pipelined_w5::<false, true, true, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlusL2, true) => decode_stream_barrier_w5::<false, true, true, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlus6a, false) => decode_stream_pipelined_w5::<true, false, true, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlus6a, true) => decode_stream_barrier_w5::<true, false, true, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aL26a, false) => decode_stream_pipelined_w5::<true, true, true, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aL26a, true) => decode_stream_barrier_w5::<true, true, true, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aL26aC0, false) => decode_stream_pipelined_w5::<true, true, true, true, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aL26aC0, true) => decode_stream_barrier_w5::<true, true, true, true, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::W3ExactRef, _) => {
            decode_ctrl_stream_pipelined::<W3RefArm>(padded, data_len, threads, chunk_bytes, cap, sink)
        }
        (Arm::M1LinMatched, _) => {
            decode_ctrl_stream_pipelined::<M1LinArm>(padded, data_len, threads, chunk_bytes, cap, sink)
        }
        (Arm::M0BranchlessMatched, _) => decode_ctrl_stream_pipelined::<M0BranchlessArm>(
            padded, data_len, threads, chunk_bytes, cap, sink,
        ),
        (Arm::M3aPlusL2NoL983, false) => decode_stream_pipelined_w5::<false, true, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlusL2NoL983, true) => decode_stream_barrier_w5::<false, true, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlus6aNoL983, false) => decode_stream_pipelined_w5::<true, false, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aPlus6aNoL983, true) => decode_stream_barrier_w5::<true, false, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aL26aNoL983, false) => decode_stream_pipelined_w5::<true, true, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
        (Arm::M3aL26aNoL983, true) => decode_stream_barrier_w5::<true, true, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, rw, sink, scratch,
        ),
    }
}

pub fn decode_fresh_arm(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    let rw = RewindSize::R192K;
    match arm {
        Arm::M3aW3Matched => {
            decode_fresh_w5::<false, false, false, false, false>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::M3aPlusL2 => {
            decode_fresh_w5::<false, true, true, false, true>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::M3aPlus6a => {
            decode_fresh_w5::<true, false, true, false, true>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::M3aL26a => {
            decode_fresh_w5::<true, true, true, false, true>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::M3aL26aC0 => {
            decode_fresh_w5::<true, true, true, true, true>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::W3ExactRef => decode_ctrl_fresh::<W3RefArm>(padded, data_len, threads, chunk_bytes),
        Arm::M1LinMatched => decode_ctrl_fresh::<M1LinArm>(padded, data_len, threads, chunk_bytes),
        Arm::M0BranchlessMatched => {
            decode_ctrl_fresh::<M0BranchlessArm>(padded, data_len, threads, chunk_bytes)
        }
        Arm::M3aPlusL2NoL983 => {
            decode_fresh_w5::<false, true, false, false, true>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::M3aPlus6aNoL983 => {
            decode_fresh_w5::<true, false, false, false, true>(padded, data_len, threads, chunk_bytes, rw)
        }
        Arm::M3aL26aNoL983 => {
            decode_fresh_w5::<true, true, false, false, true>(padded, data_len, threads, chunk_bytes, rw)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
    use upigz_integration_candidate::m3a::finder::pad_input;

    fn make_gzip(raw: &[u8], level: u8) -> Vec<u8> {
        let d = miniz_oxide::deflate::compress_to_vec(raw, level);
        wrap_gzip(&d, raw, &GzipOpts::default())
    }

    #[test]
    fn stored_block_extinction_boundaries_32767_32768_32769() {
        let mut seed = 0xDEAD_BEEF_CAFE_BABEu64;
        for &len in &[32767usize, 32768, 32769] {
            let mut raw = vec![0u8; len];
            for b in &mut raw {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                *b = (seed & 0xFF) as u8;
            }
            // Stored block followed by dynamic block referencing back into the stored block!
            let mut tail_ops = Vec::new();
            tail_ops.push(Op::Lit(b'X'));
            tail_ops.push(Op::Match(64, 32768.min(len)));
            tail_ops.push(Op::Match(32, 16));
            tail_ops.push(Op::Match(128, 3));
            let tail_raw = apply_ops(&raw, &tail_ops).unwrap();

            let mut bw = BitWriter::new();
            bw.stored_block(false, &raw);
            bw.fixed_block(true, &tail_ops);
            let deflate = bw.finish();

            let mut full_raw = raw.clone();
            full_raw.extend_from_slice(&tail_raw);
            let gz = wrap_gzip(&deflate, &full_raw, &GzipOpts::default());
            let padded = pad_input(&gz);

            for arm in [Arm::M3aW3Matched, Arm::M3aPlusL2, Arm::M3aPlus6a, Arm::M3aL26a, Arm::M3aL26aC0] {
                for &t in &[1usize, 2, 4] {
                    let (out, _) = decode_fresh_arm(arm, &padded, gz.len(), t, 8192).unwrap();
                    assert_eq!(out, full_raw, "fresh mismatch len={len} arm={} t={t}", arm.name());
                    let mut sout = Vec::new();
                    let st = decode_stream_arm(
                        arm,
                        &padded,
                        gz.len(),
                        t,
                        8192,
                        t + 2,
                        false,
                        &mut sout,
                        &mut W5StreamScratch::default(),
                    )
                    .unwrap();
                    assert_eq!(sout, full_raw, "stream mismatch len={len} arm={} t={t}", arm.name());
                    if len >= 32768 && matches!(arm, Arm::M3aPlus6a | Arm::M3aL26a | Arm::M3aL26aC0) {
                        assert!(st.extinct_chunks >= 1, "expected extinction for len={len} arm={}", arm.name());
                    }
                }
            }
        }
    }

    #[test]
    fn fp_after_extinction_chaining_exact() {
        // Multi-block stream where a chunk continues past a forced boundary after extinction!
        let mut raw = Vec::with_capacity(600_000);
        for i in 0..600_000usize {
            raw.push(((i * 31 + (i >> 8) * 17) & 0x7F) as u8);
        }
        let mut bw = BitWriter::new();
        let stored_len = 40_000;
        bw.stored_block(false, &raw[..stored_len]);
        // Append several fixed blocks so `stop_bp` lands mid-stream after extinction.
        let mut pos = stored_len;
        while pos < raw.len() {
            let end = (pos + 20_000).min(raw.len());
            let mut ops = Vec::new();
            for &b in &raw[pos..end] {
                ops.push(Op::Lit(b));
            }
            bw.fixed_block(end == raw.len(), &ops);
            pos = end;
        }
        let deflate = bw.finish();
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);

        for arm in [Arm::M3aPlus6a, Arm::M3aL26a, Arm::M3aL26aC0] {
            for &barrier in &[false, true] {
                let mut sout = Vec::new();
                decode_stream_arm(
                    arm,
                    &padded,
                    gz.len(),
                    4,
                    4096,
                    6,
                    barrier,
                    &mut sout,
                    &mut W5StreamScratch::default(),
                )
                .unwrap();
                assert_eq!(sout, raw, "arm={} barrier={barrier}", arm.name());
            }
            let (fout, _) = decode_fresh_arm(arm, &padded, gz.len(), 4, 4096).unwrap();
            assert_eq!(fout, raw, "fresh arm={}", arm.name());
        }
    }

    #[test]
    fn literal_depleted_matches_and_pad_lits_exact() {
        // Trigger `lp == lits_len` inside Pass-2 AVX2 fast loop (`match_d1_len258`, `d4_len64`, `d16_len64`).
        for &(dist, len) in &[(1usize, 258usize), (4, 64), (16, 64), (32, 258), (2, 199)] {
            let mut ops = Vec::new();
            for b in 0..dist {
                ops.push(Op::Lit(b'A' + (b as u8 % 26)));
            }
            for _ in 0..2000 {
                ops.push(Op::Match(len, dist));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            let d = bw.finish();
            let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
            let padded = pad_input(&gz);

            for arm in [Arm::M3aW3Matched, Arm::M3aPlusL2, Arm::M3aPlus6a, Arm::M3aL26a, Arm::M3aL26aC0] {
                let (fout, _) = decode_fresh_arm(arm, &padded, gz.len(), 2, 1024).unwrap();
                assert_eq!(fout, raw, "dist={dist} len={len} arm={}", arm.name());
                let mut sout = Vec::new();
                decode_stream_arm(
                    arm,
                    &padded,
                    gz.len(),
                    2,
                    1024,
                    4,
                    false,
                    &mut sout,
                    &mut W5StreamScratch::default(),
                )
                .unwrap();
                assert_eq!(sout, raw, "stream dist={dist} len={len} arm={}", arm.name());
            }
        }
    }

    #[test]
    fn strict_rfc1952_trailer_and_truncation_parity() {
        let payload = b"RFC 1952 strict data_len trailer guard check!".repeat(200);
        let opts = GzipOpts {
            fextra: Some(b"W5"),
            fname: Some(b"guard.bin"),
            fcomment: Some(b"strict trailer"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let d = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let gz = wrap_gzip(&d, &payload, &opts);
        let padded = pad_input(&gz);
        let hdr_end = upigz_integration_candidate::m3a::gzip::parse_header(&gz, 0).unwrap();

        for arm in [Arm::M3aW3Matched, Arm::M3aPlusL2, Arm::M3aPlus6a, Arm::M3aL26a, Arm::M3aL26aC0] {
            let (out, _) = decode_fresh_arm(arm, &padded, gz.len(), 2, 256).unwrap();
            assert_eq!(out, payload);

            // Truncate at every critical boundary including `gz.len() - 1`!
            for cut in [0usize, 1, 9, hdr_end - 1, hdr_end + 1, gz.len() - 9, gz.len() - 4, gz.len() - 1] {
                let tp = pad_input(&gz[..cut]);
                assert!(
                    decode_fresh_arm(arm, &tp, cut, 2, 256).is_err(),
                    "fresh expected Err cut={cut} arm={}",
                    arm.name()
                );
                let mut sout = Vec::new();
                assert!(
                    decode_stream_arm(
                        arm,
                        &tp,
                        cut,
                        2,
                        256,
                        4,
                        false,
                        &mut sout,
                        &mut W5StreamScratch::default(),
                    )
                    .is_err(),
                    "stream expected Err cut={cut} arm={}",
                    arm.name()
                );
            }

            // Flip last byte (ISIZE MSB) and flip CRC LSB — must fail!
            for idx in [gz.len() - 1, gz.len() - 8] {
                let mut bad = gz.clone();
                bad[idx] ^= 0x01;
                let bp = pad_input(&bad);
                assert!(decode_fresh_arm(arm, &bp, bad.len(), 2, 256).is_err());
                let mut sout = Vec::new();
                assert!(decode_stream_arm(
                    arm,
                    &bp,
                    bad.len(),
                    2,
                    256,
                    4,
                    false,
                    &mut sout,
                    &mut W5StreamScratch::default(),
                )
                .is_err());
            }

            // Trailing garbage — must fail!
            let mut garb = gz.clone();
            garb.extend_from_slice(b"junk");
            let gp = pad_input(&garb);
            assert!(decode_fresh_arm(arm, &gp, garb.len(), 2, 256).is_err());
        }
    }

    #[test]
    fn multimember_empty_short_main_exact() {
        let p0: &[u8] = b"";
        let p1: &[u8] = b"ab";
        let p2 = b"{\"w5\":\"composed_multimember\"}\n".repeat(3000);
        let mut gz = Vec::new();
        let mut want = Vec::new();
        for p in [p0, p1, p2.as_slice()] {
            gz.extend_from_slice(&make_gzip(p, 6));
            want.extend_from_slice(p);
        }
        let padded = pad_input(&gz);
        for arm in [
            Arm::M3aW3Matched,
            Arm::M3aPlusL2,
            Arm::M3aPlus6a,
            Arm::M3aL26a,
            Arm::M3aL26aC0,
            Arm::M1LinMatched,
            Arm::M0BranchlessMatched,
        ] {
            for &t in &[1usize, 2, 4] {
                let (fout, _) = decode_fresh_arm(arm, &padded, gz.len(), t, 8192).unwrap();
                assert_eq!(fout, want, "fresh arm={} t={t}", arm.name());
                let mut sout = Vec::new();
                decode_stream_arm(
                    arm,
                    &padded,
                    gz.len(),
                    t,
                    8192,
                    t + 2,
                    false,
                    &mut sout,
                    &mut W5StreamScratch::default(),
                )
                .unwrap();
                assert_eq!(sout, want, "stream arm={} t={t}", arm.name());
            }
        }
    }
}
