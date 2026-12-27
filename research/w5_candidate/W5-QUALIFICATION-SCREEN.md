# Wave 5 Minimal Post-W3 Bare-Metal Qualification Screen (`W5-QUALIFICATION-SCREEN.md`)

> **Status: PROPOSAL ONLY — NOT QUEUED.**
> Do **not** edit `bench/workstation-queue.txt`, do **not** dispatch to the i9-10900K, and do **not** alter or replace the frozen W3 qualification (`#24`, `ready/bench-i9-race` @ `9b840c08de0b11a959e533c5fa09e1dfc7d12af2`).
> This screen is strictly **gated AFTER W3 `#24` concludes** and measures **only surviving Wave 5 routes**.

## 1. Surviving Routes Eligible for Physical Screening

| Route | Mode / Threads | Candidate Path | Primary Comparator(s) | Screening Verdict Needed |
|---|---|---|---|---|
| **1T Direct** | `stream` & `fresh`, `t = 1` | `w5_direct_1t` (`L2` + `L4 192 KiB` stream / `ISIZE` prealloc fresh) | `w3_fast_bce_direct`, `igzip -dc`, `libdeflate-gunzip -dc` | Does `w5_direct_1t` beat `w3_fast_bce_direct` and close/beat `igzip` / `libdeflate` on Comet Lake? |
| **2T Asymmetric Split** | `stream` & `fresh`, `t = 2`, `C >= 1 MiB` | `w5_split_direct_2t` (`f* = 0.61`, `L2` + `6A`) + `w5_split_direct_2t_barrier` ablation | `w3_m3a_lin_composed` (`t = 2`), `w5_direct_1t` (`t = 1`), `w5_decoupled_spsc_2t` (`t = 2`) | Confirm active-2T gain over `1T direct`, `W3 M3a`, and `Barrier` (`Pipelined < Barrier`) on bare metal. |
| **High-Thread Stream** | `stream`, `t ∈ {4, 10, 20}` | `w5_highthread` (`M3a-lin R192K + L2 + 6A`, `DIRECT_C0 = false`, `cap = t + 2`) | `w3_m3a_lin_composed` (`t ∈ {4, 10, 20}`), `w5_highthread_barrier` (`t = 4`) | Confirm `L2 + 6A + repaired_finder` streaming speedup vs W3 without DRAM saturation regression. |

### Explicitly Excluded from Promotion (Not Qualified Here)
- **`fresh` high-thread (`t >= 3`):** Retains W3 `m3a_lin_composed` (guarded by `repaired_gzip`) inside `decode_fresh_w5_candidate` because `decode_fresh_w5` still showed `DLmw +4.84%..+14.66%` regressions on `cg_heldout-docs-8`, `cg_heldout-elf-l9-8`, and W3 `source.tar.gz`.
- **Stopped mechanisms:** `L1`, `6B`, `6C`, `2-lit`, `5A/5C`, `5B` 2-step, `L983_FIX` / `UNCOND_DIST_REFILL`, `DIRECT_C0` (default off), and `2T CRC-offload`.
- **`w5_decoupled_spsc_2t`:** Opt-in control only (not default; trails `Split-Direct 2T`).

## 2. Budget & Corpus Set (`<= 30 minutes` total wall-clock on i9-10900K)

