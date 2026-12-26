#![forbid(unsafe_code)]
//! Independent Pricing, Constructor Audit & Ablation Harness for Wave 5 (`upigz_w5_pricing`).
//!
//! Strictly `#![forbid(unsafe_code)]` (`0 unsafe`), read-only dependency on
//! `upigz_w5_candidate` (`d663ffb`) and `upigz_integration_candidate` (`ca4c8a7`).

pub const DEFAULT_CHUNK_BYTES: usize = 1024 * 1024;
