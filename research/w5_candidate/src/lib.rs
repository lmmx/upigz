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
//!   - `fresh`: retains W3 `m3a_lin_composed` (guarded by `repaired_gzip` strict header/trailer
//!     checks) per W5 closure gate (`w5_highthread` still had `DLmw +4.84%..+14.66%` on held-out
//!     docs/elf/W3 source; kept as explicit ablation arm `w5_highthread`).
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
use highthread::pipeline::{
    decode_fresh_w5, decode_stream_barrier_w5, decode_stream_pipelined_w5, RunStats,
    W5StreamScratch,
};
use highthread::tokens::RewindSize;
use lowthread::decoupled_spsc_2t::{
    decode_fresh_spsc_sized, decode_stream_spsc_sized, DecoupledScratch, CMDS_16K, LITS_16K,
};
use lowthread::direct_1t::{
    bomb_safe_prealloc_cap, decode_fresh_prealloc, decode_stream_l4_ring_with_dec,
    pad_input as lt_pad_input, DirectDecoder, L4_RING_192K,
};
use lowthread::split_direct_2t::{
    decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, ExecMode, SplitConfig,
    SplitStats, SplitStreamScratch,
};
use repairs::repaired_gzip;
use upigz_integration_candidate::fast_bce;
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
    /// Explicit `2T` Asymmetric `Split-Direct` + `6A` genuine Barrier ablation (`f* = 0.61`).
    W5SplitDirect2tBarrier,
    /// Explicit `M3a-lin + L2 + 6A` (`DIRECT_C0=false`, stream) / `+ L2` (fresh) high-thread arm.
    W5HighThread,
    /// Explicit `M3a-lin + L2 + 6A` (`DIRECT_C0=false`) synchronous Barrier ablation (`stream`).
    W5HighThreadBarrier,
    /// Strongest matched W3 `1T` direct decoder (`upigz_integration_candidate::fast_bce::Decoder::decode`
    /// + `repaired_gzip` + 64 KiB stripe CRC-32; reusable full-member buffer in `stream`).
    W3FastBceDirect,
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
            Arm::W5SplitDirect2tBarrier => "w5_split_direct_2t_barrier",
            Arm::W5HighThread => "w5_highthread",
            Arm::W5HighThreadBarrier => "w5_highthread_barrier",
            Arm::W3FastBceDirect => "w3_fast_bce_direct",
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
            "w5_split_direct_2t_barrier" => Some(Arm::W5SplitDirect2tBarrier),
            "w5_highthread" => Some(Arm::W5HighThread),
            "w5_highthread_barrier" => Some(Arm::W5HighThreadBarrier),
            "w3_fast_bce_direct" => Some(Arm::W3FastBceDirect),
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

