//! Verified W5 (`cc8d2643`) / W3 (`ca4c8a7c`) RFC 1951/1952 foundation modules.

pub type Err = &'static str;
pub const IN_PAD: usize = 64;

#[allow(dead_code)]
pub mod bitwriter;
#[allow(dead_code)]
pub mod direct_1t;
#[allow(dead_code)]
pub mod fast_bce;
#[allow(dead_code)]
pub mod fast_tables;
#[allow(dead_code)]
pub mod l2_copy;
#[allow(dead_code)]
pub mod lut_finder;
#[allow(dead_code)]
pub mod repaired_finder;
#[allow(dead_code)]
pub mod repaired_gzip;
#[allow(dead_code)]
pub mod repaired_tables;
#[allow(dead_code)]
pub mod sha256;
#[allow(dead_code)]
pub mod adversarial_suite;

/// Pad compressed input with `IN_PAD` trailing zero bytes for safe 8-byte bitreader peeks.
/// All bounds checks use the original `data.len()`, never `padded.len()`.
pub fn pad_input(data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(data.len() + IN_PAD);
    v.extend_from_slice(data);
    v.resize(data.len() + IN_PAD, 0);
    v
}
