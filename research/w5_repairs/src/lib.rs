#![forbid(unsafe_code)]
//! Wave 5 cross-cutting defect reproducers and standalone `#![forbid(unsafe_code)]` repairs.
//!
//! Covers all 4 Wave 4 cross-cutting defects:
//! 1. Literal-tail cliff (`m3a/tokens.rs:1596` `lp > lits_safe` scalar-tail drop).
//! 2. Stored-block & multi-member finder blowup (`lut_finder.rs`).
//! 3. Huffman `build_opt` overflow delegation (`len > 11` / `len > 8`) + `L983` single-refill cleanup.
//! 4. Strict `data_len` bounds across gzip header, deflate body EOF, and 8-byte trailer checks.

pub mod probes;
