//! M4: Composable Window Monoid (`WindowMap`) and prefix scan implementations.
//!
//! Each slot `j` in `0..32768` holds a `u16`:
//! - `0..256`: literal byte `v as u8`
//! - `256..33024`: reference to slot `v - 256` of the incoming 32 KiB window
//! - `65535`: `BOT` (absent history before the start of the stream)

use std::sync::{Arc, Barrier};

pub const WINDOW: usize = 32768;
pub const BOT: u16 = 65535;
pub const REF_BASE: u16 = 256;

#[derive(Clone)]
pub struct WindowMap {
    pub slots: Box<[u16; WINDOW]>,
}

impl WindowMap {
    pub fn identity() -> Self {
        let mut slots = vec![0u16; WINDOW].into_boxed_slice();
        for (i, s) in slots.iter_mut().enumerate() {
            *s = REF_BASE + i as u16;
        }
        Self {
            slots: slots.try_into().unwrap(),
        }
    }

    pub fn zeros() -> Self {
        Self {
            slots: vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap(),
        }
    }

    /// Build a `WindowMap` from a resolved byte window (e.g., chunk 0 or short history).
    /// If `bytes.len() < WINDOW`, leading slots are `BOT`.
    pub fn from_bytes_tail(bytes: &[u8]) -> Self {
        let mut slots = vec![BOT; WINDOW].into_boxed_slice();
        let take = bytes.len().min(WINDOW);
        let start = WINDOW - take;
        let src = &bytes[bytes.len() - take..];
        for (d, &b) in slots[start..].iter_mut().zip(src) {
            *d = b as u16;
        }
        Self {
            slots: slots.try_into().unwrap(),
        }
    }

    /// Apply this map to a concrete incoming window `prev`, failing if any slot references `BOT`.
    pub fn apply(&self, prev: &[u8; WINDOW], out: &mut [u8; WINDOW]) -> Result<(), &'static str> {
        for (d, &v) in out.iter_mut().zip(self.slots.iter()) {
            if v < REF_BASE {
                *d = v as u8;
            } else if v == BOT {
                return Err("window map references absent history (bot)");
            } else {
                *d = prev[(v - REF_BASE) as usize];
            }
        }
        Ok(())
    }

    /// Apply this map to an `Option<u8>` incoming window (`None` = absent history).
    /// Returns `Err` if a referenced incoming slot is `None` or if this map itself has `BOT`
    /// in an observed position (wait: `BOT` propagates as `None`).
    pub fn apply_opt(&self, prev: &[Option<u8>; WINDOW]) -> Result<[Option<u8>; WINDOW], &'static str> {
        let mut out = [None; WINDOW];
        for (d, &v) in out.iter_mut().zip(self.slots.iter()) {
            if v < REF_BASE {
                *d = Some(v as u8);
            } else if v == BOT {
                *d = None;
            } else {
                match prev[(v - REF_BASE) as usize] {
                    Some(b) => *d = Some(b),
                    None => return Err("reference into absent history (bot)"),
                }
            }
        }
        Ok(out)
    }

    /// Count how many slots hold `ref` (`256..33024`).
    pub fn active_count(&self) -> usize {
        let mut c = 0usize;
        for &v in self.slots.iter() {
            if v >= REF_BASE && v != BOT {
                c += 1;
            }
        }
        c
    }

    /// Count distinct referenced incoming window slots.
    pub fn distinct_refs(&self) -> usize {
        let mut seen = [0u64; WINDOW / 64];
        for &v in self.slots.iter() {
            if v >= REF_BASE && v != BOT {
                let w = (v - REF_BASE) as usize;
                seen[w >> 6] |= 1u64 << (w & 63);
            }
        }
        seen.iter().map(|w| w.count_ones() as usize).sum()
    }
}

/// (i) Dense compose: `dst = outer o inner` (apply `inner` first, then `outer`).
#[inline]
pub fn compose_dense(outer: &WindowMap, inner: &WindowMap, dst: &mut WindowMap) {
    let o = &*outer.slots;
    let i = &*inner.slots;
    let d = &mut *dst.slots;
    for j in 0..WINDOW {
        let v = o[j];
        d[j] = if v < REF_BASE || v == BOT {
            v
        } else {
            i[(v - REF_BASE) as usize]
        };
    }
}