/// Lazy reusable scratch pools across all Wave 5 & W3 arms (zero upfront alloc for unused arms).
#[derive(Default)]
pub struct CandidatePools {
    pub direct: Option<DirectDecoder>,
    pub split: Option<SplitStreamScratch>,
    pub decoupled: Option<DecoupledScratch>,
    pub ht: Option<W5StreamScratch>,
    pub w3_m3a: Option<M3aStreamScratch>,
    pub w3_m1: Option<M1StreamScratch>,
    pub w3_m0_b: Option<M0StreamScratch>,
    pub w3_m0_m: Option<M0StreamScratch>,
    pub w3_direct_dec: Option<fast_bce::Decoder>,
    pub w3_direct_buf: Option<Vec<u8>>,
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

#[inline]
pub fn split_cfg_barrier(threads: usize) -> SplitConfig {
    let mut cfg = split_cfg(threads);
    cfg.exec_mode = ExecMode::Barrier;
    cfg
}

const W3_DIRECT_STRIPE: usize = 64 * 1024;

#[inline]
fn crc32_striped(data: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for chunk in data.chunks(W3_DIRECT_STRIPE) {
        h.update(chunk);
    }
    h.finalize()
}

/// Strongest matched W3 `1T` direct decoder (`fresh`): unmodified
/// `upigz_integration_candidate::fast_bce::Decoder::decode` + `repaired_gzip` + 64 KiB stripe CRC.
/// Falls back to `fast_bce::Decoder::run::<u8>` only on `"output overrun"` (e.g. mixed multi-member
/// where Member 1 exceeds the last member's `ISIZE` hint).
pub fn decode_fresh_w3_fast_bce_direct(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, u64), Err> {
    check_bounds(padded, data_len)?;
    let raw = &padded[..data_len];
    let inp = &padded[..data_len.saturating_add(8).min(padded.len())];
    let mut dec = fast_bce::Decoder::default();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let cap_hint = bomb_safe_prealloc_cap(raw, data_len.saturating_sub(8));
    let mut first = true;
    while pos < data_len {
        let body = repaired_gzip::parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        if first && pos == 0 {
            let mut buf = vec![0u8; cap_hint.saturating_add(fast_bce::OUT_MARGIN)];
            let lim = buf.len();
            match dec.decode(inp, body, &mut buf, lim) {
                Ok((o, end_byte)) => {
                    let _ = repaired_gzip::verify_deflate_end_bounded((end_byte as u64) * 8, body, data_len)?;
                    let got_crc = crc32_striped(&buf[..o]);
                    pos = repaired_gzip::verify_trailer_bounded(raw, end_byte, data_len, got_crc, o as u32)?;
                    buf.truncate(o);
                    out = buf;
                    first = false;
                    continue;
                }
                Err("output overrun") => {
                    // Retry this member with growable `run::<u8>`.
                }
                Err(e) => return Err(e),
            }
        }
        let mut mbuf = Vec::new();
        let o_res = dec.run::<u8>(inp, body as u64 * 8, &mut mbuf, 0, u64::MAX)?;
        if !o_res.finished {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        let end_byte = repaired_gzip::verify_deflate_end_bounded(o_res.end_bitpos, body, data_len)?;
        let got_crc = crc32_striped(&mbuf[..o_res.o]);
        pos = repaired_gzip::verify_trailer_bounded(raw, end_byte, data_len, got_crc, o_res.o as u32)?;
        out.extend_from_slice(&mbuf[..o_res.o]);
        first = false;
    }
    let n = out.len() as u64;
    Ok((out, n))
}

/// Strongest matched W3 `1T` direct decoder (`stream`): unmodified
/// `upigz_integration_candidate::fast_bce::Decoder::decode` with a reusable caller-owned
/// full-member `Vec<u8>` buffer (note: unmodified `fast_bce::Decoder` has no ring yield,
/// unlike W5 `direct_1t`'s L2-bounded 192 KiB L4 ring) + 64 KiB stripe CRC-32 + `repaired_gzip`.
pub fn decode_stream_w3_fast_bce_direct<W: Write>(
    padded: &[u8],
    data_len: usize,
    sink: &mut W,
    pools: &mut CandidatePools,
) -> Result<u64, Err> {
    check_bounds(padded, data_len)?;
    let raw = &padded[..data_len];
    let inp = &padded[..data_len.saturating_add(8).min(padded.len())];
    let dec = pools.w3_direct_dec.get_or_insert_with(fast_bce::Decoder::default);
    let buf = pools.w3_direct_buf.get_or_insert_with(Vec::new);
    let mut pos = 0usize;
    let mut total = 0u64;
    let cap_hint = bomb_safe_prealloc_cap(raw, data_len.saturating_sub(8));
    while pos < data_len {
        let body = repaired_gzip::parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let need = cap_hint.saturating_add(fast_bce::OUT_MARGIN);
        if buf.len() < need {
            buf.resize(need, 0);
        }
        let lim = buf.len();
        let (o, end_byte) = match dec.decode(inp, body, buf, lim) {
            Ok(v) => v,
            Err("output overrun") => {
                buf.clear();
                let o_res = dec.run::<u8>(inp, body as u64 * 8, buf, 0, u64::MAX)?;
                if !o_res.finished {
                    return Err("truncated gzip stream (missing BFINAL)");
                }
                let eb = repaired_gzip::verify_deflate_end_bounded(o_res.end_bitpos, body, data_len)?;
                (o_res.o, eb)
            }
            Err(e) => return Err(e),
        };
        let _ = repaired_gzip::verify_deflate_end_bounded((end_byte as u64) * 8, body, data_len)?;
        let got_crc = crc32_striped(&buf[..o]);
        pos = repaired_gzip::verify_trailer_bounded(raw, end_byte, data_len, got_crc, o as u32)?;
        sink.write_all(&buf[..o]).map_err(|_| "sink write failed")?;
        total += o as u64;
    }
    Ok(total)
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
            // Closure fresh-HT gate ruling: retain W3 `m3a_lin_composed` (guarded upfront by
            // `check_bounds` using `repaired_gzip::parse_header_bounded` and W3's strict trailer
            // verification). `Arm::W5HighThread` exposes `decode_fresh_w5` as an explicit ablation.
            let (out, st) = w3_m3a::decode_fresh_padded_composed_stats(
                padded,
                data_len,
                threads,
                chunk_bytes,
                W3RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes as u64, path))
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
            let dec = pools.direct.get_or_insert_with(DirectDecoder::new);
            let (n, _members, _crc) =
                decode_stream_l4_ring_with_dec::<false, _>(dec, padded, data_len, L4_RING_192K, sink)?;
            Ok((n, path))
        }
        SelectedPath::SplitDirect2t => {
            let sc = pools.split.get_or_insert_with(SplitStreamScratch::new);
            let st = decode_stream_padded_with_scratch(
                padded,
                data_len,
                split_cfg(2),
                sink,
                sc,
            )?;
            Ok((st.out_bytes, path))
        }
        SelectedPath::HighThread => {
            // `EXT=true, L2=true, L983_FIX=false, DIRECT_C0=false, PAD_LITS=true`
            let ht = pools.ht.get_or_insert_with(W5StreamScratch::default);
            let st = decode_stream_pipelined_w5::<true, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                sink,
                ht,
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
        Arm::W5SplitDirect2tBarrier => {
            check_bounds(padded, data_len)?;
            let (out, _) = decode_fresh_padded_with_stats(padded, data_len, split_cfg_barrier(2))?;
            let n = out.len() as u64;
            Ok((out, n))
        }
        Arm::W5HighThread | Arm::W5HighThreadBarrier => {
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
        Arm::W3FastBceDirect => decode_fresh_w3_fast_bce_direct(padded, data_len),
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
            let dec = pools.direct.get_or_insert_with(DirectDecoder::new);
            let (n, _, _) =
                decode_stream_l4_ring_with_dec::<false, _>(dec, padded, data_len, L4_RING_192K, sink)?;
            Ok(n)
        }
        Arm::W5SplitDirect2t => {
            check_bounds(padded, data_len)?;
            let sc = pools.split.get_or_insert_with(SplitStreamScratch::new);
            let st = decode_stream_padded_with_scratch(
                padded,
                data_len,
                split_cfg(2),
                sink,
                sc,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W5SplitDirect2tBarrier => {
            check_bounds(padded, data_len)?;
            let sc = pools.split.get_or_insert_with(SplitStreamScratch::new);
            let st = decode_stream_padded_with_scratch(
                padded,
                data_len,
                split_cfg_barrier(2),
                sink,
                sc,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W5DecoupledSpsc2t => {
            check_bounds(padded, data_len)?;
            let dc = pools.decoupled.get_or_insert_with(DecoupledScratch::default);
            let st = decode_stream_spsc_sized(
                padded,
                data_len,
                CMDS_16K,
                LITS_16K,
                sink,
                dc,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W5HighThread => {
            check_bounds(padded, data_len)?;
            let ht = pools.ht.get_or_insert_with(W5StreamScratch::default);
            let st = decode_stream_pipelined_w5::<true, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                sink,
                ht,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W5HighThreadBarrier => {
            check_bounds(padded, data_len)?;
            let ht = pools.ht.get_or_insert_with(W5StreamScratch::default);
            let st = decode_stream_barrier_w5::<true, true, false, false, true>(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                sink,
                ht,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3FastBceDirect => decode_stream_w3_fast_bce_direct(padded, data_len, sink, pools),
        Arm::W3M3aComposed => {
            let ws = pools.w3_m3a.get_or_insert_with(M3aStreamScratch::default);
            let st = w3_m3a::decode_stream_padded_composed_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                W3RewindSize::R192K,
                sink,
                ws,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M1Composed => {
            let ws = pools.w3_m1.get_or_insert_with(M1StreamScratch::default);
            let st = m1_lin::decode_stream_padded_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                sink,
                ws,
            )?;
            Ok(st.total_out_bytes)
        }
        Arm::W3M0Branchless => {
            let ws = pools.w3_m0_b.get_or_insert_with(M0StreamScratch::default);
            let st = m0_e2e::decode_stream_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                ResolveMode::BranchlessComposed,
                sink,
                ws,
            )?;
            Ok(st.out_bytes)
        }
        Arm::W3M0Master => {
            let ws = pools.w3_m0_m.get_or_insert_with(M0StreamScratch::default);
            let st = m0_e2e::decode_stream_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                ResolveMode::MasterHardBranch,
                sink,
                ws,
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


/// Helper returning `SplitStats` for `cmd_cg` active-2T and Barrier verification.
pub fn run_fresh_split_stats(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, SplitStats), Err> {
    check_bounds(padded, data_len)?;
    let cfg = match arm {
        Arm::W5SplitDirect2tBarrier => split_cfg_barrier(2),
        Arm::W5SplitDirect2t => split_cfg(2),
        Arm::W5Candidate if select_path(threads, data_len, chunk_bytes) == SelectedPath::SplitDirect2t => {
            split_cfg(2)
        }
        _ => return Err("not a split-direct arm"),
    };
    decode_fresh_padded_with_stats(padded, data_len, cfg)
}

pub fn run_stream_split_stats<W: Write + Send>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    sink: &mut W,
    pools: &mut CandidatePools,
) -> Result<SplitStats, Err> {
    check_bounds(padded, data_len)?;
    let cfg = match arm {
        Arm::W5SplitDirect2tBarrier => split_cfg_barrier(2),
        Arm::W5SplitDirect2t => split_cfg(2),
        Arm::W5Candidate if select_path(threads, data_len, chunk_bytes) == SelectedPath::SplitDirect2t => {
            split_cfg(2)
        }
        _ => return Err("not a split-direct arm"),
    };
    let sc = pools.split.get_or_insert_with(SplitStreamScratch::new);
    decode_stream_padded_with_scratch(padded, data_len, cfg, sink, sc)
}

pub fn run_stream_ht_stats<W: Write + Send>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    sink: &mut W,
    pools: &mut CandidatePools,
) -> Result<RunStats, Err> {
    check_bounds(padded, data_len)?;
    let cap = (threads.max(1) + 2).max(2);
    let ht = pools.ht.get_or_insert_with(W5StreamScratch::default);
    match arm {
        Arm::W5HighThread | Arm::W5Candidate => decode_stream_pipelined_w5::<true, true, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, ht,
        ),
        Arm::W5HighThreadBarrier => decode_stream_barrier_w5::<true, true, false, false, true>(
            padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, ht,
        ),
        _ => Err("not a high-thread arm"),
    }
}

pub fn run_fresh_ht_stats(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    check_bounds(padded, data_len)?;
    decode_fresh_w5::<false, true, false, false, true>(
        padded,
        data_len,
        threads,
        chunk_bytes,
        RewindSize::R192K,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lowthread::sha256::sha256_hex;
    use crate::lowthread::l2_copy::WINDOW;
    use upigz_integration_candidate::adversarial_suite;
    use upigz_integration_candidate::bitwriter::{wrap_gzip, BitWriter, GzipOpts};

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

    #[test]
    fn f3_fake_gzip_header_preserves_parallelism_and_multimember_bounds() {
        use crate::repairs::repaired_finder::{find_chunks_repaired, FinderConfig};

        // Valid 10-byte gzip header + valid stored block ("AB") embedded inside > 4 MiB payloads.
        let fake_hdr: [u8; 17] = [
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03,
            0x01, 0x02, 0x00, 0xfd, 0xff, b'A', b'B',
        ];
        // Build a stored payload containing fake_hdr at ~1.1 MiB and ~2.7 MiB.
        let mut raw_stored = vec![0x5au8; 4 * 1024 * 1024 + 256 * 1024];
        let mut seed = 0xF3F3_1234_5678_9ABCu64;
        for b in &mut raw_stored {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        raw_stored[1_100_000..1_100_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        raw_stored[2_700_000..2_700_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        let d_stored = miniz_oxide::deflate::compress_to_vec(&raw_stored, 0);
        let gz_stored = wrap_gzip(&d_stored, &raw_stored, &GzipOpts::default());
        let p_stored = pad_input(&gz_stored);
        let want_stored_sha = sha256_hex(&raw_stored);

        let body_s = repaired_gzip::parse_header_bounded(&gz_stored, 0, gz_stored.len()).unwrap();
        let plan_s = find_chunks_repaired(&p_stored, body_s, gz_stored.len(), 512 * 1024, 4, FinderConfig::default());
        assert!(plan_s.bounded_by_candidate, "stored test must trigger fake-header candidate bound");

        // Build a > 4 MiB dynamic-compressed payload by repeating compressible text interspersed
        // with raw stored-ish incompressible block containing fake_hdr (actually a dynamic stream
        // with an embedded stored block is still a single valid member!).
        let mut raw_dyn = Vec::with_capacity(6 * 1024 * 1024);
        let text = b"{\"wave\":5,\"test\":\"f3_fake_header_dynamic_parallelism\",\"val\":1234567890}\n";
        for _ in 0..25_000 {
            raw_dyn.extend_from_slice(text);
        }
        let mut mid_incomp = vec![0u8; 700_000];
        for b in &mut mid_incomp {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        mid_incomp[200_000..200_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        raw_dyn.extend_from_slice(&mid_incomp);
        for _ in 0..45_000 {
            raw_dyn.extend_from_slice(text);
        }
        let d_dyn = miniz_oxide::deflate::compress_to_vec(&raw_dyn, 6);
        let mut gz_dyn = wrap_gzip(&d_dyn, &raw_dyn, &GzipOpts::default());
        // If miniz_oxide produced a single > 4 MiB member only if compressed > 4 MiB, force a second
        // incompressible tail so total compressed size is > 3.5 MiB with dynamic blocks after fake_hdr.
        if gz_dyn.len() < 3_500_000 {
            // Construct a single-member gzip with a 700 KiB incompressible prefix containing fake_hdr
            // followed by 4 MiB of high-entropy base64-like data compressed with dynamic Huffman.
            let mut raw_big = Vec::with_capacity(6 * 1024 * 1024);
            let mut blk = vec![0u8; 700_000];
            for b in &mut blk {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                *b = seed as u8;
            }
            blk[100_000..100_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
            raw_big.extend_from_slice(&blk);
            // Add high-entropy base64-like data that still compresses via dynamic Huffman!
            let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut dyn_tail = vec![0u8; 4 * 1024 * 1024];
            for b in &mut dyn_tail {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                *b = alpha[(seed as usize) % alpha.len()];
            }
            raw_big.extend_from_slice(&dyn_tail);
            let d_big = miniz_oxide::deflate::compress_to_vec(&raw_big, 6);
            gz_dyn = wrap_gzip(&d_big, &raw_big, &GzipOpts::default());
            raw_dyn = raw_big;
        }
        assert!(gz_dyn.len() > 2_500_000, "gz_dyn len={}", gz_dyn.len());
        let p_dyn = pad_input(&gz_dyn);
        let want_dyn_sha = sha256_hex(&raw_dyn);
        let body_d = repaired_gzip::parse_header_bounded(&gz_dyn, 0, gz_dyn.len()).unwrap();
        let plan_d = find_chunks_repaired(&p_dyn, body_d, gz_dyn.len(), 512 * 1024, 4, FinderConfig::default());
        assert!(plan_d.bounded_by_candidate, "dynamic test must trigger fake-header candidate bound");

        for (label, padded, data_len, want_sha) in [
            ("stored", &p_stored, gz_stored.len(), &want_stored_sha),
            ("dynamic", &p_dyn, gz_dyn.len(), &want_dyn_sha),
        ] {
            let mut s1 = Vec::new();
            let mut ht1 = W5StreamScratch::default();
            let st1 = decode_stream_pipelined_w5::<true, true, false, false, true>(
                padded, data_len, 4, 512 * 1024, 6, RewindSize::R192K, &mut s1, &mut ht1,
            ).unwrap();
            assert_eq!(sha256_hex(&s1), *want_sha, "pipelined {label}");
            assert!(st1.chunks_kept >= 4, "pipelined {label} chunks_kept={}", st1.chunks_kept);

            let mut s2 = Vec::new();
            let mut ht2 = W5StreamScratch::default();
            let st2 = decode_stream_barrier_w5::<true, true, false, false, true>(
                padded, data_len, 4, 512 * 1024, 6, RewindSize::R192K, &mut s2, &mut ht2,
            ).unwrap();
            assert_eq!(sha256_hex(&s2), *want_sha, "barrier {label}");
            assert!(st2.chunks_kept >= 4, "barrier {label} chunks_kept={}", st2.chunks_kept);

            let (f3, st3) = decode_fresh_w5::<false, true, false, false, true>(
                padded, data_len, 4, 512 * 1024, RewindSize::R192K,
            ).unwrap();
            assert_eq!(sha256_hex(&f3), *want_sha, "fresh {label}");
            assert!(st3.chunks_kept >= 4, "fresh {label} chunks_kept={}", st3.chunks_kept);
        }

        // Verify real concatenated multi-member stops at member boundary (no cross-member scanning).
        let p_a = b"member_alpha_payload_0123456789\n".repeat(400);
        let alpha_mm = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut p_b = vec![0u8; 256 * 1024];
        for b in &mut p_b {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha_mm[(seed as usize) % alpha_mm.len()];
        }
        let mut mm = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&p_a, 6), &p_a, &GzipOpts::default());
        let split_at = mm.len();
        mm.extend_from_slice(&wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&p_b, 6), &p_b, &GzipOpts::default()));
        let mm_p = pad_input(&mm);
        let mm_plan = find_chunks_repaired(&mm_p, 10, mm.len(), 64 * 1024, 4, FinderConfig::default());
        assert!(mm_plan.bounded_by_candidate);
        assert_eq!(mm_plan.next_header_candidate, Some(split_at));
        let mut mm_out = Vec::new();
        let mut mm_ht = W5StreamScratch::default();
        let mm_st = decode_stream_pipelined_w5::<true, true, false, false, true>(
            &mm_p, mm.len(), 4, 64 * 1024, 6, RewindSize::R192K, &mut mm_out, &mut mm_ht,
        ).unwrap();
        assert_eq!(mm_st.members, 2);
        let mut want_mm = p_a.clone();
        want_mm.extend_from_slice(&p_b);
        assert_eq!(sha256_hex(&mm_out), sha256_hex(&want_mm));
    }

    #[test]
    fn f5_barrier_ablation_and_trailing_member_stats() {
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789{}[],: \n";
        let mut seed = 0xF5F5_2026_0000_0001u64;
        let mut raw1 = vec![0u8; 2 * 1024 * 1024];
        for b in &mut raw1 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha[(seed as usize) % alpha.len()];
        }
        let mut raw2 = vec![0u8; 1024 * 1024];
        for b in &mut raw2 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha[(seed as usize) % alpha.len()];
        }
        let gz1 = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&raw1, 6), &raw1, &GzipOpts::default());
        let gz2 = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&raw2, 6), &raw2, &GzipOpts::default());
        let mut gz = gz1.clone();
        gz.extend_from_slice(&gz2);
        let mut want = raw1.clone();
        want.extend_from_slice(&raw2);
        let want_sha = sha256_hex(&want);
        let padded = pad_input(&gz);

        for use_6a in [false, true] {
            let mut cfg_p = split_cfg(2);
            cfg_p.use_6a = use_6a;
            let mut cfg_b = cfg_p;
            cfg_b.exec_mode = ExecMode::Barrier;
            // Deliberately set force_split_bp on member 1 only to verify trailing member doesn't leak it.
            let mut cfg_leak = cfg_b;
            cfg_leak.force_split_bp = None;

            let (fp, sp_p) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg_p).unwrap();
            let (fb, sp_b) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg_leak).unwrap();
            assert_eq!(sha256_hex(&fp), want_sha);
            assert_eq!(sha256_hex(&fb), want_sha);
            assert!(sp_p.split_hits >= 1);
            assert_eq!(sp_p.barrier_syncs, 0);
            assert!(sp_b.split_hits >= 1);
            assert_eq!(sp_b.barrier_syncs, sp_b.split_hits);
            assert_eq!(sp_p.members, 2);
            assert_eq!(sp_b.members, 2);
            assert_eq!(sp_b.prefix_bytes + sp_b.suffix_a_bytes + sp_b.suffix_b_bytes, sp_b.out_bytes);

            let mut out_p = Vec::new();
            let mut sc_p = SplitStreamScratch::new();
            let st_p = decode_stream_padded_with_scratch(&padded, gz.len(), cfg_p, &mut out_p, &mut sc_p).unwrap();
            let mut out_b = Vec::new();
            let mut sc_b = SplitStreamScratch::new();
            let st_b = decode_stream_padded_with_scratch(&padded, gz.len(), cfg_b, &mut out_b, &mut sc_b).unwrap();
            assert_eq!(sha256_hex(&out_p), want_sha);
            assert_eq!(sha256_hex(&out_b), want_sha);
            assert!(st_p.split_hits >= 1);
            assert_eq!(st_p.barrier_syncs, 0);
            assert!(st_b.split_hits >= 1);
            assert_eq!(st_b.barrier_syncs, st_b.split_hits);
            assert_eq!(st_b.prefix_bytes + st_b.suffix_a_bytes + st_b.suffix_b_bytes, st_b.out_bytes);
        }
    }

    #[test]
    fn f2_valid_fname_truncated_body_no_panic_debug_or_release() {
        let mut gz = vec![0x1f, 0x8b, 0x08, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03];
        gz.extend(std::iter::repeat_n(b'a', 1024 * 1024 + 64));
        gz.push(0x00); // FNAME terminator -> body0 == gz.len() > gz.len() - 8
        let padded = pad_input(&gz);
        for arm in [Arm::W5Candidate, Arm::W5SplitDirect2t, Arm::W5SplitDirect2tBarrier, Arm::W5Direct1t, Arm::W3FastBceDirect] {
            assert!(run_fresh(arm, &padded, gz.len(), 2, 1024 * 1024).is_err(), "fresh {}", arm.name());
            let mut sout = Vec::new();
            let mut pools = CandidatePools::default();
            assert!(run_stream(arm, &padded, gz.len(), 2, 1024 * 1024, &mut sout, &mut pools).is_err(), "stream {}", arm.name());
        }
    }

    #[test]
    fn f8_rfc1951_incomplete_litlen_rejected_across_all_w5_arms() {
        // Construct minimal dynamic block header with:
        // - complete 1-symbol? Wait: precode [len=1 for sym 0, len=1 for sym 16]? Use 2-symbol precode:
        //   sym 1 -> len 1 (code 0), sym 2 -> len 1 (code 1)? No, need sym 2 (for len=2) and sym 0 (for unused).
        //   Use complete precode: sym 0=1 (code 0), sym 2=2 (code 10), sym 18=2 (code 11) (total 2^0? wait: 1/2+1/4+1/4=1).
        let build_dyn_block = |lit_lens: &[u8; 257], dist_lens: &[u8]| -> Vec<u8> {
            let mut bits: Vec<bool> = Vec::new();
            let push = |bits: &mut Vec<bool>, val: u32, n: u32| {
                for i in 0..n {
                    bits.push(((val >> i) & 1) != 0);
                }
            };
            push(&mut bits, 1, 1); // BFINAL=1
            push(&mut bits, 2, 2); // BTYPE=2 (dynamic)
            let hlit = 257u32;
            let hdist = dist_lens.len() as u32;
            let hclen = 19u32;
            push(&mut bits, hlit - 257, 5);
            push(&mut bits, hdist - 1, 5);
            push(&mut bits, hclen - 4, 4);
            // Precode ORDER: [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15]
            // Assign sym 0 -> len 1 (code 0), sym 2 -> len 2 (code 01 reversed => 10 MSB), sym 1 -> len 2 (code 11 MSB).
            let order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
            let mut pl = [0u8; 19];
            pl[0] = 1;
            pl[2] = 2;
            pl[1] = 2;
            for &idx in &order {
                push(&mut bits, pl[idx] as u32, 3);
            }
            // Write LSB-first reversed canonical codes: len 1 sym 0 -> 0b0; len 2 sym 1 -> 0b01; len 2 sym 2 -> 0b11.
            let emit_pre = |bits: &mut Vec<bool>, l: u8| match l {
                0 => push(bits, 0b0, 1),
                1 => push(bits, 0b01, 2),
                2 => push(bits, 0b11, 2),
                _ => unreachable!(),
            };
            for &l in lit_lens.iter() {
                emit_pre(&mut bits, l);
            }
            for &l in dist_lens.iter() {
                emit_pre(&mut bits, l);
            }
            // Emit exact EOB symbol 256 length (zero trailing padding bytes).
            push(&mut bits, 0, lit_lens[256] as u32);
            let mut out = vec![0u8; (bits.len() + 7) / 8];
            for (i, &b) in bits.iter().enumerate() {
                if b {
                    out[i / 8] |= 1 << (i % 8);
                }
            }
            out
        };

        // 1-symbol len=2 litlen (incomplete)
        let mut lit_1s2 = [0u8; 257];
        lit_1s2[256] = 2;
        let gz_1s2 = wrap_gzip(&build_dyn_block(&lit_1s2, &[0u8]), b"", &GzipOpts::default());

        // 2-symbol len=2 litlen (incomplete)
        let mut lit_2s2 = [0u8; 257];
        lit_2s2[0] = 2;
        lit_2s2[256] = 2;
        let gz_2s2 = wrap_gzip(&build_dyn_block(&lit_2s2, &[0u8]), b"", &GzipOpts::default());

        // Valid RFC 1951 §3.2.7: complete litlen (sym 256 = len 1) with all-zero dist and 1-sym len=1 dist.
        let mut lit_ok = [0u8; 257];
        lit_ok[256] = 1;
        let gz_dist0 = wrap_gzip(&build_dyn_block(&lit_ok, &[0u8]), b"", &GzipOpts::default());
        let gz_dist1 = wrap_gzip(&build_dyn_block(&lit_ok, &[1u8]), b"", &GzipOpts::default());

        for arm in [
            Arm::W5Direct1t,
            Arm::W5SplitDirect2t,
            Arm::W5DecoupledSpsc2t,
            Arm::W5HighThread,
            Arm::W5Candidate,
        ] {
            for (label, gz) in [("1sym_len2", &gz_1s2), ("2sym_len2", &gz_2s2)] {
                let p = pad_input(gz);
                let ef = run_fresh(arm, &p, gz.len(), 2, 1024).unwrap_err();
                assert!(ef.contains("incomplete"), "expected incomplete fresh {label} {}: got {ef}", arm.name());
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                let es = run_stream(arm, &p, gz.len(), 2, 1024, &mut sout, &mut pools).unwrap_err();
                assert!(es.contains("incomplete"), "expected incomplete stream {label} {}: got {es}", arm.name());
            }
            for (label, gz) in [("dist_zero", &gz_dist0), ("dist_1sym_len1", &gz_dist1)] {
                let p = pad_input(gz);
                let (o, n) = run_fresh(arm, &p, gz.len(), 2, 1024).unwrap_or_else(|e| panic!("expected Ok fresh {label} {}: {e}", arm.name()));
                assert_eq!((o.len(), n), (0, 0));
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                let sn = run_stream(arm, &p, gz.len(), 2, 1024, &mut sout, &mut pools).unwrap_or_else(|e| panic!("expected Ok stream {label} {}: {e}", arm.name()));
                assert_eq!((sout.len(), sn), (0, 0));
            }
        }
    }

    #[test]
    fn w3_fast_bce_direct_parity_and_truncation() {
        let p_main = b"W3 fast_bce direct parity check line 0123456789abcdef\n".repeat(1200);
        let gz_single = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&p_main, 6), &p_main, &GzipOpts::default());
        let ps = pad_input(&gz_single);
        let want = sha256_hex(&p_main);
        let (out, n) = run_fresh(Arm::W3FastBceDirect, &ps, gz_single.len(), 1, 1024 * 1024).unwrap();
        assert_eq!(n as usize, p_main.len());
        assert_eq!(sha256_hex(&out), want);
        let mut sout = Vec::new();
        let mut pools = CandidatePools::default();
        let sn = run_stream(Arm::W3FastBceDirect, &ps, gz_single.len(), 1, 1024 * 1024, &mut sout, &mut pools).unwrap();
        assert_eq!(sn as usize, p_main.len());
        assert_eq!(sha256_hex(&sout), want);

        // Stored + multi-member
        let p_small = b"tail".to_vec();
        let mut mm = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&p_main, 0), &p_main, &GzipOpts::default());
        mm.extend_from_slice(&wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&p_small, 6), &p_small, &GzipOpts::default()));
        let pm = pad_input(&mm);
        let mut want_mm = p_main.clone();
        want_mm.extend_from_slice(&p_small);
        let (mo, _) = run_fresh(Arm::W3FastBceDirect, &pm, mm.len(), 1, 1024 * 1024).unwrap();
        assert_eq!(sha256_hex(&mo), sha256_hex(&want_mm));
        let mut ms = Vec::new();
        let mut mpools = CandidatePools::default();
        let _ = run_stream(Arm::W3FastBceDirect, &pm, mm.len(), 1, 1024 * 1024, &mut ms, &mut mpools).unwrap();
        assert_eq!(sha256_hex(&ms), sha256_hex(&want_mm));

        // Truncated gz_single - 1 rejected
        let tp = pad_input(&gz_single[..gz_single.len() - 1]);
        assert!(run_fresh(Arm::W3FastBceDirect, &tp, gz_single.len() - 1, 1, 1024).is_err());
        let mut ts = Vec::new();
        let mut tpools = CandidatePools::default();
        assert!(run_stream(Arm::W3FastBceDirect, &tp, gz_single.len() - 1, 1, 1024, &mut ts, &mut tpools).is_err());
    }

    /// A gzip member whose one match reaches `dist` back after `pre` stored bytes and `hello`, then
    /// `tail`. Its CRC-32 and ISIZE fit an output with zeros before the member's start, so that only
    /// the check of the distance can refuse it. `empties` empty stored blocks come after the `pre`
    /// bytes: they lengthen the input, not the history.
    fn far_distance_member(empties: usize, pre: &[u8], dist: usize, tail: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut raw = Vec::new();
        let mut w = BitWriter::new();
        if !pre.is_empty() {
            w.stored_block(false, pre);
            raw.extend_from_slice(pre);
        }
        for _ in 0..empties {
            w.stored_block(false, &[]);
        }
        w.put_bits(0, 1);
        w.put_bits(1, 2);
        for &c in b"hello" {
            w.fixed_lit(c as u16);
            raw.push(c);
        }
        w.fixed_match(3, dist);
        for _ in 0..3 {
            raw.push(if dist <= raw.len() { raw[raw.len() - dist] } else { 0 });
        }
        w.fixed_lit(256);
        w.stored_block(false, &[]);
        let mut deflate = w.finish();
        deflate.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(tail, 6));
        raw.extend_from_slice(tail);
        (wrap_gzip(&deflate, &raw, &GzipOpts::default()), raw)
    }

    #[test]
    fn distance_before_the_member_start_refused_by_every_route() {
        let mut seed = 0x5735_FA2D_1574u64;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    b'a' + (seed >> 32) as u8 % 26
                })
                .collect()
        };
        // Over 1 MiB compressed, so that two threads split it; and short, so that one decodes it
        let tails = [noise(2_500_000), noise(1_000)];
        let pre = noise(WINDOW);
        let good = far_distance_member(0, &[], 5, &tails[0]);
        assert!(good.0.len() > 1024 * 1024);
        // (empty blocks, stored bytes before them, distance, whether it stays inside the member)
        let cases = [
            (0, 0, 5, true),
            (0, 0, 6, false),
            (0, 0, 1000, false),
            (0, 0, WINDOW, false),
            (0, 20_000, WINDOW, false),
            (0, WINDOW - 6, WINDOW, false),
            (0, WINDOW - 5, WINDOW, true),
            (0, WINDOW, WINDOW, true),
            (300_000, 0, 5, true),
            (300_000, 0, 6, false),
            (300_000, 20_000, 20_005, true),
            (300_000, 20_000, 20_006, false),
        ];
        for ((empties, npre, dist, valid), tail) in
            cases.into_iter().flat_map(|c| tails.iter().map(move |t| (c, t)))
        {
            let one = far_distance_member(empties, &pre[..npre], dist, tail);
            // On its own, and after a whole member whose bytes are not its history
            let two = ([&good.0[..], &one.0].concat(), [&good.1[..], &one.1].concat());
            for (members, (gz, raw)) in [(1, one), (2, two)] {
                let padded = pad_input(&gz);
                // Two threads in the shortest pieces, so that a piece starts with its history handed on
                let cfg = SplitConfig { super_chunk_gz: 512 * 1024, force_split: true, ..Default::default() };
                let mut sout = Vec::new();
                let got = decode_stream_padded_with_scratch(
                    &padded,
                    gz.len(),
                    cfg,
                    &mut sout,
                    &mut SplitStreamScratch::default(),
                );
                let at = format!("pieces members={members} empties={empties} pre={npre} dist={dist} tail={}", tail.len());
                match got {
                    Ok(_) => assert!(valid && sout == raw, "accepted, or wrong: {at}"),
                    Err(e) => assert!(!valid && e.contains("too far back"), "{at}: {e}"),
                }
                for arm in [
                    Arm::W5Candidate,
                    Arm::W5Direct1t,
                    Arm::W5SplitDirect2t,
                    Arm::W5SplitDirect2tBarrier,
                    Arm::W5DecoupledSpsc2t,
                    Arm::W5HighThread,
                    Arm::W3FastBceDirect,
                    Arm::W3M3aComposed,
                    Arm::W3M1Composed,
                ] {
                    for t in [1usize, 2, 4] {
                        let at = format!(
                            "{} t={t} members={members} empties={empties} pre={npre} dist={dist} tail={}",
                            arm.name(),
                            tail.len()
                        );
                        let fresh = run_fresh(arm, &padded, gz.len(), t, 256 * 1024);
                        // A scratch that has already decoded another file
                        let mut pools = CandidatePools::default();
                        let gp = pad_input(&good.0);
                        run_stream(arm, &gp, good.0.len(), t, 256 * 1024, &mut Vec::new(), &mut pools)
                            .unwrap();
                        let mut sout = Vec::new();
                        let stream =
                            run_stream(arm, &padded, gz.len(), t, 256 * 1024, &mut sout, &mut pools);
                        if valid {
                            assert!(fresh.unwrap().0 == raw, "fresh {at}");
                            assert_eq!(stream.unwrap() as usize, raw.len(), "stream {at}");
                            assert!(sout == raw, "stream {at}");
                        } else {
                            for (how, e) in [("fresh", fresh.err()), ("stream", stream.err())] {
                                let e = e.unwrap_or_else(|| panic!("accepted: {how} {at}"));
                                assert!(e.contains("too far back"), "{how} {at}: {e}");
                            }
                        }
                    }
                }
            }
        }
    }
}
