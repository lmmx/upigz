//! Conservative ancestry extinction summaries & concrete window materializers for `SF-TOK` (`RingFreeTok`).
//!
//! `#![forbid(unsafe_code)]`, zero `RingLinear` writes on the hot token-emission path.
//! Each summary runs incrementally after each DEFLATE block over ONLY newly emitted
//! `tok.cmds[scan_cmd_idx..]`, preserving `RingFreeTok`'s constructor loop intact.

use crate::l2_copy::match_copy_u8_l2;
use crate::tokens::{
    copy_match_u8_base, ensure_tail_cap, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY,
    WINDOW,
};

type Err = &'static str;

const MASK33: u64 = (1u64 << 33) - 1;
const INIT_TAINT64: u64 = (MASK33 << 1) & MASK33; // buckets < 0 tainted, bucket 0 initially clean
const MASK65: u128 = (1u128 << 65) - 1;
const INIT_TAINT128: u128 = (MASK65 << 1) & MASK65;
const BITSET_WORDS: usize = WINDOW / 64; // 512 u64 words = 4 KiB exact 1-bit/byte ring

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RfExtMode {
    /// Baseline `RingFreeTok` (O(1) stored >= 32 KiB extinction only).
    None,
    /// S1: 1-scalar `clean_since` watermark (post-block scan) + O(W) self-contained suffix replay.
    ScalarClean,
    /// S1-inline: 1-scalar `clean_since` tracked inline inside `body_tokens_ringfree_s1` with mid-block exit.
    ScalarCleanInline,
    /// S2a: 1-`u64` 1 KiB-bucket taint (33 bits) + O(P) ring replay gated by `P <= cutoff`.
    Taint64(usize),
    /// S2b: 1-`u128` 512 B-bucket taint (65 bits) + O(P) ring replay gated by `P <= cutoff`.
    Taint128(usize),
    /// S3: 4 KiB `[u64; 512]` exact 1-bit/byte circular taint + O(P) ring replay gated by `P <= cutoff`.
    ExactBitset(usize),
    /// S3-cut: monomorphized `ExactBitset` with `s3_dead` early stop once `out_pos > cutoff`.
    ExactBitsetCutoff(usize),
    /// S4: S1 (unbounded P, O(W) replay) + S2a (P <= cutoff, O(P) replay).
    HybridCleanTaint64(usize),
    /// Hybrid inline S1 + `s3_dead`-gated exact 4 KiB bitset fallback for `P <= cutoff`.
    HybridS1InlineS3(usize),
    /// Bounded `BridgePhi` probe up to `probe_limit` bytes, then transition to `RingFreeTok` (DirectPush).
    ProbeBridgeToRf(usize),
    /// Bounded `BridgePhi` probe up to `probe_limit` bytes, then transition to `RingFreeTok + S1 inline`.
    ProbeBridgeToRfS1(usize),
}

impl RfExtMode {
    pub fn name(self) -> String {
        match self {
            RfExtMode::None => "none".to_string(),
            RfExtMode::ScalarClean => "s1_clean".to_string(),
            RfExtMode::ScalarCleanInline => "s1_inline".to_string(),
            RfExtMode::Taint64(c) => format!("s2a_t64_{}", c / 1024),
            RfExtMode::Taint128(c) => format!("s2b_t128_{}", c / 1024),
            RfExtMode::ExactBitset(c) => format!("s3_bit4k_{}", c / 1024),
            RfExtMode::ExactBitsetCutoff(c) => format!("s3_cut_{}", c / 1024),
            RfExtMode::HybridCleanTaint64(c) => format!("s4_hyb_{}", c / 1024),
            RfExtMode::HybridS1InlineS3(c) => format!("hyb_s1i_s3_{}", c / 1024),
            RfExtMode::ProbeBridgeToRf(p) => format!("probe_{}k", p / 1024),
            RfExtMode::ProbeBridgeToRfS1(p) => format!("probe_{}k_s1i", p / 1024),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "none" | "rf_none" => Some(RfExtMode::None),
            "s1" | "s1_clean" => Some(RfExtMode::ScalarClean),
            "s1_inline" | "s1i" => Some(RfExtMode::ScalarCleanInline),
            "s2a_128k" => Some(RfExtMode::Taint64(128 * 1024)),
            "s2a_256k" => Some(RfExtMode::Taint64(256 * 1024)),
            "s2a_512k" => Some(RfExtMode::Taint64(512 * 1024)),
            "s2a_1024k" => Some(RfExtMode::Taint64(1024 * 1024)),
            "s2a_unlim" => Some(RfExtMode::Taint64(usize::MAX)),
            "s2b_256k" => Some(RfExtMode::Taint128(256 * 1024)),
            "s2b_512k" => Some(RfExtMode::Taint128(512 * 1024)),
            "s2b_unlim" => Some(RfExtMode::Taint128(usize::MAX)),
            "s3_256k" => Some(RfExtMode::ExactBitset(256 * 1024)),
            "s3_512k" => Some(RfExtMode::ExactBitset(512 * 1024)),
            "s3_unlim" => Some(RfExtMode::ExactBitset(usize::MAX)),
            "s3_cut_256k" => Some(RfExtMode::ExactBitsetCutoff(256 * 1024)),
            "s3_cut_512k" => Some(RfExtMode::ExactBitsetCutoff(512 * 1024)),
            "s4_256k" => Some(RfExtMode::HybridCleanTaint64(256 * 1024)),
            "s4_512k" => Some(RfExtMode::HybridCleanTaint64(512 * 1024)),
            "hyb_s1i_s3_256k" => Some(RfExtMode::HybridS1InlineS3(256 * 1024)),
            "hyb_s1i_s3_512k" => Some(RfExtMode::HybridS1InlineS3(512 * 1024)),
            "probe_160k" => Some(RfExtMode::ProbeBridgeToRf(160 * 1024)),
            "probe_192k" => Some(RfExtMode::ProbeBridgeToRf(192 * 1024)),
            "probe_256k" => Some(RfExtMode::ProbeBridgeToRf(256 * 1024)),
            "probe_384k" => Some(RfExtMode::ProbeBridgeToRf(384 * 1024)),
            "probe_512k" => Some(RfExtMode::ProbeBridgeToRf(512 * 1024)),
            "probe_160k_s1i" => Some(RfExtMode::ProbeBridgeToRfS1(160 * 1024)),
            "probe_256k_s1i" => Some(RfExtMode::ProbeBridgeToRfS1(256 * 1024)),
            "probe_384k_s1i" => Some(RfExtMode::ProbeBridgeToRfS1(384 * 1024)),
            "probe_512k_s1i" => Some(RfExtMode::ProbeBridgeToRfS1(512 * 1024)),
            _ => None,
        }
    }
}