/// Sparse representation holding pre-extracted active reference positions `(dst_slot, src_slot)`.
#[derive(Clone)]
pub struct SparseIndex {
    pub refs: Vec<(u16, u16)>,
}

impl SparseIndex {
    pub fn extract(map: &WindowMap) -> Self {
        let mut refs = Vec::new();
        for (j, &v) in map.slots.iter().enumerate() {
            if v >= REF_BASE && v != BOT {
                refs.push((j as u16, v - REF_BASE));
            }
        }
        Self { refs }
    }
}

/// Sparse representation using a 4 KiB L1-resident active bitmap (`[u64; 512]`).
#[derive(Clone)]
pub struct SparseBitmap {
    pub bits: Box<[u64; WINDOW / 64]>,
}

impl SparseBitmap {
    pub fn extract(map: &WindowMap) -> Self {
        let mut bits = Box::new([0u64; WINDOW / 64]);
        for (wi, bw) in bits.iter_mut().enumerate() {
            let base = wi * 64;
            let mut m = 0u64;
            for b in 0..64 {
                let v = map.slots[base + b];
                if v >= REF_BASE && v != BOT {
                    m |= 1u64 << b;
                }
            }
            *bw = m;
        }
        Self { bits }
    }
}

/// (ii-a) Sparse active-domain compose with pre-extracted `(dst, src)` ref list:
/// copies `outer.slots` (64 KiB memcpy), then patches only active ref slots from `inner`.
#[inline]
pub fn compose_sparse_preindexed(
    outer: &WindowMap,
    outer_idx: &SparseIndex,
    inner: &WindowMap,
    dst: &mut WindowMap,
) {
    dst.slots.copy_from_slice(&*outer.slots);
    let i = &*inner.slots;
    let d = &mut *dst.slots;
    for &(j, r) in &outer_idx.refs {
        d[j as usize] = i[r as usize];
    }
}

/// (ii-b) Sparse active-domain compose using 4 KiB active bitmap.
#[inline]
pub fn compose_sparse_bitmap(
    outer: &WindowMap,
    outer_bm: &SparseBitmap,
    inner: &WindowMap,
    dst: &mut WindowMap,
) {
    dst.slots.copy_from_slice(&*outer.slots);
    let o = &*outer.slots;
    let i = &*inner.slots;
    let d = &mut *dst.slots;
    for (wi, &word) in outer_bm.bits.iter().enumerate() {
        let mut bits = word;
        let base = wi * 64;
        while bits != 0 {
            let tz = bits.trailing_zeros() as usize;
            let j = base + tz;
            d[j] = i[(o[j] - REF_BASE) as usize];
            bits &= bits - 1;
        }
    }
}

/// Serial exclusive scan using dense compose.
/// Returns `excl` of length `maps.len()` where `excl[0] = id`, `excl[k] = maps[k-1] o ... o maps[0]`,
/// plus `total = maps[n-1] o ... o maps[0]`.
pub fn scan_serial_dense(maps: &[WindowMap], excl: &mut [WindowMap], total: &mut WindowMap) {
    let n = maps.len();
    if n == 0 {
        *total = WindowMap::identity();
        return;
    }
    excl[0] = WindowMap::identity();
    for k in 1..n {
        let (left, right) = excl.split_at_mut(k);
        compose_dense(&maps[k - 1], &left[k - 1], &mut right[0]);
    }
    compose_dense(&maps[n - 1], &excl[n - 1], total);
}

/// Serial exclusive scan using sparse pre-extracted `(dst, src)` index.
pub fn scan_serial_sparse_preindexed(
    maps: &[WindowMap],
    indices: &[SparseIndex],
    excl: &mut [WindowMap],
    total: &mut WindowMap,
) {
    let n = maps.len();
    if n == 0 {
        *total = WindowMap::identity();
        return;
    }
    excl[0] = WindowMap::identity();
    for k in 1..n {
        let (left, right) = excl.split_at_mut(k);
        compose_sparse_preindexed(&maps[k - 1], &indices[k - 1], &left[k - 1], &mut right[0]);
    }
    compose_sparse_preindexed(&maps[n - 1], &indices[n - 1], &excl[n - 1], total);
}

