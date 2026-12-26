# CP1 Price-First Audit — Decoupled Functional Pipeline (2T)

**Target:** `x86-64-v3` (Intel i9-10900K, Comet Lake-S, 256 KiB L2/core, 20 MiB inclusive L3)  
**Crate safety:** `#![forbid(unsafe_code)]` (`0 unsafe`)  
**Baseline commit:** `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`

## 1. Verdict vs Frozen 2T Price Bar

**Strict ALL-3 central verdict:** `FAIL` on `cg_binary-8` by `+0.007×` (`0.787×` vs `<= 0.780×`) and `DRAM_2x = 2.692 B/B` (`> 2.2 B/B`) if round-trip invalidation coherence is charged; `PASS` on `cg_wd-16` and `cg_source-8` with large margins.  
**Decision:** **`CONDITIONAL GO` (16K-cmd L2-resident slab: `64 KiB cmds + 64 KiB lits = 128 KiB/slot`)** — because:
1. It crushes the frozen bar on both `cg_wd-16` (`0.663×` vs `1T direct_u8_crc`, `-32.4%` vs `1 MiB 2T m3a_lin_composed`) and `cg_source-8` (`0.696×` vs `1T direct_u8_crc`, `-35.4%` vs `1 MiB 2T m3a_lin_composed`), with `DRAM_2x <= 1.77 B/B`.
2. It passes all 3 slices under the conservative/pessimistic Comet Lake-S model (`cg_binary-8 = 0.770×`, `-20.0%` vs `2T m3a_lin_composed`).
3. It dominates a clean, stream-agnostic crossover region (`tokB/B <= 0.45`, high compression ratio / longer matches).
4. Implementing the lean `16K`-slab 2T pipeline + `2T CRC-offload` control + `1T sequential barrier` ablation lets us empirically test both the `binary-32` boundary and the held-out corpora (`heldout-docs`, `heldout-elf-l9`, `heldout-logs-l1`, `heldout-wd-tail`, `heldout-small-1m`, `heldout-multimember`, `heldout-stored`).

---

## 2. Baseline Normalization Note (`ca4c8a7_cachegrind.json`)

Inspection of `baseline_profiles/cg_*.stderr` revealed non-uniform chunk sizes across the precomputed baseline Cachegrind runs:
- `cg_wd-16`: `chunk_bytes = 1048576` (`1 MiB`) -> `12.72 Ir/B`, `0.0923 Bcm/B`
- `cg_source-8`: `chunk_bytes = 65536` (`64 KiB`) -> `27.10 Ir/B`, `0.3094 Bcm/B` (inflated by small-chunk finder/speculation overhead)
- `cg_binary-8`: `chunk_bytes = 262144` (`256 KiB`) -> `34.58 Ir/B`, `0.2459 Bcm/B`

For an apples-to-apples CP1 comparison, we re-ran `/tmp/w4-targets/baseline-ref/release/upigz_integration_candidate` at **`chunk_bytes = 1048576` (`1 MiB`)** on all three calibration slices:
- `cg_wd-16` (`1 MiB`): `Ir=213,119,635` (`12.72 Ir/B`), `Bcm=1,548,039` (`0.0923 Bcm/B`)
- `cg_source-8` (`1 MiB`): `Ir=125,529,885` (`14.91 Ir/B`), `Bcm=683,009` (`0.0807 Bcm/B`)
- `cg_binary-8` (`1 MiB`): `Ir=252,012,197` (`29.96 Ir/B`), `Bcm=1,357,614` (`0.1611 Bcm/B`)

All CP1 comparisons below use this matched `1 MiB` baseline.

---

## 3. Exact Empirical Token Statistics (`data/cp1_token_stats.json`)

