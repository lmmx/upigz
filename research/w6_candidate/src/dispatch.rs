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
            if compressed_bytes < caller.saturating_mul(2) {
                return caller;
            }
            if is_fresh {
                if t >= 8 && compressed_bytes >= W6_LARGE_GZ_BYTES {
                    W6_HALF_CHUNK_BYTES.min(caller)
                } else {
                    caller
                }
            } else {
                let floor = if compressed_bytes >= W6_LARGE_GZ_BYTES {
                    W6_ADAPTIVE_FLOOR_LARGE_GZ
                } else {
                    W6_ADAPTIVE_FLOOR_SMALL_GZ
                };
                let target = compressed_bytes / t.saturating_mul(2);
                if floor <= caller {
                    target.clamp(floor, caller)
                } else {
                    caller
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_chunk_sizing_matches_spec() {
        // wd-64 (~10.15 MiB gz): t=10 -> ~507 KiB, t=20 -> 384 KiB floor
        let wd64 = 10_152_896;
        let cb10 = effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 10, wd64, 1_048_576, false);
        let cb20 = effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 20, wd64, 1_048_576, false);
        assert_eq!(cb10, wd64 / 20);
        assert_eq!(cb20, W6_ADAPTIVE_FLOOR_LARGE_GZ);
        // binary (~4.9 MiB gz): floor is 512 KiB
        let bin = 4_914_340;
        let cb_bin10 = effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 10, bin, 1_048_576, false);
        assert_eq!(cb_bin10, W6_ADAPTIVE_FLOOR_SMALL_GZ);
        // fresh stays conservative: 512 KiB at t>=8 & >=8 MiB gz, else caller
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 4, wd64, 1_048_576, true), 1_048_576);
        assert_eq!(effective_chunk_bytes(ChunkPolicy::AdaptiveW6, 10, wd64, 1_048_576, true), W6_HALF_CHUNK_BYTES);
    }
}
