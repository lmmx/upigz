//! Differential verification suite for integrated and strengthened Lean 4 modules:
//! - `Upigz.Wave5Composition` (DirectAfterDeath 6A, SplitDirect 2T, L2 copy tiers, 8-byte zero-pad)
//! - `Upigz.RingLinear` (tight rewind bound, `run_ring` length bound, mixed `RingItem` + `push_stored_ring`)
//! - `Upigz.BackwardPhi` (`find_cmd_from`, `select_checkpoint`, `trace_back_checked`)
//! - `Upigz.TokenReplay` (canonical invariant, `.LitOnly(0)` no-op, exact lit need, exact decode/replay, `take_before_eob`)
//! - `Upigz.Composition` / `Upigz.StreamIntegrity` / `Upigz.BitDecoder` (pipeline soundness, window-map product,
//!   u32 LE & trailer round-trips, RFC 1951 stored + fixed Huffman bit decoder, Lean vectors, RFC 1952 optional headers)

use crate::deflate::{
    crc32, decode_gzip_concat, wrap_gzip_member, write_fixed_block, write_stored_block, BitWriter,
    DeflateDecoder, DEFLATE_WINDOW,
};
use crate::w2::{
    build_checkpoints, build_offset_cmds, crc_combine_fast, decode_cmds, encode_symbols,
    encode_trailer, flush_all_lits, flush_lits, pack_cmd, parse_trailer, remap_match,
    replay_tokens, trace_back_direct, Checkpoint, OffsetCmd, OffsetCmdKind, RingLinear, TokenCmd,
};
use crate::{
    decode_until_stop, dists_within_lz77, extract_window, init_window, non_empty_refs,
    resolve_lz77, resolve_sym, run_chunked, short_init_window, BlockDecoder, BlockStep, BlockType,
    LZ77Symbol, WindowMap, WindowSym,
};

const MAX_LIT_RUN: u32 = 510;
const MAX_LIT_ONLY: u32 = 0x7F_FFFF;
const MIN_MATCH_LEN: usize = 3;
const MAX_MATCH_LEN: usize = 258;
const MIN_DIST: usize = 1;
const MAX_DIST: usize = 32768;

const REWIND_AT_160K: usize = DEFLATE_WINDOW + 49152; // 81920
const REWIND_AT_192K: usize = DEFLATE_WINDOW + 65536; // 98304

/// Exact byte literal of `Upigz.BitDecoder.vectorMember1` (payload: `b"Hi"`, stored block `BTYPE = 00`).
pub const VECTOR_MEMBER_1: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 1, 2, 0, 253, 255, 72, 105, 14, 14, 23, 77, 2, 0, 0, 0,
];

/// Exact byte literal of `Upigz.BitDecoder.vectorMember2` (payload: `b"ababa"`, fixed Huffman `BTYPE = 01`).
pub const VECTOR_MEMBER_2: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 75, 76, 2, 66, 0, 148, 111, 52, 215, 5, 0, 0, 0,
];

pub const VECTOR_PAYLOAD_1: &[u8] = b"Hi";
pub const VECTOR_PAYLOAD_2: &[u8] = b"ababa";

// RFC 1951 §3.2.5 length code table (257..=285)
const LEN_BASE_EXTRA: [(usize, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];

// RFC 1951 §3.2.5 distance code table (0..=29)
const DIST_BASE_EXTRA: [(usize, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// Deterministic xorshift64* PRNG local to strengthened verification.
pub struct StRng(pub u64);

impl StRng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
}

#[derive(Default, Debug, Clone)]
pub struct StrengthenedReport {
    // 1. Wave5Composition
    pub w5_direct_after_death_cases: usize,
    pub w5_window_indep_cases: usize,
    pub w5_crc_combine_cases: usize,
    pub w5_split_direct_cases: usize,
    pub w5_l2_copy_sweep_cases: usize,
    pub w5_l2_copy_random_cases: usize,
    pub w5_zero_pad_cases: usize,
    // 2. RingLinear
    pub ring_tight_bound_cases: usize,
    pub ring_len_bound_cases: usize,
    pub ring_items_large_cases: usize,
    pub ring_items_fuzz_cases: usize,
    // 3. BackwardPhi
    pub phi_checkpoint_search_cases: usize,
    pub phi_checked_valid_cases: usize,
    pub phi_checked_bot_cases: usize,
    pub phi_checked_invalid_dist_cases: usize,
    pub phi_checked_oob_cases: usize,
    // 4. TokenReplay
    pub tr_canonical_cases: usize,
    pub tr_lit0_noop_cases: usize,
    pub tr_exact_lit_need_cases: usize,
    pub tr_exact_reject_cases: usize,
    pub tr_decode_roundtrip_cases: usize,
    // 5. Composition / StreamIntegrity / BitDecoder
    pub comp_pipeline_cases: usize,
    pub comp_window_map_cases: usize,
    pub si_u32_le_cases: usize,
    pub si_trailer_cases: usize,
    pub bd_diff_cases: usize,
    pub bd_reserved_reject_cases: usize,
    pub bd_vector_checks: usize,
    pub bd_rfc1952_header_cases: usize,
    pub bd_rfc1952_reject_cases: usize,
}

fn rand_lz77(rng: &mut StRng, count: usize, max_dist: usize, allow_eob: bool) -> Vec<LZ77Symbol> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let k = rng.range(100);
        if allow_eob && k < 3 {
            out.push(LZ77Symbol::EndOfBlock);
        } else if k < 58 {
            out.push(LZ77Symbol::Literal(rng.byte()));
        } else {
            let dist = 1 + rng.range(max_dist.max(1));
            let len = if dist <= 12 && rng.bool() {
                3 + rng.range(64)
            } else {
                3 + rng.range(32)
            };
            out.push(LZ77Symbol::Reference { len, dist });
        }
    }
    out
}

// =========================================================================
// 1. Wave 5 Composition (`lean/Upigz/Wave5Composition.lean`)
// =========================================================================

pub fn direct_suffix_decode(tail_syms: &[LZ77Symbol], mid_win: &[u8]) -> Option<Vec<u8>> {
    resolve_lz77(tail_syms, mid_win).map(|full| full[mid_win.len()..].to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitOutcome {
    HitSplit {
        p: Vec<u8>,
        a: Vec<u8>,
        b: Vec<u8>,
    },
    FallbackDirect(Vec<u8>),
}

impl SplitOutcome {
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            SplitOutcome::HitSplit { p, a, b } => {
                let mut out = Vec::with_capacity(p.len() + a.len() + b.len());
                out.extend_from_slice(p);
                out.extend_from_slice(a);
                out.extend_from_slice(b);
                out
            }
            SplitOutcome::FallbackDirect(full) => full.clone(),
        }
    }
}

pub fn lz_copy_ref(hist: &[u8], dist: usize, len: usize) -> Vec<u8> {
    assert!(1 <= dist && dist <= hist.len());
    let mut cur = Vec::with_capacity(len);
    for _ in 0..len {
        let full_len = hist.len() + cur.len();
        let idx = full_len - dist;
        let b = if idx < hist.len() {
            hist[idx]
        } else {
            cur[idx - hist.len()]
        };
        cur.push(b);
    }
    cur
}

pub fn l2_copy_dist1(hist: &[u8], len: usize) -> Vec<u8> {
    assert!(!hist.is_empty());
    vec![hist[hist.len() - 1]; len]
}

pub fn l2_copy_nonoverlap(hist: &[u8], dist: usize, len: usize) -> Vec<u8> {
    assert!(1 <= dist && dist <= hist.len() && len <= dist);
    let start = hist.len() - dist;
    hist[start..start + len].to_vec()
}

fn double_step(buf: &[u8], len: usize) -> Vec<u8> {
    let step = buf.len().min(len - buf.len());
    let mut out = Vec::with_capacity(buf.len() + step);
    out.extend_from_slice(buf);
    out.extend_from_slice(&buf[..step]);
    out
}

pub fn l2_copy_overlap(hist: &[u8], dist: usize, len: usize) -> Vec<u8> {
    assert!(1 <= dist && dist <= hist.len());
    let start = hist.len() - dist;
    let take_len = dist.min(len);
    let mut buf = hist[start..start + take_len].to_vec();
    for _ in 0..len {
        if buf.len() < len {
            buf = double_step(&buf, len);
        } else {
            break;
        }
    }
    buf
}

fn check_period_inv(hist: &[u8], dist: usize, len: usize, buf: &[u8]) {
    assert!(buf.len() <= len);
    if buf.len() < len {
        assert_eq!(buf.len() % dist, 0);
    }
    for (i, &b) in buf.iter().enumerate() {
        assert_eq!(b, hist[hist.len() - dist + (i % dist)]);
    }
}

