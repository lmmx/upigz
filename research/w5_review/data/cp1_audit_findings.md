# Wave 5 Independent Code & Hygiene Audit — CP1 Findings

Target commit audited: `d663ffbc0752a5bd0ddba37898b628707b6fa091` (`research/w5-integration-candidate`, crate `research/w5_candidate/`).

## Summary

- **`#![forbid(unsafe_code)]`:** Present on `research/w5_candidate/src/lib.rs:1` and `research/w5_candidate/src/main.rs:1`. Zero `unsafe` blocks anywhere in `research/w5_candidate/src/`.
- **Build target parity:** `.cargo/config.toml` sets `rustflags = ["-C", "target-cpu=x86-64-v3"]`; `Cargo.toml` `[profile.release]` sets `codegen-units = 1`, `debug = "line-tables-only"`, `lto = "fat"`.
- **W1–W4 STOPs preserved:** No `L1` input cursor, no `6B` slice-backed tokens (Wait: `tokens_6a.rs` retains `const SLICE: bool` compiled-out staging path), no `6C` 16-bit cmd packing, no `2-lit` (`5A`/`5C`), no `5B` 2-step, no `2T CRC-offload`.

## Findings (Exact `file:line` Citations)

### F1 — CRITICAL (`FIX`): Double `refill!()` missing `pos > in_end` guard in token producers
- **Locations:**
  - `research/w5_candidate/src/highthread/tokens.rs:1015,1025 -> 1054` (`body_direct_u8`, when `L983_FIX == false`)
  - `research/w5_candidate/src/highthread/tokens.rs:1272,1282 -> 1312` (`body_tokens`, when `L983_FIX == false`)
  - `research/w5_candidate/src/lowthread/tokens_6a.rs:794,804 -> 813` (`body_direct_u8`)
  - `research/w5_candidate/src/lowthread/tokens_6a.rs:1075,1085 -> 1094` (`body_tokens`)
  - `research/w5_candidate/src/lowthread/tokens_only.rs:650,660 -> 669` (`body_tokens_only_vec`)
  - `research/w5_candidate/src/lowthread/tokens_only.rs:895,905 -> 914` (`body_tokens_only_slab`)
- **Comparison:** `research/w5_candidate/src/lowthread/direct_1t.rs:711-718` properly guards `if pos > in_end { ... break false; }` before the second `refill!()`.
- **Mechanism:** The `'fast` loop checks `pos > in_end` once at loop top (where `in_end = inp.len() - 8`). When `bc` drops below `39`, the distance-decode `refill!()` advances `pos` by up to `7` bytes (e.g., to `inp.len() - 1`). Immediately after distance decode, the unconditional `refill!()` slices `inp[pos..pos + 8]` without re-checking `pos > in_end`, panicking with slice-bounds-out-of-range.
- **Note:** `highthread/pipeline.rs` instantiates `w5_candidate` with `L983_FIX = false` (`lib.rs:231,273,320,428`), leaving both `highthread/tokens.rs` sites reachable on crafted/malformed streams that decode into `IN_PAD` zeros. Enabling `L983_FIX = true` OR adding the `if pos > in_end { break false; }` guard before the second `refill!()` eliminates the panic completely.

### F2 — HIGH (`FIX`): `split_direct_2t.rs:1240` integer underflow when `body0 > data_len - 8`
- **Location:** `research/w5_candidate/src/lowthread/split_direct_2t.rs:1219-1241` (`decode_fresh_padded_with_stats`).
- **Mechanism:** `let body0 = parse_header(raw, 0)?; let body_end = data_len.saturating_sub(8); let start_bp = (body0 as u64) * 8; let end_bp = (body_end as u64) * 8; let scan_start_bp = start_bp + ((end_bp - start_bp) as f64 * ...) as u64;`.
- **Trigger:** Any `>= 1 MiB` input with a valid RFC 1952 header whose `FEXTRA`/`FNAME`/`FCOMMENT` spans past `data_len - 8` passes `check_bounds` in `lib.rs:204` (`parse_header_bounded` succeeds) and reaches `SplitDirect2t` via `select_path` (`lib.rs:157`). Then `end_bp < start_bp`, so `end_bp - start_bp` **underflows** (panics in debug / `overflow-checks=true`, wraps to `~u64::MAX` in release producing a bogus `scan_start_bp`).
- **Fix:** Guard `if body_end <= body0 { return Err("truncated gzip trailer"); }` right after line 1220 (or use `parse_header_bounded` + `checked_sub`).

