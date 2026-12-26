#![forbid(unsafe_code)]
//! Wave 5 cross-cutting defect reproducers and standalone `#![forbid(unsafe_code)]` repairs.
//!
//! Covers all 4 Wave 4 cross-cutting defects:
//! 1. Literal-tail cliff (`repaired_replay.rs`): 8-byte zero-pad + logical `lits_len`.
//! 2. Stored-block & multi-member finder blowup (`repaired_finder.rs`): interleaved stored-block
//!    chain probing + member-boundary-aware SWAR `1f 8b 08` discovery with fake-header recovery.
//! 3. Huffman `build_opt` overflow delegation + `L983` refill cleanup (`repaired_tables.rs`):
//!    single-pass inline subtable builder (`build_opt_inline`) + 3-step-preserving refill cleanup.
//! 4. Strict `data_len` bounds (`repaired_gzip.rs`): explicit `data_len` across gzip header,
//!    DEFLATE body EOF, and 8-byte trailer verification (zero `IN_PAD` leakage).

pub mod pipeline_repaired;
pub mod probes;
pub mod repaired_finder;
pub mod repaired_gzip;
pub mod repaired_replay;
pub mod repaired_tables;
pub mod verify;