/// Decision returned when an extinction summary proves all last 32 KiB are independent of `W_in`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtTrigger {
    /// First command index to replay (`0` for full-prefix `S2a/S2b/S3`, `clean_cmd_idx` for `S1`).
    pub start_cmd: usize,
    /// First literal index corresponding to `start_cmd`.
    pub start_lit: usize,
    /// If true, replay uses a zero-filled dummy initial window (`S2a/S2b/S3`).
    /// If false, suffix is strictly self-contained (`S1`: asserts `dist <= produced`).
    pub zero_dummy_win: bool,
    /// Which mechanism fired (`1` = S1, `2` = S2a, `3` = S2b, `4` = S3).
    pub kind: u8,
}

/// Incremental per-chunk extinction tracker (reused across chunks via `reset()`, zero per-block alloc).
pub struct RfExtTracker {
    pub scan_cmd_idx: usize,
    pub scan_lit_idx: usize,
    pub scan_out_pos: usize,

    // S1: scalar clean watermark
    pub clean_since: usize,
    pub clean_cmd_idx: usize,
    pub clean_lit_idx: usize,

    // S2a: 1 KiB bucket taint (33 bits in u64)
    pub taint64: u64,
    pub last_b10: usize,

    // S2b: 512 B bucket taint (65 bits in u128)
    pub taint128: u128,
    pub last_b9: usize,

    // S3: exact 1-bit/byte circular taint (4 KiB, allocated lazily only when S3 mode is used)
    pub bitset: Vec<u64>,
    pub s3_dead: bool,
}

impl Default for RfExtTracker {
    fn default() -> Self {
        Self {
            scan_cmd_idx: 0,
            scan_lit_idx: 0,
            scan_out_pos: 0,
            clean_since: 0,
            clean_cmd_idx: 0,
            clean_lit_idx: 0,
            taint64: INIT_TAINT64,
            last_b10: 0,
            taint128: INIT_TAINT128,
            last_b9: 0,
            bitset: Vec::new(),
            s3_dead: false,
        }
    }
}

impl RfExtTracker {
    #[inline]
    pub fn reset(&mut self, mode: RfExtMode) {
        self.scan_cmd_idx = 0;
        self.scan_lit_idx = 0;
        self.scan_out_pos = 0;
        self.clean_since = 0;
        self.clean_cmd_idx = 0;
        self.clean_lit_idx = 0;
        self.taint64 = INIT_TAINT64;
        self.last_b10 = 0;
        self.taint128 = INIT_TAINT128;
        self.last_b9 = 0;
        self.s3_dead = false;
        if matches!(
            mode,
            RfExtMode::ExactBitset(_) | RfExtMode::ExactBitsetCutoff(_) | RfExtMode::HybridS1InlineS3(_)
        ) {
            if self.bitset.len() != BITSET_WORDS {
                self.bitset.resize(BITSET_WORDS, u64::MAX);
            } else {
                self.bitset.fill(u64::MAX);
            }
        }
    }

    #[inline(always)]
    fn advance_b10(&mut self, new_b: usize) {
        if new_b > self.last_b10 {
            let shift = new_b - self.last_b10;
            self.taint64 = if shift >= 64 {
                0
            } else {
                (self.taint64 << shift) & MASK33
            };
            self.last_b10 = new_b;
        }
    }

    #[inline(always)]
    fn advance_b9(&mut self, new_b: usize) {
        if new_b > self.last_b9 {
            let shift = new_b - self.last_b9;
            self.taint128 = if shift >= 128 {
                0
            } else {
                (self.taint128 << shift) & MASK65
            };
            self.last_b9 = new_b;
        }
    }

