//! Upgraded Wave 5 Asymmetric `Split-Direct` 2T decoder (`#![forbid(unsafe_code)]`).
//!
//! Upgrades over W4 Peer 3 (`research/w4-asymmetric-split`):
//! 1. `L2` two-tier match copy on Core 0 prefix (`direct_1t`) AND Phase B replay (`tokens_6a`).
//! 2. Inline `build_opt` subtable fill on both Core 0 and Core 1 (zero `build_slow` delegation).
//! 3. 8-byte zero-pad on `TokenStream.lits` during replay (fixes `lp > lits_safe` cliff).
//! 4. Reusable `Box<[u16; WINDOW]>` / `TokenStream` slots inside ONE persistent worker thread
//!    across all super-chunks & members (zero per-super-chunk `vec![0u16; WINDOW]` allocations,
//!    single thread spawn per decode call).
//! 5. Explicit `use_6a` ablation (`EXT = false` vs `EXT = true` `Direct-After-Death` extinction
//!    on Core 1's suffix — zero `6B`/`6C`!).
//! 6. Strict `data_len` bounds on headers, finder `body_end`, stored blocks, and trailers.

use crate::lowthread::direct_1t::{
    bomb_safe_prealloc_cap, DirectDecoder, DirectOutcome, SplitHook, L4_RING_192K, S1_NONE,
    S1_PENDING,
};
use crate::lowthread::l2_copy::OUT_MARGIN;
use crate::lowthread::tokens_6a::{
    replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::m3a::fast::Err;
use crate::repairs::repaired_gzip::{parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded};

/// Frozen default split fraction (empirically swept in CP3 across {0.48..0.67}).
pub const F_DEFAULT: f64 = 0.57;
/// Default small-member bypass threshold B(2) in compressed bytes (swept in CP3).
pub const SMALL_FALLBACK_GZ: usize = 512 * 1024;
/// Bounded super-chunk window size (compressed bytes) for streaming mode.
pub const SUPER_CHUNK_GZ: usize = 8 * 1024 * 1024;

#[inline]
pub fn shared_lut() -> &'static crate::repairs::repaired_finder::Lut16Nibble {
    crate::repairs::repaired_finder::global_lut16_nib()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecMode {
    /// Core 0 replays `tok_a` immediately while Core 1 resolves `W(mid)` and replays `tok_b`.
    Pipelined,
    /// Barrier ablation: resolve `W(mid)` serially before Phase B replay.
    Barrier,
}

#[derive(Clone, Copy, Debug)]
pub struct SplitConfig {
    pub split_frac: f64,
    pub super_chunk_gz: usize,
    pub small_fallback_gz: usize,
    pub exec_mode: ExecMode,
    pub max_fp_retries: usize,
    pub use_6a: bool,
    /// Optional forced candidate `s_1` bit position (for deterministic FP tests).
    pub force_split_bp: Option<u64>,
    /// If true, forces splitting even below `small_fallback_gz` (for sweeps/tests).
    pub force_split: bool,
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
            use_6a: false,
            force_split_bp: None,
            force_split: false,
            threads: 2,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SplitStats {
    pub members: usize,
    pub super_chunks: usize,
    pub split_hits: usize,
    pub barrier_syncs: usize,
    pub fp_retries: usize,
    pub fp_fallbacks: usize,
    pub c1_fallbacks: usize,
    pub direct_1t_members: usize,
    pub extinct_hits_a: usize,
    pub extinct_hits_b: usize,
    pub out_bytes: u64,
    pub prefix_bytes: u64,
    pub suffix_a_bytes: u64,
    pub suffix_b_bytes: u64,
    pub tok_bytes: u64,
    pub crc32_last: u32,
}

/// Reusable scratch state owned across super-chunks & members (zero per-super-chunk allocs).
pub struct SplitStreamScratch {
    pub roll: Vec<u8>,
    pub out_a: Vec<u8>,
    pub out_b: Vec<u8>,
    pub ddec: DirectDecoder,
    pub fdec: fast_bce::Decoder,
    pub tdec: TokenDecoder,
    pub ring: RingLinear,
    pub tok_a: Option<TokenStream>,
    pub tok_b: Option<TokenStream>,
    pub phi_mid: Option<Box<[u16; WINDOW]>>,
    pub phi_end: Option<Box<[u16; WINDOW]>>,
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
            tok_a: Some(TokenStream::default()),
            tok_b: Some(TokenStream::default()),
            phi_mid: Some(vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap()),
            phi_end: Some(vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap()),
            win_cur: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_s1: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_mid: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
            win_next: vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
        }
    }
}

#[inline(always)]
fn combine_crc(h_prefix: &mut crc32fast::Hasher, crc_part: u32, part_len: usize) {
    if part_len > 0 {
        h_prefix.combine(&crc32fast::Hasher::new_with_initial_len(crc_part, part_len as u64));
    }
}

/// Core 1 Pass 1 result (no heap allocation on error/abort).
struct C1Pass1Out {
    hit: bool,
    s1: u64,
    fp_retries: usize,
    eof_reached: bool,
    #[allow(dead_code)]
    a_out_len: usize,
    #[allow(dead_code)]
    b_out_len: usize,
    #[allow(dead_code)]
    a_extinct: bool,
    #[allow(dead_code)]
    b_extinct: bool,
    tok_bytes: usize,
}

