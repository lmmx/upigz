#![forbid(unsafe_code)]
//! Wave 6 Discovery Candidate (`upigz_w6_candidate`).
//!
//! Composes and isolates exact safe-Rust mechanisms derived from the calibrated
//! instruction model (`frozen_primitive_prices_v2.json`) and physical W3 i9-10900K
//! residuals (`832366c2`):
//! - `W6-M1`: exact L2-resident 192 KiB `RingLinear` (`98_304 u16`, stride `65_214`)
//!   + fixed `copy_long_ge32_u8_l2` (`copy_from_slice`).
//! - `W6-M2`: split `worker_cv` / `writer_cv`, targeted `notify_one()`, worker cap,
//!   and single fused `std::thread::scope` per member.
//! - `W6-M2c`: persistent epoch-based worker pool inside `W6StreamScratch` (ablation).
//! - `W6-M3`: stream-agnostic adaptive chunk sizing (`AdaptiveW6` / `FixedQuarter256k`).
//! - `W6-M4`: exact 5-byte-per-`u64` SWAR stored-block detector + parallel member-header scan.
//! - `W6-M5`: zero-copy `DirectDecoder` (`L4 192 KiB` ring) on calling thread for Chunk 0.
//! - `W6-M6a`: same-worker Pass-1 -> Pass-2 L2 affinity handoff.
//! - `W6-M6b`: LPT descending dispatch for Pass 1 & Pass 2 (`fresh`).
//! - `W6-M7`: single-scope flat-window single-queue high-thread `fresh` engine.
//!
//! Zero corpus sniffing; retains W5 `direct_1t` (`t=1` & bypass) and `split_direct_2t` (`t=2`).

pub mod dispatch;
pub mod fast_tables;
pub mod fresh_w6;
pub mod l2_copy;
pub mod pipeline;
pub mod sftok_ext;
pub mod sftok_parplay;
pub mod swar_finder;
pub mod tokens;

use std::io::Write;
use std::sync::Arc;

use dispatch::{effective_chunk_bytes, select_path, ChunkPolicy, SelectedPath};
use fresh_w6::{decode_fresh_w3_with_swar_finder, decode_fresh_w6, W6FreshConfig};
use pipeline::{decode_stream_w6, decode_stream_w6_arc, SfTokPolicy, W6PipeConfig, W6RunStats, W6StreamScratch};
use upigz_w5_candidate::{
    pad_input as w5_pad_input, run_fresh as w5_run_fresh, run_stream as w5_run_stream,
    Arm as W5Arm, CandidatePools as W5CandidatePools,
};

pub type Err = &'static str;

pub const W6_DEFAULT_CHUNK_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    // Reference arms (vendored unchanged from cc8d2643)
    W3M3aComposed,
    W3FastBceDirect,
    W5Candidate,
    W5HighThread,
    W5SplitDirect2t,
    W5Direct1t,
    // Isolated W6 mechanism ablations
    W6M1,
    W6M2,
    W6M2c,
    W6M3a,
    W6M3b,
    W6M4,
    W6M4B0,
    W6M4B4k,
    W6M5,
    W6M6a,
    W6M6b,
    W6M7,
    // Non-bypassed explicit W6-CP2 HT engines
    W6StreamHt,
    W6StreamHtSfTokLastDirect,
    W6StreamHtSfTokLastSlab,
    W6StreamHtSfTokDirect,
    W6StreamHtSfTokSlab,
    W6StreamHtSfTokAllDirect,
    W6StreamHtSfTokAllSlab,
    W6StreamHtProbe384kLast,
    W6StreamHtProbe384kSel,
    W6StreamHtProbe384kAll,
    W6StreamHtS1iLast,
    W6StreamHtS1iSel,
    W6StreamHtS1iAll,
    W6StreamHtProbe384kHalf,
    W6StreamHtProbe384kTwoThirds,
    W6StreamHtProbe384kBt,
    W6StreamHtProbe384kBtBudget,
    W6StreamHtProbe384kFwdPhi,
    W6StreamHtProbe384kBtLate,
    W6StreamHtProbe384kS1Late,
    W6StreamHtProbe384kEvenHalf,
    W6StreamHtProbe384kIf1,
    W6StreamHtProbe384kIf1W1,
    W6StreamHtProbe384kIf1Late,
    W6StreamHtProbe384kSelPrio,
    W6StreamHtProbe384kEvenHalfLate,
    W6StreamHtProbe384kSelLate,
    W6FreshW3Swar,
    // Composed W6-CP2 candidate
    W6Candidate,
}