### F3 — HIGH (`FIX`): `highthread/pipeline.rs` discards `ChunkPlan.provisional_body_end` & `bounded_by_candidate`
- **Locations:** `research/w5_candidate/src/highthread/pipeline.rs:581, 882, 1158`.
- **Mechanism:** All three high-thread entry points call `find_chunks_repaired(...).starts`, throwing away `provisional_body_end`, `bounded_by_candidate`, and `next_header_candidate`.
- **Impact:** A fake `1f 8b 08` byte sequence inside a large single member (with `flg & 0xe0 == 0` and following byte `(b >> 1) & 3 == 1`, accepted unconditionally by `valid_member_body_start` at `repaired_finder.rs:155`) causes `find_chunks_repaired` (`repaired_finder.rs:474-484, 560-565`) to truncate `starts` at `cand - 8`. Because `pipeline.rs` passes `body_end = data_len - 8`, correctness is preserved (Chunk 0 or the chunk before `cand` decodes all the way to `u64::MAX`), **but all parallelism past the fake header is silently lost**.
- **Fix:** When `plan.bounded_by_candidate` is true and Pass 1 crosses `plan.provisional_body_end` without seeing `BFINAL=1`, re-plan chunks past `plan.provisional_body_end` (or validate candidate boundaries lazily).

### F4 — MEDIUM (`FIX`): `repaired_finder.rs` false-positive `valid_stored_chain` & `0x1f` SWAR borrow miss
- **Locations:**
  - `research/w5_candidate/src/repairs/repaired_finder.rs:216, 236`: After SWAR match `x.wrapping_sub(LO_BITS) & !x & HI_BITS`, the code checks `raw[cand + 1] == 0x8b && raw[cand + 2] == 0x08` without checking `raw[cand] == 0x1f`. (Safe because `probe_header_bounded` re-checks `raw[at] != 0x1f`, just redundant work on `0x1f 0x1e 0x8b 0x08`.)
  - `research/w5_candidate/src/repairs/repaired_finder.rs:322-324`: `valid_stored_chain` returns `true` when `chained >= 1 && btype <= 2`, so a single accidental `LEN == !NLEN` followed by any byte with `btype` in `{0,1,2}` (75% chance) terminates `find_block_repaired` early and skips scanning true dynamic blocks in that window.
  - `research/w5_candidate/src/repairs/repaired_finder.rs:155-158`: `valid_member_body_start` accepts any byte with `btype == 1` (`25%` of random bytes) as a valid fixed-Huffman member body start, amplifying fake `1f 8b 08` hits in F3.

### F5 — MEDIUM (`FIX`): `split_direct_2t.rs` dead code, broken `ExecMode::Barrier`, multi-member stats/config leak
- **`split_direct_2t.rs:38-43, 189, 232`:** `let lut = shared_lut(); ... let _ = lut;` allocates an unused second 32 KiB `Lut16Nibble` via `SHARED_LUT: OnceLock` alongside `global_lut16_nib()`.
- **`split_direct_2t.rs:289-293`:** Identical `if tok_a.extinct { tok_a.finalize_cmds(); } else { tok_a.finalize_cmds(); }`.
- **`split_direct_2t.rs:993-1012`:** `ExecMode::Barrier` and `ExecMode::Pipelined` arms are byte-for-byte identical; both launch `SafeReq::PhaseB` concurrently with `tok_a` replay.
- **`split_direct_2t.rs:705`:** Unused `SafeReq::ResolveMid` handler calls `resolve_phi_valid(..., 0, ...)` instead of `w_tok_a.out_len`.
- **`split_direct_2t.rs:1330-1336, 1451-1457`:** Recursive call for trailing members in `decode_fresh_padded_with_stats` forwards `cfg` without clearing `force_split_bp`, and lines `1458-1460` omit updating `prefix_bytes`, `suffix_a_bytes`, `suffix_b_bytes`, `direct_1t_members`, and `split_hits`.
- **`split_direct_2t.rs:347-366`:** When `tok_a` succeeds and `tok_b` errors (rare FP surviving `tok_a`), Core 1 aborts instead of retrying remaining candidates up to `max_fp_retries`.

### F6 — LOW (`FIX`): `lowthread/` still imports `m3a::gzip` instead of `repaired_gzip`
- **Locations:** `direct_1t.rs:21`, `split_direct_2t.rs:29`, `decoupled_spsc_2t.rs:20`.
- All three rely on `lib.rs:204` (`check_bounds`) plus slicing `raw = &padded[..data_len]`, so `data_len` is currently respected in practice, **but** consolidating onto `repairs::repaired_gzip::{parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded}` removes duplication and ensures checked arithmetic even if direct low-level APIs are called. Also `decoupled_spsc_2t.rs:587` has dead `_check_trailer_api`.

### F7 — LOW (`FIX`): `decode_fresh_w5` upfront allocation & `decode_fresh_prealloc` multi-member sizing
- **`highthread/pipeline.rs:1148`:** `Vec::with_capacity(data_len.saturating_mul(3))` allocates 3× compressed size upfront (safe against spoofed `ISIZE` bombs, but note for huge incompressible inputs).
- **`direct_1t.rs:1556`:** `bomb_safe_prealloc_cap(raw, data_len - 8)` uses the **last** member's `ISIZE` trailer to preallocate Member 1. Safe against OOM because capped at `min(max(data_len * 32, 64 KiB), PREALLOC_MAX_BYTES)`, though suboptimal for multi-member archives whose last member is much larger or spoofed.