#[allow(clippy::too_many_arguments)]
fn run_core1_pass1<const EXT: bool>(
    padded: &[u8],
    body_end: usize,
    scan_start_bp: u64,
    stop_bp: u64,
    is_last: bool,
    cfg: SplitConfig,
    published_s1: &AtomicU64,
    abort_c1: &AtomicBool,
    c1_failed: &AtomicBool,
    fdec: &mut fast_bce::Decoder,
    tdec: &mut TokenDecoder,
    ring: &mut RingLinear,
    tok_a: &mut TokenStream,
    phi_mid: &mut [u16; WINDOW],
    tok_b: &mut TokenStream,
    phi_end: &mut [u16; WINDOW],
) -> C1Pass1Out {
    let lut = crate::repairs::repaired_finder::global_lut16_nib();
    let max_retries = cfg.max_fp_retries.max(1);
    let mut fp_retries = 0usize;
    let mut scan_from_byte = (scan_start_bp / 8) as usize;
    let stop_byte = ((stop_bp / 8) as usize).min(body_end);

    if scan_from_byte >= stop_byte {
        if cfg.force_split_bp.is_none() {
            published_s1.store(S1_NONE, Ordering::Release);
        }
        c1_failed.store(true, Ordering::Release);
        return C1Pass1Out {
            hit: false,
            s1: S1_NONE,
            fp_retries: 0,
            eof_reached: false,
            a_out_len: 0,
            b_out_len: 0,
            a_extinct: false,
            b_extinct: false,
            tok_bytes: 0,
        };
    }

    let mut forced_left = cfg.force_split_bp;
    for attempt in 0..max_retries {
        if abort_c1.load(Ordering::Acquire) {
            break;
        }
        let cand_bp = if let Some(fbp) = forced_left.take() {
            fbp
        } else {
            let scan_from_bp = (scan_from_byte as u64) * 8;
            let stop_bit_lim = (stop_byte as u64) * 8;
            let found = crate::repairs::repaired_finder::find_block_repaired(
                lut,
                fdec,
                padded,
                scan_from_bp,
                stop_bit_lim,
                body_end,
                crate::repairs::repaired_finder::FinderConfig::default(),
            );
            match found {
                Some(bp) if bp < stop_bp => bp,
                _ => break,
            }
        };

        if cand_bp >= stop_bp || (cand_bp / 8) as usize >= body_end {
            break;
        }
        if attempt > 0 {
            fp_retries += 1;
        }

        let mid_bp = cand_bp + (stop_bp - cand_bp) / 2;
        // Publish `s_1` immediately after finder validates `header_ok` / `valid_stored_chain`
        // so Core 0 sees `cand_bp` before crossing it even under fair-scheduled Valgrind.
        // If `tok_a` later fails, `published_s1` is rolled back to `S1_PENDING` (or `S1_NONE`).
        if cfg.force_split_bp.is_none() {
            published_s1.store(cand_bp, Ordering::Release);
        }
        let ok_a = tdec.run_start_abort::<EXT>(
            padded,
            cand_bp,
            mid_bp,
            tok_a,
            ring,
            phi_mid,
            abort_c1,
        );
        match ok_a {
            Ok(false) => {
                // Aborted cooperatively by Core 0.
                return C1Pass1Out {
                    hit: false,
                    s1: S1_NONE,
                    fp_retries,
                    eof_reached: false,
                    a_out_len: 0,
                    b_out_len: 0,
                    a_extinct: false,
                    b_extinct: false,
                    tok_bytes: 0,
                };
            }
            Err(_) => {
                // False positive (possibly after block 1 published `cand_bp`): reset to S1_PENDING
                // before retrying the next candidate.
                if cfg.force_split_bp.is_none() {
                    published_s1.store(S1_PENDING, Ordering::Release);
                }
                scan_from_byte = (cand_bp / 8) as usize + 1;
                if scan_from_byte >= stop_byte {
                    break;
                }
                continue;
            }
            Ok(true) => {}
        }

        // Ensure `s_1` is published if `tok_a` finished cleanly before returning.
        if cfg.force_split_bp.is_none() {
            published_s1.store(cand_bp, Ordering::Release);
        }

        if tok_a.finished {
            tok_b.clear();
            tok_a.finalize_cmds();
            return C1Pass1Out {
                hit: true,
                s1: cand_bp,
                fp_retries,
                eof_reached: true,
                a_out_len: tok_a.out_len,
                b_out_len: 0,
                a_extinct: tok_a.extinct,
                b_extinct: false,
                tok_bytes: tok_a.tok_bytes(),
            };
        }

        let b_start = tok_a.end_bitpos;
        let b_stop = if is_last { u64::MAX } else { stop_bp };
        let ok_b = tdec.run_start_abort::<EXT>(
            padded,
            b_start,
            b_stop,
            tok_b,
            ring,
            phi_end,
            abort_c1,
        );
        match ok_b {
            Ok(true) => {
                tok_a.finalize_cmds();
                tok_b.finalize_cmds();
                return C1Pass1Out {
                    hit: true,
                    s1: cand_bp,
                    fp_retries,
                    eof_reached: tok_b.finished,
                    a_out_len: tok_a.out_len,
                    b_out_len: tok_b.out_len,
                    a_extinct: tok_a.extinct,
                    b_extinct: tok_b.extinct,
                    tok_bytes: tok_a.tok_bytes() + tok_b.tok_bytes(),
                };
            }
            Ok(false) => {
                return C1Pass1Out {
                    hit: false,
                    s1: S1_NONE,
                    fp_retries,
                    eof_reached: false,
                    a_out_len: 0,
                    b_out_len: 0,
                    a_extinct: false,
                    b_extinct: false,
                    tok_bytes: 0,
                };
            }
            Err(_) => {
                // `tok_a` succeeded but `tok_b` hit an error -> could be a rare FP that survived
                // `tok_a`. Retry the next candidate if budget remains and Core 0 hasn't aborted.
                if cfg.force_split_bp.is_none()
                    && fp_retries + 1 < max_retries
                    && !abort_c1.load(Ordering::Acquire)
                {
                    fp_retries += 1;
                    scan_from_byte = ((cand_bp / 8) as usize).saturating_add(1);
                    published_s1.store(S1_PENDING, Ordering::Release);
                    continue;
                }
                if cfg.force_split_bp.is_none() {
                    published_s1.store(S1_NONE, Ordering::Release);
                }
                c1_failed.store(true, Ordering::Release);
                return C1Pass1Out {
                    hit: false,
                    s1: S1_NONE,
                    fp_retries,
                    eof_reached: false,
                    a_out_len: 0,
                    b_out_len: 0,
                    a_extinct: false,
                    b_extinct: false,
                    tok_bytes: 0,
                };
            }
        }
    }

    if cfg.force_split_bp.is_none() {
        published_s1.store(S1_NONE, Ordering::Release);
    }
    c1_failed.store(true, Ordering::Release);
    C1Pass1Out {
        hit: false,
        s1: S1_NONE,
        fp_retries,
        eof_reached: false,
        a_out_len: 0,
        b_out_len: 0,
        a_extinct: false,
        b_extinct: false,
        tok_bytes: 0,
    }
}

