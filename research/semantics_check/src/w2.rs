//! Adversarial verification suite for the 4 Wave 2 Lean 4 proof modules:
//! - `Upigz.TokenReplay` (32-bit pack/unpack bijection, 510/511/512/1024 sentinels, replay == resolveLZ77)
//! - `Upigz.RingLinear` (parametric + 160 KiB & 192 KiB bounded linear rewind ring, multi-rewind, short chunks)
//! - `Upigz.BackwardPhi` (demand-driven backward Phi_k trace, 4 KiB checkpoints, modular overlap)
//! - `Upigz.StreamIntegrity` (IEEE 802.3 CRC-32 combine associativity, ISIZE mod 2^32 wrap, trailer & concat)

use crate::deflate::{
    crc32, decode_gzip_concat, wrap_gzip_member, write_dynamic_block, write_fixed_block,
    write_stored_block, BitWriter, DEFLATE_WINDOW,
};
use crate::{
    apply_opt_slice, init_window, resolve_lz77, resolve_sym, short_hist_fn, short_init_window,
    LZ77Symbol, WindowSym,
};

const MAX_LIT_RUN: u32 = 510;
const LIT_ONLY_TAG: u32 = 511;
const MAX_LIT_ONLY: u32 = 0x7F_FFFF;
const MIN_MATCH_LEN: usize = 3;
const MAX_MATCH_LEN: usize = 258;
const MIN_DIST: usize = 1;
const MAX_DIST: usize = 32768;

const REWIND_AT_160K: usize = DEFLATE_WINDOW + 49152; // 81920 u16 = 160 KiB
const REWIND_AT_192K: usize = DEFLATE_WINDOW + 65536; // 98304 u16 = 192 KiB
const LIN_OUT_MARGIN: usize = 258 + 64;

const CRC_POLY: u32 = 0xEDB8_8320;
const ISIZE_MOD: u64 = 1u64 << 32;

/// Deterministic xorshift64* PRNG local to Wave 2 verification.
pub struct W2Rng(pub u64);

impl W2Rng {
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
pub struct W2Report {
    // TokenReplay
    pub pack_roundtrip_cases: usize,
    pub pack_reject_cases: usize,
    pub pack_word_bijection_cases: usize,
    pub sentinel_cases: usize,
    pub replay_overlap_cases: usize,
    pub replay_stored_cases: usize,
    pub replay_invalid_dist_cases: usize,
    pub replay_truncation_cases: usize,
    pub replay_random_cases: usize,
    pub replay_spec_nat_cases: usize,
    // RingLinear
    pub ring_160k_cases: usize,
    pub ring_192k_cases: usize,
    pub ring_rewind_events: usize,
    pub ring_short_chunk_cases: usize,
    pub ring_invalid_dist_cases: usize,
    pub ring_small_fuzz_cases: usize,
    // BackwardPhi
    pub phi_full_checkpoint_cases: usize,
    pub phi_overlap_cases: usize,
    pub phi_stored_cases: usize,
    pub phi_short_history_cases: usize,
    pub phi_remap_strict_checks: usize,
    pub phi_random_cases: usize,
    // StreamIntegrity
    pub crc_combine_cases: usize,
    pub crc_assoc_cases: usize,
    pub crc_fold_cases: usize,
    pub isize_wrap_cases: usize,
    pub trailer_cases: usize,
    pub concat_valid_cases: usize,
    pub concat_garbage_rejected: usize,
    pub concat_trunc_rejected: usize,
    pub concat_corrupt_rejected: usize,
}

// =========================================================================
// 1. TokenReplay mirror (`lean/Upigz/TokenReplay.lean`)
// =========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenCmd {
    Match { lit_run: u32, len: usize, dist: usize },
    LitOnly { lit_run: u32 },
}

pub fn pack_cmd(cmd: TokenCmd) -> Option<u32> {
    match cmd {
        TokenCmd::Match { lit_run, len, dist } => {
            if lit_run <= MAX_LIT_RUN
                && (MIN_MATCH_LEN..=MAX_MATCH_LEN).contains(&len)
                && (MIN_DIST..=MAX_DIST).contains(&dist)
            {
                Some((lit_run << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32))
            } else {
                None
            }
        }
        TokenCmd::LitOnly { lit_run } => {
            if lit_run <= MAX_LIT_ONLY {
                Some((LIT_ONLY_TAG << 23) | lit_run)
            } else {
                None
            }
        }
    }
}

pub fn unpack_cmd(w: u32) -> TokenCmd {
    let tag = w >> 23;
    if tag == LIT_ONLY_TAG {
        TokenCmd::LitOnly {
            lit_run: w & MAX_LIT_ONLY,
        }
    } else {
        TokenCmd::Match {
            lit_run: tag,
            len: (((w >> 15) & 0xFF) as usize) + 3,
            dist: ((w & 0x7FFF) as usize) + 1,
        }
    }
}

pub fn flush_lits(mut lit_run: u32) -> (Vec<TokenCmd>, u32) {
    let mut cmds = Vec::new();
    while lit_run > MAX_LIT_RUN {
        let chunk = lit_run.min(MAX_LIT_ONLY);
        cmds.push(TokenCmd::LitOnly { lit_run: chunk });
        lit_run -= chunk;
    }
    (cmds, lit_run)
}

pub fn flush_all_lits(lit_run: u32) -> Vec<TokenCmd> {
    let (mut cmds, rem) = flush_lits(lit_run);
    if rem != 0 {
        cmds.push(TokenCmd::LitOnly { lit_run: rem });
    }
    cmds
}

pub fn encode_symbols(syms: &[LZ77Symbol]) -> (Vec<u8>, Vec<TokenCmd>) {
    let mut lits = Vec::new();
    let mut cmds = Vec::new();
    let mut pending: u32 = 0;
    for &s in syms {
        match s {
            LZ77Symbol::EndOfBlock => break,
            LZ77Symbol::Literal(b) => {
                lits.push(b);
                pending += 1;
            }
            LZ77Symbol::Reference { len, dist } => {
                let (mut flushed, rem) = flush_lits(pending);
                cmds.append(&mut flushed);
                cmds.push(TokenCmd::Match {
                    lit_run: rem,
                    len,
                    dist,
                });
                pending = 0;
            }
        }
    }
    cmds.extend(flush_all_lits(pending));
    (lits, cmds)
}

