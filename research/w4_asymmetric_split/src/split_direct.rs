//! Asymmetric `Split-Direct` Hybrid 2T decoder (`#![forbid(unsafe_code)]`).
//!
//! Protocol (single member or bounded super-chunk `[start_bp .. stop_bp]`):
//! 1. Core 0 decodes `[start_bp .. s_1]` directly in 1 pass (`direct_u8` + L2-hot striped
//!    CRC-32; zero finder, zero `RingLinear`, zero tokens, zero replay).
//! 2. Core 1 runs a 1-point finder starting at `start_bp + f* * (stop_bp - start_bp)` to the
//!    first valid block boundary `s_1`, validates `s_1` by running speculative Pass 1 on
//!    `[s_1 .. mid]` (`tok_a`, `phi_mid`), publishes `s_1` (so Core 0 stops at `s_1` iff it
//!    lands on the exact bit position!), and runs Pass 1 on `[mid .. stop_bp]` (`tok_b`, `phi_end`).
//!    - If `s_1` fails Pass 1, Core 1 advances `scan_from = s_1 + 1` and retries up to
//!      `max_fp_retries` times before publishing `S1_NONE` (graceful 1T direct fallback).
//!    - If Core 0 crosses `s_1` without landing on it (false positive!), Core 0 sets
//!      `abort_c1` and continues decoding directly to EOF / `stop_bp` (zero error!).
//! 3. Handoff & Phase B:
//!    - In `ExecMode::Pipelined`, Core 0 IMMEDIATELY replays `tok_a` from `W(s_1)` while Core 1
//!      concurrently computes `W(mid) = resolve_phi_valid(phi_mid, W(s_1))` and replays `tok_b`.
//!    - In `ExecMode::Barrier` (ablation control), `resolve_phi_valid` runs serially before
//!      either core begins Phase B replay.
//! 4. Exact CRC-32 combine (`prefix || a || b`) + strict RFC 1952 trailer verification.

use crate::direct_u8::{
    DirectDecoder, DirectOutcome, SplitHook, S1_NONE, S1_PENDING, WINDOW,
};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::lut_finder::{find_stored_block, lut_find_block_nibble, Lut16Nibble};
use upigz_integration_candidate::m3a::fast::Err;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream,
};

/// Frozen stream-agnostic minimax split fraction from CP1 (`PRICE_MODEL.md`).
pub const F_DEFAULT: f64 = 0.57;
/// Small-member bypass threshold (compressed bytes) below which 1T `direct_u8` runs directly.
pub const SMALL_FALLBACK_GZ: usize = 512 * 1024;
/// Bounded super-chunk window size (compressed bytes) for streaming mode.
pub const SUPER_CHUNK_GZ: usize = 8 * 1024 * 1024;

static SHARED_LUT: OnceLock<Lut16Nibble> = OnceLock::new();

#[inline]
pub fn shared_lut() -> &'static Lut16Nibble {
    SHARED_LUT.get_or_init(Lut16Nibble::new)
}

/// Phase-B handoff execution mode (for CP3 barrier vs pipelined ablation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecMode {
    /// Core 0 starts replaying `tok_a` immediately while Core 1 resolves `W(mid)` and replays `tok_b`.
    Pipelined,
    /// Barrier ablation: resolve `W(mid)` serially before either core begins Phase B replay.
    Barrier,
}

/// Configuration for `Split-Direct`.
#[derive(Clone, Copy, Debug)]
pub struct SplitConfig {
    pub split_frac: f64,
    pub super_chunk_gz: usize,
    pub small_fallback_gz: usize,
    pub exec_mode: ExecMode,
    pub max_fp_retries: usize,
    /// Optional forced candidate `s_1` bit position (for deterministic false-positive tests).
    pub force_split_bp: Option<u64>,
    /// If true, forces splitting even below `small_fallback_gz` (for unit tests).
    pub force_split: bool,
    /// Optional override for `1T` direct bypass.
    pub threads: usize,
}

impl Default for SplitConfig {
    fn default() -> Self {
        Self {
            split_frac: F_DEFAULT,
            super_chunk_gz: SUPER_CHUNK_GZ,
            small_fallback_gz: SMALL_FALLBACK_GZ,
            exec_mode: ExecMode::Pipelined,
            max_fp_retries: 4,
            force_split_bp: None,
            force_split: false,
            threads: 2,
        }
    }
}

/// Telemetry returned by `decode_*_with_stats`.
#[derive(Clone, Debug, Default)]
pub struct SplitStats {
    pub members: usize,
    pub super_chunks: usize,
    pub split_hits: usize,
    pub fp_retries: usize,
    pub fp_fallbacks: usize,
    pub c1_fallbacks: usize,
    pub direct_1t_members: usize,
    pub out_bytes: u64,
    pub prefix_bytes: u64,
    pub suffix_a_bytes: u64,
    pub suffix_b_bytes: u64,
    pub tok_bytes: u64,
    pub crc32_last: u32,
}

/// Reusable scratch state for bounded-memory streaming `Split-Direct`.
pub struct SplitStreamScratch {
    pub roll: Vec<u8>,
    pub out_a: Vec<u8>,
    pub out_b: Vec<u8>,
    pub ddec: DirectDecoder,
    pub fdec: fast_bce::Decoder,
    pub tdec: TokenDecoder,
    pub ring: RingLinear,
    pub tok_a: TokenStream,
    pub tok_b: TokenStream,
    pub phi_mid: Box<[u16; WINDOW]>,
    pub phi_end: Box<[u16; WINDOW]>,
    pub win_cur: Box<[u8; WINDOW]>,
    pub win_s1: Box<[u8; WINDOW]>,
    pub win_mid: Box<[u8; WINDOW]>,
    pub win_next: Box<[u8; WINDOW]>,
}

