# CP1 Design: High-Thread Composition (`M3a-lin R192K + 6A + L2 + strict pipelined_t`)

## 1. Scope & Preserved W1–W4 STOPs

This crate composes the surviving Wave 4 high-thread safe-Rust mechanisms under strict `#![forbid(unsafe_code)]`, `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`:

- **Base:** `upigz_integration_candidate` (`ca4c8a7`) `M3a-lin` (`RewindSize::R192K`, `lut16_nib` parallel chunk finder, RFC 1952 header/trailer verification).
- **Composed mechanisms:**
  1. **`6A Direct-After-Death`** (from `origin/research/w4-hybrid-extinction-m3a`): reusable `tail_buf` pool (no zero-refill on reuse), vectorized early-exit window concreteness scan at `RingLinear` rewind, O(1) extinction trigger for stored blocks `>= 32 KiB`, `body_direct_u8` with inline 64 KiB stripe-fused CRC-32.
  2. **`L2` two-tier match copy** (from `origin/research/w4-safe-kernel-bce`): unified output-frame bound + lean `dst >= 32` (AVX2) / `8 <= dst < 32` (GP/XMM) / `copy_overlap_l2` (`dst < 8` or `dst < len`).
  3. **Strict `t`-thread `pipelined_t` scheduler** (from `origin/research/w4-price-model-ablation`): `cap = t + 2`, `spawned_workers = threads.min(cap).saturating_sub(1)`, calling thread acts as worker #0 and drains ready ordered writes — **zero** hidden `(t+1)`-th writer thread. Matched `strict barrier` scheduler (`par_for_strict`) included for indicative A/B separation.
  4. **Inline `build_opt` subtable fix** (from `origin/research/w4-asymmetric-split`): single-pass inline overflow subtable fill replacing `build_slow` fallback on codes with `len > 11` (`-0.67` to `-1.04 Ir/B`).
  5. **3-step-preserving `L983` match-path refill cleanup** (extracted from `origin/research/w4-huffman-chain-breaker` finding): eliminate the mispredicting `else if (bc & 0xff) < 28 + 11` branch inside the 3-step literal loop **without** reviving the stopped 2-step loop.
  6. **`lp > lits_safe` 8-byte zero-pad fix on `TokenStream.lits`**: store exact `lits_len` separately from padded `lits` backing storage (8 trailing zero bytes appended at `finalize_cmds`), allowing the AVX2 replay loop to stay fast on literal-depleted chunks (`lit_run == 0, lp == lits_len`) while preserving the exact `lp == lits_len` rejection check.
  7. **Strict `data_len` trailer guard**: parse headers, check `end_byte >= body && end_byte <= body_end`, and verify trailers strictly on `raw = &padded[..data_len]`, never reading into `IN_PAD` (catches `gz.len() - 1` and all truncations).
  8. **Optional toggle `+direct_c0`**: direct 1-pass Chunk 0 folded **inside** the shared `Condvar` pipeline (no separate `thread::scope` mini-barrier). Evaluated honestly and given an explicit KEEP or STOP verdict.

**Preserved STOPs (not revived):** `6B` slice-backed tokens, `6C` 16-bit cmd packing, `2T CRC-offload`, `L1` input cursor, `5A`/`5B`-2-step/`5C`, `M2a/M2b/M2c`, `M3a-Ring64k`, `M3c`, `M4`.

---

## 2. `L2` Application Audit Across All Three Hot Copy Sites

