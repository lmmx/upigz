#![forbid(unsafe_code)]
//! Wave 4 Peer 5: Safe-Rust Huffman dependency-chain breaker investigation.
//!
//! Strictly `#![forbid(unsafe_code)]` (zero `unsafe`).
//! Explores:
//! - Variant 5A: Branchless packed 1-or-2 literal wild-store
//! - Variant 5B: Sign-bit dispatch & single-refill fused length+distance path
//! - Variant 5C: 2-symbol primary literal+match speculative entry (priced in CP1)

pub mod baseline;
pub mod census;
pub mod v5a;
pub mod v5b;
pub mod v5c;
