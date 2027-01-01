//! No processor counters: the timing build.
#![allow(missing_docs)]
pub const ON: bool = false;
#[inline(always)]
pub fn read() -> [u64; super::trace::COUNTERS] {
    [0; super::trace::COUNTERS]
}
