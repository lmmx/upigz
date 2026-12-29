#![forbid(unsafe_code)]
//! Fresh-output pay-once research crate for `upigz`.
//!
//! Strictly standalone (`research/fresh_output_pay_once/`):
//! - Zero edits to `src/` on `master`, `Justfile`, or `bench/workstation-queue.txt`.
//! - Imports unmodified read-only `upigz_w5_candidate` (`cc8d2643`) and
//!   `upigz_integration_candidate` (`ca4c8a7`) in the same binary for identical-condition
//!   census, Cachegrind, `strace`, parity, and indicative VM measurements.
//! - Keeps streaming/reused performance strictly separate from fresh-output measurements.

pub mod census;
pub mod pay_once;
pub mod pay_once_kernels;
pub mod proc_metrics;