- **Host:** Intel Core i9-10900K (10C/20T, DDR4-3200 dual-channel, pinned turbo/governor, idle background).
- **Exact binary:** Single release build of `upigz_w5_candidate` (`-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, zero PGO, `#![forbid(unsafe_code)]`) exposing W5 and W3 reference arms side-by-side.
- **Corpora (all pinned by SHA-256 on `bench-data`):**
  - Steady-state: `wd-256.json.gz` (or `wd-race` if present on host), `source-32.tar.gz`, `binary-32.tar.gz`, `heldout-docs.tar.gz`, `heldout-elf-l9.tar.gz`, `heldout-logs-l1.tar.gz`.
  - W3 qualification archives: `source.tar.gz` (`chunk = 256 KiB`), `binary.tar.gz` (`chunk = 1 MiB`).
  - Boundary / defect guards (correctness + timing sanity, **never** pooled into normal-corpus means): `heldout-small-1m.tar.gz` (`256 KiB`), `heldout-multimember.gz` (`64 KiB`), `heldout-stored.gz` (`1 MiB`).
- **Estimated wall-clock budget:**
  - Pre-flight SHA-256 + `verify 500` + `A/A` noise gate: **~3 min**.
  - `1T` direct + CLI (`w5_direct_1t`, `w3_fast_bce_direct`, `igzip`, `libdeflate`, 1 warmup + 7 shuffled paired rounds): **~6 min**.
  - `2T` Split-Direct + Barrier + SPSC + W3 `M3a` (1 warmup + 7 paired rounds, printing/asserting `SplitStats`): **~7 min**.
  - `4T / 10T / 20T` `stream` (`w5_highthread` vs `w3_m3a_lin_composed`, plus `w5_highthread_barrier` at `t = 4`, 1 warmup + 5 paired rounds): **~10 min**.
  - Margin / thermal cooldown: **~4 min** (total **<= 30 min**).

## 3. Noise Gate, Measurement Protocol & Stop Rules

1. **A/A Noise Gate (mandatory before accepting any ratio):**
   - Run 7 paired rounds of `w3_m3a_lin_composed` vs `w3_m3a_lin_composed` (`t = 1` and `t = 4`, `wd-256` or `wd-64`).
   - Proceed only if the geometric-mean ratio lies in **`[0.95, 1.05]`** and the 95% CI width is `<= 0.08`. Otherwise pause and check background load / thermal throttling.
2. **Active-2T & Barrier Assertions:**
   - Record `stdout` `SplitStats` for every `2T` run; verify `split_hits >= 1`, `prefix_bytes > 0`, `suffix_a_bytes + suffix_b_bytes > 0` on all non-embedded-gz `>= 1 MiB` corpora, `barrier_syncs == split_hits` on `Barrier`, and `barrier_syncs == 0` on `Pipelined`.
3. **Minimal CLI RSS Launcher (avoiding parent RSS inheritance):**
   - On bare-metal i9, measure CLI wall-clock and true child `ru_maxrss` via `/usr/bin/time -v` (or a tiny static C/Rust wrapper using `wait4`) piping stdout to `/dev/null`; avoid Python launchers because even a bare `python3 -c` child carries a `~9.4 MiB` `fork()` `ru_maxrss` floor. Verify `zcat` SHA-256 against `gzip -dc` once per `(corpus, t)` before timing.
4. **Strict Separation of `stream` vs `fresh`:**
   - Never combine `stream` and `fresh` into one mean. Report `fresh` call-only and `drop_included` separately (`4 KiB`, and `THP` only if explicitly labelled).
5. **Promotion / Stop Rules (per route, independent):**
   - **Promote `1T` `w5_direct_1t`** if paired GM ratio `< 0.97` vs `w3_fast_bce_direct` (CI95 upper `< 1.00`) across normal corpora with zero regressions `> 1.03` and RSS `<= W3 direct`.
   - **Promote `2T` `w5_split_direct_2t`** if paired GM ratio `< 0.95` vs `w5_direct_1t` (`1T`) AND `< 0.97` vs `w3_m3a_lin_composed` (`2T`), and `Pipelined <= Barrier`. Otherwise default `t = 2` to `w5_direct_1t` or W3 `M3a`.
   - **Promote `t >= 4` `stream` `w5_highthread`** if paired GM ratio `< 0.97` vs `w3_m3a_lin_composed` (`stream`, CI95 upper `< 1.00`) at `t ∈ {4, 10, 20}` with `rss <= 1.15 * W3`. Otherwise retain W3 `M3a`.
   - **Hard STOP** on any SHA-256 mismatch, panic, or `> 1.05` unexplained regression on normal corpora.