impl Arm {
    pub fn name(self) -> &'static str {
        match self {
            Arm::W3M3aComposed => "w3_m3a_lin_composed",
            Arm::W3FastBceDirect => "w3_fast_bce_direct",
            Arm::W5Candidate => "w5_candidate",
            Arm::W5HighThread => "w5_highthread",
            Arm::W5SplitDirect2t => "w5_split_direct_2t",
            Arm::W5Direct1t => "w5_direct_1t",
            Arm::W6M1 => "w6_m1",
            Arm::W6M2 => "w6_m2",
            Arm::W6M2c => "w6_m2c",
            Arm::W6M3a => "w6_m3a",
            Arm::W6M3b => "w6_m3b",
            Arm::W6M4 => "w6_m4",
            Arm::W6M4B0 => "w6_m4_b0",
            Arm::W6M4B4k => "w6_m4_b4k",
            Arm::W6M5 => "w6_m5",
            Arm::W6M6a => "w6_m6a",
            Arm::W6M6b => "w6_m6b",
            Arm::W6M7 => "w6_m7",
            Arm::W6StreamHt => "w6_stream_ht",
            Arm::W6StreamHtSfTokLastDirect => "w6_stream_ht_sftok_last_direct",
            Arm::W6StreamHtSfTokLastSlab => "w6_stream_ht_sftok_last_slab",
            Arm::W6StreamHtSfTokDirect => "w6_stream_ht_sftok_direct",
            Arm::W6StreamHtSfTokSlab => "w6_stream_ht_sftok_slab",
            Arm::W6StreamHtSfTokAllDirect => "w6_stream_ht_sftok_all_direct",
            Arm::W6StreamHtSfTokAllSlab => "w6_stream_ht_sftok_all_slab",
            Arm::W6StreamHtProbe384kLast => "w6_stream_ht_probe384k_last",
            Arm::W6StreamHtProbe384kSel => "w6_stream_ht_probe384k_sel",
            Arm::W6StreamHtProbe384kAll => "w6_stream_ht_probe384k_all",
            Arm::W6StreamHtS1iLast => "w6_stream_ht_s1i_last",
            Arm::W6StreamHtS1iSel => "w6_stream_ht_s1i_sel",
            Arm::W6StreamHtS1iAll => "w6_stream_ht_s1i_all",
            Arm::W6StreamHtProbe384kHalf => "w6_stream_ht_probe384k_half",
            Arm::W6StreamHtProbe384kTwoThirds => "w6_stream_ht_probe384k_twothirds",
            Arm::W6StreamHtProbe384kBt => "w6_stream_ht_probe384k_bt",
            Arm::W6StreamHtProbe384kBtBudget => "w6_stream_ht_probe384k_bt_budget",
            Arm::W6StreamHtProbe384kFwdPhi => "w6_stream_ht_probe384k_fwdphi",
            Arm::W6StreamHtProbe384kBtLate => "w6_stream_ht_probe384k_bt_late",
            Arm::W6StreamHtProbe384kS1Late => "w6_stream_ht_probe384k_s1late",
            Arm::W6StreamHtProbe384kEvenHalf => "w6_stream_ht_probe384k_ehalf",
            Arm::W6StreamHtProbe384kIf1 => "w6_stream_ht_probe384k_if1",
            Arm::W6StreamHtProbe384kIf1W1 => "w6_stream_ht_probe384k_if1_w1",
            Arm::W6StreamHtProbe384kIf1Late => "w6_stream_ht_probe384k_if1_late",
            Arm::W6StreamHtProbe384kSelPrio => "w6_stream_ht_probe384k_sel_prio",
            Arm::W6StreamHtProbe384kEvenHalfLate => "w6_stream_ht_probe384k_ehalf_late",
            Arm::W6StreamHtProbe384kSelLate => "w6_stream_ht_probe384k_sel_late",
            Arm::W6FreshW3Swar => "w6_fresh_w3_swar",
            Arm::W6Candidate => "w6_candidate",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "w3_m3a_lin_composed" => Some(Arm::W3M3aComposed),
            "w3_fast_bce_direct" => Some(Arm::W3FastBceDirect),
            "w5_candidate" => Some(Arm::W5Candidate),
            "w5_highthread" => Some(Arm::W5HighThread),
            "w5_split_direct_2t" => Some(Arm::W5SplitDirect2t),
            "w5_direct_1t" => Some(Arm::W5Direct1t),
            "w6_m1" => Some(Arm::W6M1),
            "w6_m2" => Some(Arm::W6M2),
            "w6_m2c" => Some(Arm::W6M2c),
            "w6_m3a" => Some(Arm::W6M3a),
            "w6_m3b" => Some(Arm::W6M3b),
            "w6_m4" => Some(Arm::W6M4),
            "w6_m4_b0" => Some(Arm::W6M4B0),
            "w6_m4_b4k" => Some(Arm::W6M4B4k),
            "w6_m5" => Some(Arm::W6M5),
            "w6_m6a" => Some(Arm::W6M6a),
            "w6_m6b" => Some(Arm::W6M6b),
            "w6_m7" => Some(Arm::W6M7),
            "w6_stream_ht" => Some(Arm::W6StreamHt),
            "w6_stream_ht_sftok_last_direct" => Some(Arm::W6StreamHtSfTokLastDirect),
            "w6_stream_ht_sftok_last_slab" => Some(Arm::W6StreamHtSfTokLastSlab),
            "w6_stream_ht_sftok_direct" => Some(Arm::W6StreamHtSfTokDirect),
            "w6_stream_ht_sftok_slab" => Some(Arm::W6StreamHtSfTokSlab),
            "w6_stream_ht_sftok_all_direct" => Some(Arm::W6StreamHtSfTokAllDirect),
            "w6_stream_ht_sftok_all_slab" => Some(Arm::W6StreamHtSfTokAllSlab),
            "w6_stream_ht_probe384k_last" => Some(Arm::W6StreamHtProbe384kLast),
            "w6_stream_ht_probe384k_sel" => Some(Arm::W6StreamHtProbe384kSel),
            "w6_stream_ht_probe384k_all" => Some(Arm::W6StreamHtProbe384kAll),
            "w6_stream_ht_s1i_last" => Some(Arm::W6StreamHtS1iLast),
            "w6_stream_ht_s1i_sel" => Some(Arm::W6StreamHtS1iSel),
            "w6_stream_ht_s1i_all" => Some(Arm::W6StreamHtS1iAll),
            "w6_stream_ht_probe384k_half" => Some(Arm::W6StreamHtProbe384kHalf),
            "w6_stream_ht_probe384k_twothirds" => Some(Arm::W6StreamHtProbe384kTwoThirds),
            "w6_stream_ht_probe384k_bt" => Some(Arm::W6StreamHtProbe384kBt),
            "w6_stream_ht_probe384k_bt_budget" => Some(Arm::W6StreamHtProbe384kBtBudget),
            "w6_stream_ht_probe384k_fwdphi" => Some(Arm::W6StreamHtProbe384kFwdPhi),
            "w6_stream_ht_probe384k_bt_late" => Some(Arm::W6StreamHtProbe384kBtLate),
            "w6_stream_ht_probe384k_s1late" => Some(Arm::W6StreamHtProbe384kS1Late),
            "w6_stream_ht_probe384k_ehalf" => Some(Arm::W6StreamHtProbe384kEvenHalf),
            "w6_stream_ht_probe384k_if1" => Some(Arm::W6StreamHtProbe384kIf1),
            "w6_stream_ht_probe384k_if1_w1" => Some(Arm::W6StreamHtProbe384kIf1W1),
            "w6_stream_ht_probe384k_if1_late" => Some(Arm::W6StreamHtProbe384kIf1Late),
            "w6_stream_ht_probe384k_sel_prio" => Some(Arm::W6StreamHtProbe384kSelPrio),
            "w6_stream_ht_probe384k_ehalf_late" => Some(Arm::W6StreamHtProbe384kEvenHalfLate),
            "w6_stream_ht_probe384k_sel_late" => Some(Arm::W6StreamHtProbe384kSelLate),
            "w6_fresh_w3_swar" => Some(Arm::W6FreshW3Swar),
            "w6_candidate" => Some(Arm::W6Candidate),
            _ => None,
        }
    }

    fn as_w5(self) -> Option<W5Arm> {
        match self {
            Arm::W3M3aComposed => Some(W5Arm::W3M3aComposed),
            Arm::W3FastBceDirect => Some(W5Arm::W3FastBceDirect),
            Arm::W5Candidate => Some(W5Arm::W5Candidate),
            Arm::W5HighThread => Some(W5Arm::W5HighThread),
            Arm::W5SplitDirect2t => Some(W5Arm::W5SplitDirect2t),
            Arm::W5Direct1t => Some(W5Arm::W5Direct1t),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct W6Pools {
    pub w5: W5CandidatePools,
    pub ht: W6StreamScratch,
}

impl W6Pools {
    /// Matched pool pre-initialization for apples-to-apples Cachegrind/wall accounting.
    /// Pre-allocates `cap = (threads.max(1) + 2).max(2)` `TokenSlot`s, `tail_buf`s at 2 MiB
    /// (eliminating scheduling-dependent `ensure_tail_cap` zero-fill races), and `out_buf`
    /// capacities at `2 * chunk_bytes` (`len = 0` so deterministic `resize(prefix_len, 0)` runs).
    pub fn preinit_matched(&mut self, threads: usize, chunk_bytes: usize) {
        let cap = (threads.max(1) + 2).max(2);
        self.ht.preinit_matched(W6PipeConfig::composed_cp2(), cap, chunk_bytes);
    }
}

#[inline]
pub fn pad_input(raw: &[u8]) -> Vec<u8> {
    w5_pad_input(raw)
}

#[inline]
fn check_bounds(padded: &[u8], data_len: usize) -> Result<(), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(64) {
        return Err("input missing padding");
    }
    let _ = upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded(
        &padded[..data_len],
        0,
        data_len,
    )?;
    Ok(())
}

pub fn run_fresh(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64, W6RunStats), Err> {
    if let Some(w5a) = arm.as_w5() {
        let (out, n) = w5_run_fresh(w5a, padded, data_len, threads, chunk_bytes)?;
        return Ok((out, n, W6RunStats { out_bytes: n, ..Default::default() }));
    }
    check_bounds(padded, data_len)?;
    let path = select_path(threads, data_len, chunk_bytes);
    match arm {
        Arm::W6Candidate => match path {
            SelectedPath::Direct1t => {
                let (out, n) = w5_run_fresh(W5Arm::W5Direct1t, padded, data_len, 1, chunk_bytes)?;
                Ok((out, n, W6RunStats { out_bytes: n, ..Default::default() }))
            }
            SelectedPath::SplitDirect2t => {
                let (out, n) = w5_run_fresh(W5Arm::W5SplitDirect2t, padded, data_len, 2, chunk_bytes)?;
                Ok((out, n, W6RunStats { out_bytes: n, ..Default::default() }))
            }
            SelectedPath::HighThread => {
                let (out, st) = decode_fresh_w3_with_swar_finder(padded, data_len, threads, chunk_bytes)?;
                let n = out.len() as u64;
                Ok((out, n, st))
            }
        },
        Arm::W6FreshW3Swar
        | Arm::W6StreamHt
        | Arm::W6StreamHtSfTokLastDirect
        | Arm::W6StreamHtSfTokLastSlab
        | Arm::W6StreamHtSfTokDirect
        | Arm::W6StreamHtSfTokSlab
        | Arm::W6StreamHtSfTokAllDirect
        | Arm::W6StreamHtSfTokAllSlab
        | Arm::W6StreamHtProbe384kLast
        | Arm::W6StreamHtProbe384kSel
        | Arm::W6StreamHtProbe384kAll
        | Arm::W6StreamHtS1iLast
        | Arm::W6StreamHtS1iSel
        | Arm::W6StreamHtS1iAll
        | Arm::W6StreamHtProbe384kHalf
        | Arm::W6StreamHtProbe384kTwoThirds
        | Arm::W6StreamHtProbe384kBt
        | Arm::W6StreamHtProbe384kBtBudget
        | Arm::W6StreamHtProbe384kFwdPhi
        | Arm::W6StreamHtProbe384kBtLate
        | Arm::W6StreamHtProbe384kS1Late
        | Arm::W6StreamHtProbe384kEvenHalf
        | Arm::W6StreamHtProbe384kIf1
        | Arm::W6StreamHtProbe384kIf1W1
        | Arm::W6StreamHtProbe384kIf1Late
        | Arm::W6StreamHtProbe384kSelPrio
        | Arm::W6StreamHtProbe384kEvenHalfLate
        | Arm::W6StreamHtProbe384kSelLate => {
            let (out, st) = decode_fresh_w3_with_swar_finder(padded, data_len, threads, chunk_bytes)?;
            let n = out.len() as u64;
            Ok((out, n, st))
        }
        Arm::W6M6b => {
            let cfg = W6FreshConfig::m6b_only();
            let (out, st) = decode_fresh_w6(padded, data_len, threads, chunk_bytes, cfg)?;
            let n = out.len() as u64;
            Ok((out, n, st))
        }
        Arm::W6M7 => {
            let cfg = W6FreshConfig::m7_only();
            let (out, st) = decode_fresh_w6(padded, data_len, threads, chunk_bytes, cfg)?;
            let n = out.len() as u64;
            Ok((out, n, st))
        }
        Arm::W6M3a => {
            let eff_cb = effective_chunk_bytes(ChunkPolicy::AdaptiveW6, threads, data_len, chunk_bytes, true);
            let (out, n) = w5_run_fresh(W5Arm::W3M3aComposed, padded, data_len, threads, eff_cb)?;
            Ok((out, n, W6RunStats { out_bytes: n, ..Default::default() }))
        }
        Arm::W6M3b => {
            let eff_cb = effective_chunk_bytes(ChunkPolicy::FixedQuarter256k, threads, data_len, chunk_bytes, true);
            let (out, n) = w5_run_fresh(W5Arm::W3M3aComposed, padded, data_len, threads, eff_cb)?;
            Ok((out, n, W6RunStats { out_bytes: n, ..Default::default() }))
        }
        _ => {
            // Stream-only isolated ablations fall back to exact W6 fresh `m1`/`m4` or W5 fresh HT.
            let cfg = match arm {
                Arm::W6M1 => W6FreshConfig {
                    rewind: tokens::RewindSize::R192K,
                    swar_finder: false,
                    dyn_budget_bytes: 16 * 1024,
                    lpt_order: false,
                    flat_windows: false,
                    chunk_policy: ChunkPolicy::FixedCaller,
                },
                Arm::W6M4 => W6FreshConfig {
                    rewind: tokens::RewindSize::R384KW5Bug,
                    swar_finder: true,
                    dyn_budget_bytes: 16 * 1024,
                    lpt_order: false,
                    flat_windows: false,
                    chunk_policy: ChunkPolicy::FixedCaller,
                },
                Arm::W6M4B0 => W6FreshConfig {
                    rewind: tokens::RewindSize::R384KW5Bug,
                    swar_finder: true,
                    dyn_budget_bytes: 0,
                    lpt_order: false,
                    flat_windows: false,
                    chunk_policy: ChunkPolicy::FixedCaller,
                },
                Arm::W6M4B4k => W6FreshConfig {
                    rewind: tokens::RewindSize::R384KW5Bug,
                    swar_finder: true,
                    dyn_budget_bytes: 4096,
                    lpt_order: false,
                    flat_windows: false,
                    chunk_policy: ChunkPolicy::FixedCaller,
                },
                _ => {
                    let (out, n) = w5_run_fresh(W5Arm::W5HighThread, padded, data_len, threads, chunk_bytes)?;
                    return Ok((out, n, W6RunStats { out_bytes: n, ..Default::default() }));
                }
            };
            let (out, st) = decode_fresh_w6(padded, data_len, threads, chunk_bytes, cfg)?;
            let n = out.len() as u64;
            Ok((out, n, st))
        }
    }
}

pub fn run_stream<W: Write + Send>(
    arm: Arm,
    padded: &[u8],
    padded_arc: Option<&Arc<[u8]>>,
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    sink: &mut W,
    pools: &mut W6Pools,
) -> Result<(u64, W6RunStats), Err> {
    if let Some(w5a) = arm.as_w5() {
        let n = w5_run_stream(w5a, padded, data_len, threads, chunk_bytes, sink, &mut pools.w5)?;
        return Ok((n, W6RunStats { out_bytes: n, ..Default::default() }));
    }
    check_bounds(padded, data_len)?;
    let cap = (threads.max(1) + 2).max(2);
    let path = select_path(threads, data_len, chunk_bytes);
    let (cfg, eff_cb) = match arm {
        Arm::W6Candidate => match path {
            SelectedPath::Direct1t => {
                let n = w5_run_stream(W5Arm::W5Direct1t, padded, data_len, 1, chunk_bytes, sink, &mut pools.w5)?;
                return Ok((n, W6RunStats { out_bytes: n, ..Default::default() }));
            }
            SelectedPath::SplitDirect2t => {
                let n = w5_run_stream(W5Arm::W5SplitDirect2t, padded, data_len, 2, chunk_bytes, sink, &mut pools.w5)?;
                return Ok((n, W6RunStats { out_bytes: n, ..Default::default() }));
            }
            SelectedPath::HighThread => {
                let cb = effective_chunk_bytes(ChunkPolicy::AdaptiveW6, threads, data_len, chunk_bytes, false);
                (W6PipeConfig::composed_cp2(), cb)
            }
        },
        Arm::W6StreamHt | Arm::W6FreshW3Swar => (W6PipeConfig::composed_cp2(), chunk_bytes),
        Arm::W6StreamHtSfTokLastDirect => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::LastOnlyDirect), chunk_bytes),
        Arm::W6StreamHtSfTokLastSlab => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::LastOnlySlab), chunk_bytes),
        Arm::W6StreamHtSfTokDirect => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::SelectiveDirect), chunk_bytes),
        Arm::W6StreamHtSfTokSlab => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::SelectiveSlab), chunk_bytes),
        Arm::W6StreamHtSfTokAllDirect => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::AllSpecDirect), chunk_bytes),
        Arm::W6StreamHtSfTokAllSlab => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::AllSpecSlab), chunk_bytes),
        Arm::W6StreamHtProbe384kLast => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kLast), chunk_bytes),
        Arm::W6StreamHtProbe384kSel => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kSelective), chunk_bytes),
        Arm::W6StreamHtProbe384kAll => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kAll), chunk_bytes),
        Arm::W6StreamHtS1iLast => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::S1InlineLast), chunk_bytes),
        Arm::W6StreamHtS1iSel => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::S1InlineSelective), chunk_bytes),
        Arm::W6StreamHtS1iAll => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::S1InlineAll), chunk_bytes),
        Arm::W6StreamHtProbe384kHalf => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kHalf), chunk_bytes),
        Arm::W6StreamHtProbe384kTwoThirds => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kTwoThirds), chunk_bytes),
        Arm::W6StreamHtProbe384kBt => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kAllBt), chunk_bytes),
        Arm::W6StreamHtProbe384kBtBudget => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kAllBtBudget), chunk_bytes),
        Arm::W6StreamHtProbe384kFwdPhi => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kAllFwdPhi), chunk_bytes),
        Arm::W6StreamHtProbe384kBtLate => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kAllBtLate), chunk_bytes),
        Arm::W6StreamHtProbe384kS1Late => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kAllS1Late), chunk_bytes),
        Arm::W6StreamHtProbe384kEvenHalf => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kEvenHalf), chunk_bytes),
        Arm::W6StreamHtProbe384kIf1 => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kInFlight1), chunk_bytes),
        Arm::W6StreamHtProbe384kIf1W1 => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kInFlight1W1), chunk_bytes),
        Arm::W6StreamHtProbe384kIf1Late => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kInFlight1Late), chunk_bytes),
        Arm::W6StreamHtProbe384kSelPrio => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kSelPrio), chunk_bytes),
        Arm::W6StreamHtProbe384kEvenHalfLate => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kEvenHalfLate), chunk_bytes),
        Arm::W6StreamHtProbe384kSelLate => (W6PipeConfig::composed_cp2_sftok(SfTokPolicy::Probe384kSelLate), chunk_bytes),
        Arm::W6M1 => (W6PipeConfig::m1_only(), chunk_bytes),
        Arm::W6M2 => (W6PipeConfig::m2_only(), chunk_bytes),
        Arm::W6M2c => (W6PipeConfig::m2c_only(), chunk_bytes),
        Arm::W6M3a => {
            let cb = effective_chunk_bytes(ChunkPolicy::AdaptiveW6, threads, data_len, chunk_bytes, false);
            (W6PipeConfig::w5_baseline(), cb)
        }
        Arm::W6M3b => {
            let cb = effective_chunk_bytes(ChunkPolicy::FixedQuarter256k, threads, data_len, chunk_bytes, false);
            (W6PipeConfig::w5_baseline(), cb)
        }
        Arm::W6M4 => (W6PipeConfig::m4_only(16 * 1024), chunk_bytes),
        Arm::W6M4B0 => (W6PipeConfig::m4_only(0), chunk_bytes),
        Arm::W6M4B4k => (W6PipeConfig::m4_only(4096), chunk_bytes),
        Arm::W6M5 => (W6PipeConfig::m5_only(), chunk_bytes),
        Arm::W6M6a => (W6PipeConfig::m6a_only(), chunk_bytes),
        Arm::W6M6b | Arm::W6M7 => (W6PipeConfig::w5_baseline(), chunk_bytes),
        _ => unreachable!(),
    };
    let st = if cfg.persistent_pool {
        if let Some(arc) = padded_arc {
            decode_stream_w6_arc(Arc::clone(arc), data_len, threads, eff_cb, cap, cfg, sink, &mut pools.ht)?
        } else {
            decode_stream_w6(padded, data_len, threads, eff_cb, cap, cfg, sink, &mut pools.ht)?
        }
    } else {
        decode_stream_w6(padded, data_len, threads, eff_cb, cap, cfg, sink, &mut pools.ht)?
    };
    Ok((st.out_bytes, st))
}
