#![forbid(unsafe_code)]
//! Wave 5 Unified Safe-Rust Successor Candidate (`upigz_w5_candidate`).
//!
//! Composes only surviving, verified Wave 4 & Wave 5A mechanisms (`0 unsafe`):
//! - **Shared repaired core:** `L2` two-tier copy, inline `build_opt` (`0 build_slow` hits),
//!   8-byte zero-padded `TokenStream.lits` (`lp > lits_safe` cliff fix), repaired member-aware
//!   & stored-chain-probed `lut16_nib` finder, strict `data_len` RFC 1952 bounds.
//! - **`t = 1` / small-input bypass (`compressed_bytes < B(t)`):**
//!   - `stream`: `direct_1t` (`L2` + `L4 192 KiB` ring + inline 64 KiB stripe CRC-32)
//!   - `fresh`: `direct_1t` (`L2` + bomb-safe exact `ISIZE` prealloc)
//! - **`t = 2` (`compressed_bytes >= 1 MiB`):**
//!   - `Split-Direct 2T` at empirically verified **`f* = 0.61`** (`L2` + `6A` suffix extinction
//!     + inline `build_opt` + 8-byte pad + persistent worker + reusable slots).
//!   - (`decoupled_spsc_2t_16k` exposed as explicit alternative / ablation arm.)
//! - **`t >= 3` (`compressed_bytes >= 2 * chunk_bytes`):**
//!   - `stream`: `M3a-lin R192K + L2 + 6A Direct-After-Death + direct_c0` (inside shared
//!     `Condvar`) + strict `t`-thread `pipelined_t` (`cap = t + 2`, no extra writer thread)
//!     + repaired finder + strict `data_len`.
//!   - `fresh`: `M3a-lin R192K + L2` (**`6A` gated OFF in `fresh`** per `LL=16 MiB` eviction
//!     regression!) + repaired finder + strict `data_len`.
//!
//! Preserves all W1–W5 STOPs (no `L1`, `6B`, `6C`, `2-lit`/`5A`/`5C`, `5B` 2-step,
//! `L983_FIX`/`UNCOND_DIST_REFILL`, or `2T CRC-offload`).
//!
//! Also exposes matched W3 reference arms directly from read-only `upigz_integration_candidate`
//! inside the same binary for identical-condition W5 vs W3 reproduction.

pub mod highthread;
pub mod lowthread;
pub mod repairs;

use std::io::Write;

use highthread::controls::{
    decode_ctrl_fresh, decode_ctrl_stream_pipelined, M0BranchlessArm, M1LinArm, W3RefArm,
};
use highthread::pipeline::{decode_fresh_w5, decode_stream_pipelined_w5, W5StreamScratch};
use highthread::tokens::RewindSize;
use lowthread::decoupled_spsc_2t::{
    decode_fresh_spsc_sized, decode_stream_spsc_sized, DecoupledScratch, CMDS_16K, LITS_16K,
};
use lowthread::direct_1t::{
    decode_fresh_prealloc, decode_stream_l4_ring, pad_input as lt_pad_input, L4_RING_192K,
};
use lowthread::split_direct_2t::{
    decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, ExecMode, SplitConfig,
    SplitStreamScratch,
};
use repairs::repaired_gzip;
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m1::m1_lin::{self, StreamScratch as M1StreamScratch};
use upigz_integration_candidate::m3a::pipeline::{self as w3_m3a, M3aStreamScratch};
use upigz_integration_candidate::m3a::RewindSize as W3RewindSize;

pub type Err = &'static str;