pub fn emit_lit_run_padded(lits: &[u8], lp: usize, lit_run: usize, out: &[u8]) -> Vec<u8> {
    let mut padded = Vec::with_capacity(lits.len() + 8);
    padded.extend_from_slice(lits);
    padded.extend_from_slice(&[0u8; 8]);
    let wild_end = (lp + 8).min(padded.len());
    let wild8 = if lp < padded.len() {
        &padded[lp..wild_end]
    } else {
        &[]
    };
    let take = lit_run.min(wild8.len());
    let mut res = Vec::with_capacity(out.len() + take);
    res.extend_from_slice(out);
    res.extend_from_slice(&wild8[..take]);
    res
}

pub fn emit_lit_run_exact(lits: &[u8], lp: usize, lit_run: usize, out: &[u8]) -> Vec<u8> {
    let mut res = out.to_vec();
    if lp < lits.len() {
        let end = (lp + lit_run).min(lits.len());
        res.extend_from_slice(&lits[lp..end]);
    }
    res
}

pub fn skip_zero_lit(lits: &[u8], lp: usize, out: &[u8]) -> Vec<u8> {
    let _ = (lits, lp);
    out.to_vec()
}

pub fn verify_wave5_composition(rng: &mut StRng, rep: &mut StrengthenedReport) {
    // 1A. DirectAfterDeath (6A)
    for &n in &[8usize, 32, 128] {
        for _ in 0..100 {
            let w_in: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            let prefix_len = n + rng.range(n * 2);
            let prefix_out: Vec<u8> = (0..prefix_len).map(|_| rng.byte()).collect();
            let mut combined = w_in.clone();
            combined.extend_from_slice(&prefix_out);
            let mid_win = &combined[combined.len() - n..];
            let tail_syms = rand_lz77(rng, 40, n, true);
            assert!(dists_within_lz77(n, &tail_syms));

            let tail_out = direct_suffix_decode(&tail_syms, mid_win).unwrap();
            let mut want = combined.clone();
            want.extend_from_slice(&tail_out);
            assert_eq!(resolve_lz77(&tail_syms, &combined), Some(want));
            rep.w5_direct_after_death_cases += 1;

            // allBytes window independence & empty active_dom
            let phi = WindowMap {
                slots: mid_win.iter().copied().map(WindowSym::Byte).collect(),
            };
            assert!(phi.all_bytes());
            assert!(phi.active_dom().is_empty());
            let h1: Vec<Option<u8>> = (0..n)
                .map(|_| if rng.range(5) == 0 { None } else { Some(rng.byte()) })
                .collect();
            let h2: Vec<Option<u8>> = (0..n)
                .map(|_| if rng.range(5) == 0 { None } else { Some(rng.byte()) })
                .collect();
            assert_eq!(phi.apply_fn(&h1), phi.apply_fn(&h2));
            rep.w5_window_indep_cases += 1;

            // CRC combine equivalence + empty prefix/tail fast paths
            let mut full = prefix_out.clone();
            full.extend_from_slice(&tail_out);
            assert_eq!(
                crc_combine_fast(crc32(&prefix_out), crc32(&tail_out), tail_out.len() as u64),
                crc32(&full)
            );
            assert_eq!(
                crc_combine_fast(crc32(&prefix_out), crc32(&[]), 0),
                crc32(&prefix_out)
            );
            assert_eq!(
                crc_combine_fast(crc32(&[]), crc32(&tail_out), tail_out.len() as u64),
                crc32(&tail_out)
            );
            rep.w5_crc_combine_cases += 1;
        }
    }

    // 1B. SplitDirect (2T): 3-way chaining, associativity, FP fallback, extinct midpoint
    for _ in 0..200 {
        let p: Vec<u8> = (0..rng.range(96)).map(|_| rng.byte()).collect();
        let a: Vec<u8> = (0..rng.range(96)).map(|_| rng.byte()).collect();
        let b: Vec<u8> = (0..rng.range(96)).map(|_| rng.byte()).collect();
        let mut pab = p.clone();
        pab.extend_from_slice(&a);
        pab.extend_from_slice(&b);

        let cp = crc32(&p);
        let ca = crc32(&a);
        let cb = crc32(&b);
        let lhs = crc_combine_fast(crc_combine_fast(cp, ca, a.len() as u64), cb, b.len() as u64);
        let rhs = crc_combine_fast(
            cp,
            crc_combine_fast(ca, cb, b.len() as u64),
            (a.len() + b.len()) as u64,
        );
        assert_eq!(lhs, crc32(&pab));
        assert_eq!(lhs, rhs);

        let hit_outcome = SplitOutcome::HitSplit { p, a, b };
        let fb_outcome = SplitOutcome::FallbackDirect(pab.clone());
        assert_eq!(hit_outcome.bytes(), pab);
        assert_eq!(crc32(&hit_outcome.bytes()), crc32(&pab));
        assert_eq!(fb_outcome.bytes(), pab);
        assert_eq!(crc32(&fb_outcome.bytes()), crc32(&pab));

        // Extinct midpoint window equivalence
        let n = 16;
        let phi_mid = WindowMap {
            slots: (0..n).map(|_| WindowSym::Byte(rng.byte())).collect(),
        };
        assert!(phi_mid.all_bytes());
        let h1: Vec<Option<u8>> = (0..n).map(|_| Some(rng.byte())).collect();
        let h2: Vec<Option<u8>> = (0..n).map(|_| None).collect();
        assert_eq!(phi_mid.apply_fn(&h1), phi_mid.apply_fn(&h2));
        rep.w5_split_direct_cases += 1;
    }

    // 1C. L2 copy tiers: exhaustive sweep dist = 1..=32, len = 3..=258
    let base_hist: Vec<u8> = (0..64).map(|i| (i * 37 + 13) as u8).collect();
    for dist in 1..=32usize {
        for len in 3..=258usize {
            let ref_out = lz_copy_ref(&base_hist, dist, len);
            let mut expected = base_hist.clone();
            expected.extend_from_slice(&ref_out);
            assert_eq!(
                resolve_lz77(&[LZ77Symbol::Reference { len, dist }], &base_hist),
                Some(expected)
            );
            if dist == 1 {
                assert_eq!(l2_copy_dist1(&base_hist, len), ref_out);
            }
            if len <= dist {
                assert_eq!(l2_copy_nonoverlap(&base_hist, dist, len), ref_out);
            }
            assert_eq!(l2_copy_overlap(&base_hist, dist, len), ref_out);
            rep.w5_l2_copy_sweep_cases += 1;
        }
    }

    // Randomized histories + explicit PeriodInv check on every doubling step
    for _ in 0..300 {
        let hlen = 1 + rng.range(128);
        let hist: Vec<u8> = (0..hlen).map(|_| rng.byte()).collect();
        let dist = 1 + rng.range(hlen);
        let len = rng.range(259);
        let ref_out = lz_copy_ref(&hist, dist, len);
        if dist == 1 {
            assert_eq!(l2_copy_dist1(&hist, len), ref_out);
        }
        if len <= dist {
            assert_eq!(l2_copy_nonoverlap(&hist, dist, len), ref_out);
        }
        let take_len = dist.min(len);
        let mut buf = hist[hist.len() - dist..hist.len() - dist + take_len].to_vec();
        check_period_inv(&hist, dist, len, &buf);
        while buf.len() < len {
            buf = double_step(&buf, len);
            check_period_inv(&hist, dist, len, &buf);
        }
        assert_eq!(buf, ref_out);
        rep.w5_l2_copy_random_cases += 1;
    }

    // 1D. 8-byte zero-pad invariance & SKIP_ZERO_LIT
    for _ in 0..200 {
        let lits_len = rng.range(64);
        let lits: Vec<u8> = (0..lits_len).map(|_| rng.byte()).collect();
        let out_init: Vec<u8> = (0..rng.range(16)).map(|_| rng.byte()).collect();
        for lit_run in 0..=8usize {
            if lit_run > lits.len() {
                continue;
            }
            let max_lp = lits.len() - lit_run;
            let lp = if max_lp == 0 {
                0
            } else {
                rng.range(max_lp + 1)
            };
            assert!(lp + 8 <= lits.len() + 8);
            assert_eq!(
                emit_lit_run_padded(&lits, lp, lit_run, &out_init),
                emit_lit_run_exact(&lits, lp, lit_run, &out_init)
            );
            if lit_run == 0 {
                assert_eq!(
                    emit_lit_run_padded(&lits, lp, 0, &out_init),
                    skip_zero_lit(&lits, lp, &out_init)
                );
                assert_eq!(emit_lit_run_padded(&lits, lp, 0, &out_init), out_init);
            }
            rep.w5_zero_pad_cases += 1;
        }
        // Depleted lp = lits.len() in-bounds check
        let mut padded = lits.clone();
        padded.extend_from_slice(&[0u8; 8]);
        assert!(lits.len() + 8 <= padded.len());
        assert_eq!(emit_lit_run_padded(&lits, lits.len(), 0, &out_init), out_init);

        // Multi-command replay_tokens zero-pad invariance
        let syms = rand_lz77(rng, 40, 24, true);
        let (slits, cmds) = encode_symbols(&syms);
        let mut padded_lits = slits.clone();
        padded_lits.extend_from_slice(&[0u8; 8]);
        let init: Vec<u8> = (0..24).map(|_| rng.byte()).collect();
        assert_eq!(
            replay_tokens(&padded_lits, &cmds, &init),
            replay_tokens(&slits, &cmds, &init)
        );
        rep.w5_zero_pad_cases += 1;
    }
}