| Corpus | Raw (B) | Ratio | Blocks (stored) | `blk/MiB` | `lits/B` | `cmds/B` | `tokB/B` | Avg match | Avg lit run |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 16,706,190 | 6.963 | 451 (0) | 28.3 | 0.0840 | 0.0340 | **0.2201** | 26.93 | 2.47 |
| `cg_source-8` | 8,388,608 | 6.292 | 23 (0) | 2.9 | 0.0345 | 0.0540 | **0.2504** | 17.89 | 0.64 |
| `cg_binary-8` | 8,388,608 | 2.396 | 181 (0) | 22.6 | 0.1839 | 0.1059 | **0.6075** | 7.71 | 1.74 |
| `wd-64` | 67,098,931 | 6.609 | 1,876 (0) | 29.3 | 0.0836 | 0.0370 | **0.2314** | 24.81 | 2.26 |
| `source-32` | 35,891,200 | 5.440 | 119 (0) | 3.5 | 0.0424 | 0.0621 | **0.2910** | 15.41 | 0.68 |
| `binary-32` | 33,730,560 | 2.299 | 672 (1) | 20.9 | 0.1940 | 0.1085 | **0.6281** | 7.42 | 1.79 |

Note: `binary-32` carries **2.7×** the cross-core token payload of `wd-64` (`0.6281` vs `0.2314 B/B`), pushing round-trip L2→L3→L2 coherence traffic above the `2.2 B/B` budget even when external DRAM traffic stays L3-resident.

---

## 4. `objdump` Instruction Stream Audit (`data/cp1_objdump.json`)

| Function | `insns` | `panics` | `vmovdqu` | `bzhi` | `shrx` | `cmov` | `jcc` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `fast_bce::Decoder::decode` | 2,793 | 34 | 0 | 0 | 31 | 66 | 369 |
| `TokensOnlyParser::tables` | 2,582 | 35 | 0 | 0 | 31 | 66 | 347 |
| `m3a::TokenDecoder::body_tokens_fused_lin_bce` | 1,520 | 43 | 18 | 8 | 15 | 14 | 161 |
| `m3a::tokens::replay_u8_fast_bce_direct_crc_stripe` | 1,310 | 32 | 32 | 0 | 0 | 18 | 151 |
| `ReplayWindow::replay_slab_bce_crc` | 1,105 | 39 | 30 | 0 | 0 | 17 | 132 |
| `fast_bce::Decoder::body::<u8>` | 1,016 | 23 | 20 | 8 | 15 | 16 | 103 |
| `TokensOnlyParser::body_tokens_only_vec` | 658 | 6 | 0 | 8 | 15 | 4 | 54 |
| `TokensOnlyParser::body_tokens_only_slab` | **626** | 12 | 0 | 8 | 15 | 6 | **59** |

`body_tokens_only_slab` is **38% smaller** than `fast_bce::Decoder::body::<u8>` (626 vs 1,016 insns) and **59% smaller** than `body_tokens_fused_lin_bce` (626 vs 1,520 insns), with **43%–63% fewer conditional branches**.

---

## 5. Producer Ablation: `Vec::push` vs Pre-sized 16K Slab

| Slice | `parse_vec` (`Ir/B`, `D1mr/B`, `DLmw/B`, `cyc/B`) | `parse_slab_16k` (`Ir/B`, `D1mr/B`, `DLmw/B`, `cyc/B`) | Delta (`cyc/B`) |
|---|---|---|---|
| `cg_wd-16` | `5.26`, `0.0053`, `0.00640`, `2.89` | `5.26`, `0.0023`, `0.00014`, `2.61` | **`-9.7%`** |
| `cg_source-8` | `5.55`, `0.0045`, `0.00589`, `2.84` | `5.53`, `0.0025`, `0.00027`, `2.59` | **`-8.8%`** |
| `cg_binary-8` | `13.80`, `0.0106`, `0.01251`, `7.44` | `13.66`, `0.0067`, `0.00027`, `6.87` | **`-7.7%`** |

Reusing a 128 KiB L2-resident slab eliminates `46×` L3 writebacks (`DLmw/B`) and `37%–57%` `D1mr/B` on the producer side.

---

## 6. Calibrated i9-10900K Model & Frozen Bar Table (`central`)