/// Empirically verified stream-agnostic `Split-Direct 2T` split fraction after `L2`.
pub const W5_SPLIT_F_STAR: f64 = 0.61;
/// Empirically verified `2T` small-input bypass threshold `B(2)` in compressed bytes.
pub const W5_BYPASS_B2_BYTES: usize = 1024 * 1024;
/// Default high-thread chunk size (compressed bytes).
pub const W5_DEFAULT_CHUNK_BYTES: usize = 1024 * 1024;
/// Default streaming super-chunk window (compressed bytes) for `Split-Direct 2T`.
pub const W5_SUPER_CHUNK_GZ: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// Unified stream-agnostic Wave 5 candidate dispatcher.
    W5Candidate,
    /// Explicit `1T` direct (`L2` + `L4 192K` stream / `prealloc` fresh).
    W5Direct1t,
    /// Explicit `2T` Asymmetric `Split-Direct` + `6A` (`f* = 0.61`).
    W5SplitDirect2t,
    /// Explicit `2T` Safe bounded-spin Decoupled SPSC (`16k` slabs).
    W5DecoupledSpsc2t,
    /// Explicit `M3a-lin + L2 + 6A + direct_c0` (stream) / `+ L2` (fresh) high-thread arm.
    W5HighThread,
    /// Exact W3 `m3a_lin_composed` reference arm (`ca4c8a7`).
    W3M3aComposed,
    /// Exact W3 `m1_lin_composed` reference arm (`ca4c8a7`).
    W3M1Composed,
    /// Exact W3 `m0_branchless_composed` reference arm (`ca4c8a7`).
    W3M0Branchless,
    /// Exact W3 `m0_master` reference arm (`ca4c8a7`).
    W3M0Master,
    /// Matched `pipelined_t` W3 `m3a_lin_composed` reference arm (no hidden writer).
    W3M3aMatched,
    /// Matched `pipelined_t` W3 `m1_lin_composed` reference arm.
    W3M1Matched,
    /// Matched `pipelined_t` W3 `m0_branchless_composed` reference arm.
    W3M0Matched,
}

impl Arm {
    pub fn name(self) -> &'static str {
        match self {
            Arm::W5Candidate => "w5_candidate",
            Arm::W5Direct1t => "w5_direct_1t",
            Arm::W5SplitDirect2t => "w5_split_direct_2t",
            Arm::W5DecoupledSpsc2t => "w5_decoupled_spsc_2t",
            Arm::W5HighThread => "w5_highthread",
            Arm::W3M3aComposed => "w3_m3a_lin_composed",
            Arm::W3M1Composed => "w3_m1_lin_composed",
            Arm::W3M0Branchless => "w3_m0_branchless_composed",
            Arm::W3M0Master => "w3_m0_master",
            Arm::W3M3aMatched => "w3_m3a_matched",
            Arm::W3M1Matched => "w3_m1_matched",
            Arm::W3M0Matched => "w3_m0_matched",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "w5_candidate" => Some(Arm::W5Candidate),
            "w5_direct_1t" => Some(Arm::W5Direct1t),
            "w5_split_direct_2t" => Some(Arm::W5SplitDirect2t),
            "w5_decoupled_spsc_2t" => Some(Arm::W5DecoupledSpsc2t),
            "w5_highthread" => Some(Arm::W5HighThread),
            "w3_m3a_lin_composed" => Some(Arm::W3M3aComposed),
            "w3_m1_lin_composed" => Some(Arm::W3M1Composed),
            "w3_m0_branchless_composed" => Some(Arm::W3M0Branchless),
            "w3_m0_master" => Some(Arm::W3M0Master),
            "w3_m3a_matched" => Some(Arm::W3M3aMatched),
            "w3_m1_matched" => Some(Arm::W3M1Matched),
            "w3_m0_matched" => Some(Arm::W3M0Matched),
            _ => None,
        }
    }
}

/// Reusable scratch pools across all Wave 5 & W3 arms.
#[derive(Default)]
pub struct CandidatePools {
    pub split: SplitStreamScratch,
    pub decoupled: DecoupledScratch,
    pub ht: W5StreamScratch,
    pub w3_m3a: M3aStreamScratch,
    pub w3_m1: M1StreamScratch,
    pub w3_m0_b: M0StreamScratch,
    pub w3_m0_m: M0StreamScratch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectedPath {
    Direct1t,
    SplitDirect2t,
    HighThread,
}

/// Frozen stream-agnostic dispatch decision (zero corpus sniffing).
#[inline]
pub fn select_path(threads: usize, compressed_bytes: usize, chunk_bytes: usize) -> SelectedPath {
    let t = threads.max(1);
    let cb = chunk_bytes.max(65536);
    if t == 1 {
        SelectedPath::Direct1t
    } else if t == 2 {
        if compressed_bytes < W5_BYPASS_B2_BYTES {
            SelectedPath::Direct1t
        } else {
            SelectedPath::SplitDirect2t
        }
    } else if compressed_bytes < cb.saturating_mul(2) {
        SelectedPath::Direct1t
    } else {
        SelectedPath::HighThread
    }
}

#[inline]
pub fn split_cfg(threads: usize) -> SplitConfig {
    SplitConfig {
        split_frac: W5_SPLIT_F_STAR,
        super_chunk_gz: W5_SUPER_CHUNK_GZ,
        small_fallback_gz: W5_BYPASS_B2_BYTES,
        exec_mode: ExecMode::Pipelined,
        max_fp_retries: 4,
        use_6a: true,
        force_split_bp: None,
        force_split: false,
        threads: threads.max(1),
    }
}

/// Pad raw gzip bytes with trailing zero bytes satisfying both lowthread and highthread `IN_PAD`.
pub fn pad_input(raw: &[u8]) -> Vec<u8> {
    let mut v = lt_pad_input(raw);
    let need = raw.len().saturating_add(64);
    if v.len() < need {
        v.resize(need, 0);
    }
    v
}

/// Guard against truncated inputs by rejecting empty or invalid-length `data_len` upfront.
#[inline]
fn check_bounds(padded: &[u8], data_len: usize) -> Result<(), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(64) {
        return Err("input missing padding");
    }
    let _ = repaired_gzip::parse_header_bounded(&padded[..data_len], 0, data_len)?;
    Ok(())
}