// =========================================================================
// 2. RingLinear (`lean/Upigz/RingLinear.lean`)
// =========================================================================

fn rewind_if_full<T: Copy>(n: usize, rewind_at: usize, r: &[T]) -> Vec<T> {
    if r.len() >= rewind_at {
        r[r.len() - n..].to_vec()
    } else {
        r.to_vec()
    }
}

fn push_stored_ring<T: Copy>(n: usize, rewind_at: usize, r: &[T], bs: &[T]) -> Vec<T> {
    if bs.len() >= n {
        bs[bs.len() - n..].to_vec()
    } else {
        let mut out = if r.len() + bs.len() > rewind_at {
            r[r.len() - n..].to_vec()
        } else {
            r.to_vec()
        };
        out.extend_from_slice(bs);
        out
    }
}

fn run_ring_spec(n: usize, rewind_at: usize, syms: &[LZ77Symbol], init: &[u8]) -> Option<Vec<u8>> {
    let mut r = init.to_vec();
    for &s in syms {
        match s {
            LZ77Symbol::EndOfBlock => return Some(r),
            LZ77Symbol::Literal(b) => {
                r = rewind_if_full(n, rewind_at, &r);
                r.push(b);
            }
            LZ77Symbol::Reference { len, dist } => {
                r = rewind_if_full(n, rewind_at, &r);
                if dist == 0 || dist > r.len() {
                    return None;
                }
                let start = r.len() - dist;
                let mut copied = Vec::with_capacity(len);
                for i in 0..len {
                    copied.push(r[start + (i % dist)]);
                }
                r.extend_from_slice(&copied);
            }
        }
    }
    Some(r)
}

#[derive(Clone, Debug)]
pub enum RingItem {
    Sym(LZ77Symbol),
    Stored(Vec<u8>),
}

fn ring_items_to_lz77(items: &[RingItem]) -> Vec<LZ77Symbol> {
    let mut out = Vec::new();
    for item in items {
        match item {
            RingItem::Sym(s) => out.push(*s),
            RingItem::Stored(bs) => {
                for &b in bs {
                    out.push(LZ77Symbol::Literal(b));
                }
            }
        }
    }
    out
}

fn run_ring_items(n: usize, rewind_at: usize, items: &[RingItem], init: &[u8]) -> Option<Vec<u8>> {
    let mut r = init.to_vec();
    for item in items {
        match item {
            RingItem::Sym(LZ77Symbol::EndOfBlock) => return Some(r),
            RingItem::Sym(LZ77Symbol::Literal(b)) => {
                r = rewind_if_full(n, rewind_at, &r);
                r.push(*b);
            }
            RingItem::Sym(LZ77Symbol::Reference { len, dist }) => {
                r = rewind_if_full(n, rewind_at, &r);
                if *dist == 0 || *dist > r.len() {
                    return None;
                }
                let start = r.len() - *dist;
                let mut copied = Vec::with_capacity(*len);
                for i in 0..*len {
                    copied.push(r[start + (i % *dist)]);
                }
                r.extend_from_slice(&copied);
            }
            RingItem::Stored(bs) => {
                r = push_stored_ring(n, rewind_at, &r, bs);
            }
        }
    }
    Some(r)
}

pub fn verify_ring_linear(rng: &mut StRng, rep: &mut StrengthenedReport) {
    // 2A. Tight bound rewind_if_full_length for BOTH rewind_at == n and rewind_at > n
    for &n in &[1usize, 4, 8, 16, 64] {
        for &rewind_at in &[n, n + 1, n + 5, 2 * n, 3 * n] {
            let extra = if rewind_at == n { 1 } else { 0 };
            for rlen in n..=(rewind_at + 20) {
                let r: Vec<u8> = (0..rlen).map(|i| i as u8).collect();
                let r_after = rewind_if_full(n, rewind_at, &r);
                assert!(n <= r_after.len());
                assert!(
                    r_after.len() < rewind_at + extra,
                    "tight bound failed: n={n} rewind_at={rewind_at} rlen={rlen} got={}",
                    r_after.len()
                );
                assert_eq!(&r_after[r_after.len() - n..], &r[r.len() - n..]);
                rep.ring_tight_bound_cases += 1;
            }
        }
    }

    // 2B. run_ring_length_bound: n <= len <= max(r.len(), rewind_at + 258)
    for &(n, rewind_at) in &[(4usize, 4usize), (8, 12), (16, 16), (16, 40), (32, 64)] {
        for _ in 0..50 {
            let init_len = n + rng.range(300);
            let init: Vec<u8> = (0..init_len).map(|_| rng.byte()).collect();
            let mut syms = Vec::new();
            for _ in 0..60 {
                if rng.range(10) < 3 {
                    syms.push(LZ77Symbol::Literal(rng.byte()));
                } else {
                    let dist = 1 + rng.range(n);
                    let len = if rng.range(4) == 0 {
                        258
                    } else {
                        1 + rng.range(258)
                    };
                    syms.push(LZ77Symbol::Reference { len, dist });
                }
            }
            let r_final = run_ring_spec(n, rewind_at, &syms, &init).unwrap();
            let upper = init.len().max(rewind_at + MAX_MATCH_LEN);
            assert!(n <= r_final.len() && r_final.len() <= upper);
            // Also verify RingLinear::new + push_* agrees on tail when init.len() == n
            if init.len() == n {
                let mut rl = RingLinear::new(n, rewind_at, &init);
                for &s in &syms {
                    match s {
                        LZ77Symbol::Literal(b) => rl.push_lit(b),
                        LZ77Symbol::Reference { len, dist } => assert!(rl.push_match(len, dist)),
                        LZ77Symbol::EndOfBlock => break,
                    }
                }
                assert_eq!(rl.tail(), &r_final[r_final.len() - n..]);
            }
            rep.ring_len_bound_cases += 1;
        }
    }

    // 2C. run_ring_items mixing .Sym and .Stored at 160 KiB and 192 KiB
    let n32k = DEFLATE_WINDOW;
    for &rewind_at in &[REWIND_AT_160K, REWIND_AT_192K] {
        for _ in 0..2 {
            let p: Vec<u8> = (0..1024).map(|_| rng.byte()).collect();
            let w: Vec<u8> = (0..n32k).map(|_| rng.byte()).collect();
            let mut pw = p.clone();
            pw.extend_from_slice(&w);
            let mut items = Vec::new();
            let mut emitted = 0usize;
            while emitted < 220_000 {
                match rng.range(5) {
                    0 => {
                        let sz = if rng.bool() {
                            rng.range(40_000)
                        } else {
                            rng.range(1000)
                        };
                        let bs: Vec<u8> = (0..sz).map(|_| rng.byte()).collect();
                        emitted += sz;
                        items.push(RingItem::Stored(bs));
                    }
                    1 => {
                        items.push(RingItem::Sym(LZ77Symbol::Literal(rng.byte())));
                        emitted += 1;
                    }
                    _ => {
                        let dist = 1 + rng.range(n32k);
                        let len = 3 + rng.range(256);
                        items.push(RingItem::Sym(LZ77Symbol::Reference { len, dist }));
                        emitted += len;
                    }
                }
            }
            let flat = ring_items_to_lz77(&items);
            let want_full = resolve_lz77(&flat, &pw).unwrap();
            let got = run_ring_items(n32k, rewind_at, &items, &w).unwrap();
            assert_eq!(&got[got.len() - n32k..], &want_full[want_full.len() - n32k..]);
            rep.ring_items_large_cases += 1;
        }
    }

    // 2D. Small-window mixed RingItem fuzzing (n = 4..=16, rewind_at = n..=3*n)
    for n in 4..=16usize {
        for trial in 0..20 {
            let rewind_at = n + rng.range(2 * n + 1);
            let p: Vec<u8> = (0..rng.range(32)).map(|_| rng.byte()).collect();
            let w: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            let mut pw = p.clone();
            pw.extend_from_slice(&w);
            let mut items = Vec::new();
            for _ in 0..40 {
                match rng.range(4) {
                    0 => {
                        let sz = rng.range(n * 2 + 3);
                        let bs: Vec<u8> = (0..sz).map(|_| rng.byte()).collect();
                        items.push(RingItem::Stored(bs));
                    }
                    1 => items.push(RingItem::Sym(LZ77Symbol::Literal(rng.byte()))),
                    _ => {
                        let dist = if trial == 0 && rng.range(20) == 0 {
                            0
                        } else {
                            1 + rng.range(n)
                        };
                        let len = 1 + rng.range(24);
                        items.push(RingItem::Sym(LZ77Symbol::Reference { len, dist }));
                    }
                }
            }
            let flat = ring_items_to_lz77(&items);
            let want = resolve_lz77(&flat, &pw).map(|v| v[v.len() - n..].to_vec());
            let got = run_ring_items(n, rewind_at, &items, &w).map(|v| v[v.len() - n..].to_vec());
            assert_eq!(got, want);
            // Also check pure-.Sym run_ring_items matches run_ring_spec
            let pure_items: Vec<RingItem> = flat.iter().copied().map(RingItem::Sym).collect();
            assert_eq!(
                run_ring_items(n, rewind_at, &pure_items, &w),
                run_ring_spec(n, rewind_at, &flat, &w)
            );
            rep.ring_items_fuzz_cases += 1;
        }
    }
}

