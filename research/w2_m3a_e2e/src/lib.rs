#![forbid(unsafe_code)]
//! Standalone safe-Rust end-to-end prototype of **M3a-lin**:
//! split-lane tokens + L2-resident `RingLinear` (<= 192 KiB) + unrolled `replay_u8_fast_direct`
//! + stripe-fused CRC-32 + exact false-positive recovery + multi-member gzip + `FHCRC`.

pub mod fast;
pub mod finder;
pub mod gzip;
pub mod pipeline;
pub mod tokens;

pub use fast::Err;
pub use pipeline::{
    decode_fresh, decode_fresh_padded_stats, decode_fresh_stats, decode_fresh_with_rewind,
    decode_stream, decode_stream_padded, decode_stream_with_rewind, FreshStats, StreamStats,
};
pub use tokens::{RewindSize, WINDOW};
