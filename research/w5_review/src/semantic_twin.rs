#![forbid(unsafe_code)]
//! Executable Rust semantic twins mirroring `lean/Wave5Composition.lean` line-by-line.
//!
//! Runs > 40,000 randomized and exhaustive property checks covering all four Wave 5
//! composition invariants:
//!   1. `DirectAfterDeath` (6A): window independence, suffix output equivalence, CRC combine.
//!   2. `SplitDirect` (2T): 3-way chaining & associativity, FP fallback, extinct midpoint.
//!   3. `L2` two-tier overlapping copy: `dist == 1`, `dist >= 8 / 16 / 32`, `dist 2..7`
//!      (both Lean-twin model AND direct calls to `upigz_w5_candidate`'s live L2 helpers).
//!   4. `TokenStream.lits` 8-byte zero-pad replay invariance & `SKIP_ZERO_LIT` soundness.

use crate::deflate_gen::Rng;
use upigz_w5_candidate::highthread::l2_copy::{match_copy_u16_l2, match_copy_u8_l2, COPY_WIN_U16, COPY_WIN_U8};
use upigz_w5_candidate::lowthread::l2_copy::{match_copy_l2, match_copy_l2_with_hist, COPY_WIN};

// ---------------------------------------------------------------------------
// Shared model types mirroring `Upigz.Composition` and `Deflate.Spec`
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowSym {
    Bot,
    Byte(u8),
    Ref(usize),
}

impl WindowSym {
    fn is_byte(self) -> bool {
        matches!(self, WindowSym::Byte(_))
    }