| Site | Baseline Implementation | `L2` Transformation | Safety & Benefit Assessment |
|---|---|---|---|
| **1. `body_direct_u8` tail** (Pass 1 after extinction) | 100-line 4-way overlap monster (`dst >= 32` rounded check, `dst >= 8` loop, `dst == 1`, generic `split_at_mut`) + `copy_match_u8` fallback | Slice-bounded `out[..out_safe_end]` + `match_copy_u8_l2`: `dst >= 32` single 32B copy + `copy_long_ge32_l2`, `8 <= dst < 32` `copy_tier2_ge8_l2`, else `copy_overlap_l2` | **Apply.** Eliminates panic paths, removes rounding-to-32 false overlap branch, keeps `dst 8..31` branch-minimal, and cuts `body_direct_u8` code size (~300 insns saved). |
| **2. `replay_prefix_bce_crc_stripe`** (Pass 2 prefix replay) | Identical 4-way overlap monster inside the AVX2 command loop + `copy_match_u8` fallback | Same `match_copy_u8_l2` helper operating on `out` (`&mut [u8]` truncated to `out_len`) with `hist_len`/window already handled for `o < WINDOW` | **Apply.** Directly removes overlap/bounds bloat on every non-extinct prefix match and on all matches when `6A` is disabled (`m3a_plus_l2`). |
| **3. `copy_match_u16_w5`** (Pass 1 `u16` ring before extinction) | 5x unrolled `[u16; 4]` (40B/iter) for `dist >= 4`, `[u16; 4]` broadcast for `dist == 1`, scalar for `dist 2..3` | `u16` non-overlapping `dist >= 16` (32B = 16 `u16`s) 2-tier helper (`copy_match_u16_l2`) vs keeping `w5` | **Audit & benchmark carefully.** Each `u16` element is 2 bytes, so `copy_match_u16_w5` already processes 40B/iter in 10 panicking-free 8B copies; switching `u16` to `[u16; 16]` (32B) with `dist >= len` avoids 40B over-copy and matches `L2`'s exact non-overlap contract. Gate behind `const L2: bool` and verify via `objdump`/Cachegrind that it reduces `Ir` without increasing spills on the `u16` loop. |

### `L983` 3-Step-Preserving Single-Refill Bit-Count Invariant

In the 3-step literal loop:
- Loop top invariant: `bc >= 56` and `pos <= in_end`.
- 0, 1, or 2 literals consumed: `bc >= 56 - 22 = 34`.
- Match `e` lookup (main `<= 11` bits, or `SUB <= 15` bits) + `len_extra` (`<= 5` bits): `saved` holds `>= 34` bits, so `extra_fast(saved, e)` is always valid (`max 20 <= 34`). After `consume!(e)` (and subtable), `bc >= 19`.
- **Branch elimination:** Remove `else if (bc & 0xff) < 28 + 11` (which caused 2.0–7.8% of all branch mispredicts in W4 Peer 5). Instead, issue **one unconditional `refill!()`** right after computing `len` (restoring `bc >= 56`), so `dist` (`<= 15` incl. `SUB`) + `dist_extra` (`<= 13`) always fits with `bc >= 28` and zero conditional refill branch inside `dist`.
- At the end of the match path (where `pos` may have advanced on the first refill), check `pos <= in_end` before the loop-top refill or perform the unconditional `refill!()` when `pos <= in_end` (otherwise `break false` to the exact scalar tail). Note: `padded` has `IN_PAD = 64`, so a single extra `refill!()` before checking `pos > in_end` is also safe on padded slices, though checking `if pos > in_end { break false; }` before the second `refill!()` keeps `pos <= in_end` strict even on short buffers. We verify zero panics across all 545 adversarial tests and `gz.len() - 1` truncations.

### `lp > lits_safe` 8-Byte Zero-Pad Fix

In `TokenStream`:
- Store `pub lits_len: usize` recording the exact unpadded literal count.
- In `finalize_cmds()`, set `self.lits_len = self.lits.len()`, then append 8 zero bytes (`self.lits.extend_from_slice(&[0u8; 8])`).
- In `replay_prefix_bce_crc_stripe`:
  - Read `let lits_len = tok.lits_len;`
  - If `tok.lits.len() >= lits_len + 8`, set `lits_pad_ok = true` and loop while `ci < cmds.len() && o <= out_safe && lp <= lits_len` (note: `lp <= lits_len` guarantees `lits[lp..lp + 8]` is always in bounds without ever reading past the 8 zero pad bytes; if `lit_run > 8`, check `lp + lit_run > lits_len` before slicing).
  - Fallback if unpadded (`tok.lits.len() < lits_len + 8`): keep `lp + 8 <= lits_len`.
  - After the scalar tail, strictly enforce `if lp != lits_len { return Err("token stream length mismatch"); }`.