/// Serial exclusive scan pricing `SparseIndex::extract` honestly inside the scan loop.
pub fn scan_serial_sparse_extract(
    maps: &[WindowMap],
    excl: &mut [WindowMap],
    total: &mut WindowMap,
) {
    let n = maps.len();
    if n == 0 {
        *total = WindowMap::identity();
        return;
    }
    excl[0] = WindowMap::identity();
    for k in 1..n {
        let idx = SparseIndex::extract(&maps[k - 1]);
        let (left, right) = excl.split_at_mut(k);
        compose_sparse_preindexed(&maps[k - 1], &idx, &left[k - 1], &mut right[0]);
    }
    let idx = SparseIndex::extract(&maps[n - 1]);
    compose_sparse_preindexed(&maps[n - 1], &idx, &excl[n - 1], total);
}

/// (iii-a) Work-efficient parallel Blelloch tree exclusive prefix scan (power-of-2 `n`).
/// Performs `2(n - 1)` composes across `2 * log2(n)` synchronized levels.
/// Non-commutative left-to-right monoid: `a (*) b = compose(outer = b, inner = a)`.
/// Returns `(total_composes, levels)`.
pub fn scan_blelloch_parallel(
    maps: &[WindowMap],
    buf: &mut [WindowMap],
    total: &mut WindowMap,
    threads: usize,
) -> (usize, usize) {
    let n = maps.len();
    assert!(n.is_power_of_two() && n >= 2);
    assert_eq!(buf.len(), n);
    for k in 0..n {
        buf[k].slots.copy_from_slice(&*maps[k].slots);
    }
    let levels = n.trailing_zeros() as usize;
    let total_composes = 2 * (n - 1);

    // Raw pointers wrapped via SendPtr strictly partitioned per disjoint pair (left, right)
    // at each barrier-separated tree level.
    let ptr = buf.as_mut_ptr() as usize;
    let barrier = Arc::new(Barrier::new(threads));

    // Up-sweep + down-sweep using persistent scoped threads synced by a barrier per level.
    let total_ptr = total as *mut WindowMap as usize;
    std::thread::scope(|sc| {
        for tid in 0..threads {
            let bar = barrier.clone();
            sc.spawn(move || {
                let mut scratch = WindowMap::zeros();
                // Up-sweep: d = 0..levels
                for d in 0..levels {
                    let step = 1usize << (d + 1);
                    let half = 1usize << d;
                    let pairs = n / step;
                    let mut p = tid;
                    while p < pairs {
                        let left_i = p * step + half - 1;
                        let right_i = p * step + step - 1;
                        unsafe {
                            let base = ptr as *mut WindowMap;
                            let left = &*base.add(left_i);
                            let right = &*base.add(right_i);
                            // right = compose(outer = right, inner = left)
                            compose_dense(right, left, &mut scratch);
                            std::mem::swap(&mut (*base.add(right_i)).slots, &mut scratch.slots);
                        }
                        p += threads;
                    }
                    bar.wait();
                }
                if tid == 0 {
                    unsafe {
                        let base = ptr as *mut WindowMap;
                        let tot = &mut *(total_ptr as *mut WindowMap);
                        tot.slots.copy_from_slice(&*(*base.add(n - 1)).slots);
                        let id = WindowMap::identity();
                        (*base.add(n - 1)).slots.copy_from_slice(&*id.slots);
                    }
                }
                bar.wait();
                // Down-sweep: d = (0..levels).rev()
                for d in (0..levels).rev() {
                    let step = 1usize << (d + 1);
                    let half = 1usize << d;
                    let pairs = n / step;
                    let mut p = tid;
                    while p < pairs {
                        let left_i = p * step + half - 1;
                        let right_i = p * step + step - 1;
                        unsafe {
                            let base = ptr as *mut WindowMap;
                            let left = &*base.add(left_i);
                            let right = &*base.add(right_i);
                            // new_right = compose(outer = old_left, inner = old_right)
                            compose_dense(left, right, &mut scratch);
                            // new_left = old_right
                            std::mem::swap(&mut (*base.add(left_i)).slots, &mut (*base.add(right_i)).slots);
                            std::mem::swap(&mut (*base.add(right_i)).slots, &mut scratch.slots);
                        }
                        p += threads;
                    }
                    bar.wait();
                }
            });
        }
    });
    (total_composes, 2 * levels)
}