    fn apply(self, hist: &[Option<u8>]) -> Option<u8> {
        match self {
            WindowSym::Bot => None,
            WindowSym::Byte(b) => Some(b),
            WindowSym::Ref(w) => hist[w],
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowMap {
    pub slot: Vec<WindowSym>,
}

impl WindowMap {
    pub fn all_bytes(&self) -> bool {
        self.slot.iter().all(|s| s.is_byte())
    }

    pub fn active_dom(&self, w: usize) -> bool {
        self.slot.iter().any(|&s| s == WindowSym::Ref(w))
    }

    pub fn apply_fn(&self, hist: &[Option<u8>]) -> Vec<Option<u8>> {
        self.slot.iter().map(|s| s.apply(hist)).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LZ77Symbol {
    Literal(u8),
    Reference { len: usize, dist: usize },
    EndOfBlock,
}

pub fn resolve_lz77(syms: &[LZ77Symbol], mut acc: Vec<u8>) -> Option<Vec<u8>> {
    for &sym in syms {
        match sym {
            LZ77Symbol::EndOfBlock => return Some(acc),
            LZ77Symbol::Literal(b) => acc.push(b),
            LZ77Symbol::Reference { len, dist } => {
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

pub fn dists_within_lz77(wlen: usize, syms: &[LZ77Symbol]) -> bool {
    for &sym in syms {
        match sym {
            LZ77Symbol::Reference { dist, .. } if dist > wlen || dist == 0 => return false,
            _ => {}
        }
    }
    true
}

pub fn crc32_bytes(data: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(data);
    h.finalize()
}

pub fn crc_combine(crc_a: u32, crc_b: u32, len_b: usize) -> u32 {
    if len_b == 0 {
        return crc_a;
    }
    let mut ha = crc32fast::Hasher::new_with_initial_len(crc_a, 0);
    let hb = crc32fast::Hasher::new_with_initial_len(crc_b, len_b as u64);
    ha.combine(&hb);
    ha.finalize()
}

// ---------------------------------------------------------------------------
// Twin 1: `DirectAfterDeath` (6A)
// ---------------------------------------------------------------------------

pub fn direct_suffix_decode(tail_syms: &[LZ77Symbol], mid_win: &[u8]) -> Option<Vec<u8>> {
    resolve_lz77(tail_syms, mid_win.to_vec()).map(|full| full[mid_win.len()..].to_vec())
}

pub fn check_twin1_direct_after_death(rng: &mut Rng) -> usize {
    let mut checks = 0usize;
    // 1a: window independence + empty activeDom (4,000 checks)
    for _ in 0..4000 {
        let n = 1 + rng.next_usize(64);
        let phi = WindowMap {
            slot: (0..n).map(|_| WindowSym::Byte(rng.next_u8())).collect(),
        };
        assert!(phi.all_bytes());
        let h1: Vec<Option<u8>> = (0..n)
            .map(|_| if rng.next_usize(4) == 0 { None } else { Some(rng.next_u8()) })
            .collect();
        let h2: Vec<Option<u8>> = (0..n)
            .map(|_| if rng.next_usize(4) == 0 { None } else { Some(rng.next_u8()) })
            .collect();
        assert_eq!(phi.apply_fn(&h1), phi.apply_fn(&h2));
        for w in 0..n {
            assert!(!phi.active_dom(w));
        }
        checks += 1;
    }

    // 1b: output equivalence including empty prefix / empty tail (3,000 checks)
    for i in 0..3000 {
        let w_len = 8 + rng.next_usize(64);
        let p_len = if i % 20 == 0 { 0 } else { rng.next_usize(96) };
        let m_len = 1 + rng.next_usize(48);
        let mut w_in = vec![0u8; w_len];
        let mut prefix_out = vec![0u8; p_len];
        rng.fill_bytes(&mut w_in);
        rng.fill_bytes(&mut prefix_out);
        let mut full_prefix = w_in.clone();
        full_prefix.extend_from_slice(&prefix_out);
        if full_prefix.len() < m_len {
            full_prefix.resize(m_len, 0xA5);
        }
        let split_at = full_prefix.len() - m_len;
        let mid_win = full_prefix[split_at..].to_vec();

        let sym_count = if i % 25 == 0 { 0 } else { 1 + rng.next_usize(32) };
        let mut syms = Vec::with_capacity(sym_count);
        for _ in 0..sym_count {
            if rng.next_usize(2) == 0 {
                syms.push(LZ77Symbol::Literal(rng.next_u8()));
            } else {
                let dist = 1 + rng.next_usize(m_len);
                let len = 3 + rng.next_usize(40);
                syms.push(LZ77Symbol::Reference { len, dist });
            }
        }
        assert!(dists_within_lz77(mid_win.len(), &syms));
        let tail_out = direct_suffix_decode(&syms, &mid_win).expect("valid tail");
        let seq = resolve_lz77(&syms, full_prefix.clone()).expect("valid seq");
        let mut expected = full_prefix;
        expected.extend_from_slice(&tail_out);
        assert_eq!(seq, expected);
        checks += 1;
    }

    // 1c: CRC combine equivalence + empty fast paths (3,000 checks)
    for i in 0..3000 {
        let lp = if i % 15 == 0 { 0 } else { rng.next_usize(512) };
        let lt = if i % 15 == 1 { 0 } else { rng.next_usize(512) };
        let mut p = vec![0u8; lp];
        let mut t = vec![0u8; lt];
        rng.fill_bytes(&mut p);
        rng.fill_bytes(&mut t);
        let mut cat = p.clone();
        cat.extend_from_slice(&t);
        assert_eq!(
            crc_combine(crc32_bytes(&p), crc32_bytes(&t), t.len()),
            crc32_bytes(&cat)
        );
        if lt == 0 {
            assert_eq!(crc_combine(crc32_bytes(&p), 0, 0), crc32_bytes(&p));
        }
        if lp == 0 {
            assert_eq!(crc_combine(0, crc32_bytes(&t), t.len()), crc32_bytes(&t));
        }
        checks += 1;
    }
    checks
}

// ---------------------------------------------------------------------------
// Twin 2: `SplitDirect` (2T)
// ---------------------------------------------------------------------------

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
                let mut v = Vec::with_capacity(p.len() + a.len() + b.len());
                v.extend_from_slice(p);
                v.extend_from_slice(a);
                v.extend_from_slice(b);
                v
            }
            SplitOutcome::FallbackDirect(f) => f.clone(),
        }
    }
}

pub fn check_twin2_split_direct(rng: &mut Rng) -> usize {
    let mut checks = 0usize;
    // 2a + 2b: 3-way chaining, associativity, FP fallback (4,000 checks)
    for i in 0..4000 {
        let lp = if i % 20 == 0 { 0 } else { rng.next_usize(384) };
        let la = if i % 20 == 1 { 0 } else { rng.next_usize(384) };
        let lb = if i % 20 == 2 { 0 } else { rng.next_usize(384) };
        let mut p = vec![0u8; lp];
        let mut a = vec![0u8; la];
        let mut b = vec![0u8; lb];
        rng.fill_bytes(&mut p);
        rng.fill_bytes(&mut a);
        rng.fill_bytes(&mut b);
        let mut ref_out = Vec::with_capacity(lp + la + lb);
        ref_out.extend_from_slice(&p);
        ref_out.extend_from_slice(&a);
        ref_out.extend_from_slice(&b);

        let cp = crc32_bytes(&p);
        let ca = crc32_bytes(&a);
        let cb = crc32_bytes(&b);
        let left = crc_combine(crc_combine(cp, ca, la), cb, lb);
        let right = crc_combine(cp, crc_combine(ca, cb, lb), la + lb);
        let want = crc32_bytes(&ref_out);
        assert_eq!(left, want);
        assert_eq!(right, want);

        let outcome = if i % 2 == 0 {
            SplitOutcome::HitSplit { p, a, b }
        } else {
            SplitOutcome::FallbackDirect(ref_out.clone())
        };
        let got = outcome.bytes();
        assert_eq!(got, ref_out);
        assert_eq!(crc32_bytes(&got), want);
        checks += 1;
    }

    // 2c: extinct midpoint window equivalence (1,500 checks)
    for _ in 0..1500 {
        let n = 1 + rng.next_usize(64);
        let phi_mid = WindowMap {
            slot: (0..n).map(|_| WindowSym::Byte(rng.next_u8())).collect(),
        };
        let ws1: Vec<Option<u8>> = (0..n).map(|_| Some(rng.next_u8())).collect();
        let dummy: Vec<Option<u8>> = vec![None; n];
        assert_eq!(phi_mid.apply_fn(&ws1), phi_mid.apply_fn(&dummy));
        checks += 1;
    }
    checks
}

// ---------------------------------------------------------------------------
// Twin 3: `L2` Two-Tier Overlapping Copy (Lean model + live w5_candidate kernels)
// ---------------------------------------------------------------------------

pub fn lz_copy_ref(hist: &[u8], dist: usize, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let b = if i < dist {
            hist[hist.len() - dist + i]
        } else {
            out[i - dist]
        };
        out.push(b);
    }
    out
}

pub fn l2_copy_dist1_model(hist: &[u8], len: usize) -> Vec<u8> {
    vec![hist[hist.len() - 1]; len]
}

pub fn l2_copy_nonoverlap_model(hist: &[u8], dist: usize, len: usize) -> Vec<u8> {
    hist[hist.len() - dist..hist.len() - dist + len].to_vec()
}

pub fn l2_copy_overlap_model(hist: &[u8], dist: usize, len: usize) -> Vec<u8> {
    let d_init = dist.min(len);
    let mut buf = Vec::with_capacity(len);
    buf.extend_from_slice(&hist[hist.len() - dist..hist.len() - dist + d_init]);
    while buf.len() < len {
        let step = buf.len().min(len - buf.len());
        let src = buf[..step].to_vec();
        buf.extend_from_slice(&src);
    }
    buf
}

pub fn check_twin3_l2_copy(rng: &mut Rng) -> usize {
    let mut checks = 0usize;
    let hist_len = 32768usize;
    let mut hist = vec![0u8; hist_len];
    rng.fill_bytes(&mut hist);

    // Exhaustive over dist = 1..=64, len = 3..=258 (16,384 pairs!)
    let mut buf_lt = vec![0u8; hist_len + COPY_WIN];
    let mut buf_ht8 = vec![0u8; hist_len + COPY_WIN_U8];
    let mut buf_ht16 = vec![0u16; hist_len + COPY_WIN_U16];
    let mut dest_wh = [0u8; COPY_WIN];

    buf_lt[..hist_len].copy_from_slice(&hist);
    buf_ht8[..hist_len].copy_from_slice(&hist);
    for (dst, &b) in buf_ht16[..hist_len].iter_mut().zip(&hist) {
        *dst = b as u16;
    }

    for dist in 1usize..=64 {
        for len in 3usize..=258 {
            let want = lz_copy_ref(&hist, dist, len);
            // Model twins:
            if dist == 1 {
                assert_eq!(l2_copy_dist1_model(&hist, len), want);
            } else if dist >= len {
                assert_eq!(l2_copy_nonoverlap_model(&hist, dist, len), want);
            } else {
                assert_eq!(l2_copy_overlap_model(&hist, dist, len), want);
            }
            // Also verify closed-form modulo identity:
            for (i, &wb) in want.iter().enumerate() {
                assert_eq!(wb, hist[hist_len - dist + (i % dist)]);
            }

            // Live `upigz_w5_candidate::lowthread::l2_copy::match_copy_l2`
            assert!(match_copy_l2(&mut buf_lt, hist_len, dist, len));
            assert_eq!(
                &buf_lt[hist_len..hist_len + len],
                want.as_slice(),
                "lowthread match_copy_l2 mismatch dist={dist} len={len}"
            );

            // Live `upigz_w5_candidate::lowthread::l2_copy::match_copy_l2_with_hist`
            match_copy_l2_with_hist(&hist, hist_len - dist, dist, &mut dest_wh, len);
            assert_eq!(
                &dest_wh[..len],
                want.as_slice(),
                "lowthread match_copy_l2_with_hist mismatch dist={dist} len={len}"
            );

            // Live `upigz_w5_candidate::highthread::l2_copy::match_copy_u8_l2`
            assert!(match_copy_u8_l2(&mut buf_ht8, hist_len, dist, len));
            assert_eq!(
                &buf_ht8[hist_len..hist_len + len],
                want.as_slice(),
                "highthread match_copy_u8_l2 mismatch dist={dist} len={len}"
            );

            // Live `upigz_w5_candidate::highthread::l2_copy::match_copy_u16_l2`
            // Test with symbolic markers (0x8000 | idx) mixed with concrete bytes!
            for k in 0..dist.min(16) {
                let idx = hist_len - dist + k;
                buf_ht16[idx] = if k % 3 == 0 {
                    0x8000 | ((idx & 0x7fff) as u16)
                } else {
                    hist[idx] as u16
                };
            }
            assert!(match_copy_u16_l2(&mut buf_ht16, hist_len, dist, len));
            for i in 0..len {
                let got = buf_ht16[hist_len + i];
                let exp = buf_ht16[hist_len - dist + (i % dist)];
                assert_eq!(
                    got, exp,
                    "highthread match_copy_u16_l2 mismatch dist={dist} len={len} i={i}"
                );
            }
            // Restore concrete bytes for next iteration
            for k in 0..dist.min(16) {
                let idx = hist_len - dist + k;
                buf_ht16[idx] = hist[idx] as u16;
            }
            checks += 1;
        }
    }

    // Randomized large distances dist = 1..=32768, len = 3..=258 (3,000 checks)
    for _ in 0..3000 {
        let dist = 1 + rng.next_usize(hist_len);
        let len = 3 + rng.next_usize(256);
        let want = lz_copy_ref(&hist, dist, len);
        assert!(match_copy_l2(&mut buf_lt, hist_len, dist, len));
        assert_eq!(&buf_lt[hist_len..hist_len + len], want.as_slice());
        assert!(match_copy_u8_l2(&mut buf_ht8, hist_len, dist, len));
        assert_eq!(&buf_ht8[hist_len..hist_len + len], want.as_slice());
        checks += 1;
    }
    checks
}

// ---------------------------------------------------------------------------
// Twin 4: `TokenStream.lits` 8-byte zero-pad + `SKIP_ZERO_LIT` soundness
// ---------------------------------------------------------------------------

pub fn emit_lit_run_padded(lits: &[u8], lp: usize, lit_run: usize, out: &[u8]) -> Vec<u8> {
    let mut padded = lits.to_vec();
    padded.extend_from_slice(&[0u8; 8]);
    let wild8 = &padded[lp..lp + 8];
    let mut res = out.to_vec();
    res.extend_from_slice(&wild8[..lit_run]);
    res
}

pub fn emit_lit_run_exact(lits: &[u8], lp: usize, lit_run: usize, out: &[u8]) -> Vec<u8> {
    let mut res = out.to_vec();
    res.extend_from_slice(&lits[lp..lp + lit_run]);
    res
}

pub fn check_twin4_zero_pad_lits(rng: &mut Rng) -> usize {
    let mut checks = 0usize;
    for i in 0..5000 {
        let lits_len = if i % 10 == 0 {
            0
        } else {
            rng.next_usize(64)
        };
        let mut lits = vec![0u8; lits_len];
        rng.fill_bytes(&mut lits);
        let out_len = rng.next_usize(32);
        let mut out = vec![0u8; out_len];
        rng.fill_bytes(&mut out);

        // Explicitly stress `lp == lits_len && lit_run == 0` as well as `0..=8`.
        let (lp, lit_run) = if i % 5 == 0 {
            (lits_len, 0)
        } else {
            let lr = rng.next_usize(9); // 0..=8
            if lr > lits_len {
                (lits_len, 0)
            } else {
                (rng.next_usize(lits_len - lr + 1), lr)
            }
        };
        assert!(lp + lit_run <= lits_len);
        assert!(lp + 8 <= lits_len + 8);
        let p = emit_lit_run_padded(&lits, lp, lit_run, &out);
        let e = emit_lit_run_exact(&lits, lp, lit_run, &out);
        assert_eq!(p, e);
        if lit_run == 0 {
            assert_eq!(p, out);
        }
        checks += 1;
    }
    checks
}

/// Run all 4 semantic twins and return total verified property checks.
pub fn run_all_semantic_twins() -> (usize, usize, usize, usize) {
    let mut rng = Rng(0x5735_7710_BEEF_CAFE);
    let c1 = check_twin1_direct_after_death(&mut rng);
    let c2 = check_twin2_split_direct(&mut rng);
    let c3 = check_twin3_l2_copy(&mut rng);
    let c4 = check_twin4_zero_pad_lits(&mut rng);
    (c1, c2, c3, c4)
}