- Result: literal-depleted chunks (`lit_run == 0, lp == lits_len`) stay in the AVX2 fast loop instead of falling to the 1 B/iter scalar tail, with zero panic risk and exact malformed-stream rejection.

---

## 3. Factorial Interaction Forecast (Before Writing Code)

Let `d_L2 = Ir(m3a_plus_l2) - Ir(m3a_w3_matched)` and `d_6A = Ir(m3a_plus_6a) - Ir(m3a_w3_matched)`.
The **interaction residual** is:

$$\epsilon = \text{Ir}(\text{m3a\_l2\_6a}) - \bigl(\text{Ir}(\text{m3a\_w3\_matched}) + d_{L2} + d_{6A}\bigr)$$

- **Sign prediction: $\epsilon > 0$ (sub-additive, partial overlap).**
  - On `m3a_plus_l2`, `L2` accelerates Pass 2 `replay_prefix_bce_crc_stripe` across **100%** of decoded bytes (`~-10%` to `-18%` of Pass 2 `Ir`, roughly `-2.5%` to `-5.5%` of total `m3a` `Ir` since `lut16_nib` + Pass 1 dominate total `Ir`).
  - On `m3a_plus_6a`, `6A` eliminates Pass 2 entirely on concrete tail bytes (`~65–90%` of `1 MiB` chunk output), substituting Pass 1 `body_direct_u8` (`-13.7%` to `-29.7%` total `Ir/B` in W4 Peer 6).
  - When **both** are enabled (`m3a_l2_6a`), `L2` replaces the same 4-way overlap monster inside `body_direct_u8` (tail) and `replay_prefix_bce_crc_stripe` (prefix). The two sites together cover **100%** of decoded bytes (just like `L2` alone did on Pass 2), *not* 200%! However, `6A` removes `replay_prefix_bce_crc_stripe`'s match-copy loop overhead on tail bytes, so the **incremental** `L2` saving on top of `6A` is slightly smaller in absolute `Ir/B` on tail bytes than `L2` alone on Pass 2 — OR comparable if `body_direct_u8` spends a larger fraction of its smaller `Ir` budget in match copy!
  - Forecasted deltas (`1 MiB` chunks, `stream`, relative to `m3a_w3_matched`):

| Slice | W4 `6A`-only `ΔIr` | Forecast `L2`-only `ΔIr` | Forecast `L2+6A` `ΔIr` | Forecast Residual $\epsilon$ |
|---|---:|---:|---:|---:|
| `cg_wd-16` | `-13.7%` | `-4%` to `-6%` | `-16%` to `-18.5%` | `+0.5%` to `+2.0%` (mildly sub-additive) |
| `cg_source-8` | `-14%` to `-22%` | `-3%` to `-5%` | `-16%` to `-25%` | `+0.5%` to `+1.5%` |
| `cg_binary-8` | `-29.7%` | `-6%` to `-9%` | `-33%` to `-36%` | `+1.5%` to `+3.0%` |
| `cg_heldout-docs-8` | `-28.3%` | `-4%` to `-7%` | `-31%` to `-33.5%` | `+1.0%` to `+2.5%` |
| `cg_heldout-elf-l9-8` | `-29.6%` | `-4%` to `-7%` | `-32%` to `-34.5%` | `+1.0%` to `+2.5%` |
| `cg_heldout-logs-l1-8` | `-18.4%` | `-5%` to `-8%` | `-22%` to `-25%` | `+1.0%` to `+2.0%` |

*(At `256 KiB` chunks, tail fraction drops from `~80–90%` to `~45–65%`, so `6A` shrinks to `-2%..-17%` while `L2` stays roughly steady, keeping the interaction residual smaller in absolute terms.)*