pub fn decode_cmds(lits: &[u8], cmds: &[TokenCmd]) -> Option<Vec<LZ77Symbol>> {
    let mut pos = 0usize;
    let mut syms = Vec::new();
    for &c in cmds {
        match c {
            TokenCmd::LitOnly { lit_run } => {
                let k = lit_run as usize;
                if lits.len() - pos < k {
                    return None;
                }
                for &b in &lits[pos..pos + k] {
                    syms.push(LZ77Symbol::Literal(b));
                }
                pos += k;
            }
            TokenCmd::Match { lit_run, len, dist } => {
                let k = lit_run as usize;
                if lits.len() - pos < k {
                    return None;
                }
                for &b in &lits[pos..pos + k] {
                    syms.push(LZ77Symbol::Literal(b));
                }
                pos += k;
                syms.push(LZ77Symbol::Reference { len, dist });
            }
        }
    }
    Some(syms)
}

pub fn replay_tokens(lits: &[u8], cmds: &[TokenCmd], initial: &[u8]) -> Option<Vec<u8>> {
    let mut acc = initial.to_vec();
    let mut pos = 0usize;
    for &c in cmds {
        match c {
            TokenCmd::LitOnly { lit_run } => {
                let k = lit_run as usize;
                if lits.len() - pos < k {
                    return None;
                }
                acc.extend_from_slice(&lits[pos..pos + k]);
                pos += k;
            }
            TokenCmd::Match { lit_run, len, dist } => {
                let k = lit_run as usize;
                if lits.len() - pos < k {
                    return None;
                }
                acc.extend_from_slice(&lits[pos..pos + k]);
                pos += k;
                if dist == 0 || dist > acc.len() {
                    return None;
                }
                let start = acc.len() - dist;
                let mut copied = Vec::with_capacity(len);
                for i in 0..len {
                    copied.push(acc[start + (i % dist)]);
                }
                acc.extend_from_slice(&copied);
            }
        }
    }
    Some(acc)
}

pub fn replay_tokens_sym(lits: &[WindowSym], cmds: &[TokenCmd], initial: &[WindowSym]) -> Option<Vec<WindowSym>> {
    let mut acc = initial.to_vec();
    let mut pos = 0usize;
    for &c in cmds {
        match c {
            TokenCmd::LitOnly { lit_run } => {
                let k = lit_run as usize;
                if lits.len() - pos < k {
                    return None;
                }
                acc.extend_from_slice(&lits[pos..pos + k]);
                pos += k;
            }
            TokenCmd::Match { lit_run, len, dist } => {
                let k = lit_run as usize;
                if lits.len() - pos < k {
                    return None;
                }
                acc.extend_from_slice(&lits[pos..pos + k]);
                pos += k;
                if dist == 0 || dist > acc.len() {
                    return None;
                }
                let start = acc.len() - dist;
                let mut copied = Vec::with_capacity(len);
                for i in 0..len {
                    copied.push(acc[start + (i % dist)]);
                }
                acc.extend_from_slice(&copied);
            }
        }
    }
    Some(acc)
}

fn total_lit_need(cmds: &[TokenCmd]) -> usize {
    cmds.iter()
        .map(|c| match *c {
            TokenCmd::LitOnly { lit_run } => lit_run as usize,
            TokenCmd::Match { lit_run, .. } => lit_run as usize,
        })
        .sum()
}