impl Default for SplitStreamScratch {
    fn default() -> Self {
        Self::new()
    }
}

impl SplitStreamScratch {
    pub fn new() -> Self {
        Self {
            roll: Vec::new(),
            out_a: Vec::new(),
            out_b: Vec::new(),
            ddec: DirectDecoder::new(),
            fdec: fast_bce::Decoder::default(),
            tdec: TokenDecoder::default(),
            ring: RingLinear::new(RewindSize::R192K),
            tok_a: TokenStream::default(),
            tok_b: TokenStream::default(),
            phi_mid: vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap(),
            phi_end: vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_cur: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_s1: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_mid: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_next: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
        }
    }
}

enum C1Suffix {
    Ready {
        s1: u64,
        tok_a: TokenStream,
        phi_mid: Box<[u16; WINDOW]>,
        tok_b: TokenStream,
        phi_end: Box<[u16; WINDOW]>,
        fp_retries: usize,
        eof_reached: bool,
    },
    Failed {
        fp_retries: usize,
    },
}

/// Core 1's 1-point finder + speculative Pass 1 (`[s_1 .. mid]` + `[mid .. stop_bp]`).
#[allow(clippy::too_many_arguments)]
fn run_core1_pass1(
    padded: &[u8],
    body_end: usize,
    scan_start_bp: u64,
    stop_bp: u64,
    is_member_end: bool,
    cfg: &SplitConfig,
    published_s1: &AtomicU64,
    abort_c1: &AtomicBool,
    c1_failed: &AtomicBool,
    fdec: &mut fast_bce::Decoder,
    tdec: &mut TokenDecoder,
    ring: &mut RingLinear,
    mut tok_a: TokenStream,
    mut phi_mid: Box<[u16; WINDOW]>,
    mut tok_b: TokenStream,
    mut phi_end: Box<[u16; WINDOW]>,
) -> (C1Suffix, Option<(TokenStream, Box<[u16; WINDOW]>, TokenStream, Box<[u16; WINDOW]>)>) {
    let lut = shared_lut();
    let mut scan_bp = scan_start_bp;
    let mut retries = 0usize;
    let end_bp = (body_end as u64) * 8;
    let max_attempts = if cfg.force_split_bp.is_some() {
        1
    } else {
        cfg.max_fp_retries + 1
    };

    for attempt in 0..max_attempts {
        if abort_c1.load(Ordering::Acquire) || scan_bp >= stop_bp {
            break;
        }
        let cand = if attempt == 0 {
            if let Some(forced) = cfg.force_split_bp {
                if forced < end_bp {
                    // Publish immediately so Core 0 exercises the exact chaining FP fallback.
                    published_s1.store(forced, Ordering::Release);
                    Some(forced)
                } else {
                    None
                }
            } else {
                lut_find_block_nibble(lut, fdec, padded, scan_bp, stop_bp)
                    .or_else(|| find_stored_block(padded, scan_bp, stop_bp, body_end))
            }
        } else {
            lut_find_block_nibble(lut, fdec, padded, scan_bp, stop_bp)
                .or_else(|| find_stored_block(padded, scan_bp, stop_bp, body_end))
        };

        let Some(s1) = cand else {
            break;
        };
        if s1 >= stop_bp || s1 >= end_bp {
            break;
        }

        // Compute midpoint target inside `[s1 .. stop_bp]` (slightly earlier in Pipelined mode
        // to balance Core 1's `resolve_phi_valid` overhead).
        let span = stop_bp - s1;
        let mid_target = if cfg.exec_mode == ExecMode::Pipelined && span > 8192 {
            s1 + (span * 48) / 100
        } else {
            s1 + span / 2
        };

        // Validate candidate `s1` by running Pass 1 on `[s1 .. mid_target]` BEFORE publishing
        // (unless forced for deterministic FP testing).
        let r_a = tdec.run_tokens_fused_lin_start_bce(
            padded,
            s1,
            mid_target,
            &mut tok_a,
            ring,
            &mut phi_mid,
        );
        if r_a.is_err() {
            if cfg.force_split_bp.is_some() {
                break;
            }
            retries += 1;
            scan_bp = s1 + 1;
            continue;
        }
        tok_a.finalize_cmds();

        if abort_c1.load(Ordering::Acquire) {
            break;
        }

        // Candidate `s1` survived the full first half (`tok_a`, ~21.5% of member).
        // Publish `s1` NOW (well before Core 0 reaches 57%!) so Core 0 never races past it.
        // If `tok_b` later errors (rare), `c1_failed` triggers Core 0's exact direct fallback.
        if cfg.force_split_bp.is_none() {
            published_s1.store(s1, Ordering::Release);
        }

        // Candidate `s1` survived `tok_a`. Check `tok_b` if not finished yet.
        // Once published, never overwrite `published_s1` with a new candidate.
        let mut eof_reached = tok_a.finished;
        if !tok_a.finished {
            let mid_bp = tok_a.end_bitpos;
            if is_member_end && mid_bp >= end_bp {
                break;
            }
            if mid_bp < stop_bp {
                let r_b = tdec.run_tokens_fused_lin_start_bce(
                    padded,
                    mid_bp,
                    stop_bp,
                    &mut tok_b,
                    ring,
                    &mut phi_end,
                );
                if r_b.is_err() {
                    break;
                }
                tok_b.finalize_cmds();
                eof_reached = tok_b.finished;
                if is_member_end && !eof_reached {
                    break;
                }
                if is_member_end && ((tok_b.end_bitpos + 7) / 8) as usize != body_end {
                    break;
                }
            } else {
                tok_b.clear();
                for (i, v) in phi_end.iter_mut().enumerate() {
                    *v = 256 + i as u16;
                }
            }
        } else {
            if is_member_end && ((tok_a.end_bitpos + 7) / 8) as usize != body_end {
                break;
            }
            tok_b.clear();
            for (i, v) in phi_end.iter_mut().enumerate() {
                *v = 256 + i as u16;
            }
        }

        return (
            C1Suffix::Ready {
                s1,
                tok_a,
                phi_mid,
                tok_b,
                phi_end,
                fp_retries: retries,
                eof_reached,
            },
            None,
        );
    }

    if cfg.force_split_bp.is_none() {
        published_s1.store(S1_NONE, Ordering::Release);
        c1_failed.store(true, Ordering::Release);
    }
    (
        C1Suffix::Failed {
            fp_retries: retries,
        },
        Some((tok_a, phi_mid, tok_b, phi_end)),
    )
}