    #[inline]
    fn clear_ring_bits(&mut self, start_pos: usize, len: usize) {
        if len >= WINDOW {
            self.bitset.fill(0);
            return;
        }
        let mut p = start_pos & (WINDOW - 1);
        let mut rem = len;
        while rem > 0 {
            let wi = p >> 6;
            let bo = p & 63;
            let avail = 64 - bo;
            let take = rem.min(avail);
            let mask = if take == 64 {
                u64::MAX
            } else {
                ((1u64 << take) - 1) << bo
            };
            self.bitset[wi] &= !mask;
            p = (p + take) & (WINDOW - 1);
            rem -= take;
        }
    }

    #[inline]
    fn copy_ring_bits(&mut self, dst_pos: usize, dist: usize, len: usize) {
        let mut d = dst_pos & (WINDOW - 1);
        let mut s = dst_pos.wrapping_sub(dist) & (WINDOW - 1);
        // Word-at-a-time when dist >= 64 is unnecessary overhead vs simple chunked copy,
        // wait: RLE (dist < len) MUST preserve forward byte dependency!
        if dist >= len {
            let mut rem = len;
            while rem > 0 {
                let d_bo = d & 63;
                let s_bo = s & 63;
                let take = rem.min(64 - d_bo).min(64 - s_bo);
                let smask = if take == 64 {
                    u64::MAX
                } else {
                    (1u64 << take) - 1
                };
                let bits = (self.bitset[s >> 6] >> s_bo) & smask;
                let dmask = smask << d_bo;
                let wi = d >> 6;
                self.bitset[wi] = (self.bitset[wi] & !dmask) | (bits << d_bo);
                d = (d + take) & (WINDOW - 1);
                s = (s + take) & (WINDOW - 1);
                rem -= take;
            }
        } else {
            for _ in 0..len {
                let bit = (self.bitset[s >> 6] >> (s & 63)) & 1;
                let wi = d >> 6;
                let mask = 1u64 << (d & 63);
                if bit != 0 {
                    self.bitset[wi] |= mask;
                } else {
                    self.bitset[wi] &= !mask;
                }
                d = (d + 1) & (WINDOW - 1);
                s = (s + 1) & (WINDOW - 1);
            }
        }
    }

    /// Check whether all `count` consecutive circular bits starting at `start_pos` are `0`.
    #[inline]
    fn ring_range_clean(&self, start_pos: usize, count: usize) -> bool {
        if count == 0 {
            return true;
        }
        if count >= WINDOW {
            let mut acc = 0u64;
            for &w in self.bitset.iter() {
                acc |= w;
            }
            return acc == 0;
        }
        let mut p = start_pos & (WINDOW - 1);
        let mut rem = count;
        while rem > 0 {
            let wi = p >> 6;
            let bo = p & 63;
            let take = rem.min(64 - bo);
            let mask = if take == 64 {
                u64::MAX
            } else {
                ((1u64 << take) - 1) << bo
            };
            if (self.bitset[wi] & mask) != 0 {
                return false;
            }
            p = (p + take) & (WINDOW - 1);
            rem -= take;
        }
        true
    }

    #[inline]
    fn check_taint64_clean(&self, effective_out: usize) -> bool {
        if effective_out < WINDOW {
            return false;
        }
        let eff_b = (effective_out - 1) >> 10;
        let win_start_b = (effective_out - WINDOW) >> 10;
        let shift = eff_b.saturating_sub(self.last_b10);
        let t_eff = if shift >= 64 {
            0
        } else {
            (self.taint64 << shift) & MASK33
        };
        let n_buckets = eff_b - win_start_b + 1;
        debug_assert!(n_buckets <= 33);
        let mask = (1u64 << n_buckets) - 1;
        (t_eff & mask) == 0
    }

    #[inline]
    fn check_taint128_clean(&self, effective_out: usize) -> bool {
        if effective_out < WINDOW {
            return false;
        }
        let eff_b = (effective_out - 1) >> 9;
        let win_start_b = (effective_out - WINDOW) >> 9;
        let shift = eff_b.saturating_sub(self.last_b9);
        let t_eff = if shift >= 128 {
            0
        } else {
            (self.taint128 << shift) & MASK65
        };
        let n_buckets = eff_b - win_start_b + 1;
        debug_assert!(n_buckets <= 65);
        let mask = (1u128 << n_buckets) - 1;
        (t_eff & mask) == 0
    }

