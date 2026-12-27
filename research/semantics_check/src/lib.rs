//! 1-to-1 Rust semantic twin of `lean/Upigz/Speculative.lean` and `lean/Upigz/Composition.lean`.
//!
//! No dependency on `src/`, `build.rs`, or `csrc/isal_shim.c`.

pub mod compositional;
pub mod deflate;
pub mod dynamic_rfc;
pub mod strengthened;
pub mod w2;

/// Mirror of `Deflate.Spec.LZ77Symbol` (`lean/Zip/Spec/LZ77.lean`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LZ77Symbol {
    Literal(u8),
    Reference { len: usize, dist: usize },
    EndOfBlock,
}

/// Mirror of `Upigz.Composition.WindowSym n`.
/// Slot indices are in `0..n`, where `0` is `n` bytes back and `n - 1` is `1` byte back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowSym {
    Bot,
    Byte(u8),
    Ref(usize),
}

impl WindowSym {
    /// Mirror of `WindowSym.isByte`.
    pub fn is_byte(self) -> bool {
        matches!(self, WindowSym::Byte(_))
    }

    /// Mirror of `WindowSym.subst`.
    pub fn subst(self, phi: &WindowMap) -> WindowSym {
        match self {
            WindowSym::Bot => WindowSym::Bot,
            WindowSym::Byte(b) => WindowSym::Byte(b),
            WindowSym::Ref(w) => phi.slots[w],
        }
    }

    /// Mirror of `WindowSym.apply`.
    pub fn apply(self, h: &[Option<u8>]) -> Option<u8> {
        match self {
            WindowSym::Bot => None,
            WindowSym::Byte(b) => Some(b),
            WindowSym::Ref(w) => h[w],
        }
    }
}

/// Mirror of `Upigz.Composition.WindowMap n`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowMap {
    pub slots: Vec<WindowSym>,
}

impl WindowMap {
    pub fn n(&self) -> usize {
        self.slots.len()
    }

    /// Mirror of `WindowMap.id`.
    pub fn id(n: usize) -> Self {
        Self {
            slots: (0..n).map(WindowSym::Ref).collect(),
        }
    }

    /// Mirror of `WindowMap.comp`: `psi.comp(phi)` applies `phi` first, then `psi`.
    pub fn comp(&self, phi: &WindowMap) -> WindowMap {
        assert_eq!(self.n(), phi.n(), "window sizes must match");
        WindowMap {
            slots: self.slots.iter().map(|&s| s.subst(phi)).collect(),
        }
    }

    /// Mirror of `WindowMap.applyFn`.
    pub fn apply_fn(&self, h: &[Option<u8>]) -> Vec<Option<u8>> {
        assert_eq!(self.n(), h.len(), "history length must match window size");
        self.slots.iter().map(|&s| s.apply(h)).collect()
    }

    /// Mirror of `WindowMap.apply`.
    pub fn apply(&self, h: &[Option<u8>]) -> Option<Vec<u8>> {
        assert_eq!(self.n(), h.len(), "history length must match window size");
        let mut out = Vec::with_capacity(self.n());
        for &s in &self.slots {
            out.push(s.apply(h)?);
        }
        Some(out)
    }

    /// Mirror of `WindowMap.applyList`.
    pub fn apply_list(&self, w: &[u8]) -> Option<Vec<u8>> {
        let h = win_fn(self.n(), w);
        self.apply(&h)
    }

    /// Mirror of `WindowMap.isBotFree`.
    pub fn is_bot_free(&self) -> bool {
        self.slots.iter().all(|&s| s != WindowSym::Bot)
    }

    /// Mirror of `WindowMap.allBytes`.
    pub fn all_bytes(&self) -> bool {
        self.slots.iter().all(|&s| s.is_byte())
    }

    /// Mirror of `activeDomB`: returns all incoming slot indices `w` referenced by `self`.
    pub fn active_dom(&self) -> Vec<usize> {
        let mut seen = vec![false; self.n()];
        for &s in &self.slots {
            if let WindowSym::Ref(w) = s {
                seen[w] = true;
            }
        }
        seen.into_iter()
            .enumerate()
            .filter_map(|(w, present)| if present { Some(w) } else { None })
            .collect()
    }