/// Unified Wave 5 `fresh` decode (single contiguous allocation where possible).
pub fn decode_fresh_w5_candidate(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64, SelectedPath), Err> {
    check_bounds(padded, data_len)?;
    let path = select_path(threads, data_len, chunk_bytes);
    match path {
        SelectedPath::Direct1t => {
            let (out, _crc) = decode_fresh_prealloc::<false>(padded, data_len)?;
            let n = out.len() as u64;
            Ok((out, n, path))
        }
        SelectedPath::SplitDirect2t => {
            let (out, _st) = decode_fresh_padded_with_stats(padded, data_len, split_cfg(2))?;
            let n = out.len() as u64;
            Ok((out, n, path))
        }
        SelectedPath::HighThread => {
            // `6A` gated OFF in `fresh` mode per W5 Peer 2 LL=16 MiB eviction discovery.
            // `EXT=false, L2=true, L983_FIX=false, DIRECT_C0=false, PAD_LITS=true`
            let (out, st) = decode_fresh_w5::<false, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes, path))
        }
    }
}

/// Unified Wave 5 `stream` decode (bounded memory, reusable caller-owned scratch).
pub fn decode_stream_w5_candidate<W: Write + Send>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    sink: &mut W,
    pools: &mut CandidatePools,
) -> Result<(u64, SelectedPath), Err> {
    check_bounds(padded, data_len)?;
    let path = select_path(threads, data_len, chunk_bytes);
    let cap = (threads.max(1) + 2).max(2);
    match path {
        SelectedPath::Direct1t => {
            let (n, _crc) =
                decode_stream_l4_ring::<false, _>(padded, data_len, L4_RING_192K, sink)?;
            Ok((n, path))
        }
        SelectedPath::SplitDirect2t => {
            let st = decode_stream_padded_with_scratch(
                padded,
                data_len,
                split_cfg(2),
                sink,
                &mut pools.split,
            )?;
            Ok((st.out_bytes, path))
        }
        SelectedPath::HighThread => {
            // `EXT=true, L2=true, L983_FIX=false, DIRECT_C0=true, PAD_LITS=true`
            let st = decode_stream_pipelined_w5::<true, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                sink,
                &mut pools.ht,
            )?;
            Ok((st.out_bytes, path))
        }
    }
}