/// (iii-b) Block-partitioned parallel exclusive prefix scan (3 phases, 2 barriers).
/// Each thread reduces its contiguous slice, thread 0 scans the `p` slice totals,
/// then each thread scans its slice starting from its incoming prefix.
/// Returns `(total_composes, barriers)`.
pub fn scan_chunked_parallel(
    maps: &[WindowMap],
    excl: &mut [WindowMap],
    total: &mut WindowMap,
    threads: usize,
) -> (usize, usize) {
    let n = maps.len();
    assert!(n >= threads && threads >= 1);
    assert_eq!(excl.len(), n);
    if threads == 1 || n < 2 {
        scan_serial_dense(maps, excl, total);
        return (n.saturating_sub(1), 0);
    }
    let chunk = (n + threads - 1) / threads;
    let active_threads = (n + chunk - 1) / chunk;
    let mut slice_totals: Vec<WindowMap> = (0..active_threads).map(|_| WindowMap::identity()).collect();
    let mut slice_prefixes: Vec<WindowMap> = (0..active_threads).map(|_| WindowMap::identity()).collect();

    let maps_ptr = maps.as_ptr() as usize;
    let excl_ptr = excl.as_mut_ptr() as usize;
    let totals_ptr = slice_totals.as_mut_ptr() as usize;
    let prefs_ptr = slice_prefixes.as_mut_ptr() as usize;
    let total_ptr = total as *mut WindowMap as usize;
    let bar = Arc::new(Barrier::new(active_threads));

    std::thread::scope(|sc| {
        for tid in 0..active_threads {
            let bar = bar.clone();
            sc.spawn(move || {
                let lo = tid * chunk;
                let hi = (lo + chunk).min(n);
                let mut scratch = WindowMap::zeros();
                // Phase 1: local reduction over maps[lo..hi]
                unsafe {
                    let ms = maps_ptr as *const WindowMap;
                    let tot = &mut *(totals_ptr as *mut WindowMap).add(tid);
                    tot.slots.copy_from_slice(&*(*ms.add(lo)).slots);
                    for k in (lo + 1)..hi {
                        compose_dense(&*ms.add(k), tot, &mut scratch);
                        tot.slots.copy_from_slice(&*scratch.slots);
                    }
                }
                bar.wait();
                // Phase 2: thread 0 scans the `active_threads` slice totals
                if tid == 0 {
                    unsafe {
                        let ts = totals_ptr as *const WindowMap;
                        let ps = prefs_ptr as *mut WindowMap;
                        let id = WindowMap::identity();
                        (*ps.add(0)).slots.copy_from_slice(&*id.slots);
                        for t in 1..active_threads {
                            compose_dense(&*ts.add(t - 1), &*ps.add(t - 1), &mut *ps.add(t));
                        }
                        let tot = &mut *(total_ptr as *mut WindowMap);
                        compose_dense(
                            &*ts.add(active_threads - 1),
                            &*ps.add(active_threads - 1),
                            tot,
                        );
                    }
                }
                bar.wait();
                // Phase 3: local exclusive scan over maps[lo..hi] seeded by slice_prefixes[tid]
                unsafe {
                    let ms = maps_ptr as *const WindowMap;
                    let ex = excl_ptr as *mut WindowMap;
                    let pref = &*(prefs_ptr as *const WindowMap).add(tid);
                    (*ex.add(lo)).slots.copy_from_slice(&*pref.slots);
                    for k in (lo + 1)..hi {
                        compose_dense(&*ms.add(k - 1), &*ex.add(k - 1), &mut *ex.add(k));
                    }
                }
            });
        }
    });
    let phase1 = n - active_threads;
    let phase2 = active_threads;
    let phase3 = n - active_threads;
    (phase1 + phase2 + phase3, 2)
}

/// Same as `scan_blelloch_parallel`, but reuses caller-provided persistent worker pool?
/// Here we also provide a reusable `ScanPool` so barrier sync latency can be measured
/// without OS thread creation noise on `n = 16, 64, 256, 512`.
pub struct ScanPool {
    threads: usize,
    // Simple spin-synchronized worker pool would add complexity; instead we compare both
    // scoped-spawn (realistic one-shot) and pre-allocated buffers in `main.rs`.
    _private: (),
}

impl ScanPool {
    pub fn new(threads: usize) -> Self {
        Self {
            threads,
            _private: (),
        }
    }
    pub fn threads(&self) -> usize {
        self.threads
    }
}