pub fn verify_token_replay(rng: &mut W2Rng, rep: &mut W2Report) {
    // 1. Pack / unpack boundary grid
    for &lr in &[0u32, 1, 255, 509, 510] {
        for &len in &[3usize, 4, 127, 257, 258] {
            for &dist in &[1usize, 2, 12, 256, 32767, 32768] {
                let cmd = TokenCmd::Match {
                    lit_run: lr,
                    len,
                    dist,
                };
                let w = pack_cmd(cmd).expect("valid matchCmd must pack");
                assert_eq!(unpack_cmd(w), cmd);
                rep.pack_roundtrip_cases += 1;
            }
        }
    }
    for &lr in &[
        0u32,
        1,
        510,
        511,
        512,
        1024,
        65535,
        MAX_LIT_ONLY - 1,
        MAX_LIT_ONLY,
    ] {
        let cmd = TokenCmd::LitOnly { lit_run: lr };
        let w = pack_cmd(cmd).expect("valid litOnly must pack");
        assert_eq!(unpack_cmd(w), cmd);
        rep.pack_roundtrip_cases += 1;
    }

    // Out-of-range rejection
    for bad in [
        TokenCmd::Match {
            lit_run: 511,
            len: 3,
            dist: 1,
        },
        TokenCmd::Match {
            lit_run: 0,
            len: 2,
            dist: 1,
        },
        TokenCmd::Match {
            lit_run: 0,
            len: 259,
            dist: 1,
        },
        TokenCmd::Match {
            lit_run: 0,
            len: 3,
            dist: 0,
        },
        TokenCmd::Match {
            lit_run: 0,
            len: 3,
            dist: 32769,
        },
        TokenCmd::LitOnly {
            lit_run: MAX_LIT_ONLY + 1,
        },
    ] {
        assert!(pack_cmd(bad).is_none());
        rep.pack_reject_cases += 1;
    }

    // Converse word bijection: pack_cmd(unpack_cmd(w)) == Some(w)
    for _ in 0..50_000 {
        let w = rng.u32();
        assert_eq!(pack_cmd(unpack_cmd(w)), Some(w));
        rep.pack_word_bijection_cases += 1;
    }
    for &edge in &[
        0u32,
        0x7FFF,
        0x8000,
        0x7F_FFFF,
        510 << 23,
        (510 << 23) | 0x7F_FFFF,
        511 << 23,
        (511 << 23) | 510,
        (511 << 23) | 511,
        (511 << 23) | 512,
        (511 << 23) | 1024,
        u32::MAX,
    ] {
        assert_eq!(pack_cmd(unpack_cmd(edge)), Some(edge));
        rep.pack_word_bijection_cases += 1;
    }

    // 2. Multi-sentinel flush_lits invariants (including 510/511/512/1024 & > MAX_LIT_ONLY)
    for &(n, expected_cmds, expected_rem) in &[
        (0u32, 0usize, 0u32),
        (1, 0, 1),
        (509, 0, 509),
        (510, 0, 510),
        (511, 1, 0),
        (512, 1, 0),
        (1024, 1, 0),
        (MAX_LIT_ONLY, 1, 0),
        (MAX_LIT_ONLY + 1, 1, 1),
        (MAX_LIT_ONLY + 510, 1, 510),
        (MAX_LIT_ONLY + 511, 2, 0),
        (2 * MAX_LIT_ONLY + 512, 3, 0),
    ] {
        let (cmds, rem) = flush_lits(n);
        assert_eq!(cmds.len(), expected_cmds, "flush_lits({n}) cmd count");
        assert_eq!(rem, expected_rem, "flush_lits({n}) rem");
        assert!(rem <= MAX_LIT_RUN);
        assert_eq!(total_lit_need(&cmds) + rem as usize, n as usize);
        for &c in &cmds {
            assert!(matches!(c, TokenCmd::LitOnly { .. }));
            assert!(pack_cmd(c).is_some());
        }
        rep.sentinel_cases += 1;
    }

    // 3. Overlapping copies dist=1..=12, len=258 (and intermediate lengths)
    let base: Vec<u8> = (0..64).map(|i| (i * 19 + 5) as u8).collect();
    for dist in 1..=12usize {
        for &len in &[3usize, dist.max(3), (dist + 1).max(3), 64, 257, 258] {
            let syms = vec![
                LZ77Symbol::Literal(0xA5),
                LZ77Symbol::Reference { len, dist },
                LZ77Symbol::Reference { len: 258, dist },
                LZ77Symbol::EndOfBlock,
                LZ77Symbol::Literal(0xFF), // after EOB: must be ignored
            ];
            let (lits, cmds) = encode_symbols(&syms);
            let want = resolve_lz77(&syms, &base);
            let got = replay_tokens(&lits, &cmds, &base);
            assert_eq!(got, want, "overlap dist={dist} len={len}");
            assert_eq!(
                decode_cmds(&lits, &cmds).and_then(|s| resolve_lz77(&s, &base)),
                want
            );
            for &c in &cmds {
                assert!(pack_cmd(c).is_some());
            }
            rep.replay_overlap_cases += 1;
        }
    }

    // 4. Stored-block-like long literal runs: 510, 511, 512, 1024, 65535
    for &run in &[510usize, 511, 512, 1024, 65535] {
        let mut syms: Vec<LZ77Symbol> = (0..run)
            .map(|i| LZ77Symbol::Literal((i * 31 + 3) as u8))
            .collect();
        syms.push(LZ77Symbol::Reference { len: 258, dist: 12 });
        syms.push(LZ77Symbol::Reference { len: 100, dist: 500 });
        let (lits, cmds) = encode_symbols(&syms);
        let want = resolve_lz77(&syms, &base);
        assert_eq!(replay_tokens(&lits, &cmds, &base), want);
        assert_eq!(
            decode_cmds(&lits, &cmds).and_then(|s| resolve_lz77(&s, &base)),
            want
        );
        // Check exact sentinel behavior right before the match
        if run == 510 {
            assert_eq!(cmds.len(), 2);
            assert_eq!(
                cmds[0],
                TokenCmd::Match {
                    lit_run: 510,
                    len: 258,
                    dist: 12
                }
            );
        } else {
            assert_eq!(cmds.len(), 3);
            assert_eq!(cmds[0], TokenCmd::LitOnly { lit_run: run as u32 });
            assert_eq!(
                cmds[1],
                TokenCmd::Match {
                    lit_run: 0,
                    len: 258,
                    dist: 12
                }
            );
        }
        rep.replay_stored_cases += 1;
    }

    // 5. Invalid distances: dist == 0 and dist > acc.len()
    for &(hist_len, dist) in &[(0usize, 0usize), (0, 1), (10, 0), (10, 11), (32, 100)] {
        let h: Vec<u8> = (0..hist_len).map(|i| i as u8).collect();
        let syms = vec![
            LZ77Symbol::Literal(1),
            LZ77Symbol::Literal(2),
            LZ77Symbol::Reference {
                len: 5,
                dist: dist + if dist > hist_len { 2 } else { 0 },
            },
        ];
        let (lits, cmds) = encode_symbols(&syms);
        let want = resolve_lz77(&syms, &h);
        assert!(want.is_none());
        assert_eq!(replay_tokens(&lits, &cmds, &h), None);
        assert_eq!(
            decode_cmds(&lits, &cmds).and_then(|s| resolve_lz77(&s, &h)),
            None
        );
        rep.replay_invalid_dist_cases += 1;
    }

    // 6. Short lits truncation
    for &trunc in &[1usize, 2, 3, 5, 10, 50] {
        let syms: Vec<LZ77Symbol> = (0..60)
            .map(|i| LZ77Symbol::Literal(i as u8))
            .chain(std::iter::once(LZ77Symbol::Reference { len: 10, dist: 3 }))
            .collect();
        let (lits, cmds) = encode_symbols(&syms);
        let short = &lits[..lits.len() - trunc];
        assert!(short.len() < total_lit_need(&cmds));
        assert_eq!(replay_tokens(short, &cmds, &base), None);
        assert_eq!(decode_cmds(short, &cmds), None);
        rep.replay_truncation_cases += 1;
    }

    // 7. Random streams + speculative replay naturality
    for _ in 0..500 {
        let hist_len = rng.range(48);
        let h: Vec<u8> = (0..hist_len).map(|_| rng.byte()).collect();
        let n_syms = rng.range(120);
        let mut syms = Vec::with_capacity(n_syms);
        for _ in 0..n_syms {
            let kind = rng.range(100);
            if kind < 3 {
                syms.push(LZ77Symbol::EndOfBlock);
            } else if kind < 60 {
                syms.push(LZ77Symbol::Literal(rng.byte()));
            } else {
                let dist = if rng.range(25) == 0 {
                    0
                } else {
                    1 + rng.range(32.max(hist_len + 4))
                };
                let len = MIN_MATCH_LEN + rng.range(MAX_MATCH_LEN - MIN_MATCH_LEN + 1);
                syms.push(LZ77Symbol::Reference { len, dist });
            }
        }
        let (lits, cmds) = encode_symbols(&syms);
        let want = resolve_lz77(&syms, &h);
        assert_eq!(replay_tokens(&lits, &cmds, &h), want);
        assert_eq!(
            decode_cmds(&lits, &cmds).and_then(|s| resolve_lz77(&s, &h)),
            want
        );
        rep.replay_random_cases += 1;

        // Speculative naturality check over WindowSym
        if hist_len > 0 {
            let win_syms = init_window(hist_len);
            let lit_syms: Vec<WindowSym> = lits.iter().copied().map(WindowSym::Byte).collect();
            let hist_opt: Vec<Option<u8>> = h.iter().copied().map(Some).collect();
            let got_sym = replay_tokens_sym(&lit_syms, &cmds, &win_syms);
            match (got_sym, want) {
                (None, None) => {}
                (Some(s), Some(b)) => {
                    assert_eq!(apply_opt_slice(&hist_opt, &s), Some(b));
                }
                _ => panic!("speculative replay naturality mismatch"),
            }
            rep.replay_spec_nat_cases += 1;
        }
    }
}