// =========================================================================
// 3. BackwardPhi (`lean/Upigz/BackwardPhi.lean`)
// =========================================================================

pub fn find_cmd_from(cmds: &[OffsetCmd], start_idx: usize, pos: usize) -> Option<usize> {
    if start_idx >= cmds.len() {
        return None;
    }
    for (offset, c) in cmds[start_idx..].iter().enumerate() {
        if pos < c.out_start + c.out_len() {
            return Some(start_idx + offset);
        }
    }
    None
}

pub fn select_checkpoint(init_len: usize, cps: &[Checkpoint], pos: usize) -> Checkpoint {
    cps.iter().copied().fold(
        Checkpoint {
            cmd_idx: 0,
            out_pos: init_len,
        },
        |best, cp| {
            if cp.out_pos <= pos && best.out_pos < cp.out_pos {
                cp
            } else {
                best
            }
        },
    )
}

pub fn trace_back_checked(init: &[WindowSym], cmds: &[OffsetCmd], mut pos: usize) -> Option<WindowSym> {
    for c in cmds.iter().rev() {
        if pos < c.out_start {
            continue;
        }
        if pos < c.out_start + c.out_len() {
            match &c.kind {
                OffsetCmdKind::Lits(bs) => return Some(WindowSym::Byte(bs[pos - c.out_start])),
                OffsetCmdKind::Match { dist, .. } => {
                    if *dist == 0 || *dist > c.out_start {
                        return None;
                    }
                    pos = remap_match(c.out_start, *dist, pos);
                }
            }
        } else {
            return None;
        }
    }
    init.get(pos).copied()
}

pub fn verify_backward_phi(rng: &mut StRng, rep: &mut StrengthenedReport) {
    // 3A. find_cmd_from + select_checkpoint + trace_back_via_checkpoint_search
    for _ in 0..150 {
        let n = 16;
        let init_s = init_window(n);
        let syms = rand_lz77(rng, 60, n, false);
        let out = resolve_sym(&syms, &init_s).unwrap();
        let (cmds, out_end) = build_offset_cmds(n, &syms);
        assert_eq!(out_end, out.len());
        let stride = 1 + rng.range(32);
        let cps = build_checkpoints(n, &cmds, stride);

        for pos in 0..out.len() {
            let cp = select_checkpoint(n, &cps, pos);
            if pos < n {
                assert!(pos < cp.out_pos);
                assert_eq!(trace_back_direct(&init_s, &cmds[..cp.cmd_idx], pos), out[pos]);
            } else {
                assert!(cp.out_pos <= pos);
                let j = find_cmd_from(&cmds, cp.cmd_idx, pos).expect("must find covering cmd");
                assert!(cp.cmd_idx <= j && j < cmds.len());
                assert!(cmds[j].out_start <= pos && pos < cmds[j].out_start + cmds[j].out_len());
                assert_eq!(trace_back_direct(&init_s, &cmds[..=j], pos), out[pos]);
            }
            let checked = trace_back_checked(&init_s, &cmds, pos);
            assert_eq!(checked, Some(out[pos]));
            assert_eq!(
                checked.unwrap_or(WindowSym::Bot),
                trace_back_direct(&init_s, &cmds, pos)
            );
            rep.phi_checked_valid_cases += 1;
        }
        rep.phi_checkpoint_search_cases += 1;

        // Out-of-range positions must return None (never Some(Bot))
        for extra in [0usize, 1, 7, 100] {
            let oob = out_end + extra;
            assert_eq!(trace_back_checked(&init_s, &cmds, oob), None);
            assert_eq!(
                trace_back_checked(&init_s, &cmds, oob).unwrap_or(WindowSym::Bot),
                trace_back_direct(&init_s, &cmds, oob)
            );
            rep.phi_checked_oob_cases += 1;
        }
    }

    // 3B. Short-history absent slots -> Some(WindowSym::Bot) (distinct from None!)
    for &(n, k) in &[(16usize, 0usize), (16, 5), (16, 15), (32, 10)] {
        let init_short = short_init_window(n, k);
        let syms = vec![
            LZ77Symbol::Literal(0x42),
            LZ77Symbol::Reference { len: 8, dist: n }, // references Bot slot 0..8
        ];
        let out = resolve_sym(&syms, &init_short).unwrap();
        let (cmds, _) = build_offset_cmds(n, &syms);
        for pos in 0..out.len() {
            let checked = trace_back_checked(&init_short, &cmds, pos);
            assert_eq!(checked, Some(out[pos]));
            if pos < n - k {
                assert_eq!(checked, Some(WindowSym::Bot));
            }
            assert_eq!(
                checked.unwrap_or(WindowSym::Bot),
                trace_back_direct(&init_short, &cmds, pos)
            );
            rep.phi_checked_bot_cases += 1;
        }
    }

    // 3C. Invalid distances (dist == 0 and dist > c.out_start) -> None
    let init_s = init_window(8);
    for &(dist, pos) in &[(0usize, 8usize), (0, 10), (9, 8), (100, 9)] {
        let cmds = vec![OffsetCmd {
            out_start: 8,
            kind: OffsetCmdKind::Match { len: 4, dist },
        }];
        let checked = trace_back_checked(&init_s, &cmds, pos);
        assert_eq!(checked, None);
        assert_eq!(
            checked.unwrap_or(WindowSym::Bot),
            trace_back_direct(&init_s, &cmds, pos)
        );
        rep.phi_checked_invalid_dist_cases += 1;
    }
}

// =========================================================================
// 4. TokenReplay (`lean/Upigz/TokenReplay.lean`)
// =========================================================================

pub fn is_canonical(cmd: TokenCmd) -> bool {
    match cmd {
        TokenCmd::Match { lit_run, len, dist } => {
            lit_run <= MAX_LIT_RUN
                && (MIN_MATCH_LEN..=MAX_MATCH_LEN).contains(&len)
                && (MIN_DIST..=MAX_DIST).contains(&dist)
        }
        TokenCmd::LitOnly { lit_run } => lit_run > 0 && lit_run <= MAX_LIT_ONLY,
    }
}

pub fn total_lit_need(cmds: &[TokenCmd]) -> usize {
    cmds.iter()
        .map(|c| match *c {
            TokenCmd::LitOnly { lit_run } => lit_run as usize,
            TokenCmd::Match { lit_run, .. } => lit_run as usize,
        })
        .sum()
}

pub fn take_before_eob(syms: &[LZ77Symbol]) -> Vec<LZ77Symbol> {
    let mut out = Vec::new();
    for &s in syms {
        if s == LZ77Symbol::EndOfBlock {
            break;
        }
        out.push(s);
    }
    out
}

