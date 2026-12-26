# Re-Decode Census & F2 Bounded-Ring Measurement (`redecode_census`)

## Pre-Registration (written before any benchmark execution)

Date: 2026-12-26
Base commit: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`
Branch: `research/w1-census-redecode`
Environment: Shared 4-vCPU cloud VM (`Intel(R) Xeon(R) Platinum 8581C CPU @ 2.10GHz`, KVM, no hardware PMU), `rustc 1.99.1`, `valgrind-3.22.0`.

> **Evidence caveat:** All wall-clock timings on this shared cloud VM are **indicative only** and are **not** acceptance evidence. Acceptance decisions require registered workstation (i9) runs. Host-independent algorithmic census counts and `valgrind --tool=cachegrind` instruction/simulated-cache counts are exact for this binary and corpora.

### Hypotheses

- **H1 (Ring vs full `u16`):** Replacing full-buffer `Vec<u16>` output with a cache-resident 64 KiB-entry (128 KiB) `u16` ring in Pass-1 eliminates bulk `u16` DRAM write traffic and sharply cuts `DLmw`, yielding `u16_ring / u16_full <= 0.90` on large corpora (`wd-64.json.gz`, `wd-256.json.gz`).
- **H2 (Ring vs `u8_direct`):** Because the ring `u16` kernel processes 16-bit symbols (4 symbols per 8-byte word vs 8 bytes per word) and handles ring wraparound, `u16_ring / u8_direct > 1.0` (expected ~1.3–2.0×).
- **H3 (M1 total compute bound):** `u16_ring_plus_u8 / u8_direct` will approximately equal `1 + (u16_ring / u8_direct)` (expected ~2.3–3.0×). Multi-thread M1 can only beat M0 (marker-resolve) if M0's DRAM bandwidth penalty exceeds the extra `u8` decode pass.
- **H4 (Backward reachability):** Tracing LZ77 copy dependencies backward from the final 32 KiB (`Φ_k`) to chunk start tests whether demand-driven backward `Φ_k` construction can skip most of a chunk. Hypothesis: either dense matching keeps most tokens/bytes reachable (> 0.50), or dead match subtrees make the ancestor fraction small (< 0.25). Measuring directly settles this.
- **H5 (Active window domain & dead markers):** On Wikidata (`wd-64`, `wd-256`), markers persist to the end of nearly 100% of chunks, and `|activeDom(Φ_k)|` (distinct window bytes surviving in the final 32 KiB) is strictly smaller than the distinct window bytes referenced anywhere in the chunk body. On `source.tar.gz` and `binary.tar.gz`, markers may die before chunk end in some chunks.
- **H6 (Block finder cost):** `precheck` rejects > 99.5% of bit positions, `header_ok` runs on a tiny fraction of positions, false positives are rare, and bit-scan bytes per chunk are small relative to chunk size.

### F2 / F1 Pricing Rules

1. **Exactness gate (mandatory before timing):** On every speculative chunk (`k >= 1`) across all available corpora (`wd-256.json.gz`, `wd-64.json.gz`, `source.tar.gz`, `binary.tar.gz`) at `256 KiB`, `512 KiB`, `1 MiB`, and `2 MiB` compressed chunk targets, plus 500 random DEFLATE streams (covering overlapping copies `dist = 1..12`, stored/fixed/dynamic blocks, and short chunks `< 32 KiB`), the bounded 64 KiB `u16` ring must match full-buffer `u16` speculative decode bit-for-bit on:
   - final 32 KiB `Φ_k` (or full `WINDOW`-seeded tail when output length `< 32 KiB`),
   - exact output length,
   - `end_bitpos`,
   - `finished` flag.
2. **Paired, shuffled same-binary A/B:**
   - Warmup round 0 dropped; 11 timed rounds (`1..=11`) with shuffled arm execution order per round.
   - Arms (all timing the exact same non-initial speculative chunks `k >= 1` using pre-resolved true windows `W_{k-1}` prepared outside the timer):
     - `u8_direct`: unmodified `fast.rs` `Decoder::run::<u8>` with known window `W_{k-1}`.
     - `u16_full`: unmodified `fast.rs` `Decoder::run::<u16>` writing full `Vec<u16>`.
     - `u16_ring`: 64 KiB-entry (128 KiB) `u16` ring Pass-1 keeping only final 32 KiB `Φ_k`, length, `end_bitpos`, `finished`.
     - `u16_ring_plus_u8`: total M1 compute (`u16_ring` Pass-1 + `u8_direct` Pass-2; output buffer reused and dropped outside the timer).
   - Both safe (default) and `unchecked` builds measured and clearly labeled.
   - Summary statistic: geometric mean ratio `exp(mean(log(t_arm / t_ref)))` with two-sided 95% Student's t-CI on the log scale (`df = 10`, `t = 2.2281388519649385`).
3. **Deterministic simulation:** 1-pass `valgrind --tool=cachegrind` on `wd-64.json.gz` and `source.tar.gz` (using a chunk size yielding speculative chunks `k >= 1`) reporting `Ir`, `D1mr`, `DLmr`, `DLmw` per arm.

### Stop / Decision Rules

- **F2 → F1:**
  - `u16_ring / u8_direct <= 1.6`: F1 has a strong compute budget; proceed to i9 thread sweep.
  - `1.6 < u16_ring / u8_direct <= 2.3`: F1 is conditional on F3 (faster Pass-1 kernel) or severe M0 memory bandwidth stalling on the i9.
  - `u16_ring / u8_direct > 2.3`: pause unoptimized `u16` ring re-decode until F3 reduces Pass-1 cost.
- **Backward reachability:**
  - Ancestor fraction of output bytes `< 0.25` on Wikidata: open follow-up probe for demand-driven backward `Φ_k`.
  - Ancestor fraction `>= 0.50`: backward `Φ_k` alone cannot skip most of a chunk.
- **Exactness:** Any mismatch halts benchmarking until fixed.

---

*Results section to be appended after running census, exact checks, A/B benchmarks, and cachegrind.*