// =========================================================================
// 2. RingLinear mirror (`lean/Upigz/RingLinear.lean`)
// =========================================================================

pub struct RingLinear<T: Copy + Default> {
    buf: Vec<T>,
    cursor: usize,
    n: usize,
    rewind_at: usize,
    rewinds: usize,
}

impl<T: Copy + Default> RingLinear<T> {
    pub fn new(n: usize, rewind_at: usize, init: &[T]) -> Self {
        assert!(n <= rewind_at);
        assert_eq!(init.len(), n);
        let cap = rewind_at + LIN_OUT_MARGIN;
        let mut buf = vec![T::default(); cap];
        buf[..n].copy_from_slice(init);
        Self {
            buf,
            cursor: n,
            n,
            rewind_at,
            rewinds: 0,
        }
    }

    fn rewind_if_full(&mut self) {
        if self.cursor >= self.rewind_at {
            let cap_before = self.buf.len();
            self.buf.copy_within(self.cursor - self.n..self.cursor, 0);
            self.cursor = self.n;
            assert_eq!(self.buf.len(), cap_before);
            self.rewinds += 1;
        }
    }

    pub fn push_lit(&mut self, v: T) {
        self.rewind_if_full();
        self.buf[self.cursor] = v;
        self.cursor += 1;
    }

    pub fn push_stored(&mut self, src: &[T]) {
        if src.len() >= self.n {
            self.buf[..self.n].copy_from_slice(&src[src.len() - self.n..]);
            self.cursor = self.n;
            self.rewinds += 1;
        } else {
            if self.cursor + src.len() > self.rewind_at {
                self.buf.copy_within(self.cursor - self.n..self.cursor, 0);
                self.cursor = self.n;
                self.rewinds += 1;
            }
            self.buf[self.cursor..self.cursor + src.len()].copy_from_slice(src);
            self.cursor += src.len();
        }
    }

    pub fn push_match(&mut self, len: usize, dist: usize) -> bool {
        self.rewind_if_full();
        if dist == 0 || dist > self.n || dist > self.cursor {
            return false;
        }
        let start = self.cursor - dist;
        for i in 0..len {
            let v = self.buf[start + (i % dist)];
            self.buf[self.cursor + i] = v;
        }
        self.cursor += len;
        true
    }

    pub fn tail(&self) -> &[T] {
        &self.buf[self.cursor - self.n..self.cursor]
    }
}

impl Default for WindowSym {
    fn default() -> Self {
        WindowSym::Bot
    }
}

fn run_ring_sym(n: usize, rewind_at: usize, syms: &[LZ77Symbol], init: &[WindowSym]) -> Option<(Vec<WindowSym>, usize)> {
    let mut ring = RingLinear::new(n, rewind_at, init);
    for &s in syms {
        match s {
            LZ77Symbol::EndOfBlock => break,
            LZ77Symbol::Literal(b) => ring.push_lit(WindowSym::Byte(b)),
            LZ77Symbol::Reference { len, dist } => {
                if !ring.push_match(len, dist) {
                    return None;
                }
            }
        }
    }
    Some((ring.tail().to_vec(), ring.rewinds))
}

fn run_ring_byte(n: usize, rewind_at: usize, syms: &[LZ77Symbol], init: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut ring = RingLinear::new(n, rewind_at, init);
    for &s in syms {
        match s {
            LZ77Symbol::EndOfBlock => break,
            LZ77Symbol::Literal(b) => ring.push_lit(b),
            LZ77Symbol::Reference { len, dist } => {
                if !ring.push_match(len, dist) {
                    return None;
                }
            }
        }
    }
    Some((ring.tail().to_vec(), ring.rewinds))
}