    pub fn in_active_dom(&self, w: usize) -> bool {
        self.slots.contains(&WindowSym::Ref(w))
    }
}

/// Mirror of `Upigz.Composition.winFn`.
pub fn win_fn(n: usize, w: &[u8]) -> Vec<Option<u8>> {
    (0..n).map(|i| w.get(i).copied()).collect()
}

/// Mirror of `Upigz.Composition.initWindow`.
pub fn init_window(n: usize) -> Vec<WindowSym> {
    (0..n).map(WindowSym::Ref).collect()
}

/// Mirror of `Upigz.Composition.shortInitWindow`.
pub fn short_init_window(n: usize, k: usize) -> Vec<WindowSym> {
    assert!(k <= n, "short history length k must satisfy k <= n");
    let mut out = Vec::with_capacity(n);
    out.resize(n - k, WindowSym::Bot);
    for i in 0..k {
        out.push(WindowSym::Ref(n - k + i));
    }
    out
}

/// Mirror of `Upigz.Composition.shortHistFn`.
pub fn short_hist_fn(n: usize, w: &[u8]) -> Vec<Option<u8>> {
    assert!(w.len() <= n, "short history length must satisfy w.len() <= n");
    let pad = n - w.len();
    (0..n)
        .map(|i| {
            if i < pad {
                None
            } else {
                w.get(i - pad).copied()
            }
        })
        .collect()
}

/// Mirror of `Upigz.Composition.extractWindow`.
pub fn extract_window(n: usize, out: &[WindowSym]) -> WindowMap {
    assert!(out.len() >= n, "output must be at least n symbols");
    WindowMap {
        slots: out[out.len() - n..].to_vec(),
    }
}

