pub mod fast;
pub mod gzip;
pub mod m1_lin;
pub mod tokens;

pub use fast::Err;
pub use m1_lin::{
    decode_fresh, decode_stream, decode_stream_with_scratch, DecodeStats, StreamScratch,
};