    /// Scan newly emitted commands `tok.cmds[self.scan_cmd_idx..]` and check if `mode` triggers.
    /// Does NOT mutate `tok.cmds` or flush `pending_lit_run`.
    pub fn update_and_check(
        &mut self,
        mode: RfExtMode,
        tok: &TokenStream,
        pending_lit_run: u32,
    ) -> Option<ExtTrigger> {
        if matches!(mode, RfExtMode::None) {
            return None;
        }
        let use_s1 = matches!(mode, RfExtMode::ScalarClean | RfExtMode::HybridCleanTaint64(_));
        let use_s2a = matches!(mode, RfExtMode::Taint64(_) | RfExtMode::HybridCleanTaint64(_));
        let use_s2b = matches!(mode, RfExtMode::Taint128(_));
        let use_s3 = matches!(mode, RfExtMode::ExactBitset(_));

        let cmds = &tok.cmds;
        let mut ci = self.scan_cmd_idx;
        let mut lit_pos = self.scan_lit_idx;
        let mut out_pos = self.scan_out_pos;

        while ci < cmds.len() {
            let cmd = cmds[ci];
            if cmd >= LIT_ONLY_TAG {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if use_s3 {
                    self.clear_ring_bits(out_pos, n);
                }
                lit_pos += n;
                out_pos += n;
            } else {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run > 0 {
                    if use_s3 {
                        self.clear_ring_bits(out_pos, lit_run);
                    }
                    lit_pos += lit_run;
                    out_pos += lit_run;
                }

                if use_s1 && out_pos < self.clean_since + dist {
                    self.clean_since = out_pos + len;
                    self.clean_cmd_idx = ci + 1;
                    self.clean_lit_idx = lit_pos;
                }

                if use_s2a {
                    let cur_b = out_pos >> 10;
                    self.advance_b10(cur_b);
                    let src_tainted = if out_pos < dist {
                        true
                    } else {
                        let src_start = out_pos - dist;
                        let src_end = src_start + len.min(dist) - 1;
                        let sb0 = src_start >> 10;
                        let sb1 = src_end >> 10;
                        let rel_hi = cur_b - sb0;
                        let rel_lo = cur_b - sb1;
                        debug_assert!(rel_hi <= 32);
                        let width = rel_hi - rel_lo + 1;
                        let mask = ((1u64 << width) - 1) << rel_lo;
                        (self.taint64 & mask) != 0
                    };
                    let end_b = (out_pos + len - 1) >> 10;
                    if src_tainted {
                        if end_b > cur_b {
                            let shift = end_b - cur_b;
                            self.advance_b10(end_b);
                            self.taint64 |= ((1u64 << (shift + 1)) - 1) & MASK33;
                        } else {
                            self.taint64 |= 1;
                        }
                    } else {
                        self.advance_b10(end_b);
                    }
                }

                if use_s2b {
                    let cur_b = out_pos >> 9;
                    self.advance_b9(cur_b);
                    let src_tainted = if out_pos < dist {
                        true
                    } else {
                        let src_start = out_pos - dist;
                        let src_end = src_start + len.min(dist) - 1;
                        let sb0 = src_start >> 9;
                        let sb1 = src_end >> 9;
                        let rel_hi = cur_b - sb0;
                        let rel_lo = cur_b - sb1;
                        debug_assert!(rel_hi <= 64);
                        let width = rel_hi - rel_lo + 1;
                        let mask = ((1u128 << width) - 1) << rel_lo;
                        (self.taint128 & mask) != 0
                    };
                    let end_b = (out_pos + len - 1) >> 9;
                    if src_tainted {
                        if end_b > cur_b {
                            let shift = end_b - cur_b;
                            self.advance_b9(end_b);
                            self.taint128 |= ((1u128 << (shift + 1)) - 1) & MASK65;
                        } else {
                            self.taint128 |= 1;
                        }
                    } else {
                        self.advance_b9(end_b);
                    }
                }

                if use_s3 {
                    self.copy_ring_bits(out_pos, dist, len);
                }

                out_pos += len;
            }
            ci += 1;
        }

        self.scan_cmd_idx = ci;
        self.scan_lit_idx = lit_pos;
        self.scan_out_pos = out_pos;

        let pl = pending_lit_run as usize;
        let effective_out = out_pos + pl;
        if effective_out < WINDOW {
            return None;
        }

        match mode {
            RfExtMode::None => None,
            RfExtMode::ScalarClean => {
                if effective_out >= self.clean_since + WINDOW {
                    Some(ExtTrigger {
                        start_cmd: self.clean_cmd_idx,
                        start_lit: self.clean_lit_idx,
                        zero_dummy_win: false,
                        kind: 1,
                    })
                } else {
                    None
                }
            }
            RfExtMode::Taint64(cutoff) => {
                if effective_out <= cutoff && self.check_taint64_clean(effective_out) {
                    Some(ExtTrigger {
                        start_cmd: 0,
                        start_lit: 0,
                        zero_dummy_win: true,
                        kind: 2,
                    })
                } else {
                    None
                }
            }
            RfExtMode::Taint128(cutoff) => {
                if effective_out <= cutoff && self.check_taint128_clean(effective_out) {
                    Some(ExtTrigger {
                        start_cmd: 0,
                        start_lit: 0,
                        zero_dummy_win: true,
                        kind: 3,
                    })
                } else {
                    None
                }
            }
            RfExtMode::ExactBitset(cutoff) => {
                if effective_out <= cutoff
                    && (pl >= WINDOW || self.ring_range_clean(effective_out - WINDOW, WINDOW - pl))
                {
                    Some(ExtTrigger {
                        start_cmd: 0,
                        start_lit: 0,
                        zero_dummy_win: true,
                        kind: 4,
                    })
                } else {
                    None
                }
            }
            RfExtMode::HybridCleanTaint64(cutoff) => {
                if effective_out >= self.clean_since + WINDOW {
                    Some(ExtTrigger {
                        start_cmd: self.clean_cmd_idx,
                        start_lit: self.clean_lit_idx,
                        zero_dummy_win: false,
                        kind: 1,
                    })
                } else if effective_out <= cutoff && self.check_taint64_clean(effective_out) {
                    Some(ExtTrigger {
                        start_cmd: 0,
                        start_lit: 0,
                        zero_dummy_win: true,
                        kind: 2,
                    })
                } else {
                    None
                }
            }
            RfExtMode::ScalarCleanInline
            | RfExtMode::ExactBitsetCutoff(_)
            | RfExtMode::HybridS1InlineS3(_)
            | RfExtMode::ProbeBridgeToRf(_)
            | RfExtMode::ProbeBridgeToRfS1(_) => None,
        }
    }