/// Replay a `TokenStream` (handles both normal and `6A` extinct streams) into `out_prefix`
/// (size >= `tok.prefix_len`). Returns `(crc32, prefix_len, tail_len)`.
/// When `tok.extinct == true`, `tok.tail_bytes()` holds the concrete tail bytes directly.
#[inline]
fn replay_token_stream_crc(
    tok: &mut TokenStream,
    win_in: &[u8; WINDOW],
    hist_in: usize,
    out_prefix: &mut [u8],
) -> Result<(u32, usize, usize), Err> {
    let plen = tok.prefix_len;
    let crc_p = if plen > 0 {
        replay_prefix_bce_crc_stripe(tok, win_in, hist_in, &mut out_prefix[..plen])?
    } else {
        0
    };
    if tok.extinct {
        let tlen = tok.tail_len;
        let crc_t = tok.finalize_tail_crc();
        let mut h = crc32fast::Hasher::new_with_initial_len(crc_p, plen as u64);
        combine_crc(&mut h, crc_t, tlen);
        Ok((h.finalize(), plen, tlen))
    } else {
        Ok((crc_p, plen, 0))
    }
}

/// Minimal safe slot-channel for keeping Core 1 alive across super-chunks & members.
struct SyncChan<T> {
    mu: Mutex<Option<T>>,
    cv: Condvar,
}

impl<T> SyncChan<T> {
    fn new() -> Self {
        Self {
            mu: Mutex::new(None),
            cv: Condvar::new(),
        }
    }

    fn send(&self, v: T) {
        let mut g = self.mu.lock().unwrap();
        *g = Some(v);
        self.cv.notify_one();
    }

    fn recv(&self) -> T {
        let mut g = self.mu.lock().unwrap();
        loop {
            if let Some(v) = g.take() {
                return v;
            }
            g = self.cv.wait(g).unwrap();
        }
    }
}

// Completely safe (`#![forbid(unsafe_code)]`) persistent worker request.
struct Pass1Job {
    body_end: usize,
    scan_start_bp: u64,
    stop_bp: u64,
    is_last: bool,
    force_split_bp: Option<u64>,
}

enum SafeReq {
    Pass1(Pass1Job),
    PhaseB {
        hist_s1: usize,
        win_s1: Box<[u8; WINDOW]>,
        need_resolve_mid: bool,
        a_out_len: usize,
        a_end_bp: u64,
        hist_mid_if_pre: usize,
        win_mid_if_pre: Option<Box<[u8; WINDOW]>>,
    },
    /// Return `tok_a` + `win_s1` back without running Phase B (on fallback / abort).
    ReturnBufs {
        tok_a_back: Option<TokenStream>,
        #[allow(dead_code)]
        win_s1_back: Option<Box<[u8; WINDOW]>>,
        out_b_back: Option<Vec<u8>>,
        win_mid_back: Option<Box<[u8; WINDOW]>>,
    },
    /// Ask Core 1 to resolve `W(mid)` only (for `Barrier` ablation mode).
    ResolveMid {
        hist_s1: usize,
        win_s1: Box<[u8; WINDOW]>,
        a_out_len: usize,
    },
    Shutdown,
}

enum SafeResp {
    Pass1Done {
        out: C1Pass1Out,
        /// Moved to Core 0 so Core 0 replays `tok_a` concurrently with Core 1 replaying `tok_b`.
        tok_a: Option<TokenStream>,
        /// Copy of `phi_mid` sent only if `Barrier` resolves serially — otherwise Core 1 keeps it!
        #[allow(dead_code)]
        a_extinct: bool,
    },
    MidResolved {
        win_s1: Box<[u8; WINDOW]>,
        win_mid: Box<[u8; WINDOW]>,
        hist_mid: usize,
    },
    PhaseBDone {
        crc_b: Result<u32, Err>,
        b_prefix_len: usize,
        b_tail_len: usize,
        hist_mid: usize,
        win_s1: Box<[u8; WINDOW]>,
        win_mid: Box<[u8; WINDOW]>,
        /// Moved to Core 0 for zero-copy streaming write (returned on next super-chunk).
        out_b: Vec<u8>,
        /// Only moved when `b_tail_len > 0` (via `tok_b` swap).
        tok_b_tail: Option<TokenStream>,
        chunk_end_bp: u64,
        hist_next: usize,
        win_next: Box<[u8; WINDOW]>,
    },
    Returned,
}



