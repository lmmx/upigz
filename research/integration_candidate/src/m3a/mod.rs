pub mod fast;
pub mod finder;
pub mod gzip;
pub mod pipeline;
pub mod tokens;

pub use fast::Err;
pub use pipeline::{
    decode_fresh, decode_fresh_into_padded_composed_stats, decode_fresh_into_padded_stats,
    decode_fresh_padded_composed_stats, decode_fresh_padded_flavor, decode_fresh_padded_stats,
    decode_fresh_stats, decode_fresh_with_rewind, decode_stream, decode_stream_padded,
    decode_stream_padded_composed_with_scratch, decode_stream_padded_flavor_with_scratch,
    decode_stream_padded_with_scratch, decode_stream_with_rewind, FreshStats, M3aStreamScratch,
    StreamStats,
};
pub use tokens::{RewindSize, WINDOW};
