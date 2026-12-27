//! W6-M3: Stream-agnostic adaptive chunk sizing & dispatch rules (`#![forbid(unsafe_code)]`).
//!
//! ZERO corpus sniffing: decisions depend strictly on `(compressed_bytes, threads, caller_chunk_bytes, is_fresh)`.

pub const W6_BYPASS_B2_BYTES: usize = 1024 * 1024;
pub const W6_DEFAULT_CHUNK_BYTES: usize = 1024 * 1024;
pub const W6_QUARTER_CHUNK_BYTES: usize = 256 * 1024;
pub const W6_HALF_CHUNK_BYTES: usize = 512 * 1024;
pub const W6_ADAPTIVE_FLOOR_LARGE_GZ: usize = 393_216; // 384 KiB (finder-safe floor for >= 8 MiB gz)
pub const W6_ADAPTIVE_FLOOR_SMALL_GZ: usize = 524_288; // 512 KiB
pub const W6_LARGE_GZ_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectedPath {
    Direct1t,
    SplitDirect2t,
    HighThread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkPolicy {
    /// Use caller-supplied chunk size unchanged.
    FixedCaller,
    /// W6-M3a: stream-agnostic adaptive ~2.5 waves/thread with finder-safe floor.
    AdaptiveW6,
    /// W6-M3b ablation: fixed 256 KiB quarter-chunks when `compressed_bytes >= 2 * 256 KiB`.
    FixedQuarter256k,
}

/// Frozen stream-agnostic path dispatch matching `cc8d2643`.
#[inline]
pub fn select_path(threads: usize, compressed_bytes: usize, chunk_bytes: usize) -> SelectedPath {
    let t = threads.max(1);
    let cb = chunk_bytes.max(65536);
    if t == 1 {
        SelectedPath::Direct1t
    } else if t == 2 {
        if compressed_bytes < W6_BYPASS_B2_BYTES {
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

/// Compute effective chunk size (compressed bytes) under the chosen stream-agnostic policy.
#[inline]
pub fn effective_chunk_bytes(
    policy: ChunkPolicy,
    threads: usize,
    compressed_bytes: usize,
    caller_chunk_bytes: usize,
    is_fresh: bool,
) -> usize {
    let t = threads.max(1);
    let caller = caller_chunk_bytes.max(65_536);
    if t < 3 {
        return caller;
    }
    match policy {
        ChunkPolicy::FixedCaller => caller,
        ChunkPolicy::FixedQuarter256k => {
            if compressed_bytes >= W6_QUARTER_CHUNK_BYTES * 2 {
                W6_QUARTER_CHUNK_BYTES.min(caller)
            } else {
                caller
            }
        }
        ChunkPolicy::AdaptiveW6 => {
            if is_fresh || compressed_bytes < caller.saturating_mul(2) {
                return caller;
            }
            let n_caller = (compressed_bytes + caller - 1) / caller;
            if n_caller >= t {
                return caller;
            }
            let floor = W6_HALF_CHUNK_BYTES.min(caller);
            let target = compressed_bytes / t;
            target.clamp(floor, caller)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_chunk_sizing_matches_spec() {
        let cb = 1_048_576;
        // fresh ALWAYS stays FixedCaller (W6-M3a rejected on fresh by Peer W6-1).
        let dyn_886 = 8_861_946;
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 4, dyn_886, cb, true), cb);
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 10, dyn_886, cb, true), cb);
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 20, dyn_886, cb, true), cb);
        // Under-saturated stream: cg_wd-16 (2.4 MiB) at t=4 -> n_caller=3 < 4 -> 599,773 B (>= 512 KiB floor).
        assert_eq!(
            effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 4, 2_399_093, cb, false),
            2_399_093 / 4
        );
        // Already-saturated streams: n_caller >= t -> caller unchanged (no over-split!).
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 4, 3_500_892, cb, false), cb);
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 4, 3_145_996, cb, false), cb);
        // synth_dyn_16m (~8.86 MiB): t=10 -> 886,194 B; t=20 -> 512 KiB floor.
        assert_eq!(
            effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 10, dyn_886, cb, false),
            dyn_886 / 10
        );
        assert_eq!(
            effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 20, dyn_886, cb, false),
            W6_HALF_CHUNK_BYTES
        );
    }
}