---

## 4. `fresh`-Mode `6A` `DLmw` & L3 Pressure Analysis

Why did W4 Peer 6 measure `DLmw` rising **`1.53×–1.73×`** in `fresh` mode?

- **In `stream` mode:** `sink.write_all(&job.tail_buf[WINDOW..WINDOW + job.tail_len])` emits concrete tail bytes directly from the pooled `tail_buf` — **zero** extra copy, `DLmw ≈ 1.04–1.44 B/B` total DRAM (strictly better than `m3a`!).
- **In `fresh` mode:** The caller requires a single contiguous `Vec<u8>`.
  - Without `6A` (`m3a`): Pass 1 writes `(lits, cmds)` (`~0.15–0.30×` of `out_bytes`) → Pass 2 reads `(lits, cmds)` (`DLmr`) and writes `out` (`1.0×` of `out_bytes`). Total DRAM ≈ `1.30–1.60 B/B`.
  - With `6A`: Pass 1 writes concrete tail bytes into `tail_buf` (`~0.8–0.9×` of `out_bytes`) → Pass 2 copies `tail_buf` into `out` (`~0.8–0.9×` write + possible L3-evicted read!) while eliminating `(lits, cmds)` reads (`DLmr` collapses **`-50%` to `-99.9%`**).
  - **Key hardware caveat:** Valgrind Cachegrind simulates a **48 MiB LL cache**, so `8–16 MiB` `cg_*` slices fit in LL during the copy (hiding `DLmr` from `tail_buf` eviction!). On a **20 MiB L3** i9-10900K at `t = 4` with `1 MiB` compressed chunks (`~2.3–6.7 MiB` uncompressed each), 4 active `tail_buf`s total **`9–27 MiB`** — on high-ratio corpora (`wd-64`, `source-32`), `tail_buf` + `out` **will exceed 20 MiB L3** and incur real DRAM read-back on the copy!

**Pre-registered `fresh` `6A` Decision Rule (evaluated at CP3):**
- Keep `6A` ON in `fresh` only if **both**:
  1. Modeled i9-10900K `cyc/B` improves cleanly on `>= 5/6` slices (accounting for both `DLmw` and worst-case `tail_buf` DRAM read-back when `t * chunk_out > 20 MiB`), **AND**
  2. Total DRAM B/B stays `<= 2.2 B/B` (or clearly beats `m3a_plus_l2` in `cyc/B` even under pessimistic cold-L3 DRAM read-back penalty).
- Otherwise gate `6A` to `stream` mode only (keeping `L2` + `lp > lits_safe` + `build_opt` + `L983` ON in both modes).

---

## 5. `+direct_c0` Inside Shared `Condvar` Design

In W4 Peer 1, `direct_chunk0_bypass` ran Chunk 0 in a **separate** `thread::scope` prefetch before starting the main pipeline, creating a mini-barrier (`0.98–1.19×` regression in `stream`).