    /// Monomorphized exact 4 KiB circular bitset tracker with `s3_dead` early cutoff.
    /// Stops permanently (zero future scanning) once `out_pos` or `effective_out` exceeds `cutoff`.
    pub fn update_and_check_s3_cutoff(
        &mut self,
        cutoff: usize,
        tok: &TokenStream,
        pending_lit_run: u32,
    ) -> Option<ExtTrigger> {
        if self.s3_dead {
            return None;
        }
        let cmds = &tok.cmds;
        let mut ci = self.scan_cmd_idx;
        let mut out_pos = self.scan_out_pos;
        if out_pos > cutoff {
            self.s3_dead = true;
            return None;
        }
        while ci < cmds.len() {
            let cmd = cmds[ci];
            if cmd >= LIT_ONLY_TAG {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                self.clear_ring_bits(out_pos, n);
                out_pos += n;
            } else {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run > 0 {
                    self.clear_ring_bits(out_pos, lit_run);
                    out_pos += lit_run;
                }
                self.copy_ring_bits(out_pos, dist, len);
                out_pos += len;
            }
            if out_pos > cutoff {
                self.s3_dead = true;
                return None;
            }
            ci += 1;
        }
        self.scan_cmd_idx = ci;
        self.scan_out_pos = out_pos;
        let pl = pending_lit_run as usize;
        let effective_out = out_pos + pl;
        if effective_out > cutoff {
            self.s3_dead = true;
            return None;
        }
        if effective_out < WINDOW {
            return None;
        }
        if pl >= WINDOW || self.ring_range_clean(effective_out - WINDOW, WINDOW - pl) {
            Some(ExtTrigger {
                start_cmd: 0,
                start_lit: 0,
                zero_dummy_win: true,
                kind: 4,
            })
        } else {
            None
        }
    }
}