#[inline]
fn combine_crc(h_prefix: &mut crc32fast::Hasher, crc_part: u32, part_len: usize) {
    if part_len > 0 {
        let part = crc32fast::Hasher::new_with_initial_len(crc_part, part_len as u64);
        h_prefix.combine(&part);
    }
}

/// Safe `1T` direct fresh decode (zero finder, zero `RingLinear`, zero tokens, zero replay).
pub fn decode_direct_1t_fresh_padded(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, SplitStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let mut out = Vec::new();
    let mut ddec = DirectDecoder::new();
    let mut stats = SplitStats::default();

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let isize_hint =
            u32::from_le_bytes(raw[data_len - 4..data_len].try_into().unwrap()) as usize;
        let cap_hint = if pos == 0 {
            isize_hint
                .min(data_len.saturating_mul(32).max(1 << 20))
                .saturating_add(322)
        } else {
            0
        };
        let mut mem_out = if pos == 0 && cap_hint > 0 {
            vec![0u8; cap_hint]
        } else {
            Vec::new()
        };
        let outcome = ddec.decode_fresh_direct(padded, (body as u64) * 8, &mut mem_out, None)?;
        let (n, end_bp, crc) = match outcome {
            DirectOutcome::Eof {
                out_len,
                end_bp,
                crc32,
                ..
            } => (out_len, end_bp, crc32),
            _ => return Err("unexpected direct stop"),
        };
        let next_pos = ((end_bp + 7) / 8) as usize;
        if next_pos + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let _ = body_end;
        verify_trailer(raw, next_pos, crc, n as u32)?;
        mem_out.truncate(n);
        if pos == 0 {
            out = mem_out;
        } else {
            out.extend_from_slice(&mem_out);
        }
        pos = next_pos + 8;
        stats.members += 1;
        stats.direct_1t_members += 1;
        stats.out_bytes += n as u64;
        stats.prefix_bytes += n as u64;
        stats.crc32_last = crc;
    }
    Ok((out, stats))
}

/// Safe `1T` direct bounded-memory streaming decode (zero finder, zero tokens, ~288 KiB RAM).
pub fn decode_direct_1t_stream_padded<W: Write>(
    padded: &[u8],
    data_len: usize,
    writer: &mut W,
    scratch: &mut SplitStreamScratch,
) -> Result<SplitStats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let mut stats = SplitStats::default();
    let mut pos = 0usize;
    let mut hist_out = 0usize;
    let zero_win = [0u8; WINDOW];

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let outcome = scratch.ddec.decode_stream_direct(
            padded,
            (body as u64) * 8,
            None,
            &mut scratch.roll,
            &zero_win,
            0,
            &mut scratch.win_next,
            &mut hist_out,
            writer,
            None,
        )?;
        let (n, end_bp, crc) = match outcome {
            DirectOutcome::Eof {
                out_len,
                end_bp,
                crc32,
                ..
            } => (out_len, end_bp, crc32),
            _ => return Err("unexpected direct stop"),
        };
        let next_pos = ((end_bp + 7) / 8) as usize;
        if next_pos + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        verify_trailer(raw, next_pos, crc, n as u32)?;
        pos = next_pos + 8;
        stats.members += 1;
        stats.direct_1t_members += 1;
        stats.out_bytes += n as u64;
        stats.prefix_bytes += n as u64;
        stats.crc32_last = crc;
    }
    Ok(stats)
}