/// Execute any named arm in `fresh` mode (identical inputs/padding/CRC semantics).
pub fn run_fresh(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64), Err> {
    match arm {
        Arm::W5Candidate => {
            let (out, n, _) = decode_fresh_w5_candidate(padded, data_len, threads, chunk_bytes)?;
            Ok((out, n))
        }
        Arm::W5Direct1t => {
            check_bounds(padded, data_len)?;
            let (out, _) = decode_fresh_prealloc::<false>(padded, data_len)?;
            let n = out.len() as u64;
            Ok((out, n))
        }
        Arm::W5SplitDirect2t => {
            check_bounds(padded, data_len)?;
            let (out, _) = decode_fresh_padded_with_stats(padded, data_len, split_cfg(2))?;
            let n = out.len() as u64;
            Ok((out, n))
        }
        Arm::W5DecoupledSpsc2t => {
            check_bounds(padded, data_len)?;
            let (out, st) = decode_fresh_spsc_sized(padded, data_len, CMDS_16K, LITS_16K)?;
            Ok((out, st.out_bytes))
        }
        Arm::W5HighThread => {
            check_bounds(padded, data_len)?;
            let (out, st) = decode_fresh_w5::<false, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes))
        }
        Arm::W3M3aComposed => {
            let (out, st) = w3_m3a::decode_fresh_padded_composed_stats(
                padded,
                data_len,
                threads,
                chunk_bytes,
                W3RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes as u64))
        }
        Arm::W3M1Composed => {
            let (out, st) = m1_lin::decode_fresh_padded(padded, data_len, threads, chunk_bytes)?;
            Ok((out, st.total_out_bytes))
        }
        Arm::W3M0Branchless => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                ResolveMode::BranchlessComposed,
            )?;
            Ok((out, st.out_bytes))
        }
        Arm::W3M0Master => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                ResolveMode::MasterHardBranch,
            )?;
            Ok((out, st.out_bytes))
        }
        Arm::W3M3aMatched => {
            let (out, st) =
                decode_ctrl_fresh::<W3RefArm>(padded, data_len, threads, chunk_bytes)?;
            Ok((out, st.out_bytes))
        }
        Arm::W3M1Matched => {
            let (out, st) =
                decode_ctrl_fresh::<M1LinArm>(padded, data_len, threads, chunk_bytes)?;
            Ok((out, st.out_bytes))
        }
        Arm::W3M0Matched => {
            let (out, st) =
                decode_ctrl_fresh::<M0BranchlessArm>(padded, data_len, threads, chunk_bytes)?;
            Ok((out, st.out_bytes))
        }
    }
}