pub fn decode_cmds_exact(lits: &[u8], cmds: &[TokenCmd]) -> Option<Vec<LZ77Symbol>> {
    if lits.len() == total_lit_need(cmds) {
        decode_cmds(lits, cmds)
    } else {
        None
    }
}

pub fn replay_tokens_exact(lits: &[u8], cmds: &[TokenCmd], acc: &[u8]) -> Option<Vec<u8>> {
    if lits.len() == total_lit_need(cmds) {
        replay_tokens(lits, cmds, acc)
    } else {
        None
    }
}

pub fn verify_token_replay(rng: &mut StRng, rep: &mut StrengthenedReport) {
    // 4A. Canonical invariant on boundary literal runs (0, 1, 510, 511, 512, 1024, 0x7FFFFF, 0x800000)
    for &run in &[
        0usize,
        1,
        510,
        511,
        512,
        1024,
        MAX_LIT_ONLY as usize,
        (MAX_LIT_ONLY + 1) as usize,
    ] {
        let (fl_cmds, rem) = flush_lits(run as u32);
        assert!(rem <= MAX_LIT_RUN);
        for &c in &fl_cmds {
            assert!(is_canonical(c), "flush_lits({run}) emitted non-canonical {c:?}");
            assert!(pack_cmd(c).is_some());
        }
        let all_cmds = flush_all_lits(run as u32);
        assert_eq!(total_lit_need(&all_cmds), run);
        for &c in &all_cmds {
            assert!(
                is_canonical(c),
                "flush_all_lits({run}) emitted non-canonical {c:?}"
            );
            assert!(pack_cmd(c).is_some());
        }

        // Also run encode_symbols end-to-end (for <= 0x800000)
        let mut syms = Vec::with_capacity(run + 1);
        for i in 0..run {
            syms.push(LZ77Symbol::Literal((i & 0xFF) as u8));
        }
        if run > 0 && run <= 1024 {
            syms.push(LZ77Symbol::Reference { len: 3, dist: 1 });
        }
        let (lits, cmds) = encode_symbols(&syms);
        assert_eq!(total_lit_need(&cmds), lits.len());
        for &c in &cmds {
            assert!(is_canonical(c), "encode_symbols({run}) emitted non-canonical {c:?}");
        }
        if run <= 1024 {
            assert_eq!(decode_cmds(&lits, &cmds), Some(take_before_eob(&syms)));
            assert_eq!(decode_cmds_exact(&lits, &cmds), Some(take_before_eob(&syms)));
        }
        rep.tr_canonical_cases += 1;
        rep.tr_exact_lit_need_cases += 1;
    }

    // 4B. .LitOnly(0) is NOT canonical, yet valid & a strict no-op during replay
    let noop = TokenCmd::LitOnly { lit_run: 0 };
    assert!(!is_canonical(noop));
    assert!(pack_cmd(noop).is_some());
    for _ in 0..50 {
        let lits: Vec<u8> = (0..rng.range(32)).map(|_| rng.byte()).collect();
        let acc: Vec<u8> = (0..rng.range(32)).map(|_| rng.byte()).collect();
        assert_eq!(replay_tokens(&lits, &[noop], &acc), Some(acc.clone()));
        assert_eq!(decode_cmds(&lits, &[noop]), Some(Vec::new()));
        let syms = rand_lz77(rng, 20, 16, true);
        let (slits, mut cmds) = encode_symbols(&syms);
        let want = replay_tokens(&slits, &cmds, &acc);
        cmds.insert(0, noop);
        cmds.push(noop);
        assert_eq!(replay_tokens(&slits, &cmds, &acc), want);
        rep.tr_lit0_noop_cases += 1;
    }

    // 4C. Random canonicality, exact_lit_need, exact trailing-byte rejection, decode_cmds_encode_symbols
    for _ in 0..400 {
        let syms = rand_lz77(rng, 80, 32, true);
        let (lits, cmds) = encode_symbols(&syms);
        assert_eq!(total_lit_need(&cmds), lits.len());
        for &c in &cmds {
            assert!(is_canonical(c));
        }
        let expected_syms = take_before_eob(&syms);
        assert_eq!(decode_cmds(&lits, &cmds), Some(expected_syms.clone()));
        assert_eq!(decode_cmds_exact(&lits, &cmds), Some(expected_syms));

        let init: Vec<u8> = (0..32).map(|_| rng.byte()).collect();
        let want_out = resolve_lz77(&syms, &init);
        assert_eq!(replay_tokens(&lits, &cmds, &init), want_out);
        assert_eq!(replay_tokens_exact(&lits, &cmds, &init), want_out);

        // Append extra trailing padding bytes: non-exact ignores, exact rejects!
        let pad_len = 1 + rng.range(16);
        let mut padded = lits.clone();
        for _ in 0..pad_len {
            padded.push(rng.byte());
        }
        assert_eq!(decode_cmds(&padded, &cmds), decode_cmds(&lits, &cmds));
        assert_eq!(
            replay_tokens(&padded, &cmds, &init),
            replay_tokens(&lits, &cmds, &init)
        );
        assert_eq!(decode_cmds_exact(&padded, &cmds), None);
        assert_eq!(replay_tokens_exact(&padded, &cmds, &init), None);

        rep.tr_canonical_cases += 1;
        rep.tr_exact_lit_need_cases += 1;
        rep.tr_exact_reject_cases += 1;
        rep.tr_decode_roundtrip_cases += 1;
    }
}

// =========================================================================
// 5. Composition, StreamIntegrity & BitDecoder
// =========================================================================

pub fn encode_u32_le(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

pub fn decode_u32_le(bs: &[u8]) -> Option<u32> {
    if bs.len() != 4 {
        return None;
    }
    Some(u32::from_le_bytes([bs[0], bs[1], bs[2], bs[3]]))
}

/// Concrete RFC 1951 bit reader mirroring `Upigz.BitDecoder`.
fn bd_read_bit(bs: &[u8], bit_pos: usize) -> Option<bool> {
    let byte = *bs.get(bit_pos / 8)?;
    Some(((byte >> (bit_pos % 8)) & 1) == 1)
}

fn bd_read_bits_lsb(bs: &[u8], bit_pos: usize, k: usize) -> Option<(usize, usize)> {
    if bit_pos + k > bs.len() * 8 {
        return None;
    }
    let mut val = 0usize;
    for i in 0..k {
        if bd_read_bit(bs, bit_pos + i)? {
            val |= 1 << i;
        }
    }
    Some((val, bit_pos + k))
}

fn bd_read_bits_msb(bs: &[u8], bit_pos: usize, k: usize) -> Option<(usize, usize)> {
    let mut val = 0usize;
    let mut cur = bit_pos;
    for _ in 0..k {
        let b = bd_read_bit(bs, cur)?;
        val = (val << 1) | (if b { 1 } else { 0 });
        cur += 1;
    }
    Some((val, cur))
}

fn bd_read_u16_le(bs: &[u8], pos: usize) -> Option<u16> {
    let lo = *bs.get(pos)?;
    let hi = *bs.get(pos + 1)?;
    Some(u16::from_le_bytes([lo, hi]))
}

pub fn bd_decode_stored_block(bs: &[u8], bit_pos: usize) -> Option<(usize, Vec<LZ77Symbol>)> {
    let bp = bit_pos.div_ceil(8);
    let len = bd_read_u16_le(bs, bp)? as usize;
    let nlen = bd_read_u16_le(bs, bp + 2)? as usize;
    if len + nlen != 65535 {
        return None;
    }
    let start = bp + 4;
    if start + len > bs.len() {
        return None;
    }
    let syms = bs[start..start + len]
        .iter()
        .copied()
        .map(LZ77Symbol::Literal)
        .collect();
    Some(((start + len) * 8, syms))
}

pub fn bd_decode_fixed_lit_len(bs: &[u8], bit_pos: usize) -> Option<(usize, usize)> {
    let (c7, p7) = bd_read_bits_msb(bs, bit_pos, 7)?;
    if c7 <= 23 {
        return Some((p7, 256 + c7));
    }
    let b8 = bd_read_bit(bs, p7)?;
    let c8 = (c7 << 1) | (if b8 { 1 } else { 0 });
    if (48..=191).contains(&c8) {
        Some((p7 + 1, c8 - 48))
    } else if (192..=197).contains(&c8) {
        Some((p7 + 1, 280 + (c8 - 192)))
    } else if (198..=199).contains(&c8) {
        None // reserved codes 286/287
    } else {
        let b9 = bd_read_bit(bs, p7 + 1)?;
        let c9 = (c8 << 1) | (if b9 { 1 } else { 0 });
        if (400..=511).contains(&c9) {
            Some((p7 + 2, 144 + (c9 - 400)))
        } else {
            None
        }
    }
}

pub fn bd_decode_fixed_dist(bs: &[u8], bit_pos: usize) -> Option<(usize, usize)> {
    let (code, p5) = bd_read_bits_msb(bs, bit_pos, 5)?;
    let &(base, extra_bits) = DIST_BASE_EXTRA.get(code)?; // rejects 30 and 31
    let (extra, next) = bd_read_bits_lsb(bs, p5, extra_bits as usize)?;
    Some((next, base + extra))
}

pub fn bd_decode_fixed_body(bs: &[u8], mut bit_pos: usize) -> Option<(usize, Vec<LZ77Symbol>)> {
    let mut syms = Vec::new();
    loop {
        let (p1, sym) = bd_decode_fixed_lit_len(bs, bit_pos)?;
        if sym < 256 {
            syms.push(LZ77Symbol::Literal(sym as u8));
            bit_pos = p1;
        } else if sym == 256 {
            return Some((p1, syms));
        } else {
            let &(base, extra_bits) = LEN_BASE_EXTRA.get(sym.checked_sub(257)?)?;
            let (extra, p2) = bd_read_bits_lsb(bs, p1, extra_bits as usize)?;
            let (p3, dist) = bd_decode_fixed_dist(bs, p2)?;
            syms.push(LZ77Symbol::Reference {
                len: base + extra,
                dist,
            });
            bit_pos = p3;
        }
    }
}

/// Concrete RFC 1951 `BlockDecoder` mirroring `Upigz.BitDecoder.rfc1951BlockDecoder`
/// (stored `BTYPE = 00` and fixed Huffman `BTYPE = 01` only).
pub struct Rfc1951BitDecoder<'a> {
    pub data: &'a [u8],
}