/// Asymmetric `Split-Direct` 2T fresh decode (single contiguous `Vec<u8>` output per member).
///
/// Multi-member safe: handles concatenated gzip streams cleanly (including empty + 2-byte
/// members), falling back to `1T direct_u8` for tiny members or when `s_1` is crossed / rejected.
pub fn decode_fresh_padded_with_stats(
    padded: &[u8],
    data_len: usize,
    cfg: &SplitConfig,
) -> Result<(Vec<u8>, SplitStats), Err> {
    if cfg.threads <= 1 {
        return decode_direct_1t_fresh_padded(padded, data_len);
    }
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let mut final_all = Vec::new();
    let mut stats = SplitStats::default();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        // For multi-member streams, locate member end strictly only after decoding; for the
        // common single-member case, `body_end = data_len - 8` is exact.
        let body_end = data_len - 8;
        let member_span = body_end.saturating_sub(body);
        let allow_split = cfg.force_split || member_span >= cfg.small_fallback_gz;

        if !allow_split {
            let mut ddec = DirectDecoder::new();
            let mut mem_out = Vec::new();
            let outcome =
                ddec.decode_fresh_direct(padded, (body as u64) * 8, &mut mem_out, None)?;
            let (n, end_bp, crc) = match outcome {
                DirectOutcome::Eof {
                    out_len,
                    end_bp,
                    crc32,
                    ..
                } => (out_len, end_bp, crc32),
                _ => return Err("unexpected direct stop"),
            };
            let next_pos = ((end_bp + 7) / 8) as usize;
            if next_pos + 8 > data_len {
                return Err("truncated gzip trailer");
            }
            verify_trailer(raw, next_pos, crc, n as u32)?;
            mem_out.truncate(n);
            if pos == 0 {
                final_all = mem_out;
            } else {
                final_all.extend_from_slice(&mem_out);
            }
            pos = next_pos + 8;
            stats.members += 1;
            stats.direct_1t_members += 1;
            stats.out_bytes += n as u64;
            stats.prefix_bytes += n as u64;
            stats.crc32_last = crc;
            continue;
        }

        // Pre-allocate safe capped `isize_hint` for zero-copy single-buffer fresh output.
        let isize_hint =
            u32::from_le_bytes(raw[data_len - 4..data_len].try_into().unwrap()) as usize;
        let cap_hint = if pos == 0 {
            isize_hint
                .min(data_len.saturating_mul(32).max(1 << 20))
                .saturating_add(322)
        } else {
            (member_span.saturating_mul(4)).max(65536) + 322
        };
        let mut out_buf = vec![0u8; cap_hint];

        let published_s1 = AtomicU64::new(cfg.force_split_bp.unwrap_or(S1_PENDING));
        let abort_c1 = AtomicBool::new(false);
        let c1_failed = AtomicBool::new(false);

        let start_bp = (body as u64) * 8;
        let end_bp = (body_end as u64) * 8;
        let scan_start_bp =
            start_bp + ((end_bp - start_bp) as f64 * cfg.split_frac.clamp(0.05, 0.95)) as u64;

        let (c0_res, (c1_res, _)) = std::thread::scope(|sc| {
            let h1 = sc.spawn(|| {
                let mut fdec = fast_bce::Decoder::default();
                let mut tdec = TokenDecoder::default();
                let mut ring = RingLinear::new(RewindSize::R192K);
                let tok_a = TokenStream::default();
                let tok_b = TokenStream::default();
                let phi_mid: Box<[u16; WINDOW]> =
                    vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap();
                let phi_end: Box<[u16; WINDOW]> =
                    vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap();
                run_core1_pass1(
                    padded,
                    body_end,
                    scan_start_bp,
                    end_bp,
                    true,
                    cfg,
                    &published_s1,
                    &abort_c1,
                    &c1_failed,
                    &mut fdec,
                    &mut tdec,
                    &mut ring,
                    tok_a,
                    phi_mid,
                    tok_b,
                    phi_end,
                )
            });

            let mut ddec = DirectDecoder::new();
            let hook = SplitHook {
                target_bp: &published_s1,
                abort_c1: &abort_c1,
                c1_failed: &c1_failed,
            };
            let r0 = ddec.decode_fresh_direct(padded, start_bp, &mut out_buf, Some(hook));
            if r0.is_err() {
                abort_c1.store(true, Ordering::Release);
            }
            let r1 = h1.join().expect("core1 panic");
            (r0, r1)
        });

        let c0_out = c0_res?;
        match (c0_out, c1_res) {
            (
                DirectOutcome::Eof {
                    out_len,
                    end_bp: eof_bp,
                    crc32,
                    fp_crossed,
                },
                c1_other,
            ) => {
                match c1_other {
                    C1Suffix::Ready { fp_retries, .. } | C1Suffix::Failed { fp_retries } => {
                        stats.fp_retries += fp_retries;
                    }
                }
                if fp_crossed {
                    stats.fp_fallbacks += 1;
                } else {
                    stats.c1_fallbacks += 1;
                }
                let next_pos = ((eof_bp + 7) / 8) as usize;
                if next_pos + 8 > data_len {
                    return Err("truncated gzip trailer");
                }
                verify_trailer(raw, next_pos, crc32, out_len as u32)?;
                out_buf.truncate(out_len);
                if pos == 0 {
                    final_all = out_buf;
                } else {
                    final_all.extend_from_slice(&out_buf);
                }
                pos = next_pos + 8;
                stats.members += 1;
                stats.super_chunks += 1;
                stats.out_bytes += out_len as u64;
                stats.prefix_bytes += out_len as u64;
                stats.crc32_last = crc32;
            }
            (
                DirectOutcome::HitSplit {
                    out_len: out_s1,
                    end_bp: hit_bp,
                    mut prefix_crc,
                    ..
                },
                C1Suffix::Ready {
                    s1,
                    tok_a,
                    phi_mid,
                    tok_b,
                    fp_retries,
                    eof_reached,
                    ..
                },
            ) if hit_bp == s1 && eof_reached => {
                stats.fp_retries += fp_retries;
                let a_len = tok_a.out_len;
                let b_len = tok_b.out_len;
                let total_len = out_s1
                    .checked_add(a_len)
                    .and_then(|v| v.checked_add(b_len))
                    .ok_or("output size overflow")?;
                if out_buf.len() < total_len {
                    out_buf.resize(total_len, 0);
                }

                // Extract exact resolved 32 KiB window `W(s_1)`.
                let hist_s1 = out_s1.min(WINDOW);
                let mut win_s1 = [0u8; WINDOW];
                if hist_s1 > 0 {
                    win_s1[WINDOW - hist_s1..WINDOW]
                        .copy_from_slice(&out_buf[out_s1 - hist_s1..out_s1]);
                }

                let (crc_a, crc_b) = if b_len == 0 {
                    let (_, suf) = out_buf.split_at_mut(out_s1);
                    let ca = replay_u8_fast_bce_direct_crc_stripe(
                        &tok_a,
                        &win_s1,
                        hist_s1,
                        &mut suf[..a_len],
                    )?;
                    (ca, 0u32)
                } else {
                    match cfg.exec_mode {
                        ExecMode::Pipelined => {
                            let (_, suf) = out_buf.split_at_mut(out_s1);
                            let (out_a, out_b_all) = suf.split_at_mut(a_len);
                            let out_b = &mut out_b_all[..b_len];
                            let (ra, rb) = std::thread::scope(|sc| {
                                let hb = sc.spawn(|| -> Result<u32, Err> {
                                    let mut win_mid = [0u8; WINDOW];
                                    let hist_mid = resolve_phi_valid(
                                        &phi_mid,
                                        &win_s1,
                                        hist_s1,
                                        a_len,
                                        &mut win_mid,
                                    );
                                    replay_u8_fast_bce_direct_crc_stripe(
                                        &tok_b, &win_mid, hist_mid, out_b,
                                    )
                                });
                                let ra = replay_u8_fast_bce_direct_crc_stripe(
                                    &tok_a, &win_s1, hist_s1, out_a,
                                );
                                let rb = hb.join().expect("phase b panic");
                                (ra, rb)
                            });
                            (ra?, rb?)
                        }
                        ExecMode::Barrier => {
                            let mut win_mid = [0u8; WINDOW];
                            let hist_mid = resolve_phi_valid(
                                &phi_mid,
                                &win_s1,
                                hist_s1,
                                a_len,
                                &mut win_mid,
                            );
                            let (_, suf) = out_buf.split_at_mut(out_s1);
                            let (out_a, out_b_all) = suf.split_at_mut(a_len);
                            let out_b = &mut out_b_all[..b_len];
                            let (ra, rb) = std::thread::scope(|sc| {
                                let hb = sc.spawn(|| {
                                    replay_u8_fast_bce_direct_crc_stripe(
                                        &tok_b, &win_mid, hist_mid, out_b,
                                    )
                                });
                                let ra = replay_u8_fast_bce_direct_crc_stripe(
                                    &tok_a, &win_s1, hist_s1, out_a,
                                );
                                let rb = hb.join().expect("phase b panic");
                                (ra, rb)
                            });
                            (ra?, rb?)
                        }
                    }
                };

                combine_crc(&mut prefix_crc, crc_a, a_len);
                combine_crc(&mut prefix_crc, crc_b, b_len);
                let total_crc = prefix_crc.finalize();
                let final_end_bp = if b_len > 0 || tok_b.end_bitpos > 0 {
                    tok_b.end_bitpos
                } else {
                    tok_a.end_bitpos
                };
                let next_pos = ((final_end_bp + 7) / 8) as usize;
                if next_pos + 8 > data_len {
                    return Err("truncated gzip trailer");
                }
                verify_trailer(raw, next_pos, total_crc, total_len as u32)?;
                out_buf.truncate(total_len);
                if pos == 0 {
                    final_all = out_buf;
                } else {
                    final_all.extend_from_slice(&out_buf);
                }
                pos = next_pos + 8;
                stats.members += 1;
                stats.super_chunks += 1;
                stats.split_hits += 1;
                stats.out_bytes += total_len as u64;
                stats.prefix_bytes += out_s1 as u64;
                stats.suffix_a_bytes += a_len as u64;
                stats.suffix_b_bytes += b_len as u64;
                stats.tok_bytes += (tok_a.tok_bytes() + tok_b.tok_bytes()) as u64;
                stats.crc32_last = total_crc;
            }
            (
                DirectOutcome::HitSplit {
                    out_len: out_s1,
                    end_bp: hit_bp,
                    mut prefix_crc,
                    ..
                },
                _,
            ) => {
                // Fallback: Core 1 didn't return a matching ready suffix; finish directly from hit_bp!
                stats.c1_fallbacks += 1;
                let mut roll = Vec::new();
                let mut win_s1 = [0u8; WINDOW];
                let hist_s1 = out_s1.min(WINDOW);
                if hist_s1 > 0 {
                    win_s1[WINDOW - hist_s1..WINDOW]
                        .copy_from_slice(&out_buf[out_s1 - hist_s1..out_s1]);
                }
                let mut ddec = DirectDecoder::new();
                let mut win_dummy = [0u8; WINDOW];
                let mut hist_dummy = 0usize;
                out_buf.truncate(out_s1);
                let mut tail_out = &mut out_buf;
                let outcome = ddec.decode_stream_direct(
                    padded,
                    hit_bp,
                    None,
                    &mut roll,
                    &win_s1,
                    hist_s1,
                    &mut win_dummy,
                    &mut hist_dummy,
                    &mut tail_out,
                    None,
                )?;
                let (tail_len, eof_bp, tail_crc) = match outcome {
                    DirectOutcome::Eof {
                        out_len,
                        end_bp,
                        crc32,
                        ..
                    } => (out_len, end_bp, crc32),
                    _ => return Err("unexpected direct stop"),
                };
                combine_crc(&mut prefix_crc, tail_crc, tail_len);
                let total_crc = prefix_crc.finalize();
                let total_len = out_s1 + tail_len;
                let next_pos = ((eof_bp + 7) / 8) as usize;
                if next_pos + 8 > data_len {
                    return Err("truncated gzip trailer");
                }
                verify_trailer(raw, next_pos, total_crc, total_len as u32)?;
                if pos == 0 {
                    final_all = out_buf;
                } else {
                    final_all.extend_from_slice(&out_buf);
                }
                pos = next_pos + 8;
                stats.members += 1;
                stats.super_chunks += 1;
                stats.out_bytes += total_len as u64;
                stats.prefix_bytes += total_len as u64;
                stats.crc32_last = total_crc;
            }
            (DirectOutcome::Stopped { .. }, _) => return Err("unexpected direct stop"),
        }
    }

    Ok((final_all, stats))
}