/// Execute any named arm in `stream` mode (bounded memory, reusable scratch pools).
pub fn run_stream<W: Write + Send>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    sink: &mut W,
    pools: &mut CandidatePools,
) -> Result<u64, Err> {
    let cap = (threads.max(1) + 2).max(2);
    match arm {
        Arm::W5Candidate => {
            let (n, _) =
                decode_stream_w5_candidate(padded, data_len, threads, chunk_bytes, sink, pools)?;
            Ok(n)
        }
        Arm::W5Direct1t => {
            check_bounds(padded, data_len)?;
            let (n, _) = decode_stream_l4_ring::<false, _>(padded, data_len, L4_RING_192K, sink)?;
            Ok(n)
        }
        Arm::W5SplitDirect2t => {
            check_bounds(padded, data_len)?;
            let st = decode_stream_padded_with_scratch(
                padded,
                data_len,
                split_cfg(2),
                sink,
                &mut pools.split,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W5DecoupledSpsc2t => {
            check_bounds(padded, data_len)?;
            let st = decode_stream_spsc_sized(
                padded,
                data_len,
                CMDS_16K,
                LITS_16K,
                sink,
                &mut pools.decoupled,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W5HighThread => {
            check_bounds(padded, data_len)?;
            let st = decode_stream_pipelined_w5::<true, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                sink,
                &mut pools.ht,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M3aComposed => {
            let st = w3_m3a::decode_stream_padded_composed_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                W3RewindSize::R192K,
                sink,
                &mut pools.w3_m3a,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M1Composed => {
            let st = m1_lin::decode_stream_padded_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                sink,
                &mut pools.w3_m1,
            )?;
            Ok(st.total_out_bytes)
        }
        Arm::W3M0Branchless => {
            let st = m0_e2e::decode_stream_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                ResolveMode::BranchlessComposed,
                sink,
                &mut pools.w3_m0_b,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M0Master => {
            let st = m0_e2e::decode_stream_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                ResolveMode::MasterHardBranch,
                sink,
                &mut pools.w3_m0_m,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M3aMatched => {
            let st = decode_ctrl_stream_pipelined::<W3RefArm>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                sink,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M1Matched => {
            let st = decode_ctrl_stream_pipelined::<M1LinArm>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                sink,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M0Matched => {
            let st = decode_ctrl_stream_pipelined::<M0BranchlessArm>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                sink,
            )?;
            Ok(st.out_bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lowthread::sha256::sha256_hex;
    use upigz_integration_candidate::adversarial_suite;
    use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};

    #[test]
    fn adversarial_suite_all_545_zero_gaps() {
        let results = adversarial_suite::run_all();
        assert_eq!(results.len(), 545);
        let (mut fail, mut panic_cnt, mut gap) = (0usize, 0usize, 0usize);
        for r in &results {
            match r.outcome {
                adversarial_suite::Outcome::Pass => {}
                adversarial_suite::Outcome::Fail => fail += 1,
                adversarial_suite::Outcome::Panic => panic_cnt += 1,
                adversarial_suite::Outcome::KnownGap => gap += 1,
            }
        }
        assert_eq!((fail, panic_cnt, gap), (0, 0, 0));
    }

    #[test]
    fn dispatch_rule_stream_agnostic() {
        assert_eq!(select_path(1, 100_000_000, 1024 * 1024), SelectedPath::Direct1t);
        assert_eq!(select_path(2, 512 * 1024, 1024 * 1024), SelectedPath::Direct1t);
        assert_eq!(select_path(2, 1024 * 1024, 1024 * 1024), SelectedPath::SplitDirect2t);
        assert_eq!(select_path(4, 1024 * 1024, 1024 * 1024), SelectedPath::Direct1t);
        assert_eq!(select_path(4, 2 * 1024 * 1024, 1024 * 1024), SelectedPath::HighThread);
    }

    #[test]
    fn strict_rfc1952_and_truncation_gz_len_minus_1() {
        let payload = b"Wave 5 integration RFC 1952 parity check payload.\n".repeat(40);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"W5"),
            fname: Some(b"test.bin"),
            fcomment: Some(b"wave5"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&deflate, &payload, &opts);
        let padded = pad_input(&gz);
        let want_sha = sha256_hex(&payload);

        for arm in [
            Arm::W5Candidate,
            Arm::W5Direct1t,
            Arm::W5SplitDirect2t,
            Arm::W5DecoupledSpsc2t,
            Arm::W5HighThread,
        ] {
            for &t in &[1usize, 2, 4] {
                let (out, n) = run_fresh(arm, &padded, gz.len(), t, 256 * 1024).unwrap();
                assert_eq!(n as usize, payload.len());
                assert_eq!(sha256_hex(&out), want_sha);
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                let sn =
                    run_stream(arm, &padded, gz.len(), t, 256 * 1024, &mut sout, &mut pools)
                        .unwrap();
                assert_eq!(sn as usize, payload.len());
                assert_eq!(sha256_hex(&sout), want_sha);
            }

            // Truncation at critical offsets incl. gz.len() - 1 with trailing zeros in IN_PAD.
            for cut in [0usize, 1, 5, 10, gz.len() - 9, gz.len() - 8, gz.len() - 4, gz.len() - 1] {
                let tp = pad_input(&gz[..cut]);
                assert!(run_fresh(arm, &tp, cut, 2, 1024).is_err(), "fresh cut={cut} {}", arm.name());
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                assert!(
                    run_stream(arm, &tp, cut, 2, 1024, &mut sout, &mut pools).is_err(),
                    "stream cut={cut} {}",
                    arm.name()
                );
            }
            // Trailing garbage rejected.
            let mut g = gz.clone();
            g.extend_from_slice(b"junk");
            let gp = pad_input(&g);
            assert!(run_fresh(arm, &gp, g.len(), 2, 1024).is_err());
        }
    }

    #[test]
    fn concat_multimember_and_stored_exact() {
        let mut raw = Vec::new();
        let mut gz = Vec::new();
        let mut seed = 0x5735_C0CA_7001u64;
        let mut rand_buf = vec![0u8; 100_000];
        for b in &mut rand_buf {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        let p_main = b"{\"wave\":5,\"kind\":\"concat\",\"payload\":\"abcdef0123456789\"}\n".repeat(2500);
        for (p, lvl) in [
            (&b""[..], 6u8),
            (&b"[\n"[..], 6u8),
            (&rand_buf[..], 0u8),
            (&p_main[..], 6u8),
        ] {
            let d = miniz_oxide::deflate::compress_to_vec(p, lvl);
            gz.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
            raw.extend_from_slice(p);
        }
        let padded = pad_input(&gz);
        let want_sha = sha256_hex(&raw);
        for &t in &[1usize, 2, 4] {
            let (out, n) = run_fresh(Arm::W5Candidate, &padded, gz.len(), t, 64 * 1024).unwrap();
            assert_eq!(n as usize, raw.len());
            assert_eq!(sha256_hex(&out), want_sha);
            let mut sout = Vec::new();
            let mut pools = CandidatePools::default();
            let sn = run_stream(
                Arm::W5Candidate,
                &padded,
                gz.len(),
                t,
                64 * 1024,
                &mut sout,
                &mut pools,
            )
            .unwrap();
            assert_eq!(sn as usize, raw.len());
            assert_eq!(sha256_hex(&sout), want_sha);
        }
    }
}