Here we fold Chunk 0 **directly inside the shared `Condvar` pipeline**:
- `find_chunks_parallel_nibble` runs first as usual so `s[1]` bounds Chunk 0.
- When worker #0 (or any worker) pops `idx == 0` under `DIRECT_C0 = true`, it dispatches `WorkItem::DirectC0(start_bp, stop_bp, slot)` instead of `StartP1`.
- Meanwhile, workers `1..t-1` immediately pop `idx = 1, 2, ...` and execute speculative `StartP1` **concurrently** with Chunk 0 — zero mini-barrier!
- `run_direct_c0` decodes Chunk 0 in 1 pass directly into `slot.tok.tail_buf` starting at `o = WINDOW` with `hist_start = WINDOW` (enforcing `dst > 0 && dst <= o - hist_start` so zero uninitialized window bytes can ever be referenced!). Once `o >= 2 * WINDOW`, the window check reduces to `dst <= o`? Even simpler: keep `let base = WINDOW;` and check `dst == 0 || dst > o - base` (just one subtraction, identical cost!).
- If Chunk 0 hits a false positive (`end_bp != next_bp`), `drain_commits` returns `ContinueFront` and `run_direct_c0_continue` resumes directly in `u8` with `base = WINDOW` (never falling back to `u16` ring!).
- When Chunk 0 commits (`end_bp == next_bp` or `finished`):
  - `drain_commits` copies the trailing `tail_len.min(WINDOW)` bytes into `st.prev_win` (aligned to end of `prev_win` when `tail_len < WINDOW`, setting `st.cur_hist = tail_len.min(WINDOW)`).
  - Because `prefix_len == 0` and `tail_crc` is already finalized inline, `drain_commits` inserts a `WriteJob` **directly into `st.write_map`** — completely bypassing `replay_queue` and `free_out_pool`!
  - Note: in `drain_commits`, check `st.next_seq < st.next_write_seq + cap as u64` (always true for `seq == 0` since `next_write_seq == 0` and `cap >= 1`!).

**Pre-registered `+direct_c0` Decision Rule:**
- **KEEP** if `m3a_l2_6a_c0` strictly reduces `Ir/B`, `DLmw/B` (or `DLmr/B`), and modeled i9-10900K `cyc/B` relative to `m3a_l2_6a` across `>= 5/6` slices at `1 MiB` and `256 KiB` with zero regression in indicative `pipelined_t` A/B.
- **STOP** if gains are negligible (`< 1%` `Ir/B` or `cyc/B`) relative to complexity, or if Chunk 0 latency stalls the commit queue / regresses `cyc/B` or `pipelined_t` A/B.

---

## 6. Verification & Measurement Plan (CP2 & CP3)

- **CP2 (Correctness):**
  - `#![forbid(unsafe_code)]` on `src/lib.rs` and `src/main.rs` (`0 unsafe`).
  - `cargo test --release` unit tests: FP-after-extinction, `32767`/`32768`/`32769` stored-block extinction boundaries, Chunk-0 empty/short/FP/multi-member tests, literal-depleted `lp == lits_len` fast-loop test, strict `gz.len() - 1` RFC 1952 invalid-stream parity.
  - `545/545` adversarial suite (`0 fail, 0 panic, 0 known_gap`) across composed arms.
  - `spectest 1000` (`0 failures`, levels `0..=10`, stored/fixed/dynamic, overlaps, multi-member).
  - Byte-exact SHA-256 + CRC-32 + ISIZE mod 2^32 on all 12 calibration + held-out corpora (`1T/2T/4T`, `fresh` & `stream`).
- **CP3 (Factorial Ablations & Report):**
  - Full Cachegrind matrix (`Ir`, `Dr`, `Dw`, `D1mr`, `D1mw`, `DLmr`, `DLmw`, `Bc`, `Bcm`, DRAM B/B, modeled i9-10900K `cyc/B`) across `{cg_wd-16, cg_source-8, cg_binary-8, cg_heldout-docs-8, cg_heldout-elf-l9-8, cg_heldout-logs-l1-8}` × `{stream, fresh}` × `{1 MiB, 256 KiB}` × 7 arms (`m3a_w3_matched`, `m3a_plus_l2`, `m3a_plus_6a`, `m3a_l2_6a`, `m3a_l2_6a_c0`, `m1_lin_matched`, `m0_branchless_matched`), with explicit interaction residuals.
  - `objdump` ISA table (instructions, panic sites, `memcpy`/`memset` calls) for `body_direct_u8`, `replay_prefix_bce_crc_stripe`, `copy_match_u16`, and `build_opt`.
  - Indicative shuffled paired A/B (`round 0` dropped, log-GM + 95% t-CI, `1T/2T/4T`, `pipelined_t` vs strict `barrier`).
  - Explicit KEEP/STOP verdicts for `+direct_c0` and `fresh 6A` in `REPORT.md`.