/// Asymmetric `Split-Direct` 2T bounded super-chunk streaming decode.
///
/// Prefix output streams straight to `writer` via a 288 KiB rolling buffer while Core 1 holds
/// only suffix tokens for `(1 - f*) * super_chunk_gz` (~2–6 MiB, L3-resident!).
pub fn decode_stream_padded_with_scratch<W: Write>(
    padded: &[u8],
    data_len: usize,
    cfg: &SplitConfig,
    writer: &mut W,
    scratch: &mut SplitStreamScratch,
) -> Result<SplitStats, Err> {
    if cfg.threads <= 1 {
        return decode_direct_1t_stream_padded(padded, data_len, writer, scratch);
    }
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let mut stats = SplitStats::default();
    let mut pos = 0usize;

    let mut fdec = fast_bce::Decoder::default();
    let mut tdec = TokenDecoder::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut tok_a = TokenStream::default();
    let mut tok_b = TokenStream::default();
    let mut phi_mid: Box<[u16; WINDOW]> =
        vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap();
    let mut phi_end: Box<[u16; WINDOW]> =
        vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap();

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let end_bp = (body_end as u64) * 8;
        let member_span = body_end.saturating_sub(body);

        if !cfg.force_split && member_span < cfg.small_fallback_gz {
            let zero_win = [0u8; WINDOW];
            let mut hist_dummy = 0usize;
            let outcome = scratch.ddec.decode_stream_direct(
                padded,
                (body as u64) * 8,
                None,
                &mut scratch.roll,
                &zero_win,
                0,
                &mut scratch.win_next,
                &mut hist_dummy,
                writer,
                None,
            )?;
            let (n, eof_bp, crc) = match outcome {
                DirectOutcome::Eof {
                    out_len,
                    end_bp,
                    crc32,
                    ..
                } => (out_len, end_bp, crc32),
                _ => return Err("unexpected direct stop"),
            };
            let next_pos = ((eof_bp + 7) / 8) as usize;
            if next_pos + 8 > data_len {
                return Err("truncated gzip trailer");
            }
            verify_trailer(raw, next_pos, crc, n as u32)?;
            pos = next_pos + 8;
            stats.members += 1;
            stats.direct_1t_members += 1;
            stats.out_bytes += n as u64;
            stats.prefix_bytes += n as u64;
            stats.crc32_last = crc;
            continue;
        }

        let mut cur_bp = (body as u64) * 8;
        let mut hist_cur = 0usize;
        let mut member_crc = crc32fast::Hasher::new();
        let mut member_out = 0u64;
        let mut saw_eof = false;
        let mut final_end_bp = cur_bp;
        let win_sz = cfg.super_chunk_gz.max(1024 * 1024);

        while cur_bp < end_bp {
            let rem_bytes = ((end_bp - cur_bp) / 8) as usize;
            let is_last = cfg.force_split_bp.is_some() || rem_bytes <= (win_sz * 3) / 2;
            let stop_bp = if is_last {
                end_bp
            } else {
                cur_bp + (win_sz as u64) * 8
            };
            let scan_start_bp =
                cur_bp + ((stop_bp - cur_bp) as f64 * cfg.split_frac.clamp(0.05, 0.95)) as u64;

            let published_s1 = AtomicU64::new(cfg.force_split_bp.unwrap_or(S1_PENDING));
            let abort_c1 = AtomicBool::new(false);
            let c1_failed = AtomicBool::new(false);

            let (c0_res, (c1_res, returned_bufs)) = std::thread::scope(|sc| {
                let local_tok_a = std::mem::take(&mut tok_a);
                let local_tok_b = std::mem::take(&mut tok_b);
                let local_phi_mid =
                    std::mem::replace(&mut phi_mid, vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap());
                let local_phi_end =
                    std::mem::replace(&mut phi_end, vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap());
                // Avoid allocating dummy boxes inside hot loop: actually move & return!
                let h1 = sc.spawn(|| {
                    run_core1_pass1(
                        padded,
                        body_end,
                        scan_start_bp,
                        stop_bp,
                        is_last,
                        cfg,
                        &published_s1,
                        &abort_c1,
                        &c1_failed,
                        &mut fdec,
                        &mut tdec,
                        &mut ring,
                        local_tok_a,
                        local_phi_mid,
                        local_tok_b,
                        local_phi_end,
                    )
                });

                let hook = SplitHook {
                    target_bp: &published_s1,
                    abort_c1: &abort_c1,
                    c1_failed: &c1_failed,
                };
                let r0 = scratch.ddec.decode_stream_direct(
                    padded,
                    cur_bp,
                    if is_last { None } else { Some(stop_bp) },
                    &mut scratch.roll,
                    &scratch.win_cur,
                    hist_cur,
                    &mut scratch.win_s1,
                    &mut hist_cur,
                    writer,
                    Some(hook),
                );
                if r0.is_err() {
                    abort_c1.store(true, Ordering::Release);
                }
                let r1 = h1.join().expect("core1 panic");
                (r0, r1)
            });

            if let Some((ta, pm, tb, pe)) = returned_bufs {
                tok_a = ta;
                phi_mid = pm;
                tok_b = tb;
                phi_end = pe;
            }

            let c0_out = c0_res?;
            match (c0_out, c1_res) {
                (
                    DirectOutcome::Eof {
                        out_len,
                        end_bp: eof_bp,
                        crc32,
                        fp_crossed,
                    },
                    c1_other,
                ) => {
                    if let C1Suffix::Ready {
                        tok_a: ta,
                        phi_mid: pm,
                        tok_b: tb,
                        phi_end: pe,
                        fp_retries,
                        ..
                    } = c1_other
                    {
                        tok_a = ta;
                        phi_mid = pm;
                        tok_b = tb;
                        phi_end = pe;
                        stats.fp_retries += fp_retries;
                    } else if let C1Suffix::Failed { fp_retries } = c1_other {
                        stats.fp_retries += fp_retries;
                    }
                    if fp_crossed {
                        stats.fp_fallbacks += 1;
                    } else {
                        stats.c1_fallbacks += 1;
                    }
                    combine_crc(&mut member_crc, crc32, out_len);
                    member_out += out_len as u64;
                    stats.prefix_bytes += out_len as u64;
                    stats.super_chunks += 1;
                    final_end_bp = eof_bp;
                    saw_eof = true;
                    break;
                }
                (
                    DirectOutcome::Stopped {
                        out_len,
                        end_bp: st_bp,
                        crc32,
                    },
                    c1_other,
                ) => {
                    if let C1Suffix::Ready {
                        tok_a: ta,
                        phi_mid: pm,
                        tok_b: tb,
                        phi_end: pe,
                        fp_retries,
                        ..
                    } = c1_other
                    {
                        tok_a = ta;
                        phi_mid = pm;
                        tok_b = tb;
                        phi_end = pe;
                        stats.fp_retries += fp_retries;
                    } else if let C1Suffix::Failed { fp_retries } = c1_other {
                        stats.fp_retries += fp_retries;
                    }
                    stats.c1_fallbacks += 1;
                    combine_crc(&mut member_crc, crc32, out_len);
                    member_out += out_len as u64;
                    stats.prefix_bytes += out_len as u64;
                    stats.super_chunks += 1;
                    std::mem::swap(&mut scratch.win_cur, &mut scratch.win_s1);
                    cur_bp = st_bp;
                }
                (
                    DirectOutcome::HitSplit {
                        out_len: out_s1,
                        end_bp: hit_bp,
                        prefix_crc,
                        ..
                    },
                    C1Suffix::Ready {
                        s1,
                        tok_a: ta,
                        phi_mid: pm,
                        tok_b: tb,
                        phi_end: pe,
                        fp_retries,
                        eof_reached,
                    },
                ) if hit_bp == s1 => {
                    tok_a = ta;
                    phi_mid = pm;
                    tok_b = tb;
                    phi_end = pe;
                    stats.fp_retries += fp_retries;
                    let hist_s1 = hist_cur;
                    let a_len = tok_a.out_len;
                    let b_len = tok_b.out_len;
                    if scratch.out_a.len() < a_len {
                        scratch.out_a.resize(a_len, 0);
                    }
                    if scratch.out_b.len() < b_len {
                        scratch.out_b.resize(b_len, 0);
                    }

                    let hist_mid;
                    let (crc_a, crc_b) = if b_len == 0 {
                        let ca = replay_u8_fast_bce_direct_crc_stripe(
                            &tok_a,
                            &scratch.win_s1,
                            hist_s1,
                            &mut scratch.out_a[..a_len],
                        )?;
                        hist_mid = (hist_s1 + a_len).min(WINDOW);
                        (ca, 0u32)
                    } else {
                        match cfg.exec_mode {
                            ExecMode::Pipelined => {
                                let out_a = &mut scratch.out_a[..a_len];
                                let out_b = &mut scratch.out_b[..b_len];
                                let win_s1 = &*scratch.win_s1;
                                let win_mid = &mut *scratch.win_mid;
                                let (ra, rb) = std::thread::scope(|sc| {
                                    let hb = sc.spawn(|| -> Result<(u32, usize), Err> {
                                        let hm = resolve_phi_valid(
                                            &phi_mid, win_s1, hist_s1, a_len, win_mid,
                                        );
                                        let cb = replay_u8_fast_bce_direct_crc_stripe(
                                            &tok_b, win_mid, hm, out_b,
                                        )?;
                                        Ok((cb, hm))
                                    });
                                    let ra = replay_u8_fast_bce_direct_crc_stripe(
                                        &tok_a, win_s1, hist_s1, out_a,
                                    );
                                    let rb = hb.join().expect("phase b panic");
                                    (ra, rb)
                                });
                                let (cb, hm) = rb?;
                                hist_mid = hm;
                                (ra?, cb)
                            }
                            ExecMode::Barrier => {
                                hist_mid = resolve_phi_valid(
                                    &phi_mid,
                                    &scratch.win_s1,
                                    hist_s1,
                                    a_len,
                                    &mut scratch.win_mid,
                                );
                                let out_a = &mut scratch.out_a[..a_len];
                                let out_b = &mut scratch.out_b[..b_len];
                                let win_s1 = &*scratch.win_s1;
                                let win_mid = &*scratch.win_mid;
                                let (ra, rb) = std::thread::scope(|sc| {
                                    let hb = sc.spawn(|| {
                                        replay_u8_fast_bce_direct_crc_stripe(
                                            &tok_b, win_mid, hist_mid, out_b,
                                        )
                                    });
                                    let ra = replay_u8_fast_bce_direct_crc_stripe(
                                        &tok_a, win_s1, hist_s1, out_a,
                                    );
                                    let rb = hb.join().expect("phase b panic");
                                    (ra, rb)
                                });
                                (ra?, rb?)
                            }
                        }
                    };

                    // Flush `out_a` and `out_b` in strict order to writer.
                    if a_len > 0 {
                        writer
                            .write_all(&scratch.out_a[..a_len])
                            .map_err(|_| "write failed")?;
                    }
                    if b_len > 0 {
                        writer
                            .write_all(&scratch.out_b[..b_len])
                            .map_err(|_| "write failed")?;
                    }

                    let mut pc = prefix_crc;
                    combine_crc(&mut pc, crc_a, a_len);
                    combine_crc(&mut pc, crc_b, b_len);
                    let chunk_crc = pc.finalize();
                    let chunk_out = out_s1 + a_len + b_len;
                    combine_crc(&mut member_crc, chunk_crc, chunk_out);
                    member_out += chunk_out as u64;
                    stats.super_chunks += 1;
                    stats.split_hits += 1;
                    stats.prefix_bytes += out_s1 as u64;
                    stats.suffix_a_bytes += a_len as u64;
                    stats.suffix_b_bytes += b_len as u64;
                    stats.tok_bytes += (tok_a.tok_bytes() + tok_b.tok_bytes()) as u64;

                    let chunk_end_bp = if b_len > 0 || tok_b.end_bitpos > 0 {
                        tok_b.end_bitpos
                    } else {
                        tok_a.end_bitpos
                    };
                    if eof_reached {
                        final_end_bp = chunk_end_bp;
                        saw_eof = true;
                        break;
                    }
                    // Carry exact resolved 32 KiB window to the next super-chunk!
                    if b_len == 0 {
                        let new_h = resolve_phi_valid(
                            &phi_mid,
                            &scratch.win_s1,
                            hist_s1,
                            a_len,
                            &mut scratch.win_cur,
                        );
                        hist_cur = new_h;
                    } else {
                        let new_h = resolve_phi_valid(
                            &phi_end,
                            &scratch.win_mid,
                            hist_mid,
                            b_len,
                            &mut scratch.win_cur,
                        );
                        hist_cur = new_h;
                    }
                    cur_bp = chunk_end_bp;
                }
                (
                    DirectOutcome::HitSplit {
                        out_len: out_s1,
                        end_bp: hit_bp,
                        prefix_crc,
                        ..
                    },
                    c1_other,
                ) => {
                    if let C1Suffix::Ready {
                        tok_a: ta,
                        phi_mid: pm,
                        tok_b: tb,
                        phi_end: pe,
                        fp_retries,
                        ..
                    } = c1_other
                    {
                        tok_a = ta;
                        phi_mid = pm;
                        tok_b = tb;
                        phi_end = pe;
                        stats.fp_retries += fp_retries;
                    } else if let C1Suffix::Failed { fp_retries } = c1_other {
                        stats.fp_retries += fp_retries;
                    }
                    stats.c1_fallbacks += 1;
                    let pc_crc = prefix_crc.finalize();
                    combine_crc(&mut member_crc, pc_crc, out_s1);
                    member_out += out_s1 as u64;
                    stats.prefix_bytes += out_s1 as u64;

                    let outcome = scratch.ddec.decode_stream_direct(
                        padded,
                        hit_bp,
                        if is_last { None } else { Some(stop_bp) },
                        &mut scratch.roll,
                        &scratch.win_s1,
                        hist_cur,
                        &mut scratch.win_next,
                        &mut hist_cur,
                        writer,
                        None,
                    )?;
                    match outcome {
                        DirectOutcome::Eof {
                            out_len: tl,
                            end_bp: eb,
                            crc32: tc,
                            ..
                        } => {
                            combine_crc(&mut member_crc, tc, tl);
                            member_out += tl as u64;
                            stats.prefix_bytes += tl as u64;
                            stats.super_chunks += 1;
                            final_end_bp = eb;
                            saw_eof = true;
                            break;
                        }
                        DirectOutcome::Stopped {
                            out_len: tl,
                            end_bp: eb,
                            crc32: tc,
                        } => {
                            combine_crc(&mut member_crc, tc, tl);
                            member_out += tl as u64;
                            stats.prefix_bytes += tl as u64;
                            stats.super_chunks += 1;
                            std::mem::swap(&mut scratch.win_cur, &mut scratch.win_next);
                            cur_bp = eb;
                        }
                        _ => return Err("unexpected direct split"),
                    }
                }
            }
        }

        if !saw_eof {
            return Err("unexpected EOF");
        }
        let next_pos = ((final_end_bp + 7) / 8) as usize;
        if next_pos + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let total_crc = member_crc.finalize();
        verify_trailer(raw, next_pos, total_crc, member_out as u32)?;
        pos = next_pos + 8;
        stats.members += 1;
        stats.out_bytes += member_out;
        stats.crc32_last = total_crc;
    }

    Ok(stats)
}