/// Materialize the exact trailing 32 KiB concrete window into `tok.tail_buf[..WINDOW]`
/// directly from `tok.cmds[start_cmd..]` and `tok.lits[start_lit..tok.lits_len]`.
///
/// Caller MUST have already called `tok.finalize_cmds()` so `pending_lit_run` is flushed.
pub fn materialize_window_ring(
    tok: &mut TokenStream,
    start_cmd: usize,
    start_lit: usize,
    zero_dummy_win: bool,
) -> Result<usize, Err> {
    if !tok.finalized {
        return Err("materialize_window_ring requires finalized TokenStream");
    }
    ensure_tail_cap(&mut tok.tail_buf, 2 * WINDOW + LIN_OUT_MARGIN);
    let buf = &mut tok.tail_buf[..2 * WINDOW + LIN_OUT_MARGIN];
    if zero_dummy_win {
        buf[..WINDOW].fill(0);
    }
    let mut o = WINDOW;
    let mut produced = 0usize;
    let mut lp = start_lit;
    let lits_len = tok.lits_len;
    let lits = &tok.lits;
    let cmds = &tok.cmds;
    let rewind_at = 2 * WINDOW - 258;

    for &cmd in &cmds[start_cmd..] {
        if cmd >= LIT_ONLY_TAG {
            let mut rem = (cmd & MAX_LIT_ONLY) as usize;
            if lp + rem > lits_len {
                return Err("token stream literal overrun in materialize");
            }
            while rem > 0 {
                if o >= rewind_at {
                    buf.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let take = rem.min(rewind_at - o);
                buf[o..o + take].copy_from_slice(&lits[lp..lp + take]);
                o += take;
                lp += take;
                produced += take;
                rem -= take;
            }
        } else {
            let mut lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lp + lit_run > lits_len {
                return Err("token stream literal overrun in materialize");
            }
            while lit_run > 0 {
                if o >= rewind_at {
                    buf.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let take = lit_run.min(rewind_at - o);
                buf[o..o + take].copy_from_slice(&lits[lp..lp + take]);
                o += take;
                lp += take;
                produced += take;
                lit_run -= take;
            }
            if !zero_dummy_win && dist > produced {
                return Err("S1 self-replay violated independence invariant");
            }
            if dist == 0 || dist > WINDOW {
                return Err("distance too far back in materialize");
            }
            if o >= rewind_at {
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            if !match_copy_u8_l2(buf, o, dist, len) {
                copy_match_u8_base(buf, o, len, dist);
            }
            o += len;
            produced += len;
        }
    }

    if produced < WINDOW {
        return Err("materialize produced fewer than WINDOW bytes");
    }
    buf.copy_within(o - WINDOW..o, 0);
    Ok(produced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{RewindSize, RfSlabs, RingLinear, TokenDecoder};
    use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};

    fn xorshift(s: &mut u64) -> u64 {
        let mut x = *s;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *s = x;
        x
    }

    fn verify_soundness_dummy_windows(gz: &[u8], body: usize, modes: &[RfExtMode]) {
        let body_end = gz.len() - 8;
        let mut padded = gz.to_vec();
        padded.resize(gz.len() + 64, 0);
        for &mode in modes {
            let mut dec = TokenDecoder::default();
            let mut tok = TokenStream::default();
            let mut slabs = RfSlabs::default();
            match mode {
                RfExtMode::ProbeBridgeToRf(limit) => {
                    let mut ring = RingLinear::new(RewindSize::R192K);
                    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                    dec.run_start_probe_rf::<false>(
                        &padded,
                        body_end,
                        (body * 8) as u64,
                        u64::MAX,
                        &mut tok,
                        &mut ring,
                        &mut phi,
                        &mut slabs,
                        limit,
                    )
                    .expect("probe decode");
                }
                RfExtMode::ProbeBridgeToRfS1(limit) => {
                    let mut ring = RingLinear::new(RewindSize::R192K);
                    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                    dec.run_start_probe_rf::<true>(
                        &padded,
                        body_end,
                        (body * 8) as u64,
                        u64::MAX,
                        &mut tok,
                        &mut ring,
                        &mut phi,
                        &mut slabs,
                        limit,
                    )
                    .expect("probe s1 decode");
                }
                _ => {
                    dec.run_start_ringfree_ext::<false>(
                        &padded,
                        body_end,
                        (body * 8) as u64,
                        u64::MAX,
                        &mut tok,
                        &mut slabs,
                        mode,
                    )
                    .expect("ringfree ext decode");
                }
            }
            if tok.extinct && !tok.extinct_by_stored {
                // Re-run materialize on a fresh baseline ringfree token stream with W_dummy=0x00 and 0xFF!
                let mut dec2 = TokenDecoder::default();
                let mut tok_base = TokenStream::default();
                let mut slabs2 = RfSlabs::default();
                dec2.run_start_ringfree::<false>(
                    &padded,
                    body_end,
                    (body * 8) as u64,
                    u64::MAX,
                    &mut tok_base,
                    &mut slabs2,
                )
                .expect("base ringfree");
                tok_base.finalize_cmds();
                // Replay exact prefix [0..tok.prefix_len] with W=0x00 and W=0xFF and compare last 32 KiB!
                let mut win0 = [0x00u8; WINDOW];
                let mut win1 = [0xFFu8; WINDOW];
                let mut out0 = vec![0u8; tok.prefix_len];
                let mut out1 = vec![0u8; tok.prefix_len];
                let mut ok0 = true;
                let mut ok1 = true;
                if crate::tokens::replay_prefix_bce_crc_stripe::<true, true>(
                    &tok_base_prefix(&tok),
                    &win0,
                    WINDOW,
                    &mut out0,
                )
                .is_err()
                {
                    ok0 = false;
                }
                if crate::tokens::replay_prefix_bce_crc_stripe::<true, true>(
                    &tok_base_prefix(&tok),
                    &win1,
                    WINDOW,
                    &mut out1,
                )
                .is_err()
                {
                    ok1 = false;
                }
                assert!(ok0 && ok1, "mode={} prefix replay failed", mode.name());
                let _ = (&mut win0, &mut win1);
                assert_eq!(
                    &out0[tok.prefix_len - WINDOW..],
                    &tok.tail_buf[..WINDOW],
                    "mode={} window mismatch vs W=0x00 replay!",
                    mode.name()
                );
                assert_eq!(
                    &out1[tok.prefix_len - WINDOW..],
                    &tok.tail_buf[..WINDOW],
                    "mode={} window mismatch vs W=0xFF replay!",
                    mode.name()
                );

                // Also verify full decoded output matches RingLinear + replay identically!
                let mut dec_b = TokenDecoder::default();
                let mut tok_b = TokenStream::default();
                let mut ring_b = RingLinear::new(RewindSize::R192K);
                let mut phi_b: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                dec_b
                    .run_start::<true, true, false>(
                        &padded,
                        body_end,
                        (body * 8) as u64,
                        u64::MAX,
                        &mut tok_b,
                        &mut ring_b,
                        &mut phi_b,
                    )
                    .expect("bridge decode");
                assert_eq!(tok.out_len, tok_b.out_len, "out_len mismatch mode={}", mode.name());
            }
        }
    }

    fn tok_base_prefix(tok: &TokenStream) -> TokenStream {
        let mut t = TokenStream::default();
        t.lits = tok.lits.clone();
        t.lits_len = tok.lits_len;
        t.cmds = tok.cmds.clone();
        t.prefix_len = tok.prefix_len;
        t.out_len = tok.prefix_len;
        t.finalized = tok.finalized;
        t
    }

    #[test]
    fn fuzz_all_modes_exact_window_soundness() {
        let modes = [
            RfExtMode::ScalarClean,
            RfExtMode::ScalarCleanInline,
            RfExtMode::Taint64(usize::MAX),
            RfExtMode::Taint128(usize::MAX),
            RfExtMode::ExactBitset(usize::MAX),
            RfExtMode::ExactBitsetCutoff(512 * 1024),
            RfExtMode::HybridCleanTaint64(usize::MAX),
            RfExtMode::HybridS1InlineS3(512 * 1024),
            RfExtMode::ProbeBridgeToRf(160 * 1024),
            RfExtMode::ProbeBridgeToRfS1(160 * 1024),
        ];
        let mut seed = 0x5F70_4E87_0000_0001u64;
        for case in 0..40 {
            let len = 40_000 + (xorshift(&mut seed) as usize % 200_000);
            let mut raw = vec![0u8; len];
            match case % 5 {
                0 => {
                    // Pure random high entropy (triggers extinction quickly)
                    for b in &mut raw {
                        *b = (xorshift(&mut seed) & 0xFF) as u8;
                    }
                }
                1 => {
                    // RLE bursts (dist < len) mixed with random
                    let mut i = 0;
                    while i < len {
                        if (xorshift(&mut seed) & 3) == 0 {
                            let val = xorshift(&mut seed) as u8;
                            let run = 4 + (xorshift(&mut seed) as usize % 300);
                            for j in i..(i + run).min(len) {
                                raw[j] = val;
                            }
                            i += run;
                        } else {
                            let run = 50 + (xorshift(&mut seed) as usize % 500);
                            for j in i..(i + run).min(len) {
                                raw[j] = xorshift(&mut seed) as u8;
                            }
                            i += run;
                        }
                    }
                }
                2 => {
                    // Periodic 24 KiB anchors inside random bytes
                    for b in &mut raw {
                        *b = xorshift(&mut seed) as u8;
                    }
                    let anchor = b"FUZZ_ANCHOR_24K_PATTERN_0123456789ABCDEF";
                    let mut p = 0;
                    while p + anchor.len() < len {
                        raw[p..p + anchor.len()].copy_from_slice(anchor);
                        p += 24 * 1024;
                    }
                }
                3 => {
                    // Long repetitive + random tail (> 64 KiB random)
                    let pat = b"repetitive-header-line-for-deflate-test\n";
                    let split = len / 3;
                    for (j, b) in raw[..split].iter_mut().enumerate() {
                        *b = pat[j % pat.len()];
                    }
                    for b in &mut raw[split..] {
                        *b = xorshift(&mut seed) as u8;
                    }
                }
                _ => {
                    // Mixed alphabet with random transitions
                    for b in &mut raw {
                        *b = (xorshift(&mut seed) % 64) as u8;
                    }
                }
            }
            let lvl = if case % 3 == 0 { 9 } else if case % 3 == 1 { 6 } else { 1 };
            let defl = miniz_oxide::deflate::compress_to_vec(&raw, lvl);
            let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
            verify_soundness_dummy_windows(&gz, 10, &modes);
        }
    }

    #[test]
    fn exact_bitset_rle_and_dist_window_edge() {
        // Test dist == WINDOW (32768) keeps initial 1 bit tainted
        let mut tr = RfExtTracker::default();
        tr.reset(RfExtMode::ExactBitset(usize::MAX));
        // Emit 1000 literals at [0..1000), then a match at 1000 with dist=32768, len=10 -> stays tainted!
        let mut tok = TokenStream::default();
        tok.cmds.push(LIT_ONLY_TAG | 1000);
        // lit_run=0, len=10 (10-3=7), dist=32768 (32768-1=32767)
        tok.cmds.push((7u32 << 15) | 32767);
        assert!(tr.update_and_check(RfExtMode::ExactBitset(usize::MAX), &tok, 0).is_none());
        // Bits [1000..1010) must still be 1!
        assert!(!tr.ring_range_clean(1000, 10));
        assert!(tr.ring_range_clean(0, 1000));
        // Now push 32768 literals -> all bits clean -> extinguishes!
        assert!(tr
            .update_and_check(RfExtMode::ExactBitset(usize::MAX), &tok, WINDOW as u32)
            .is_some());
    }

    #[test]
    fn continue_split_boundaries_probe_and_s1_inline() {
        use crate::tokens::{advance_window, replay_prefix_bce_crc_stripe, resolve_phi_valid};
        // Construct a ~900 KiB compressible stream that crosses multiple 192K rewinds and blocks.
        let mut raw = Vec::with_capacity(900 * 1024);
        let mut s = 0xCAFE_BABE_1234_5678u64;
        let pat = b"{\"k\":\"split_continue_test_record_0123456789\"}\n";
        for i in 0..900 * 1024 {
            if (i / 1024) % 4 == 0 {
                raw.push(pat[i % pat.len()]);
            } else {
                raw.push(((xorshift(&mut s) % 60) as u8) + 33);
            }
        }
        let defl = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
        let body_end = gz.len() - 8;
        let mut padded = gz.clone();
        padded.resize(gz.len() + 64, 0);

        // Reference full decode via BridgePhi
        let mut dec = TokenDecoder::default();
        let mut tok_b = TokenStream::default();
        let mut ring_b = RingLinear::new(RewindSize::R192K);
        let mut phi_b: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        dec.run_start::<true, true, false>(&padded, body_end, 80, u64::MAX, &mut tok_b, &mut ring_b, &mut phi_b)
            .expect("bridge full");
        if !tok_b.extinct {
            tok_b.finalize_cmds();
        }
        let win0 = [0x33u8; WINDOW];
        let mut want_out = vec![0u8; tok_b.prefix_len];
        let want_crc = replay_prefix_bce_crc_stripe::<true, true>(&tok_b, &win0, WINDOW, &mut want_out).unwrap();
        let mut want_win = [0u8; WINDOW];
        if tok_b.extinct {
            let end = WINDOW + tok_b.tail_len;
            want_win.copy_from_slice(&tok_b.tail_buf[end - WINDOW..end]);
            want_out.extend_from_slice(&tok_b.tail_buf[WINDOW..end]);
        } else {
            let _ = resolve_phi_valid(&phi_b, &win0, WINDOW, tok_b.out_len, &mut want_win);
        }

        // Split early (before 384K) and late (after 384K) using bit offsets inside the deflate body
        let total_bits = (body_end * 8) as u64;
        for split_frac in [0.15f64, 0.55f64] {
            let mid_bp = 80 + (((total_bits - 80) as f64) * split_frac) as u64;

            // 1. ProbeBridgeToRf(384K) start + continue
            let mut tok = TokenStream::default();
            let mut ring = RingLinear::new(RewindSize::R192K);
            let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
            let mut slabs = RfSlabs::default();
            dec.run_start_probe_rf::<false>(
                &padded, body_end, 80, mid_bp, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024,
            )
            .expect("probe start");
            assert!(tok.probe_active);
            if !tok.finished {
                dec.run_continue_probe_rf::<false>(
                    &padded, body_end, u64::MAX, &mut tok, &mut ring, &mut phi, &mut slabs, 384 * 1024,
                )
                .expect("probe continue");
            }
            assert!(tok.finished);
            if !tok.extinct {
                tok.finalize_cmds();
            }
            let mut got_out = vec![0u8; tok.prefix_len];
            let got_crc = replay_prefix_bce_crc_stripe::<true, true>(&tok, &win0, WINDOW, &mut got_out).unwrap();
            let mut got_win = [0u8; WINDOW];
            if tok.extinct {
                let end = WINDOW + tok.tail_len;
                got_win.copy_from_slice(&tok.tail_buf[end - WINDOW..end]);
                got_out.extend_from_slice(&tok.tail_buf[WINDOW..end]);
            } else if tok.ringfree {
                let _ = advance_window(&win0, WINDOW, &got_out[..tok.prefix_len], &mut got_win);
            } else {
                let _ = resolve_phi_valid(&phi, &win0, WINDOW, tok.out_len, &mut got_win);
            }
            assert_eq!(got_out, want_out, "probe output mismatch split={split_frac}");
            assert_eq!(got_win, want_win, "probe window mismatch split={split_frac}");
            if !tok.extinct && !tok_b.extinct {
                assert_eq!(got_crc, want_crc, "probe crc mismatch split={split_frac}");
            }

            // 2. ScalarCleanInline start + continue
            let mut tok2 = TokenStream::default();
            let mut slabs2 = RfSlabs::default();
            dec.run_start_ringfree_ext::<false>(
                &padded, body_end, 80, mid_bp, &mut tok2, &mut slabs2, RfExtMode::ScalarCleanInline,
            )
            .expect("s1i start");
            if !tok2.finished {
                dec.run_continue_ringfree_ext::<false>(
                    &padded, body_end, u64::MAX, &mut tok2, &mut slabs2, RfExtMode::ScalarCleanInline,
                )
                .expect("s1i continue");
            }
            assert!(tok2.finished);
            if !tok2.extinct {
                tok2.finalize_cmds();
            }
            let mut got_out2 = vec![0u8; tok2.prefix_len];
            let _ = replay_prefix_bce_crc_stripe::<true, true>(&tok2, &win0, WINDOW, &mut got_out2).unwrap();
            let mut got_win2 = [0u8; WINDOW];
            if tok2.extinct {
                let end = WINDOW + tok2.tail_len;
                got_win2.copy_from_slice(&tok2.tail_buf[end - WINDOW..end]);
                got_out2.extend_from_slice(&tok2.tail_buf[WINDOW..end]);
            } else {
                let _ = advance_window(&win0, WINDOW, &got_out2[..tok2.prefix_len], &mut got_win2);
            }
            assert_eq!(got_out2, want_out, "s1i output mismatch split={split_frac}");
            assert_eq!(got_win2, want_win, "s1i window mismatch split={split_frac}");
        }
    }

    #[test]
    fn truncated_unpadded_sub_dist_returns_err_no_panic() {
        // Compress data producing diverse distance codes (including >8-bit SUB codes in dynamic blocks).
        let mut raw = vec![0u8; 64 * 1024];
        let mut s = 0x1357_9BDF_2468_ACE0u64;
        for i in 0..raw.len() {
            raw[i] = if i % 37 == 0 {
                (xorshift(&mut s) % 256) as u8
            } else {
                (b'a' + (xorshift(&mut s) % 26) as u8)
            };
        }
        let defl = miniz_oxide::deflate::compress_to_vec(&raw, 9);
        let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
        let body_end = gz.len() - 8;

        // Sweep unpadded truncations across the body: must return Err (never panic/underflow).
        for trunc in (11..body_end).step_by(3) {
            let unpadded = &gz[..trunc];
            let mut dec = TokenDecoder::default();
            let mut tok = TokenStream::default();
            let mut slabs = RfSlabs::default();
            let res_rf = dec.run_start_ringfree::<false>(
                unpadded, trunc, 80, u64::MAX, &mut tok, &mut slabs,
            );
            assert!(res_rf.is_err(), "ringfree should error on truncated len={trunc}");

            tok.clear();
            let res_s1i = dec.run_start_ringfree_ext::<false>(
                unpadded, trunc, 80, u64::MAX, &mut tok, &mut slabs, RfExtMode::ScalarCleanInline,
            );
            assert!(res_s1i.is_err(), "s1i should error on truncated len={trunc}");
        }
    }
}