impl<'a> BlockDecoder for Rfc1951BitDecoder<'a> {
    fn step(&self, bitpos: usize) -> Option<BlockStep> {
        let bfinal = bd_read_bit(self.data, bitpos)?;
        let (btype, p3) = bd_read_bits_lsb(self.data, bitpos + 1, 2)?;
        match btype {
            0 => {
                let (next_bitpos, syms) = bd_decode_stored_block(self.data, p3)?;
                Some(BlockStep {
                    next_bitpos,
                    bfinal,
                    btype: BlockType::Stored,
                    syms,
                })
            }
            1 => {
                let (next_bitpos, syms) = bd_decode_fixed_body(self.data, p3)?;
                Some(BlockStep {
                    next_bitpos,
                    bfinal,
                    btype: BlockType::Fixed,
                    syms,
                })
            }
            _ => None, // BTYPE = 10 (dynamic) and 11 (reserved) outside BitDecoder
        }
    }
}

fn bd_skip_null_terminated(bs: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        let b = *bs.get(pos)?;
        pos += 1;
        if b == 0 {
            return Some(pos);
        }
    }
}

/// Mirror of `Upigz.BitDecoder.parseGzipHeader` (checks reserved flags `0xE0` and bounds).
pub fn parse_gzip_header_rfc1952(bs: &[u8]) -> Option<usize> {
    if bs.len() < 10 || bs[0] != 0x1F || bs[1] != 0x8B || bs[2] != 0x08 || (bs[3] & 0xE0) != 0 {
        return None;
    }
    let flg = bs[3];
    let mut pos = 10;
    if flg & 0x04 != 0 {
        let xlen = bd_read_u16_le(bs, pos)? as usize;
        pos = pos.checked_add(2 + xlen)?;
        if pos > bs.len() {
            return None;
        }
    }
    if flg & 0x08 != 0 {
        pos = bd_skip_null_terminated(bs, pos)?;
    }
    if flg & 0x10 != 0 {
        pos = bd_skip_null_terminated(bs, pos)?;
    }
    if flg & 0x02 != 0 {
        if pos + 2 > bs.len() {
            return None;
        }
        pos += 2;
    }
    Some(pos)
}

/// Mirror of `Upigz.BitDecoder.decodeGzipMemberOne`.
pub fn decode_gzip_member_one_rfc1952(bs: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let hdr_end = parse_gzip_header_rfc1952(bs)?;
    let dec = Rfc1951BitDecoder { data: bs };
    let mut bitpos = hdr_end * 8;
    let mut syms = Vec::new();
    loop {
        let st = dec.step(bitpos)?;
        assert!(st.next_bitpos > bitpos);
        syms.extend_from_slice(&st.syms);
        bitpos = st.next_bitpos;
        if st.bfinal {
            break;
        }
    }
    let trailer_pos = bitpos.div_ceil(8);
    if trailer_pos + 8 > bs.len() {
        return None;
    }
    let (want_crc, want_isize) = parse_trailer(&bs[trailer_pos..trailer_pos + 8])?;
    let payload = resolve_lz77(&syms, &[])?;
    if crc32(&payload) != want_crc || (payload.len() as u32) != want_isize {
        return None;
    }
    Some((payload, &bs[trailer_pos + 8..]))
}

/// Mirror of `decodeAllMembers rfc1952MemberDecoder`.
pub fn decode_all_members_rfc1952(mut bs: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::new();
    let mut count = 0usize;
    while !bs.is_empty() {
        let (payload, rest) = decode_gzip_member_one_rfc1952(bs)?;
        assert!(rest.len() < bs.len());
        out.extend_from_slice(&payload);
        bs = rest;
        count += 1;
    }
    Some((out, count))
}

fn wrap_gzip_member_with_header(
    raw_deflate: &[u8],
    uncompressed: &[u8],
    fextra: Option<&[u8]>,
    fname: Option<&[u8]>,
    fcomment: Option<&[u8]>,
    fhcrc: bool,
) -> Vec<u8> {
    let mut flg = 0u8;
    if fextra.is_some() {
        flg |= 0x04;
    }
    if fname.is_some() {
        flg |= 0x08;
    }
    if fcomment.is_some() {
        flg |= 0x10;
    }
    if fhcrc {
        flg |= 0x02;
    }
    let mut out = vec![0x1F, 0x8B, 0x08, flg, 0, 0, 0, 0, 0x00, 0xFF];
    if let Some(ex) = fextra {
        out.extend_from_slice(&(ex.len() as u16).to_le_bytes());
        out.extend_from_slice(ex);
    }
    if let Some(name) = fname {
        out.extend_from_slice(name);
        out.push(0);
    }
    if let Some(cmt) = fcomment {
        out.extend_from_slice(cmt);
        out.push(0);
    }
    if fhcrc {
        let hcrc = (crc32(&out) & 0xFFFF) as u16;
        out.extend_from_slice(&hcrc.to_le_bytes());
    }
    out.extend_from_slice(raw_deflate);
    out.extend_from_slice(&encode_trailer(crc32(uncompressed), uncompressed.len() as u32));
    out
}

