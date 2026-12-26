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