/// Run `Split-Direct 2T` in `stream` mode with a SINGLE persistent Core 1 worker thread
/// across ALL super-chunks and members, zero per-super-chunk `Box` allocations, `L2` copy,
/// inline `build_opt`, and optional `6A` extinction on Core 1's suffix.
pub fn decode_stream_padded_with_scratch<W: Write>(
    padded: &[u8],
    data_len: usize,
    cfg: SplitConfig,
    writer: &mut W,
    scratch: &mut SplitStreamScratch,
) -> Result<SplitStats, Err> {
    if data_len > padded.len() {
        return Err("data_len exceeds padded buffer");
    }
    let raw = &padded[..data_len];
    if cfg.threads <= 1 {
        let (n, members, crc) = crate::lowthread::direct_1t::decode_stream_l4_ring_stats::<false, _>(
            padded,
            data_len,
            L4_RING_192K,
            writer,
        )?;
        return Ok(SplitStats {
            members,
            direct_1t_members: members,
            out_bytes: n,
            prefix_bytes: n,
            crc32_last: crc,
            ..SplitStats::default()
        });
    }

    // Fast pre-check: if the entire input is smaller than `small_fallback_gz` and not forced,
    // bypass worker thread spawn completely.
    if !cfg.force_split && data_len < cfg.small_fallback_gz {
        let mut stats = SplitStats::default();
        let mut pos = 0usize;
        while pos < data_len {
            let body = parse_header_bounded(raw, pos, data_len)?;
            let (end_byte, mlen, crc) = scratch
                .ddec
                .decode_member_l4_ring::<false, _>(padded, body, data_len, L4_RING_192K, writer)?;
            let _ = verify_deflate_end_bounded((end_byte as u64) * 8, body, data_len)?;
            pos = verify_trailer_bounded(raw, end_byte, data_len, crc, mlen as u32)?;
            stats.members += 1;
            stats.direct_1t_members += 1;
            stats.out_bytes += mlen;
            stats.prefix_bytes += mlen;
            stats.crc32_last = crc;
        }
        if stats.members == 0 {
            return Err("empty gzip input");
        }
        return Ok(stats);
    }

    let mut stats = SplitStats::default();
    let published_s1 = AtomicU64::new(S1_PENDING);
    let abort_c1 = AtomicBool::new(false);
    let c1_failed = AtomicBool::new(false);
    let req_ch: SyncChan<SafeReq> = SyncChan::new();
    let resp_ch: SyncChan<SafeResp> = SyncChan::new();

    // Move reusable buffers into the persistent worker for the duration of the stream.
    let mut w_fdec = std::mem::take(&mut scratch.fdec);
    let mut w_tdec = std::mem::take(&mut scratch.tdec);
    let mut w_ring = std::mem::replace(&mut scratch.ring, RingLinear::new(RewindSize::R192K));
    let mut w_tok_a = scratch.tok_a.take().unwrap_or_default();
    let mut w_tok_b = scratch.tok_b.take().unwrap_or_default();
    let mut w_phi_mid = scratch
        .phi_mid
        .take()
        .unwrap_or_else(|| vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap());
    let mut w_phi_end = scratch
        .phi_end
        .take()
        .unwrap_or_else(|| vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap());
    let mut w_out_b = std::mem::take(&mut scratch.out_b);
    let mut w_win_mid = std::mem::replace(
        &mut scratch.win_mid,
        vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
    );
    let mut w_win_next = std::mem::replace(
        &mut scratch.win_next,
        vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
    );

    let _ = shared_lut();
    let res: Result<(), Err> = std::thread::scope(|sc| {
        let worker = sc.spawn(|| {
            loop {
                match req_ch.recv() {
                    SafeReq::Shutdown => break,
                    SafeReq::Pass1(job) => {
                        let mut jcfg = cfg;
                        jcfg.force_split_bp = job.force_split_bp;
                        let out = if cfg.use_6a {
                            run_core1_pass1::<true>(
                                padded,
                                job.body_end,
                                job.scan_start_bp,
                                job.stop_bp,
                                job.is_last,
                                jcfg,
                                &published_s1,
                                &abort_c1,
                                &c1_failed,
                                &mut w_fdec,
                                &mut w_tdec,
                                &mut w_ring,
                                &mut w_tok_a,
                                &mut w_phi_mid,
                                &mut w_tok_b,
                                &mut w_phi_end,
                            )
                        } else {
                            run_core1_pass1::<false>(
                                padded,
                                job.body_end,
                                job.scan_start_bp,
                                job.stop_bp,
                                job.is_last,
                                jcfg,
                                &published_s1,
                                &abort_c1,
                                &c1_failed,
                                &mut w_fdec,
                                &mut w_tdec,
                                &mut w_ring,
                                &mut w_tok_a,
                                &mut w_phi_mid,
                                &mut w_tok_b,
                                &mut w_phi_end,
                            )
                        };
                        let tok_a_send = if out.hit {
                            Some(std::mem::take(&mut w_tok_a))
                        } else {
                            None
                        };
                        let a_ext = out.a_extinct;
                        resp_ch.send(SafeResp::Pass1Done {
                            out,
                            tok_a: tok_a_send,
                            a_extinct: a_ext,
                        });
                    }
                    SafeReq::ResolveMid { hist_s1, win_s1, a_out_len } => {
                        let hm = resolve_phi_valid(&w_phi_mid, &win_s1, hist_s1, a_out_len, &mut w_win_mid);
                        let wm_send = std::mem::replace(
                            &mut w_win_mid,
                            vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
                        );
                        resp_ch.send(SafeResp::MidResolved {
                            win_s1,
                            win_mid: wm_send,
                            hist_mid: hm,
                        });
                    }
                    SafeReq::PhaseB {
                        hist_s1,
                        win_s1,
                        need_resolve_mid,
                        a_out_len,
                        a_end_bp,
                        hist_mid_if_pre,
                        win_mid_if_pre,
                    } => {
                        if let Some(wm) = win_mid_if_pre {
                            w_win_mid = wm;
                        }
                        let hist_mid = if need_resolve_mid {
                            resolve_phi_valid(
                                &w_phi_mid,
                                &win_s1,
                                hist_s1,
                                a_out_len,
                                &mut w_win_mid,
                            )
                        } else {
                            hist_mid_if_pre
                        };
                        let b_plen = w_tok_b.prefix_len;
                        if w_out_b.len() < b_plen {
                            w_out_b.resize(b_plen, 0);
                        }
                        let crc_res = if w_tok_b.out_len == 0 {
                            Ok((0u32, 0usize, 0usize))
                        } else {
                            replay_token_stream_crc(
                                &mut w_tok_b,
                                &w_win_mid,
                                hist_mid,
                                &mut w_out_b,
                            )
                        };
                        let hist_next = if w_tok_b.out_len == 0 {
                            w_win_next.copy_from_slice(&*w_win_mid);
                            hist_mid
                        } else if w_tok_b.extinct {
                            w_tok_b.capture_extinct_window(&mut w_win_next);
                            (hist_mid + w_tok_b.out_len).min(WINDOW)
                        } else {
                            resolve_phi_valid(
                                &w_phi_end,
                                &w_win_mid,
                                hist_mid,
                                w_tok_b.out_len,
                                &mut w_win_next,
                            )
                        };
                        let chunk_end_bp = if w_tok_b.out_len > 0 || w_tok_b.end_bitpos > 0 {
                            w_tok_b.end_bitpos
                        } else {
                            a_end_bp
                        };
                        let (crc_b, bp_len, bt_len) = match crc_res {
                            Ok((c, pl, tl)) => (Ok(c), pl, tl),
                            Err(e) => (Err(e), 0, 0),
                        };
                        let tok_b_tail = if bt_len > 0 {
                            Some(std::mem::take(&mut w_tok_b))
                        } else {
                            None
                        };
                        let out_b_send = std::mem::take(&mut w_out_b);
                        let win_mid_send = std::mem::replace(
                            &mut w_win_mid,
                            vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
                        );
                        let win_next_send = std::mem::replace(
                            &mut w_win_next,
                            vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
                        );
                        resp_ch.send(SafeResp::PhaseBDone {
                            crc_b,
                            b_prefix_len: bp_len,
                            b_tail_len: bt_len,
                            hist_mid,
                            win_s1,
                            win_mid: win_mid_send,
                            out_b: out_b_send,
                            tok_b_tail,
                            chunk_end_bp,
                            hist_next,
                            win_next: win_next_send,
                        });
                    }
                    SafeReq::ReturnBufs {
                        tok_a_back,
                        win_s1_back: _,
                        out_b_back,
                        win_mid_back,
                    } => {
                        if let Some(ta) = tok_a_back {
                            w_tok_a = ta;
                        }
                        if let Some(ob) = out_b_back {
                            w_out_b = ob;
                        }
                        if let Some(wm) = win_mid_back {
                            w_win_mid = wm;
                        }
                        resp_ch.send(SafeResp::Returned);
                    }
                }
            }
        });

        let main_res: Result<(), Err> = (|| {
            let mut pos = 0usize;
            while pos < data_len {
                let body = parse_header_bounded(raw, pos, data_len)?;
                let body_end = data_len.saturating_sub(8);
                let member_gz_len = body_end.saturating_sub(body);

                if !cfg.force_split && member_gz_len < cfg.small_fallback_gz {
                    let (end_byte, mlen, crc) = scratch.ddec.decode_member_l4_ring::<false, _>(
                        padded,
                        body,
                        data_len,
                        L4_RING_192K,
                        writer,
                    )?;
                    let _ = verify_deflate_end_bounded((end_byte as u64) * 8, body, data_len)?;
                    pos = verify_trailer_bounded(raw, end_byte, data_len, crc, mlen as u32)?;
                    stats.members += 1;
                    stats.direct_1t_members += 1;
                    stats.out_bytes += mlen;
                    stats.prefix_bytes += mlen;
                    stats.crc32_last = crc;
                    continue;
                }

                let end_bp = (body_end as u64) * 8;
                let mut cur_bp = (body as u64) * 8;
                let mut hist_cur = 0usize;
                let mut member_crc = crc32fast::Hasher::new();
                let mut member_out = 0u64;
                let mut final_end_bp = cur_bp;
                let win_sz = cfg.super_chunk_gz.max(512 * 1024);

                while cur_bp < end_bp {
                    let rem_bytes = ((end_bp - cur_bp) / 8) as usize;
                    let is_last = cfg.force_split_bp.is_some() || rem_bytes <= (win_sz * 3) / 2;
                    let stop_bp = if is_last {
                        end_bp
                    } else {
                        cur_bp + (win_sz as u64) * 8
                    };
                    let scan_start_bp = cur_bp
                        + ((stop_bp - cur_bp) as f64 * cfg.split_frac.clamp(0.05, 0.95)) as u64;

                    published_s1.store(cfg.force_split_bp.unwrap_or(S1_PENDING), Ordering::Release);
                    abort_c1.store(false, Ordering::Release);
                    c1_failed.store(false, Ordering::Release);

                    req_ch.send(SafeReq::Pass1(Pass1Job {
                        body_end,
                        scan_start_bp,
                        stop_bp,
                        is_last,
                        force_split_bp: cfg.force_split_bp,
                    }));

                    let hook = SplitHook {
                        target_bp: &published_s1,
                        abort_c1: &abort_c1,
                        c1_failed: &c1_failed,
                    };
                    let c0_res = scratch.ddec.decode_stream_direct(
                        padded,
                        data_len,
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
                    if c0_res.is_err() {
                        abort_c1.store(true, Ordering::Release);
                    }
                    let c1_resp = resp_ch.recv();
                    let (p1, mut maybe_tok_a) = match c1_resp {
                        SafeResp::Pass1Done { out, tok_a, .. } => (out, tok_a),
                        _ => unreachable!(),
                    };
                    stats.fp_retries += p1.fp_retries;

                    let c0_out = c0_res?;
                    match c0_out {
                        DirectOutcome::Eof {
                            out_len,
                            end_bp: eof_bp,
                            crc32,
                            fp_crossed,
                        } => {
                            if let Some(ta) = maybe_tok_a.take() {
                                req_ch.send(SafeReq::ReturnBufs {
                                    tok_a_back: Some(ta),
                                    win_s1_back: None,
                                    out_b_back: None,
                                    win_mid_back: None,
                                });
                                let _ = resp_ch.recv();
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
                            break;
                        }
                        DirectOutcome::Stopped {
                            out_len,
                            end_bp: st_bp,
                            crc32,
                        } => {
                            if let Some(ta) = maybe_tok_a.take() {
                                req_ch.send(SafeReq::ReturnBufs {
                                    tok_a_back: Some(ta),
                                    win_s1_back: None,
                                    out_b_back: None,
                                    win_mid_back: None,
                                });
                                let _ = resp_ch.recv();
                            }
                            stats.c1_fallbacks += 1;
                            combine_crc(&mut member_crc, crc32, out_len);
                            member_out += out_len as u64;
                            stats.prefix_bytes += out_len as u64;
                            stats.super_chunks += 1;
                            std::mem::swap(&mut scratch.win_cur, &mut scratch.win_s1);
                            cur_bp = st_bp;
                        }
                        DirectOutcome::HitSplit {
                            out_len: out_s1,
                            end_bp: hit_bp,
                            prefix_crc,
                            ..
                        } if p1.hit && hit_bp == p1.s1 => {
                            let mut tok_a = maybe_tok_a.take().expect("tok_a present on hit");
                            let hist_s1 = hist_cur;
                            let a_plen = tok_a.prefix_len;
                            if scratch.out_a.len() < a_plen {
                                scratch.out_a.resize(a_plen, 0);
                            }

                            // Swap `win_s1` into Phase B request (zero 32 KiB copy!).
                            let win_s1_box = std::mem::replace(
                                &mut scratch.win_s1,
                                vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap(),
                            );
                            // Wait: `Pipelined` needs `win_s1` on BOTH Core 0 (`tok_a` replay) and
                            // Core 1 (`resolve_phi_valid`). Clone 32 KiB once (~2 us, L1/L2 hot).
                            let win_s1_for_c1 = win_s1_box.clone();

                            // Launch Phase B on Core 1 while Core 0 replays `tok_a`.
                            // Wait: in `Pipelined` mode, Core 1 needs `tok_a`'s extinct window if `tok_a.extinct`.
                            let mut win_mid_pre = if tok_a.extinct {
                                let mut wm: Box<[u8; WINDOW]> =
                                    vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap();
                                tok_a.capture_extinct_window(&mut wm);
                                Some(wm)
                            } else {
                                None
                            };
                            let hist_mid_pre = (hist_s1 + tok_a.out_len).min(WINDOW);

                            let (need_resolve_mid, wm_opt, hm_val, win_s1_box) = match cfg.exec_mode {
                                ExecMode::Pipelined => {
                                    if let Some(wm) = win_mid_pre.take() {
                                        (false, Some(wm), hist_mid_pre, win_s1_box)
                                    } else {
                                        (true, None, 0, win_s1_box)
                                    }
                                }
                                ExecMode::Barrier => {
                                    // Genuine barrier ablation: serially resolve W(mid) and wait
                                    // for MidResolved BEFORE Core 0 replays tok_a or Core 1 replays tok_b!
                                    stats.barrier_syncs += 1;
                                    if let Some(wm) = win_mid_pre.take() {
                                        (false, Some(wm), hist_mid_pre, win_s1_box)
                                    } else {
                                        req_ch.send(SafeReq::ResolveMid {
                                            hist_s1,
                                            win_s1: win_s1_box,
                                            a_out_len: tok_a.out_len,
                                        });
                                        match resp_ch.recv() {
                                            SafeResp::MidResolved {
                                                win_s1: ws1_ret,
                                                win_mid: wm_ret,
                                                hist_mid: hm_ret,
                                            } => (false, Some(wm_ret), hm_ret, ws1_ret),
                                            _ => unreachable!(),
                                        }
                                    }
                                }
                            };

                            let a_out_len = tok_a.out_len;
                            let a_end_bp = tok_a.end_bitpos;
                            let (crc_a, a_pl, a_tl) = match cfg.exec_mode {
                                ExecMode::Pipelined => {
                                    // Overlap Core 1 Phase B concurrently with Core 0 `tok_a` replay.
                                    req_ch.send(SafeReq::PhaseB {
                                        hist_s1,
                                        win_s1: win_s1_for_c1,
                                        need_resolve_mid,
                                        a_out_len,
                                        a_end_bp,
                                        hist_mid_if_pre: hm_val,
                                        win_mid_if_pre: wm_opt,
                                    });
                                    replay_token_stream_crc(
                                        &mut tok_a,
                                        &win_s1_box,
                                        hist_s1,
                                        &mut scratch.out_a,
                                    )?
                                }
                                ExecMode::Barrier => {
                                    // Genuine barrier ablation: W(mid) is already resolved above;
                                    // serialize Core 0 `tok_a` replay to completion BEFORE sending PhaseB.
                                    let res_a = replay_token_stream_crc(
                                        &mut tok_a,
                                        &win_s1_box,
                                        hist_s1,
                                        &mut scratch.out_a,
                                    )?;
                                    req_ch.send(SafeReq::PhaseB {
                                        hist_s1,
                                        win_s1: win_s1_for_c1,
                                        need_resolve_mid,
                                        a_out_len,
                                        a_end_bp,
                                        hist_mid_if_pre: hm_val,
                                        win_mid_if_pre: wm_opt,
                                    });
                                    res_a
                                }
                            };
                            scratch.win_s1 = win_s1_box;
                            if a_tl > 0 {
                                stats.extinct_hits_a += 1;
                            }

                            let b_resp = resp_ch.recv();
                            let (
                                crc_b_res,
                                b_pl,
                                b_tl,
                                _hist_mid,
                                _ws1_ret,
                                wm_ret,
                                ob_ret,
                                tok_b_tail,
                                chunk_end_bp,
                                hist_next,
                                win_next_ret,
                            ) = match b_resp {
                                SafeResp::PhaseBDone {
                                    crc_b,
                                    b_prefix_len,
                                    b_tail_len,
                                    hist_mid,
                                    win_s1,
                                    win_mid,
                                    out_b,
                                    tok_b_tail,
                                    chunk_end_bp,
                                    hist_next,
                                    win_next,
                                } => (
                                    crc_b,
                                    b_prefix_len,
                                    b_tail_len,
                                    hist_mid,
                                    win_s1,
                                    win_mid,
                                    out_b,
                                    tok_b_tail,
                                    chunk_end_bp,
                                    hist_next,
                                    win_next,
                                ),
                                _ => unreachable!(),
                            };
                            let crc_b = crc_b_res?;
                            if b_tl > 0 {
                                stats.extinct_hits_b += 1;
                            }

                            // Write `out_a` (prefix + extinct tail) and `out_b` (prefix + extinct tail).
                            if a_pl > 0 {
                                writer
                                    .write_all(&scratch.out_a[..a_pl])
                                    .map_err(|_| "write failed")?;
                            }
                            if a_tl > 0 {
                                writer
                                    .write_all(tok_a.tail_bytes())
                                    .map_err(|_| "write failed")?;
                            }
                            if b_pl > 0 {
                                writer
                                    .write_all(&ob_ret[..b_pl])
                                    .map_err(|_| "write failed")?;
                            }
                            if let Some(ref tb) = tok_b_tail {
                                if b_tl > 0 {
                                    writer
                                        .write_all(tb.tail_bytes())
                                        .map_err(|_| "write failed")?;
                                }
                            }

                            // Return reusable buffers to worker immediately.
                            req_ch.send(SafeReq::ReturnBufs {
                                tok_a_back: Some(tok_a),
                                win_s1_back: None,
                                out_b_back: Some(ob_ret),
                                win_mid_back: Some(wm_ret),
                            });
                            let _ = resp_ch.recv();

                            let a_len = a_pl + a_tl;
                            let b_len = b_pl + b_tl;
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
                            stats.tok_bytes += p1.tok_bytes as u64;

                            scratch.win_cur = win_next_ret;
                            hist_cur = hist_next;
                            cur_bp = chunk_end_bp;
                            if p1.eof_reached {
                                final_end_bp = chunk_end_bp;
                                break;
                            }
                        }
                        DirectOutcome::HitSplit { .. } => {
                            if let Some(ta) = maybe_tok_a.take() {
                                req_ch.send(SafeReq::ReturnBufs {
                                    tok_a_back: Some(ta),
                                    win_s1_back: None,
                                    out_b_back: None,
                                    win_mid_back: None,
                                });
                                let _ = resp_ch.recv();
                            }
                            return Err("split mismatch");
                        }
                    }
                }

                let next_pos = verify_deflate_end_bounded(final_end_bp, body, data_len)?;
                let final_crc = member_crc.finalize();
                pos = verify_trailer_bounded(raw, next_pos, data_len, final_crc, member_out as u32)?;
                stats.members += 1;
                stats.out_bytes += member_out;
                stats.crc32_last = final_crc;
            }
            if stats.members == 0 {
                return Err("empty gzip input");
            }
            Ok(())
        })();

        req_ch.send(SafeReq::Shutdown);
        worker.join().expect("split_direct_2t worker panicked");
        main_res
    });

    // Restore reusable buffers back to `scratch`.
    scratch.fdec = w_fdec;
    scratch.tdec = w_tdec;
    scratch.ring = w_ring;
    scratch.tok_a = Some(w_tok_a);
    scratch.tok_b = Some(w_tok_b);
    scratch.phi_mid = Some(w_phi_mid);
    scratch.phi_end = Some(w_phi_end);
    scratch.out_b = w_out_b;
    scratch.win_mid = w_win_mid;
    scratch.win_next = w_win_next;

    res?;
    Ok(stats)
}

/// Run `Split-Direct 2T` in `fresh` mode (returns full `Vec<u8>` + `SplitStats`).
/// Uses bomb-safe exact `ISIZE` prealloc + `L2` + `use_6a` ablation + persistent worker.
pub fn decode_fresh_padded_with_stats(
    padded: &[u8],
    data_len: usize,
    cfg: SplitConfig,
) -> Result<(Vec<u8>, SplitStats), Err> {
    if data_len > padded.len() {
        return Err("data_len exceeds padded buffer");
    }
    let raw = &padded[..data_len];
    if cfg.threads <= 1 || (!cfg.force_split && data_len < cfg.small_fallback_gz) {
        let (out, members, crc) = crate::lowthread::direct_1t::decode_fresh_prealloc_stats::<false>(padded, data_len)?;
        let n = out.len() as u64;
        return Ok((
            out,
            SplitStats {
                members,
                direct_1t_members: members,
                out_bytes: n,
                prefix_bytes: n,
                crc32_last: crc,
                ..SplitStats::default()
            },
        ));
    }

    // For `fresh` mode on a single large member, decode prefix directly into `out[..]`
    // and replay `tok_a`/`tok_b` directly into `out[s1..]` and `out[mid..]` in parallel!
    // Multi-member falls back seamlessly to `decode_stream_padded_with_scratch` into a pre-sized Vec.
    let body0 = parse_header_bounded(raw, 0, data_len)?;
    let body_end = data_len.saturating_sub(8);
    let cap = bomb_safe_prealloc_cap(raw, body_end);
    let mut out = Vec::with_capacity(cap + OUT_MARGIN);

    let mut ddec = DirectDecoder::new();
    let mut fdec = fast_bce::Decoder::default();
    let mut tdec = TokenDecoder::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut tok_a = TokenStream::default();
    let mut tok_b = TokenStream::default();
    let mut phi_mid: Box<[u16; WINDOW]> = vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap();
    let mut phi_end: Box<[u16; WINDOW]> = vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap();

    let published_s1 = AtomicU64::new(cfg.force_split_bp.unwrap_or(S1_PENDING));
    let abort_c1 = AtomicBool::new(false);
    let c1_failed = AtomicBool::new(false);

    if body_end <= body0 {
        return Err("truncated gzip body");
    }
    let start_bp = (body0 as u64) * 8;
    let end_bp = (body_end as u64) * 8;
    let scan_start_bp =
        start_bp + ((end_bp - start_bp) as f64 * cfg.split_frac.clamp(0.05, 0.95)) as u64;

    out.resize(cap + OUT_MARGIN, 0);

    let _ = shared_lut();
    let (c0_res, c1_out) = std::thread::scope(|sc| {
        let h1 = sc.spawn(|| {
            if cfg.use_6a {
                run_core1_pass1::<true>(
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
                    &mut tok_a,
                    &mut phi_mid,
                    &mut tok_b,
                    &mut phi_end,
                )
            } else {
                run_core1_pass1::<false>(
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
                    &mut tok_a,
                    &mut phi_mid,
                    &mut tok_b,
                    &mut phi_end,
                )
            }
        });
        let hook = SplitHook {
            target_bp: &published_s1,
            abort_c1: &abort_c1,
            c1_failed: &c1_failed,
        };
        let r0 = ddec.decode_fresh_direct(padded, data_len, start_bp, &mut out, 0, Some(hook));
        if r0.is_err() {
            abort_c1.store(true, Ordering::Release);
        }
        let r1 = h1.join().expect("core1 fresh panic");
        (r0, r1)
    });

    let mut stats = SplitStats {
        fp_retries: c1_out.fp_retries,
        ..SplitStats::default()
    };

    match c0_res? {
        DirectOutcome::Eof {
            out_len,
            end_bp: eof_bp,
            crc32,
            fp_crossed,
        } => {
            let next_pos = verify_deflate_end_bounded(eof_bp, body0, data_len)?;
            let after_pos = verify_trailer_bounded(raw, next_pos, data_len, crc32, out_len as u32)?;
            out.truncate(out_len);
            if fp_crossed {
                stats.fp_fallbacks += 1;
            } else {
                stats.c1_fallbacks += 1;
            }
            stats.members = 1;
            stats.super_chunks = 1;
            stats.out_bytes = out_len as u64;
            stats.prefix_bytes = out_len as u64;
            stats.crc32_last = crc32;
            // Trailing member(s)?
            if after_pos < data_len {
                let mut sc_buf = SplitStreamScratch::new();
                let mut tail_cfg = cfg;
                tail_cfg.force_split_bp = None;
                let tail_stats = decode_stream_padded_with_scratch(
                    &padded[after_pos..],
                    data_len - after_pos,
                    tail_cfg,
                    &mut out,
                    &mut sc_buf,
                )?;
                stats.members += tail_stats.members;
                stats.super_chunks += tail_stats.super_chunks;
                stats.split_hits += tail_stats.split_hits;
                stats.barrier_syncs += tail_stats.barrier_syncs;
                stats.fp_retries += tail_stats.fp_retries;
                stats.fp_fallbacks += tail_stats.fp_fallbacks;
                stats.c1_fallbacks += tail_stats.c1_fallbacks;
                stats.direct_1t_members += tail_stats.direct_1t_members;
                stats.extinct_hits_a += tail_stats.extinct_hits_a;
                stats.extinct_hits_b += tail_stats.extinct_hits_b;
                stats.out_bytes += tail_stats.out_bytes;
                stats.prefix_bytes += tail_stats.prefix_bytes;
                stats.suffix_a_bytes += tail_stats.suffix_a_bytes;
                stats.suffix_b_bytes += tail_stats.suffix_b_bytes;
                stats.tok_bytes += tail_stats.tok_bytes;
                stats.crc32_last = tail_stats.crc32_last;
            }
            Ok((out, stats))
        }
        DirectOutcome::HitSplit {
            out_len: out_s1,
            end_bp: hit_bp,
            prefix_crc,
            hist_len: hist_s1,
        } if c1_out.hit && hit_bp == c1_out.s1 => {
            let a_len = tok_a.out_len;
            let b_len = tok_b.out_len;
            let total_len = out_s1 + a_len + b_len;
            if out.len() < total_len {
                out.resize(total_len, 0);
            }
            // Capture `W(s_1)`.
            let mut win_s1: Box<[u8; WINDOW]> =
                vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap();
            if hist_s1 > 0 {
                win_s1[WINDOW - hist_s1..WINDOW].copy_from_slice(&out[out_s1 - hist_s1..out_s1]);
            }
            let mut win_mid: Box<[u8; WINDOW]> =
                vec![0u8; WINDOW].into_boxed_slice().try_into().unwrap();

            let (out_ab_a, out_ab_b) = out[out_s1..total_len].split_at_mut(a_len);
            let (ra, rb) = if b_len == 0 {
                if cfg.exec_mode == ExecMode::Barrier {
                    stats.barrier_syncs += 1;
                }
                let ra = replay_token_stream_crc(&mut tok_a, &win_s1, hist_s1, out_ab_a).map(
                    |(c, pl, tl)| {
                        if tl > 0 {
                            out_ab_a[pl..pl + tl].copy_from_slice(tok_a.tail_bytes());
                        }
                        (c, tl)
                    },
                );
                (ra, Ok((0u32, 0usize)))
            } else {
                match cfg.exec_mode {
                    ExecMode::Barrier => {
                        // Genuine Barrier ablation: resolve W(mid) serially, replay `tok_a` to
                        // completion, and only THEN replay `tok_b` (zero Phase B overlap).
                        stats.barrier_syncs += 1;
                        let hm = if tok_a.extinct {
                            tok_a.capture_extinct_window(&mut win_mid);
                            (hist_s1 + a_len).min(WINDOW)
                        } else {
                            resolve_phi_valid(&phi_mid, &win_s1, hist_s1, a_len, &mut win_mid)
                        };
                        let ra = replay_token_stream_crc(&mut tok_a, &win_s1, hist_s1, out_ab_a).map(
                            |(c, pl, tl)| {
                                if tl > 0 {
                                    out_ab_a[pl..pl + tl].copy_from_slice(tok_a.tail_bytes());
                                }
                                (c, tl)
                            },
                        );
                        let rb = replay_token_stream_crc(&mut tok_b, &win_mid, hm, out_ab_b).map(
                            |(cb, pl, tl)| {
                                if tl > 0 {
                                    out_ab_b[pl..pl + tl].copy_from_slice(tok_b.tail_bytes());
                                }
                                (cb, tl)
                            },
                        );
                        (ra, rb)
                    }
                    ExecMode::Pipelined => {
                        let hm_opt = if tok_a.extinct {
                            tok_a.capture_extinct_window(&mut win_mid);
                            Some((hist_s1 + a_len).min(WINDOW))
                        } else {
                            None
                        };
                        std::thread::scope(|sc| {
                            let wm_ref = &mut *win_mid;
                            let ws1_ref = &*win_s1;
                            let pm_ref = &*phi_mid;
                            let tb_ref = &mut tok_b;
                            let hb = sc.spawn(move || -> Result<(u32, usize), Err> {
                                let hm = match hm_opt {
                                    Some(h) => h,
                                    None => resolve_phi_valid(pm_ref, ws1_ref, hist_s1, a_len, wm_ref),
                                };
                                let (cb, pl, tl) =
                                    replay_token_stream_crc(tb_ref, wm_ref, hm, out_ab_b)?;
                                if tl > 0 {
                                    out_ab_b[pl..pl + tl].copy_from_slice(tb_ref.tail_bytes());
                                }
                                Ok((cb, tl))
                            });
                            let ra = replay_token_stream_crc(&mut tok_a, ws1_ref, hist_s1, out_ab_a)
                                .map(|(c, pl, tl)| {
                                    if tl > 0 {
                                        out_ab_a[pl..pl + tl].copy_from_slice(tok_a.tail_bytes());
                                    }
                                    (c, tl)
                                });
                            let rb = hb.join().expect("phase b fresh panic");
                            (ra, rb)
                        })
                    }
                }
            };

            let (crc_a, a_tl) = ra?;
            let (crc_b, b_tl) = rb?;
            if a_tl > 0 {
                stats.extinct_hits_a += 1;
            }
            if b_tl > 0 {
                stats.extinct_hits_b += 1;
            }
            let mut pc = prefix_crc;
            combine_crc(&mut pc, crc_a, a_len);
            combine_crc(&mut pc, crc_b, b_len);
            let final_crc = pc.finalize();
            let final_end_bp = if b_len > 0 || tok_b.end_bitpos > 0 {
                tok_b.end_bitpos
            } else {
                tok_a.end_bitpos
            };
            let next_pos = verify_deflate_end_bounded(final_end_bp, body0, data_len)?;
            let after_pos = verify_trailer_bounded(raw, next_pos, data_len, final_crc, total_len as u32)?;
            out.truncate(total_len);
            stats.members = 1;
            stats.super_chunks = 1;
            stats.split_hits = 1;
            stats.out_bytes = total_len as u64;
            stats.prefix_bytes = out_s1 as u64;
            stats.suffix_a_bytes = a_len as u64;
            stats.suffix_b_bytes = b_len as u64;
            stats.tok_bytes = c1_out.tok_bytes as u64;
            stats.crc32_last = final_crc;

            if after_pos < data_len {
                let mut sc_buf = SplitStreamScratch::new();
                let mut tail_cfg = cfg;
                tail_cfg.force_split_bp = None;
                let tail_stats = decode_stream_padded_with_scratch(
                    &padded[after_pos..],
                    data_len - after_pos,
                    tail_cfg,
                    &mut out,
                    &mut sc_buf,
                )?;
                stats.members += tail_stats.members;
                stats.super_chunks += tail_stats.super_chunks;
                stats.split_hits += tail_stats.split_hits;
                stats.barrier_syncs += tail_stats.barrier_syncs;
                stats.fp_retries += tail_stats.fp_retries;
                stats.fp_fallbacks += tail_stats.fp_fallbacks;
                stats.c1_fallbacks += tail_stats.c1_fallbacks;
                stats.direct_1t_members += tail_stats.direct_1t_members;
                stats.extinct_hits_a += tail_stats.extinct_hits_a;
                stats.extinct_hits_b += tail_stats.extinct_hits_b;
                stats.out_bytes += tail_stats.out_bytes;
                stats.prefix_bytes += tail_stats.prefix_bytes;
                stats.suffix_a_bytes += tail_stats.suffix_a_bytes;
                stats.suffix_b_bytes += tail_stats.suffix_b_bytes;
                stats.tok_bytes += tail_stats.tok_bytes;
                stats.crc32_last = tail_stats.crc32_last;
            }
            Ok((out, stats))
        }
        _ => Err("split mismatch"),
    }
}