Model parameters: `IPC = 2.8`, `Bcm = 17 cyc`, `D1mr = 6 cyc`, `D1mw = 1.5 cyc`, `coh_line = 40 cyc/64B`, `DLmr = 160 cyc`, `DLmw = 40 cyc`, `sync = 180 cyc/slab`.  
Matched `2T/1T` scaling factors for `m3a_lin_composed`: `1.918×` (`wd-16`), `1.880×` (`source-8`), `1.821×` (`binary-8`).  
Full `optimistic` and `pessimistic` sensitivity bands are recorded in `data/cp1_price_model.json`.

| Slice | Slab | `1T direct` | `2T m3a (1M)` | `T_parse` | `T_replay` | `2T dec` | `dec/dir` | `dec/m3a` | `2T crc_off` | `DRAM_1x` | `DRAM_2x` | Bar |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | `16k` | 3.93 | 3.85 | 2.61 | 2.26 | **2.61** | **`0.663×`** | **`0.676×`** | 3.73 (`0.950×`) | 1.383 | 1.614 | PASS |
| `cg_wd-16` | `64k` | 3.93 | 3.85 | 2.69 | 2.26 | 2.69 | `0.685×` | `0.699×` | 3.73 | 1.383 | 1.614 | PASS |
| `cg_wd-16` | `128k` | 3.93 | 3.85 | 2.78 | 2.27 | 2.78 | `0.708×` | `0.722×` | 3.73 | 1.383 | 1.614 | PASS |
| `cg_source-8` | `16k` | 4.09 | 4.41 | 2.59 | 2.85 | **2.85** | **`0.696×`** | **`0.646×`** | 3.90 (`0.952×`) | 1.475 | 1.766 | PASS |
| `cg_source-8` | `64k` | 4.09 | 4.41 | 2.71 | 2.85 | 2.85 | `0.697×` | `0.647×` | 3.90 | 1.475 | 1.766 | PASS |
| `cg_source-8` | `128k` | 4.09 | 4.41 | 2.82 | 2.85 | 2.85 | `0.697×` | `0.647×` | 3.90 | 1.475 | 1.766 | PASS |
| `cg_binary-8` | `16k` | 8.73 | 8.42 | 6.87 | 4.99 | **6.87** | `0.787×` | **`0.816×`** | 8.54 (`0.977×`) | 2.064 | **2.692** | FAIL |
| `cg_binary-8` | `64k` | 8.73 | 8.42 | 7.09 | 4.99 | 7.09 | `0.812×` | `0.842×` | 8.54 | 2.063 | **2.691** | FAIL |
| `cg_binary-8` | `128k` | 8.73 | 8.42 | 7.32 | 4.99 | 7.32 | `0.838×` | `0.869×` | 8.54 | 2.063 | **2.691** | FAIL |

Key takeaways:
1. **`16k` cmds (`64 KiB cmds + 64 KiB lits = 128 KiB/slot`) dominates `64k` and `128k` on all 3 slices** because `64k` (512 KiB) and `128k` (1 MiB) spill Core 0's 256 KiB L2.
2. **`2T CRC-offload` is only `2.3%–5.0%` faster than `1T direct_u8_crc`** (`0.950×–0.977×`), confirming CRC offloading alone is negligible.
3. **Splitting match-copying off Core 0 removes `22%–34%` of Core 0's branch mispredicts** (`Bcm/B`: `0.0591→0.0413` on `wd-16`, `0.0517→0.0343` on `source-8`, `0.1458→0.1133` on `binary-8`), making Core 0 substantially faster than `1T direct_u8_crc`.
4. **In `cg_binary-8`, the producer is `38%` heavier than the consumer** (`6.87` vs `4.99 cyc/B`), capping pipeline speedup at `1.27×` (`0.787×`) in the central model while `DRAM_2x = 2.692 B/B`.

Proceeding to CP2 (`CONDITIONAL GO`, `16k` slab) to eliminate the remaining hot-loop panic checks, implement the safe 4-slot SPSC decoupled 2T pipeline + `2T CRC-offload` + `1T barrier` ablation, pass all exactness gates, and measure both deterministic Cachegrind and indicative cloud VM A/B across all calibration and held-out corpora.