pub fn verify_composition_stream_and_bitdecoder(rng: &mut StRng, rep: &mut StrengthenedReport) {
    // 5A. pipeline_soundness_full & pipeline_resolve_lz77_exact
    for _ in 0..80 {
        let mut bw = BitWriter::default();
        let nblocks = 3 + rng.range(6);
        let mut block_starts = Vec::new();
        let mut expected = Vec::new();
        for b in 0..nblocks {
            let bfinal = b + 1 == nblocks;
            block_starts.push(bw.bitpos());
            if rng.bool() {
                let raw: Vec<u8> = (0..rng.range(48)).map(|_| rng.byte()).collect();
                write_stored_block(&mut bw, bfinal, &raw);
                expected.extend_from_slice(&raw);
            } else {
                let mut syms = Vec::new();
                let mut cur = expected.clone();
                for _ in 0..(1 + rng.range(24)) {
                    let avail = cur.len().min(DEFLATE_WINDOW);
                    if avail > 0 && rng.bool() {
                        let dist = 1 + rng.range(avail);
                        let len = 3 + rng.range(30);
                        let s = LZ77Symbol::Reference { len, dist };
                        cur = resolve_lz77(&[s], &cur).unwrap();
                        syms.push(s);
                    } else {
                        let byte = rng.byte();
                        cur.push(byte);
                        syms.push(LZ77Symbol::Literal(byte));
                    }
                }
                write_fixed_block(&mut bw, bfinal, &syms);
                expected = cur;
            }
        }
        let stream = bw.finish();
        let dec = Rfc1951BitDecoder { data: &stream };

        // (i) Early bfinal = true termination before later candidates
        let late_cands = [block_starts[1], stream.len() * 8 + 8, stream.len() * 8 + 64];
        let (end_pos, fin, syms, _, _) = run_chunked(&dec, 0, &late_cands).unwrap();
        assert!(fin);
        let (seq_end, seq_fin, seq_syms) = decode_until_stop(&dec, 0, end_pos).unwrap();
        assert_eq!((end_pos, fin, &syms), (seq_end, seq_fin, &seq_syms));
        assert!(non_empty_refs(&syms));
        assert!(dists_within_lz77(DEFLATE_WINDOW, &syms));
        assert_eq!(resolve_lz77(&syms, &[]), Some(expected.clone()));

        // (ii) Exact termination at final boundary (with exact candidate)
        let exact_cands = [block_starts[1], end_pos];
        let (e2, fin2, s2, _, _) = run_chunked(&dec, 0, &exact_cands).unwrap();
        assert_eq!((e2, fin2, s2), (end_pos, true, syms.clone()));

        // (iii) Non-final bfinal = false chaining
        let mid_cands = [block_starts[1], block_starts[2]];
        let (em, finm, sm, _, _) = run_chunked(&dec, 0, &mid_cands).unwrap();
        assert!(!finm);
        let (sem, sfinm, ssm) = decode_until_stop(&dec, 0, em).unwrap();
        assert_eq!((em, finm, sm), (sem, sfinm, ssm));
        rep.comp_pipeline_cases += 1;
    }

    // 5B. pipeline_window_map_sound: reversed WindowMap composition product
    for &n in &[8usize, 16, 32] {
        for _ in 0..80 {
            let nchunks = rng.range(5);
            let mut chunks: Vec<(Vec<LZ77Symbol>, WindowMap)> = Vec::new();
            let mut flat = Vec::new();
            for _ in 0..nchunks {
                let sym_len = 10 + rng.range(n * 2);
                let syms = rand_lz77(rng, sym_len, n, false);
                let out_sym = resolve_sym(&syms, &init_window(n)).unwrap();
                let phi = extract_window(n, &out_sym);
                assert!(phi.is_bot_free());
                flat.extend_from_slice(&syms);
                chunks.push((syms, phi));
            }
            // Reversed product: (chunks.map snd).reverse.prod
            let prod_map = chunks
                .iter()
                .rev()
                .fold(WindowMap::id(n), |acc, (_, phi)| acc.comp(phi));
            assert!(prod_map.is_bot_free());
            let flat_out = resolve_sym(&flat, &init_window(n)).unwrap();
            assert_eq!(prod_map, extract_window(n, &flat_out));

            // Action on partial history matches chronological application
            let h: Vec<Option<u8>> = (0..n)
                .map(|_| if rng.range(6) == 0 { None } else { Some(rng.byte()) })
                .collect();
            let chrono = chunks.iter().fold(h.clone(), |acc, (_, phi)| phi.apply_fn(&acc));
            assert_eq!(prod_map.apply_fn(&h), chrono);

            // Concrete n-byte window matches tail of resolve_lz77
            let w: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            let res = resolve_lz77(&flat, &w).unwrap();
            assert_eq!(Some(res[res.len() - n..].to_vec()), prod_map.apply_list(&w));
            rep.comp_window_map_cases += 1;
        }
    }

    // 5C. encode_u32_le / decode_u32_le & encode_trailer / parse_trailer round-trips
    for &v in &[
        0u32,
        1,
        0xFF,
        0x100,
        0xFFFF,
        0x1_0000,
        0x7FFF_FFFF,
        0x8000_0000,
        0xDEAD_BEEF,
        u32::MAX,
    ] {
        let enc = encode_u32_le(v);
        assert_eq!(decode_u32_le(&enc), Some(v));
        for bad_len in [0usize, 1, 2, 3, 5, 8] {
            let bad = vec![0xAAu8; bad_len];
            assert_eq!(decode_u32_le(&bad), None);
        }
        rep.si_u32_le_cases += 1;
    }
    for _ in 0..200 {
        let c = rng.u32();
        let s = rng.u32();
        assert_eq!(decode_u32_le(&encode_u32_le(c)), Some(c));
        let enc = encode_trailer(c, s);
        assert_eq!(parse_trailer(&enc), Some((c, s)));
        for bad_len in 0..10 {
            if bad_len == 8 {
                continue;
            }
            assert_eq!(parse_trailer(&vec![0u8; bad_len]), None);
        }
        rep.si_trailer_cases += 1;
    }

    // 5D. Differential check: Rfc1951BitDecoder vs deflate::DeflateDecoder
    // Exhaustively exercise all 256 literal bytes (7/8/9-bit bands), all lengths 3..=258,
    // all distance codes 0..=29 (1..=32768), and overlapping matches.
    {
        let mut bw = BitWriter::default();
        // Stored block
        let raw: Vec<u8> = (0..=255u8).collect();
        write_stored_block(&mut bw, false, &raw);
        // Fixed block with all literals 0..=255 + every length 3..=258
        let mut syms: Vec<LZ77Symbol> = (0..=255u8).map(LZ77Symbol::Literal).collect();
        for len in 3..=258usize {
            syms.push(LZ77Symbol::Reference { len, dist: 1 + (len % 12) });
        }
        // Plus full distance code sweep up to 32768
        let mut cur_len = resolve_lz77(&syms, &raw).unwrap().len();
        for &(base, _) in &DIST_BASE_EXTRA {
            if base <= cur_len {
                let s = LZ77Symbol::Reference { len: 3, dist: base };
                syms.push(s);
                cur_len += 3;
            }
        }
        write_fixed_block(&mut bw, true, &syms);
        let stream = bw.finish();
        let d_ref = DeflateDecoder { data: &stream };
        let d_bd = Rfc1951BitDecoder { data: &stream };
        let r1 = decode_until_stop(&d_ref, 0, stream.len() * 8 + 8).unwrap();
        let r2 = decode_until_stop(&d_bd, 0, stream.len() * 8 + 8).unwrap();
        assert_eq!(r1, r2);
        rep.bd_diff_cases += 1;
    }

    // Randomized differential tests across stored + fixed blocks
    for _ in 0..80 {
        let mut bw = BitWriter::default();
        let nblocks = 1 + rng.range(5);
        for b in 0..nblocks {
            let bfinal = b + 1 == nblocks;
            if rng.bool() {
                let raw: Vec<u8> = (0..rng.range(64)).map(|_| rng.byte()).collect();
                write_stored_block(&mut bw, bfinal, &raw);
            } else {
                let syms = rand_lz77(rng, 25, 64, false);
                write_fixed_block(&mut bw, bfinal, &syms);
            }
        }
        let stream = bw.finish();
        let d_ref = DeflateDecoder { data: &stream };
        let d_bd = Rfc1951BitDecoder { data: &stream };
        let mut p = 0;
        loop {
            let s1 = d_ref.step(p);
            let s2 = d_bd.step(p);
            assert_eq!(s1, s2);
            match s2 {
                Some(st) => {
                    p = st.next_bitpos;
                    if st.bfinal {
                        break;
                    }
                }
                None => break,
            }
        }
        rep.bd_diff_cases += 1;
    }

    // Explicit reserved-code rejection in Rfc1951BitDecoder: lit/len 286, 287; dist 30, 31; BTYPE 10, 11
    for reserved_c8 in [198u32, 199u32] {
        // 8-bit MSB code for reserved lit/len 286 (198 = 11000110) and 287 (199 = 11000111)
        let mut bw = BitWriter::default();
        bw.write_bits(1, 1); // bfinal = true
        bw.write_bits(1, 2); // btype = 01 (fixed)
        bw.write_code(reserved_c8, 8);
        let bytes = bw.finish();
        assert_eq!(bd_decode_fixed_lit_len(&bytes, 3), None);
        assert_eq!(Rfc1951BitDecoder { data: &bytes }.step(0), None);
        rep.bd_reserved_reject_cases += 1;
    }
    for reserved_dist in [30u32, 31u32] {
        let mut bw2 = BitWriter::default();
        bw2.write_code(reserved_dist, 5);
        let dbytes = bw2.finish();
        assert_eq!(bd_decode_fixed_dist(&dbytes, 0), None);

        // Full block with literal 'a', match len 3 (code 257 = 7-bit 0000001), reserved dist 30/31
        let mut bw3 = BitWriter::default();
        bw3.write_bits(1, 1);
        bw3.write_bits(1, 2);
        bw3.write_code(48 + b'a' as u32, 8);
        bw3.write_code(1, 7); // symbol 257 => len 3, 0 extra
        bw3.write_code(reserved_dist, 5);
        let fbytes = bw3.finish();
        assert_eq!(Rfc1951BitDecoder { data: &fbytes }.step(0), None);
        rep.bd_reserved_reject_cases += 1;
    }
    for bad_btype in [2u32, 3u32] {
        let mut bw = BitWriter::default();
        bw.write_bits(1, 1);
        bw.write_bits(bad_btype, 2);
        let bytes = bw.finish();
        assert_eq!(Rfc1951BitDecoder { data: &bytes }.step(0), None);
        rep.bd_reserved_reject_cases += 1;
    }

    // 5E. Exact Lean byte vectors: vectorMember1 ("Hi"), vectorMember2 ("ababa"), and concatenation
    let (p1, r1) = decode_gzip_member_one_rfc1952(VECTOR_MEMBER_1).expect("vectorMember1 valid");
    assert_eq!(p1.as_slice(), VECTOR_PAYLOAD_1);
    assert!(r1.is_empty());
    assert_eq!(
        decode_gzip_concat(VECTOR_MEMBER_1),
        Some((VECTOR_PAYLOAD_1.to_vec(), 1))
    );
    rep.bd_vector_checks += 1;

    let (p2, r2) = decode_gzip_member_one_rfc1952(VECTOR_MEMBER_2).expect("vectorMember2 valid");
    assert_eq!(p2.as_slice(), VECTOR_PAYLOAD_2);
    assert!(r2.is_empty());
    assert_eq!(
        decode_gzip_concat(VECTOR_MEMBER_2),
        Some((VECTOR_PAYLOAD_2.to_vec(), 1))
    );
    rep.bd_vector_checks += 1;

    let mut m12 = Vec::with_capacity(VECTOR_MEMBER_1.len() + VECTOR_MEMBER_2.len());
    m12.extend_from_slice(VECTOR_MEMBER_1);
    m12.extend_from_slice(VECTOR_MEMBER_2);
    let mut want12 = Vec::with_capacity(VECTOR_PAYLOAD_1.len() + VECTOR_PAYLOAD_2.len());
    want12.extend_from_slice(VECTOR_PAYLOAD_1);
    want12.extend_from_slice(VECTOR_PAYLOAD_2);
    assert_eq!(decode_all_members_rfc1952(&m12), Some((want12.clone(), 2)));
    assert_eq!(decode_gzip_concat(&m12), Some((want12, 2)));
    rep.bd_vector_checks += 1;

    // 5F. RFC 1952 optional headers (FEXTRA, FNAME, FCOMMENT, FHCRC) across all 16 combinations
    for mask in 0..16u8 {
        let fextra = if mask & 1 != 0 {
            Some(&b"EX"[..])
        } else {
            None
        };
        let fname = if mask & 2 != 0 {
            Some(&b"file.txt"[..])
        } else {
            None
        };
        let fcomment = if mask & 4 != 0 {
            Some(&b"note"[..])
        } else {
            None
        };
        let fhcrc = mask & 8 != 0;

        let payload = b"ababa-header-test";
        let mut bw = BitWriter::default();
        if mask % 2 == 0 {
            write_stored_block(&mut bw, true, payload);
        } else {
            let syms = [
                LZ77Symbol::Literal(b'a'),
                LZ77Symbol::Literal(b'b'),
                LZ77Symbol::Reference { len: 3, dist: 2 },
                LZ77Symbol::Literal(b'-'),
                LZ77Symbol::Literal(b'h'),
                LZ77Symbol::Literal(b'e'),
                LZ77Symbol::Literal(b'a'),
                LZ77Symbol::Literal(b'd'),
                LZ77Symbol::Literal(b'e'),
                LZ77Symbol::Literal(b'r'),
                LZ77Symbol::Literal(b'-'),
                LZ77Symbol::Literal(b't'),
                LZ77Symbol::Literal(b'e'),
                LZ77Symbol::Literal(b's'),
                LZ77Symbol::Literal(b't'),
            ];
            write_fixed_block(&mut bw, true, &syms);
        }
        let raw = bw.finish();
        let member = wrap_gzip_member_with_header(&raw, payload, fextra, fname, fcomment, fhcrc);
        let (got, cnt) = decode_all_members_rfc1952(&member).expect("header combo must decode");
        assert_eq!(cnt, 1);
        assert_eq!(got.as_slice(), payload);
        assert_eq!(decode_gzip_concat(&member), Some((payload.to_vec(), 1)));
        rep.bd_rfc1952_header_cases += 1;
    }

    // Multi-member concat with mixed optional headers
    {
        let mut concat = Vec::new();
        let mut want = Vec::new();
        let configs = [
            (Some(&b"123"[..]), Some(&b"a.gz"[..]), None, false),
            (None, None, Some(&b"hello"[..]), true),
            (Some(&b"X"[..]), Some(&b"b"[..]), Some(&b"c"[..]), true),
        ];
        for (i, &(ex, nm, cm, hc)) in configs.iter().enumerate() {
            let payload = format!("member-{i}").into_bytes();
            let mut bw = BitWriter::default();
            write_stored_block(&mut bw, true, &payload);
            let m = wrap_gzip_member_with_header(&bw.finish(), &payload, ex, nm, cm, hc);
            concat.extend_from_slice(&m);
            want.extend_from_slice(&payload);
        }
        assert_eq!(decode_all_members_rfc1952(&concat), Some((want.clone(), 3)));
        assert_eq!(decode_gzip_concat(&concat), Some((want, 3)));
        rep.bd_rfc1952_header_cases += 1;
    }

    // Rejection tests: reserved flags (0x20, 0x40, 0x80), bad magic, bad CRC, bad ISIZE, truncated trailer, trailing garbage
    let base_raw = {
        let mut bw = BitWriter::default();
        write_stored_block(&mut bw, true, b"Hi");
        bw.finish()
    };
    let valid_member = wrap_gzip_member(&base_raw, b"Hi");
    for res_flag in [0x20u8, 0x40, 0x80, 0xE0] {
        let mut bad = valid_member.clone();
        bad[3] |= res_flag;
        assert_eq!(parse_gzip_header_rfc1952(&bad), None);
        assert_eq!(decode_gzip_member_one_rfc1952(&bad), None);
        rep.bd_rfc1952_reject_cases += 1;
    }
    // Bad CRC
    {
        let mut bad = valid_member.clone();
        let len = bad.len();
        bad[len - 8] ^= 0xFF;
        assert_eq!(decode_gzip_member_one_rfc1952(&bad), None);
        assert_eq!(decode_all_members_rfc1952(&bad), None);
        rep.bd_rfc1952_reject_cases += 1;
    }
    // Bad ISIZE
    {
        let mut bad = valid_member.clone();
        let len = bad.len();
        bad[len - 1] ^= 0x01;
        assert_eq!(decode_gzip_member_one_rfc1952(&bad), None);
        assert_eq!(decode_all_members_rfc1952(&bad), None);
        rep.bd_rfc1952_reject_cases += 1;
    }
    // Truncated trailer (remove 1..=8 bytes from end)
    for drop_n in 1..=8usize {
        let trunc = &valid_member[..valid_member.len() - drop_n];
        assert_eq!(decode_gzip_member_one_rfc1952(trunc), None);
        assert_eq!(decode_all_members_rfc1952(trunc), None);
        rep.bd_rfc1952_reject_cases += 1;
    }
    // Trailing garbage
    for garbage in [&[0u8][..], b"junk", &[0x1F, 0x8B]] {
        let mut bad = valid_member.clone();
        bad.extend_from_slice(garbage);
        assert_eq!(decode_all_members_rfc1952(&bad), None);
        rep.bd_rfc1952_reject_cases += 1;
    }
    // Truncated optional header fields
    {
        let full = wrap_gzip_member_with_header(
            &base_raw,
            b"Hi",
            Some(b"EXTRA"),
            Some(b"name"),
            Some(b"cmt"),
            true,
        );
        let hdr_len = parse_gzip_header_rfc1952(&full).unwrap();
        for t in 1..hdr_len {
            assert_eq!(parse_gzip_header_rfc1952(&full[..t]), None);
            rep.bd_rfc1952_reject_cases += 1;
        }
    }
}

pub fn verify_all() -> StrengthenedReport {
    let mut rng = StRng(0xD00D_F00D_1234_5678);
    let mut rep = StrengthenedReport::default();
    verify_wave5_composition(&mut rng, &mut rep);
    verify_ring_linear(&mut rng, &mut rep);
    verify_backward_phi(&mut rng, &mut rep);
    verify_token_replay(&mut rng, &mut rep);
    verify_composition_stream_and_bitdecoder(&mut rng, &mut rep);
    rep
}