/// Mirror of `Deflate.Spec.resolveLZ77`.
pub fn resolve_lz77(syms: &[LZ77Symbol], initial_acc: &[u8]) -> Option<Vec<u8>> {
    let mut acc = initial_acc.to_vec();
    for &sym in syms {
        match sym {
            LZ77Symbol::Literal(b) => acc.push(b),
            LZ77Symbol::EndOfBlock => return Some(acc),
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

/// Mirror of `Upigz.Speculative.resolve` specialized to `WindowSym` with `liftSyms`.
pub fn resolve_sym(syms: &[LZ77Symbol], initial_acc: &[WindowSym]) -> Option<Vec<WindowSym>> {
    let mut acc = initial_acc.to_vec();
    for &sym in syms {
        match sym {
            LZ77Symbol::Literal(b) => acc.push(WindowSym::Byte(b)),
            LZ77Symbol::EndOfBlock => return Some(acc),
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

/// Apply `WindowSym::apply` over a slice, returning `None` if any slot yields `None`.
pub fn apply_opt_slice(h: &[Option<u8>], syms: &[WindowSym]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(syms.len());
    for &s in syms {
        out.push(s.apply(h)?);
    }
    Some(out)
}

/// Mirror of `Upigz.Composition.distsWithinLZ77`.
pub fn dists_within_lz77(wlen: usize, syms: &[LZ77Symbol]) -> bool {
    syms.iter().all(|&s| match s {
        LZ77Symbol::Reference { dist, .. } => dist <= wlen,
        _ => true,
    })
}

/// Mirror of `Upigz.Composition.nonEmptyRefs`.
pub fn non_empty_refs(syms: &[LZ77Symbol]) -> bool {
    syms.iter().all(|&s| match s {
        LZ77Symbol::Reference { len, .. } => len >= 1,
        _ => true,
    })
}

/// Mirror of `Upigz.Composition.tailAllBytes`.
pub fn tail_all_bytes(n: usize, acc: &[WindowSym]) -> bool {
    let start = acc.len().saturating_sub(n);
    acc[start..].iter().all(|&s| s.is_byte())
}

/// Constructive witness generator matching `windowMap_minimal`: returns `(syms2, history)`
/// separating two distinct `WindowMap`s over a single valid 1-byte reference continuation.
pub fn separate_window_maps(phi: &WindowMap, psi: &WindowMap) -> Option<(Vec<LZ77Symbol>, Vec<Option<u8>>)> {
    assert_eq!(phi.n(), psi.n());
    let n = phi.n();
    let j = (0..n).find(|&i| phi.slots[i] != psi.slots[i])?;
    let h = match (phi.slots[j], psi.slots[j]) {
        (WindowSym::Bot, _) | (_, WindowSym::Bot) => vec![Some(0u8); n],
        (WindowSym::Byte(_), WindowSym::Byte(_)) => vec![Some(0u8); n],
        (WindowSym::Byte(b), WindowSym::Ref(_)) | (WindowSym::Ref(_), WindowSym::Byte(b)) => {
            vec![Some(b.wrapping_add(1)); n]
        }
        (WindowSym::Ref(w1), WindowSym::Ref(_)) => (0..n)
            .map(|u| Some(if u == w1 { 0 } else { 1 }))
            .collect(),
    };
    let d = n - j;
    Some((vec![LZ77Symbol::Reference { len: 1, dist: d }], h))
}

/// Mirror of `Upigz.Composition.BlockType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockType {
    Stored,
    Fixed,
    Dynamic,
}

/// Output of one deterministic block step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockStep {
    pub next_bitpos: usize,
    pub bfinal: bool,
    pub btype: BlockType,
    pub syms: Vec<LZ77Symbol>,
}

/// Mirror of `Upigz.Composition.BlockDecoder`.
pub trait BlockDecoder {
    fn step(&self, bitpos: usize) -> Option<BlockStep>;
}

/// Mirror of `Upigz.Composition.boundaryAt`.
pub fn boundary_at<D: BlockDecoder>(d: &D, start: usize, k: usize) -> Option<usize> {
    let mut cur = start;
    for _ in 0..k {
        let st = d.step(cur)?;
        if st.bfinal {
            return None;
        }
        assert!(st.next_bitpos > cur, "BlockDecoder progress violated");
        cur = st.next_bitpos;
    }
    Some(cur)
}

/// All true block boundaries starting from `start` up to (not past) a `bfinal = true` block.
pub fn all_true_boundaries<D: BlockDecoder>(d: &D, start: usize) -> Vec<usize> {
    let mut out = vec![start];
    let mut cur = start;
    while let Some(st) = d.step(cur) {
        assert!(st.next_bitpos > cur, "BlockDecoder progress violated");
        if st.bfinal {
            break;
        }
        cur = st.next_bitpos;
        out.push(cur);
    }
    out
}

/// Mirror of `Upigz.Composition.decodeUntilStop`.
/// Returns `(end_bitpos, finished, syms)` where `syms` is the concatenated stream of block
/// symbols (excluding internal block-ending `EndOfBlock` markers when chaining is checked via
/// `resolve_lz77_append_eob_free`, or preserving raw `syms` verbatim).
pub fn decode_until_stop<D: BlockDecoder>(
    d: &D,
    mut p: usize,
    stop: usize,
) -> Option<(usize, bool, Vec<LZ77Symbol>)> {
    let mut syms = Vec::new();
    loop {
        if p >= stop {
            return Some((p, false, syms));
        }
        let st = d.step(p)?;
        assert!(st.next_bitpos > p, "BlockDecoder progress violated");
        syms.extend_from_slice(&st.syms);
        p = st.next_bitpos;
        if st.bfinal {
            return Some((p, true, syms));
        }
    }
}

/// Mirror of `Upigz.Composition.runChunked`.
/// Accepts a candidate `s` iff `end_pos == s`; otherwise merges across `s` to `end_pos`.
/// Also returns `(accepted_boundaries, rejected_candidates)` for reporting.
pub fn run_chunked<D: BlockDecoder>(
    d: &D,
    start: usize,
    candidates: &[usize],
) -> Option<(usize, bool, Vec<LZ77Symbol>, Vec<usize>, Vec<usize>)> {
    let mut p = start;
    let mut syms = Vec::new();
    let mut accepted = vec![start];
    let mut rejected = Vec::new();
    for &s in candidates {
        let (end_pos, fin, seg) = decode_until_stop(d, p, s)?;
        syms.extend_from_slice(&seg);
        p = end_pos;
        if fin {
            return Some((p, true, syms, accepted, rejected));
        }
        if end_pos == s {
            accepted.push(s);
        } else {
            rejected.push(s);
        }
    }
    Some((p, false, syms, accepted, rejected))
}