pub fn verify_ring_linear(rng: &mut W2Rng, rep: &mut W2Report) {
    let n = DEFLATE_WINDOW;
    let init_s = init_window(n);
    let init_b: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();

    // 1. Multi-rewind stress tests at both 160 KiB and 192 KiB (emits > 300 KiB per stream!)
    for trial in 0..8 {
        let mut syms = Vec::with_capacity(4000);
        // Seed overlapping copies dist=1..=12 len=258
        for dist in 1..=12usize {
            syms.push(LZ77Symbol::Reference { len: 258, dist });
        }
        // Push past multiple rewinds with mixed literals, dist=32768, and overlaps
        let mut emitted = 12 * 258;
        while emitted < 280_000 + trial * 15_000 {
            let k = rng.range(10);
            if k < 4 {
                syms.push(LZ77Symbol::Literal(rng.byte()));
                emitted += 1;
            } else if k < 6 {
                let dist = 1 + rng.range(12);
                let len = 3 + rng.range(256);
                syms.push(LZ77Symbol::Reference { len, dist });
                emitted += len;
            } else if k == 6 {
                let len = 3 + rng.range(256);
                syms.push(LZ77Symbol::Reference { len, dist: n });
                emitted += len;
            } else {
                let dist = 1 + rng.range(n);
                let len = 3 + rng.range(256);
                syms.push(LZ77Symbol::Reference { len, dist });
                emitted += len;
            }
        }
        let want_s = resolve_sym(&syms, &init_s).unwrap();
        let want_s_tail = &want_s[want_s.len() - n..];
        let want_b = resolve_lz77(&syms, &init_b).unwrap();
        let want_b_tail = &want_b[want_b.len() - n..];

        let (got_160_s, rw160) = run_ring_sym(n, REWIND_AT_160K, &syms, &init_s).unwrap();
        let (got_192_s, rw192) = run_ring_sym(n, REWIND_AT_192K, &syms, &init_s).unwrap();
        assert_eq!(got_160_s.as_slice(), want_s_tail);
        assert_eq!(got_192_s.as_slice(), want_s_tail);
        assert!(rw160 >= 5, "expected multiple rewinds at 160K, got {rw160}");
        assert!(rw192 >= 4, "expected multiple rewinds at 192K, got {rw192}");

        let (got_160_b, _) = run_ring_byte(n, REWIND_AT_160K, &syms, &init_b).unwrap();
        let (got_192_b, _) = run_ring_byte(n, REWIND_AT_192K, &syms, &init_b).unwrap();
        assert_eq!(got_160_b.as_slice(), want_b_tail);
        assert_eq!(got_192_b.as_slice(), want_b_tail);

        rep.ring_160k_cases += 1;
        rep.ring_192k_cases += 1;
        rep.ring_rewind_events += rw160 + rw192;
    }

    // Stored block push_stored (both < 32 KiB across rewind boundary and >= 32 KiB!)
    for &(rewind_at, stored_sizes) in &[
        (REWIND_AT_160K, &[1000usize, 50_000, 12_000, 32_768, 70_000][..]),
        (REWIND_AT_192K, &[32_767usize, 65_535, 100, 40_000, 8_000][..]),
    ] {
        let mut ring = RingLinear::new(n, rewind_at, &init_b);
        let mut hist = init_b.clone();
        for &sz in stored_sizes {
            let block: Vec<u8> = (0..sz).map(|_| rng.byte()).collect();
            ring.push_stored(&block);
            hist.extend_from_slice(&block);
            assert_eq!(ring.tail(), &hist[hist.len() - n..]);
        }
        rep.ring_rewind_events += ring.rewinds;
    }

    // 2. Short chunks (< 32 KiB): 0, 1, 100, 4096, 32767 bytes
    for &target in &[0usize, 1, 100, 4096, 32767] {
        let mut syms = Vec::new();
        let mut emitted = 0usize;
        while emitted < target {
            if rng.bool() || emitted == 0 {
                syms.push(LZ77Symbol::Literal(rng.byte()));
                emitted += 1;
            } else {
                let len = (3 + rng.range(100)).min(target - emitted);
                if len == 0 {
                    break;
                }
                let dist = 1 + rng.range(n);
                syms.push(LZ77Symbol::Reference { len, dist });
                emitted += len;
            }
        }
        let want_s = resolve_sym(&syms, &init_s).unwrap();
        let want_tail = &want_s[want_s.len() - n..];
        let (got_160, rw160) = run_ring_sym(n, REWIND_AT_160K, &syms, &init_s).unwrap();
        let (got_192, rw192) = run_ring_sym(n, REWIND_AT_192K, &syms, &init_s).unwrap();
        assert_eq!(got_160.as_slice(), want_tail);
        assert_eq!(got_192.as_slice(), want_tail);
        assert_eq!(rw160, 0);
        assert_eq!(rw192, 0);
        rep.ring_short_chunk_cases += 1;
    }

    // 3. Invalid distances (dist = 0, dist = 32770 > 32768 + 1)
    for &dist in &[0usize, n + 2] {
        let syms = vec![LZ77Symbol::Literal(7), LZ77Symbol::Reference { len: 5, dist }];
        assert!(run_ring_sym(n, REWIND_AT_160K, &syms, &init_s).is_none());
        assert!(run_ring_sym(n, REWIND_AT_192K, &syms, &init_s).is_none());
        assert!(resolve_sym(&syms, &init_s).is_none());
        rep.ring_invalid_dist_cases += 1;
    }

    // 4. Dense small-window multi-rewind fuzzing (n=16, rewind_at=24)
    for _ in 0..200 {
        let sn = 16;
        let rew = 16 + rng.range(32);
        let sinit = init_window(sn);
        let mut syms = Vec::new();
        for _ in 0..100 {
            if rng.range(10) < 4 {
                syms.push(LZ77Symbol::Literal(rng.byte()));
            } else {
                let dist = if rng.range(40) == 0 {
                    0
                } else {
                    1 + rng.range(sn)
                };
                let len = 1 + rng.range(24);
                syms.push(LZ77Symbol::Reference { len, dist });
            }
        }
        let want = resolve_sym(&syms, &sinit).map(|o| o[o.len() - sn..].to_vec());
        let got = run_ring_sym(sn, rew, &syms, &sinit).map(|(t, rw)| {
            rep.ring_rewind_events += rw;
            t
        });
        assert_eq!(got, want);
        rep.ring_small_fuzz_cases += 1;
    }
}

// =========================================================================
// 3. BackwardPhi mirror (`lean/Upigz/BackwardPhi.lean`)
// =========================================================================

#[derive(Clone, Debug)]
pub enum OffsetCmdKind {
    Lits(Vec<u8>),
    Match { len: usize, dist: usize },
}

#[derive(Clone, Debug)]
pub struct OffsetCmd {
    pub out_start: usize,
    pub kind: OffsetCmdKind,
}

impl OffsetCmd {
    pub fn out_len(&self) -> usize {
        match &self.kind {
            OffsetCmdKind::Lits(bs) => bs.len(),
            OffsetCmdKind::Match { len, .. } => *len,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Checkpoint {
    pub cmd_idx: usize,
    pub out_pos: usize,
}

#[inline]
pub fn remap_match(match_start: usize, dist: usize, pos: usize) -> usize {
    match_start - dist + (pos - match_start) % dist
}

pub fn build_offset_cmds(init_len: usize, syms: &[LZ77Symbol]) -> (Vec<OffsetCmd>, usize) {
    let mut cmds = Vec::new();
    let mut cur = init_len;
    let mut pending: Vec<u8> = Vec::new();
    let flush = |cmds: &mut Vec<OffsetCmd>, cur: &mut usize, pending: &mut Vec<u8>| {
        if !pending.is_empty() {
            let bs = std::mem::take(pending);
            let l = bs.len();
            cmds.push(OffsetCmd {
                out_start: *cur,
                kind: OffsetCmdKind::Lits(bs),
            });
            *cur += l;
        }
    };
    for &s in syms {
        match s {
            LZ77Symbol::EndOfBlock => break,
            LZ77Symbol::Literal(b) => pending.push(b),
            LZ77Symbol::Reference { len, dist } => {
                flush(&mut cmds, &mut cur, &mut pending);
                cmds.push(OffsetCmd {
                    out_start: cur,
                    kind: OffsetCmdKind::Match { len, dist },
                });
                cur += len;
            }
        }
    }
    flush(&mut cmds, &mut cur, &mut pending);
    (cmds, cur)
}

pub fn build_checkpoints(init_len: usize, cmds: &[OffsetCmd], stride: usize) -> Vec<Checkpoint> {
    let mut cps = vec![Checkpoint {
        cmd_idx: 0,
        out_pos: init_len,
    }];
    let mut next_cp = init_len + stride;
    for (i, c) in cmds.iter().enumerate() {
        let end = c.out_start + c.out_len();
        if end >= next_cp {
            cps.push(Checkpoint {
                cmd_idx: i + 1,
                out_pos: end,
            });
            while next_cp <= end {
                next_cp += stride;
            }
        }
    }
    cps
}

/// Demand-driven backward `traceBack` using checkpoint jumps (`cps`).
/// Also checks `remap_match(match_start, dist, pos) < match_start <= pos` on every match hit.
pub fn trace_back_checkpointed(
    init: &[WindowSym],
    cmds: &[OffsetCmd],
    cps: &[Checkpoint],
    mut pos: usize,
    strict_checks: &mut usize,
) -> WindowSym {
    loop {
        if pos < init.len() {
            return init[pos];
        }
        // Binary search last checkpoint with out_pos <= pos
        let cp_i = cps.partition_point(|cp| cp.out_pos <= pos).saturating_sub(1);
        let mut idx = cps[cp_i].cmd_idx;
        while idx < cmds.len() && cmds[idx].out_start + cmds[idx].out_len() <= pos {
            idx += 1;
        }
        if idx >= cmds.len() {
            return WindowSym::Bot;
        }
        let c = &cmds[idx];
        assert!(c.out_start <= pos && pos < c.out_start + c.out_len());
        match &c.kind {
            OffsetCmdKind::Lits(bs) => {
                return WindowSym::Byte(bs[pos - c.out_start]);
            }
            OffsetCmdKind::Match { dist, .. } => {
                if *dist == 0 || *dist > c.out_start {
                    return WindowSym::Bot;
                }
                let next_pos = remap_match(c.out_start, *dist, pos);
                assert!(next_pos < c.out_start && next_pos < pos);
                *strict_checks += 1;
                pos = next_pos;
            }
        }
    }
}

/// Direct uncheckpointed `traceBack` (exact mirror of Lean `traceBackRev`).
pub fn trace_back_direct(init: &[WindowSym], cmds: &[OffsetCmd], mut pos: usize) -> WindowSym {
    for c in cmds.iter().rev() {
        if pos < c.out_start {
            continue;
        }
        if pos < c.out_start + c.out_len() {
            match &c.kind {
                OffsetCmdKind::Lits(bs) => return WindowSym::Byte(bs[pos - c.out_start]),
                OffsetCmdKind::Match { dist, .. } => {
                    if *dist == 0 || *dist > c.out_start {
                        return WindowSym::Bot;
                    }
                    pos = remap_match(c.out_start, *dist, pos);
                }
            }
        } else {
            return WindowSym::Bot;
        }
    }
    if pos < init.len() {
        init[pos]
    } else {
        WindowSym::Bot
    }
}

pub fn verify_backward_phi(rng: &mut W2Rng, rep: &mut W2Report) {
    let n = DEFLATE_WINDOW;
    let init_s = init_window(n);

    // 1. Full 32 KiB window with 4 KiB checkpoints across > 128 KiB output (32+ checkpoint pages)
    for _ in 0..4 {
        let mut syms = Vec::new();
        let mut emitted = 0usize;
        while emitted < 140_000 {
            let r = rng.range(100);
            if r < 40 {
                let run = 1 + rng.range(300);
                for _ in 0..run {
                    syms.push(LZ77Symbol::Literal(rng.byte()));
                }
                emitted += run;
            } else if r < 65 {
                let dist = 1 + rng.range(12);
                let len = 3 + rng.range(256);
                syms.push(LZ77Symbol::Reference { len, dist });
                emitted += len;
            } else {
                let dist = 1 + rng.range(n);
                let len = 3 + rng.range(256);
                syms.push(LZ77Symbol::Reference { len, dist });
                emitted += len;
            }
        }
        let want = resolve_sym(&syms, &init_s).unwrap();
        let (cmds, total_end) = build_offset_cmds(n, &syms);
        assert_eq!(total_end, want.len());
        let cps = build_checkpoints(n, &cmds, 4096);
        assert!(cps.len() >= 30);
        // Verify every single slot of final 32 KiB Phi_k!
        for j in 0..n {
            let pos = want.len() - n + j;
            let got_cp = trace_back_checkpointed(&init_s, &cmds, &cps, pos, &mut rep.phi_remap_strict_checks);
            assert_eq!(got_cp, want[pos], "4 KiB checkpoint Phi mismatch at slot {j}");
        }
        // Spot-check direct traceBack on 128 slots across chunk
        for j in 0..128 {
            let pos = n + (j * (want.len() - n)) / 128;
            assert_eq!(trace_back_direct(&init_s, &cmds, pos), want[pos]);
        }
        rep.phi_full_checkpoint_cases += 1;
    }

    // 2. Overlapping copies dist=1..=12, len=258 crossing 4 KiB checkpoint boundaries
    for dist in 1..=12usize {
        let mut syms: Vec<LZ77Symbol> = (0..4090).map(|i| LZ77Symbol::Literal(i as u8)).collect();
        syms.push(LZ77Symbol::Reference { len: 258, dist });
        syms.push(LZ77Symbol::Reference { len: 258, dist });
        let want = resolve_sym(&syms, &init_s).unwrap();
        let (cmds, _) = build_offset_cmds(n, &syms);
        let cps = build_checkpoints(n, &cmds, 4096);
        for pos in n + 4080..want.len() {
            let got = trace_back_checkpointed(&init_s, &cmds, &cps, pos, &mut rep.phi_remap_strict_checks);
            assert_eq!(got, want[pos]);
        }
        rep.phi_overlap_cases += 1;
    }

    // 3. Stored-block literal run crossing multiple 4 KiB checkpoints
    for &run in &[4096usize, 8193, 35_000] {
        let mut syms: Vec<LZ77Symbol> = (0..run).map(|i| LZ77Symbol::Literal((i * 13) as u8)).collect();
        syms.push(LZ77Symbol::Reference { len: 258, dist: 12 });
        let want = resolve_sym(&syms, &init_s).unwrap();
        let (cmds, _) = build_offset_cmds(n, &syms);
        let cps = build_checkpoints(n, &cmds, 4096);
        for j in (0..n).step_by(64) {
            let pos = want.len() - n + j;
            assert_eq!(
                trace_back_checkpointed(&init_s, &cmds, &cps, pos, &mut rep.phi_remap_strict_checks),
                want[pos]
            );
        }
        rep.phi_stored_cases += 1;
    }

    // 4. Short history (Bot-padded) with 4 KiB checkpoints
    for &k in &[0usize, 1, 100, 1000, 32767] {
        let init_short = short_init_window(n, k);
        let mut syms: Vec<LZ77Symbol> = (0..5000).map(|i| LZ77Symbol::Literal((i * 7) as u8)).collect();
        // Reference into both Bot region (if k < 32768) and live region
        syms.push(LZ77Symbol::Reference { len: 120, dist: 5000 });
        syms.push(LZ77Symbol::Reference { len: 200, dist: 100 });
        syms.push(LZ77Symbol::Reference { len: 150, dist: 32768 });
        let want = resolve_sym(&syms, &init_short).unwrap();
        let (cmds, _) = build_offset_cmds(n, &syms);
        let cps = build_checkpoints(n, &cmds, 4096);
        for j in 0..n {
            let pos = want.len() - n + j;
            assert_eq!(
                trace_back_checkpointed(&init_short, &cmds, &cps, pos, &mut rep.phi_remap_strict_checks),
                want[pos]
            );
        }
        // Check short_hist_fn consistency on bytes emitted beyond short window
        let w: Vec<u8> = (0..k).map(|i| (i * 23 + 1) as u8).collect();
        let h = short_hist_fn(n, &w);
        if k > 0 {
            // Only positions that don't reference Bot evaluate to Some
            let res_byte = apply_opt_slice(&h, &want[n..]);
            let want_byte = resolve_lz77(&syms, &w).map(|v| v[k..].to_vec());
            assert_eq!(res_byte, want_byte);
        }
        rep.phi_short_history_cases += 1;
    }

    // 5. Random small-window exhaustive tests across all positions & checkpoint strides
    for _ in 0..300 {
        let sn = 32;
        let sinit = init_window(sn);
        let mut syms = Vec::new();
        for _ in 0..60 {
            if rng.range(10) < 5 {
                syms.push(LZ77Symbol::Literal(rng.byte()));
            } else {
                let dist = 1 + rng.range(sn);
                let len = 1 + rng.range(20);
                syms.push(LZ77Symbol::Reference { len, dist });
            }
        }
        let want = resolve_sym(&syms, &sinit).unwrap();
        let (cmds, _) = build_offset_cmds(sn, &syms);
        let stride = 1 + rng.range(32);
        let cps = build_checkpoints(sn, &cmds, stride);
        for pos in 0..want.len() {
            assert_eq!(trace_back_direct(&sinit, &cmds, pos), want[pos]);
            assert_eq!(
                trace_back_checkpointed(&sinit, &cmds, &cps, pos, &mut rep.phi_remap_strict_checks),
                want[pos]
            );
        }
        rep.phi_random_cases += 1;
    }
}

// =========================================================================
// 4. StreamIntegrity mirror (`lean/Upigz/StreamIntegrity.lean`)
// =========================================================================

#[inline]
fn crc_bit_step(mut c: u32) -> u32 {
    if (c & 1) != 0 {
        c = (c >> 1) ^ CRC_POLY;
    } else {
        c >>= 1;
    }
    c
}

fn crc_zero_byte(mut c: u32) -> u32 {
    for _ in 0..8 {
        c = crc_bit_step(c);
    }
    c
}

/// Direct linear-operator `crcZero` matching Lean `Upigz.StreamIntegrity.crcZero`.
pub fn crc_zero_direct(n: usize, mut c: u32) -> u32 {
    for _ in 0..n {
        c = crc_zero_byte(c);
    }
    c
}

/// Fast O(log n) GF(2) matrix squaring matching zlib's `crc32_combine`.
fn gf2_mat_vec(mat: &[u32; 32], mut vec: u32) -> u32 {
    let mut sum = 0u32;
    let mut i = 0;
    while vec != 0 {
        if (vec & 1) != 0 {
            sum ^= mat[i];
        }
        vec >>= 1;
        i += 1;
    }
    sum
}

fn gf2_mat_sq(sq: &mut [u32; 32], mat: &[u32; 32]) {
    for n in 0..32 {
        sq[n] = gf2_mat_vec(mat, mat[n]);
    }
}

pub fn crc_combine_fast(mut crc1: u32, crc2: u32, mut len2: u64) -> u32 {
    if len2 == 0 {
        return crc1 ^ crc2;
    }
    let mut odd = [0u32; 32];
    let mut even = [0u32; 32];
    odd[0] = CRC_POLY;
    let mut row = 1u32;
    for slot in odd.iter_mut().skip(1) {
        *slot = row;
        row <<= 1;
    }
    gf2_mat_sq(&mut even, &odd);
    gf2_mat_sq(&mut odd, &even);
    loop {
        gf2_mat_sq(&mut even, &odd);
        if (len2 & 1) != 0 {
            crc1 = gf2_mat_vec(&even, crc1);
        }
        len2 >>= 1;
        if len2 == 0 {
            break;
        }
        gf2_mat_sq(&mut odd, &even);
        if (len2 & 1) != 0 {
            crc1 = gf2_mat_vec(&odd, crc1);
        }
        len2 >>= 1;
        if len2 == 0 {
            break;
        }
    }
    crc1 ^ crc2
}

pub fn encode_trailer(crc: u32, isize: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&crc.to_le_bytes());
    out[4..].copy_from_slice(&isize.to_le_bytes());
    out
}

pub fn parse_trailer(bs: &[u8]) -> Option<(u32, u32)> {
    if bs.len() != 8 {
        return None;
    }
    let c = u32::from_le_bytes([bs[0], bs[1], bs[2], bs[3]]);
    let s = u32::from_le_bytes([bs[4], bs[5], bs[6], bs[7]]);
    Some((c, s))
}

fn make_member(payload: &[u8], kind: usize) -> Vec<u8> {
    let mut bw = BitWriter::default();
    match kind % 3 {
        0 => write_stored_block(&mut bw, true, payload),
        1 => {
            let syms: Vec<LZ77Symbol> = payload.iter().copied().map(LZ77Symbol::Literal).collect();
            write_fixed_block(&mut bw, true, &syms);
        }
        _ => {
            let syms: Vec<LZ77Symbol> = payload.iter().copied().map(LZ77Symbol::Literal).collect();
            write_dynamic_block(&mut bw, true, &syms);
        }
    }
    let raw = bw.finish();
    wrap_gzip_member(&raw, payload)
}

pub fn verify_stream_integrity(rng: &mut W2Rng, rep: &mut W2Report) {
    // 1. Standard IEEE 802.3 check vector
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(&[]), 0);

    // 2. Direct Lean operator crc_zero_direct vs fast matrix squaring vs crc32(A ++ B)
    for _ in 0..400 {
        let len_a = rng.range(128);
        let len_b = rng.range(128);
        let a: Vec<u8> = (0..len_a).map(|_| rng.byte()).collect();
        let b: Vec<u8> = (0..len_b).map(|_| rng.byte()).collect();
        let mut ab = a.clone();
        ab.extend_from_slice(&b);
        let ca = crc32(&a);
        let cb = crc32(&b);
        let want = crc32(&ab);
        assert_eq!(crc_zero_direct(b.len(), ca) ^ cb, want);
        assert_eq!(crc_combine_fast(ca, cb, b.len() as u64), want);
        rep.crc_combine_cases += 1;
    }

    // 3. Associativity of crc_combine across random triples (incl. huge lengths > 2^32)
    for _ in 0..500 {
        let ca = rng.u32();
        let cb = rng.u32();
        let cc = rng.u32();
        let lb = rng.next_u64() & 0x0003_FFFF_FFFF;
        let lc = rng.next_u64() & 0x0003_FFFF_FFFF;
        let lhs = crc_combine_fast(crc_combine_fast(ca, cb, lb), cc, lc);
        let rhs = crc_combine_fast(ca, crc_combine_fast(cb, cc, lc), lb + lc);
        assert_eq!(lhs, rhs);
        rep.crc_assoc_cases += 1;
    }

    // 4. Multi-chunk fold (1..=32 chunks including empty chunks)
    for n_chunks in 0..=32usize {
        let mut chunks = Vec::with_capacity(n_chunks);
        let mut flat = Vec::new();
        for i in 0..n_chunks {
            let l = if i % 5 == 0 { 0 } else { rng.range(200) };
            let c: Vec<u8> = (0..l).map(|_| rng.byte()).collect();
            flat.extend_from_slice(&c);
            chunks.push(c);
        }
        let folded = chunks.iter().fold(0u32, |acc, c| {
            crc_combine_fast(acc, crc32(c), c.len() as u64)
        });
        assert_eq!(folded, crc32(&flat));
        rep.crc_fold_cases += 1;
    }

    // 5. ISIZE mod 2^32 additivity and wraparound past 2^32
    for &(a, b, c) in &[
        (ISIZE_MOD - 5, 12u64, 0u64),
        (ISIZE_MOD - 1, 1, 0),
        (ISIZE_MOD, 17, 0),
        (3 * ISIZE_MOD + 100, 2 * ISIZE_MOD + 50, ISIZE_MOD - 150),
        (u32::MAX as u64, 1, 42),
        (u32::MAX as u64, u32::MAX as u64, 2),
    ] {
        let expected = ((a + b + c) % ISIZE_MOD) as u32;
        let is_ab = ((a % ISIZE_MOD) + (b % ISIZE_MOD)) % ISIZE_MOD;
        let is_abc = (is_ab + (c % ISIZE_MOD)) % ISIZE_MOD;
        let is_bc = ((b % ISIZE_MOD) + (c % ISIZE_MOD)) % ISIZE_MOD;
        let is_abc_r = ((a % ISIZE_MOD) + is_bc) % ISIZE_MOD;
        assert_eq!(is_abc as u32, expected);
        assert_eq!(is_abc_r as u32, expected);
        assert_eq!((a as u32).wrapping_add(b as u32).wrapping_add(c as u32), expected);
        rep.isize_wrap_cases += 1;
    }

    // 6. Exact 8-byte LE trailer round-trip + short/long rejection
    for _ in 0..200 {
        let c = rng.u32();
        let s = rng.u32();
        let enc = encode_trailer(c, s);
        assert_eq!(parse_trailer(&enc), Some((c, s)));
        for short_len in 0..8 {
            assert_eq!(parse_trailer(&enc[..short_len]), None);
        }
        let mut long = enc.to_vec();
        long.push(0);
        assert_eq!(parse_trailer(&long), None);
        rep.trailer_cases += 1;
    }

    // 7. Multi-member gzip concatenation exactness (incl. 2-byte leading member "[\n")
    let member_sets: Vec<Vec<Vec<u8>>> = vec![
        vec![b"[\n".to_vec(), b"{\"a\":1}\n".to_vec(), b"]\n".to_vec()],
        vec![b"".to_vec(), b"[\n".to_vec(), b"hello world".to_vec()],
        vec![b"stored".to_vec(), b"fixed".to_vec(), b"dynamic".to_vec(), b"!".to_vec()],
    ];
    for payloads in member_sets {
        let mut stream = Vec::new();
        let mut want = Vec::new();
        let mut want_crc = 0u32;
        let mut want_isize = 0u32;
        let mut member_ends = Vec::new();
        for (i, p) in payloads.iter().enumerate() {
            let m = make_member(p, i);
            stream.extend_from_slice(&m);
            member_ends.push(stream.len());
            want.extend_from_slice(p);
            want_crc = crc_combine_fast(want_crc, crc32(p), p.len() as u64);
            want_isize = want_isize.wrapping_add(p.len() as u32);
        }
        let (got, count) = decode_gzip_concat(&stream).expect("valid multi-member must decode");
        assert_eq!(got, want);
        assert_eq!(count, payloads.len());
        assert_eq!(want_crc, crc32(&want));
        assert_eq!(want_isize, (want.len() as u64 % ISIZE_MOD) as u32);
        rep.concat_valid_cases += 1;

        // Trailing garbage MUST be rejected
        for garbage in [&[0u8][..], b"junk", &[0x1F, 0x8B], &[0xFF, 0xFE, 0xFD]] {
            let mut bad = stream.clone();
            bad.extend_from_slice(garbage);
            assert!(
                decode_gzip_concat(&bad).is_none(),
                "trailing garbage {garbage:?} must be rejected"
            );
            rep.concat_garbage_rejected += 1;
        }

        // Exact member boundaries MUST succeed; every non-boundary truncation MUST be rejected
        for t in 1..stream.len() {
            if member_ends.contains(&t) {
                assert!(
                    decode_gzip_concat(&stream[..t]).is_some(),
                    "exact member boundary {t}/{} must succeed",
                    stream.len()
                );
            } else {
                assert!(
                    decode_gzip_concat(&stream[..t]).is_none(),
                    "truncation at {t}/{} must be rejected",
                    stream.len()
                );
                rep.concat_trunc_rejected += 1;
            }
        }

        // 1-bit flip in CRC-32 and ISIZE trailer bytes MUST be rejected
        for flip_from_end in 1..=8 {
            let mut bad = stream.clone();
            let idx = bad.len() - flip_from_end;
            bad[idx] ^= 0x01;
            assert!(
                decode_gzip_concat(&bad).is_none(),
                "corrupted trailer byte -{flip_from_end} must be rejected"
            );
            rep.concat_corrupt_rejected += 1;
        }
    }
}

pub fn run_all_w2() -> W2Report {
    let mut rng = W2Rng(0xCAFE_BABE_1234_5678);
    let mut rep = W2Report::default();
    verify_token_replay(&mut rng, &mut rep);
    verify_ring_linear(&mut rng, &mut rep);
    verify_backward_phi(&mut rng, &mut rep);
    verify_stream_integrity(&mut rng, &mut rep);
    rep
}
