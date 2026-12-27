# Wave 6 Algorithmic Inventor Swarm — Final Report (`research/w6-algo-swarm@c90c559`)

**Frozen candidate:** `c90c559761ae90a319c90d8e42732aa94c77a5c6` (`research/w6_algo_swarm/w6_candidate`, `#![forbid(unsafe_code)]`, zero edits after freeze)  
**Comparison baselines:** W3 (`ca4c8a7c`), W5 (`cc8d2643`), `w6-discovery` (`08209bd`, `w6_stream_ht` FixedCaller / `w6_candidate` AdaptiveW6), `pay_once_fresh` (`3eeefa0`)  
**Base & foundation:** `research/cfar-perf-interface@6b02c4e`, Lean `Upigz.*`, frozen CFAR v2 primitive prices (`frozen_primitive_prices_v2.json`)  
**Constraints respected:** zero changes outside `research/w6_algo_swarm/` and `docs/journal/2026-12-27-w6-dual-ir-algo-swarm.md`; zero workstation queue edits; zero `ready/*` tags; zero production merges; zero heavy CI. All wall-time numbers are **4-vCPU Xeon 8581C cloud VM, indicative only**.

---

## 1. Executive Summary & Defensible Route Selection

We ran five independent algorithmic inventors and three independent adversarial reviewers to invent genuinely new representations for LZ77 ancestry, boundary windows, token streams, and direct output. Two mechanisms survived adversarial review and were frozen together at `c90c559` as a safe-Rust dual-IR decoder (`Palette-Direct` + `SF-TOK` + `DirectC0`).

After freezing, an independent audit verified binary identity, `408/408` unseen parity checks, `470/470` Adv 3 stress checks (`47` `.gz` files), `545/545` adversarial checks, `7/7` red-team/spectest tests, exact raw Cachegrind arithmetic (`204/204`, `0` diff), and **caught a critical upstream corpus contamination bug**: `val2-pylib-10` shares **`59.37%` tar-file bytes (`53.30%` CDC)** with calibration `cg_source-8`, and `w3_source` shares **`61.84%` (`28.53%` CDC)** with calibration `source-small`. We disqualify both from primary strictly-disjoint unseen headlines (**Strictly Disjoint 10** primary; All 12 flagged alongside).

We also compared both mechanisms separately against the two strongest sibling architectures developed concurrently: **`w6_stream_ht` (`08209bd`)** in `stream` mode and **`pay_once_fresh` (`3eeefa0`)** in `fresh` mode.

### Defensible Route Verdict Matrix

| Mode | Route | Verdict | Defensible Basis (Strictly Disjoint 10 Unseen Real Corpora, `t = 4`) |
|---|---|---|---|
| **`fresh` (`t >= 3`)** | `w6_candidate` (Dual-IR) | **REJECT** | `pay_once_fresh` wins **7-3 `Ir/B`**, **9-1 `LLd/B`/`DLmr`/`DLmw`**, **7-3 `Bcm/KB`**, **5-0 Adv 3 stress `Ir/B`**, **4-0 `minflt`**, **7-0 idle-VM wall time** (`13×` faster `Ir` on stored, `2×` on multimember). Avoids `F9` slab write amplification and Two-Scope respawn. |
| **`fresh` (`t >= 3`)** | `w6_palette` (`Palette-Direct`) | **REJECT** | Loses **3-7 `Ir/B`**, **2-8 `D1m/B`**, **1-9 `LLd/B`/`DLmr`/`DLmw`**, **0-7 idle-VM wall** vs `pay_once_fresh`. |
| **`fresh` (`t >= 3`)** | `w6_sftok` (`SF-TOK`) | **REJECT standalone; OPTIONAL low-priority graft** | Standalone loses **2-8 `Ir/B`**, **1-9 `LLd/B`/`DLmr`/`DLmw`**, **0-7 idle-VM wall** vs `pay_once_fresh`. Only positive angle: `D1m/B` wins **6-4** (`-5%..-9%` on dynamic streams), warranting at most a future graft inside `pay_once_fresh`'s single-scope recycled `TokenBuf`. |
| **`stream` (`t >= 3`)** | Standalone `w6_candidate` / `w6_palette` / `w6_sftok` | **REJECT as drop-in replacement** | Lacks `w6_stream_ht`'s `W6-M4(b0)` SWAR stored finder (`+278.1%` Ir on `val2-stored-6`, `+49.4%` on `val2-mixed-stored-dyn-6`) and `W6-M2` worker cap/wakeups (`+9.5%` on `val2-multimember-large`), increases `DLmw` (`1-9` to `2-8`), and trails `w6_stream_ht` on idle-VM wall time (`0-7` `w6_cand`/`w6_pal`, `2-5` `w6_sftok`). |
| **`stream` (`t >= 3`)** | **`SF-TOK` (`RingFreeTok` graft onto `w6_stream_ht`)** | **PRIMARY SURVIVOR (composable graft)** | Cuts `Ir/B` by **`-2.8%` to `-11.8%`** and `D1m/B` strictly **above `w6_stream_ht`** on **all 5/5** non-bypassed dynamic disjoint corpora (`val2-dense-l9-10 -11.8%`, `val2-jsonl-16 -9.9%`, `val2-docs-12 -9.1%`, `val2-fast-l1-10 -3.1%`, `w3_binary -2.8%`) and `3/5` Adv 3 stress workloads; zero alphabet assumptions; lower `DLmw` than `w6_palette`; beat `w6_stream_ht` in VM wall on `w3_binary` (`-7.5%`) and `val2-docs-12` (`-1.3%`). |
| **`stream` (`t >= 3`)** | **`Palette-Direct` (graft onto `w6_stream_ht`)** | **SECONDARY CONDITIONAL (downgraded)** | Huge calibration wins (`-20.0%` to `-24.4%` Ir, `-48.5%` to `-50.5%` D1m vs `w6_stream_ht`), **but** after disqualifying contaminated `val2-pylib-10`, fired `>5%` on **only one** strictly disjoint corpus (`val2-fast-l1-10`: `20.2%` pal, `-4.8%` Ir vs `w6_stream_ht`, `6` collisions, `4` bailouts, `+37%` `DLmw`). Not falsified (synthetic JSONL does not collapse; `val2-pylib-10` was mis-constructed), but **unproven on disjoint real structured text/code** pending a clean corpus test. |

**Bottom line:** On **calibration**, `w6_candidate` beat `pay_once_fresh` **3-0** (`fresh`) and `w6_stream_ht` **2-1** (`-24.4%`/`-20.0%`, `stream`). On **strictly disjoint unseen corpora**, `pay_once_fresh` decisively wins `fresh` and `w6_stream_ht` anchors `stream`. The **one clean, defensible surviving algorithmic mechanism from this swarm** is **`SF-TOK` (`RingFreeTok`) as a composable streaming graft onto `w6_stream_ht`**, with **`Palette-Direct`** retained only as a **secondary conditional experiment** gated on a genuinely disjoint real structured-text/code corpus.

---

## 2. Baseline Failure Anatomy & Calibration Census

From [`FAILED_MECHANISMS_AND_CHARTER.md`](FAILED_MECHANISMS_AND_CHARTER.md) and [`CALIBRATION_DOM_DECAY.txt`](CALIBRATION_DOM_DECAY.txt):

- **Baseline gap vs `direct_1t` (`t=4`):** W3 `m3a_lin_composed` and W5 `w5_highthread` pay `1.52×–2.42×` `direct_1t`'s `Ir/B` across `cg_wd-16` (`12.78 / 10.70` vs `5.83`), `cg_source-8` (`14.93 / 10.50` vs `6.17`), and `cg_binary-8` (`30.06 / 21.33` vs `14.06`).
- **Previously refuted mechanisms avoided:** `M0` full-chunk `u16` (`5.66 B/B` DRAM), `M1` double Huffman, `M2a/b/c` per-byte bitmaps & refcounts (`3.48–3.96×`), `M3a-Ring64k` wrap masking, `M3b` full-stream backward `Φ_k`, `M3c` `rev4k` jump-backward (IPC collapse `8.85` vs `13.56 GIr/s`), `M4` parallel Blelloch compose, `5A/5B/5C`, `6B/6C`, `L1`, `W5 F9` (`tail_buf -> out` double-write), `2T CRC-offload`, `unsafe MaybeUninit`, outlined `transition_direct`.
- **Calibration `|activeDom|` decay census (`CALIBRATION_DOM_DECAY.txt`):**
  - `cg_wd-16` (`1024K` chunks): `|activeDom|` decays from `3,401–4,991` at `32 KiB` to `<= 84` by `128–384 KiB` and `6–15` at chunk end, while `161–166 / 256` byte values never occur in literals (`U_free`).
  - `cg_source-8` (`512K` chunks): decays to `<= 73–100` by `384–512 KiB` (`158–159 / 256` unused).
  - `cg_binary-8` (`512K` chunks): `0 / 256` unused (`U_free = 0`), **but** exact extinction (`K = 0`) occurs by `64–1024 KiB` across all 6 chunks.

---

## 3. Swarm Invention & Adversarial Audit Matrix

Five independent inventors worked strictly on calibration corpora (`CP2`, `fd58b16`), followed by three independent red-team auditors (`CP3`, `0b9b249`, full matrix in [`DECISION_RECORD.md`](DECISION_RECORD.md)):

| Mechanism | Inventor(s) | Adv 1 (Semantics) | Adv 2 (Cost/DRAM) | Adv 3 (Worst-Case) | Verdict |
|---|---|---|---|---|---|
| `DIOP-IBP` (in-place placement + cut-bridge compaction) | `inv2` | KILL (5 counterexamples) | KILL (`234.8 Ir/B` shift, `5.9–7.4 B/B` DRAM) | KILL (`527 KB` silent corruption on `cg_wd-16`, `497%` ISIZE bomb) | **KILLED (3-0)** |
| `Adaptive TailPhi` (suffix `TailRing` + max-heap trace) | `inv3` | COND-GO | KILL (dominated by `SF-TOK`) | KILL (`+54.8% Ir/B`, `+69.6%` wall cliff on L1 JSON) | **KILLED (2-1)** |
| `FD-PR` `u8` Palette-Ring | `inv5` | COND-GO | KILL (`<3%` gain, `+2%` regression) | *(superseded)* | **KILLED (`u8` ring)**; salvaged `DirectC0-in-out` |
| **Hardened `Palette-Direct`** | `inv1–5` | COND-GO (`8` guards) | COND-GO (`clean_slice`, `16 KiB` L1 sink) | COND-GO (`PAL_COLL = 1<<12`, `arb_cmp{4,8,16}`, `max_bailouts=1`) | **SURVIVOR #1 (frozen in `c90c559`)** |
| **`SF-TOK`** (Ring-Free L1-Slab Token IR + `DirectC0`) | `inv4` | GO (`lit_run`, `in_end`, last-chunk gate) | COND-GO (`f*(N,t)`, `t<=10`) | GO (only zero-cliff universal mechanism) | **SURVIVOR #2 (frozen in `c90c559`)** |

*Self-killed during invention:* `inv5` disproved Pass-1 `GF(2)[x]/(P(x))` CRC basis accumulation (`7.506 Ir/B`, `409.6K Bcm` at 30% taint) vs 16 KiB L1-hot stripe-fused `crc32fast::update` + `crcCombine` (`0.298 Ir/B`).  
*Abandoned during calibration before CP4:* `highbit_only_markers` 64-byte `u64` OR-skip regressed `lut256_inplace` from `19.65M -> 24.27M Ir` (`+4.62M Ir`, `+180K Bcm`) on `cg_wd-16` JSON and was reverted.

---

## 4. Frozen W6 Dual-IR Architecture (`c90c559`) & Invariants

All code lives in [`research/w6_algo_swarm/w6_candidate/`](w6_candidate/) (`#![forbid(unsafe_code)]`, zero `unsafe` hits):

- **[`body_clean_slice`](w6_candidate/src/w6/decoder.rs#L506):** Register-lean `u8` decoder modeled on `direct_1t::body_u8` with reversible literal collision bit `PAL_COLL = 1 << 12` (never collides with `SUB/EOB/EXC/LIT`). Handles dynamic, fixed, and stored blocks uniformly.
- **Hardened `Palette-Direct` ([`palette.rs`](w6_candidate/src/w6/palette.rs), [`run_chunk_bridge_palette`](w6_candidate/src/w6/decoder.rs#L2201)):** Phase A uses L2-resident `192 KiB` `RingLinear` (`98,304 u16` entries, milestone stride `65,214`). At `64 KiB` milestones post-`p_1 >= 32,768`, checks `window_is_concrete_early_exit` (`K == 0` -> Phase C concrete) or `census_window_u16` (`1 <= K <= min(128, |U_free| - 16)` -> Phase B on recycled `512 KiB` immutable-sealed slabs). Guards: `MAX_COLLISIONS = 4`, `REMAP_COOLDOWN = 32,768`, `MAX_BAILOUTS = 1`, `ContinueFront` safe recovery, single-pass `16 KiB` L1-hot [`arb_cmp_to_dst`](w6_candidate/src/w6/palette.rs#L533) (`K <= 4/8/16`) and [`lut256_to_dst`](w6_candidate/src/w6/palette.rs#L579) with `.bot` short-history bounds checks (immune to `H[w_r] ∈ P` aliasing).
- **`SF-TOK` ([`body_tokens_ringfree`](w6_candidate/src/w6/decoder.rs#L830), [`is_ringfree_chunk`](w6_candidate/src/w6/pipeline.rs#L126)):** Assigns `RingFreeTok` to the last chunk (`!bounded_by_candidate`) and finite-`N` interior wave boundaries (`idx % t == 0`, `n_chunks > t + 2`, `3 <= t <= 10`). Runs an 11-register L1-slab token constructor (`lit_slab` 4K + `cmd_slab` 1K -> `TokenStream`), eliminating `RingLinear(u16)`, `phi[32K]`, and rewinds completely.
- **`DirectC0` & `fresh` Two-Scope pipeline ([`run_direct_c0_stream`](w6_candidate/src/w6/decoder.rs#L1606), [`decode_fresh_member_palette_pipelined`](w6_candidate/src/w6/pipeline.rs#L2224)):** Chunk 0 decodes 1-pass directly into a `192 KiB` ring (`stream`) or bomb-safe `calloc` `out` (`fresh`). In `fresh`, `w6_candidate`/`w6_palette` spawn two thread scopes per member and allocate `512 KiB` slabs (`cap = t + 2`), writing concrete resolved bytes to disjoint `&mut out[off..]` slices via `split_at_mut`.

---

## 5. Independent Audit Summary (`audit/AUDIT_REPORT.md`)

| Audit Check | Result | Key Detail |
|---|---|---|
| Binary identity & source freeze | **PASS** | `git diff c90c559` empty; `corpus_split_v2.json` clean; `0` `unsafe` hits; `884ce676...e941` matched after rebuild check; fresh worktree rebuild `293/293` identical symbol sizes, `17/17` verify match. |
| Unseen parity (`17 × 4 × {1,2,4} × {stream,fresh}`) | **PASS** | **`408/408`** SHA-256 + length exact vs `gzip -dc` (supersedes unlogged inline "170/170" claim). |
| Adv 3 stress parity (`47` `.gz` files) | **PASS** | **`470/470`** exact vs `gzip -dc` (pre-freeze stress suite, **NOT** holdout). |
| Adversarial & red-team tests | **PASS** | **`545/545`** `adv` (`0 fail, 0 panic, 0 gap`) + **`7/7`** `cargo test --release`. |
| Cachegrind arithmetic & determinism | **PASS** | `255` raw `.cg` files, **`204/204` exact (`0` diff)**; 4-cell rerun `Ir` drift `0.0000%..0.3181%` (`Bcm/KB` header prints KiB incl. `Bim`). |
| Calibration/holdout non-overlap | **FAIL (`15/17` clean)** | **`val2-pylib-10`**: `59.37%` tar (`390/616` files, `53.30%` CDC) vs `cg_source-8` (`build_v2_validation_corpora.py:143` stopped inside `/usr/include`); **`w3_source`**: `61.84%` tar (`73/222`, `28.53%` CDC) vs `source-small`. Other 15 corpora clean (`0.00%` tar, `<= 0.091%` CDC). |
| Idle-VM timing reproduction | **PARTIAL** | `12/14` (`85.7%`) sign match vs original `eval_unseen.py` (2 flips both overlapping IQRs); `eval_unseen.py` omitted raw per-round samples; `none`-subtraction distorts short decodes (`val2-fast-l1-10 stream`). |

---

## 6. Matched Results Tables (`t = 4`, Cachegrind `--fair-sched=yes`, `I1=32K D1=32K LL=20M`, minus `none`)

### 6.1 Calibration Cachegrind (`CALIBRATION_W6_CG.json`, `cb = 262144`)

| Corpus | Mode | `W3` Ir/B | `W5` Ir/B | `w6_ht`/`PO` Ir/B | `w6_cand` Ir/B | `w6_pal` Ir/B | `w6_sftok` Ir/B | `cnd` vs `W5` | `cnd` vs `ht`/`PO` | `cnd` D1m/B |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `stream` | 13.34 | 12.64 | 13.21 | **9.99** | 10.06 | 11.79 | -21.0% | -24.4% | 0.0685 (-44.8%) |
| `cg_wd-16` | `fresh` | 12.39 | 12.38 | 10.09 | **9.74** | 9.77 | 10.83 | -21.3% | -3.5% | 0.0739 (-44.0%) |
| `cg_source-8` | `stream` | 17.29 | 16.07 | 15.90 | **12.72** | 12.82 | 14.42 | -20.9% | -20.0% | 0.0723 (-43.3%) |
| `cg_source-8` | `fresh` | 16.30 | 16.24 | 13.86 | **12.57** | 12.68 | 13.63 | -22.6% | -9.4% | 0.0760 (-45.3%) |
| `cg_binary-8` | `stream` | 34.80 | 31.56 | 30.69 | 30.78 | **30.02** | 30.65 | -2.5% | +0.3% | 0.1698 (+9.1%) |
| `cg_binary-8` | `fresh` | 34.04 | 33.88 | 30.94 | 29.93 | **29.45** | 31.43 | -11.7% | -3.3% | 0.1569 (-13.7%) |

*Cross-binary sanity:* `w6-discovery` `w5_highthread` vs `ref-w5` `w5_cand`: `-0.05%` (`cg_wd-16`), `+0.03%` (`val2-pylib-10`), `-0.41%` (`w3_binary`). `pay_once` `w3_m3a` vs `ref-w3` `m3a_lin_composed`: `+0.32%`, `+0.43%`, `+0.18%`.

### 6.2 Stream Mode — Strictly Disjoint 10 Primary + 2 Flagged (`w6disc_reconcile/SUMMARY.md`, `cb = 262144`)

| Corpus | `W3` Ir/B | `W5` Ir/B | `w6_ht` Ir/B | `w6_cand` Ir/B | `w6_pal` Ir/B | `w6_sf` Ir/B | `cnd/ht` | `sf/ht` | `pal/ht` | `ht` D1m | `cnd` D1m | `ht` DLmw | `cnd` DLmw |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `val2-docs-12` | 17.08 | 16.24 | 16.50 | 15.43 | 16.03 | **14.99** | -6.5% | **-9.1%** | -2.8% | 0.1525 | 0.1279 | 205830 | 254972 |
| `val2-jsonl-16` | 17.59 | 16.76 | 17.43 | **15.69** | 16.38 | 15.70 | **-10.0%** | -9.9% | -6.0% | 0.1761 | 0.1460 | 241545 | 280055 |
| `val2-fast-l1-10` | 29.14 | 26.53 | 26.77 | 25.71 | **25.48** | 25.95 | -4.0% | -3.1% | **-4.8%** | 0.1630 | 0.1522 | 206158 | 272016 |
| `val2-dense-l9-10` | 16.27 | 15.40 | 15.99 | 14.17 | 14.75 | **14.10** | -11.4% | **-11.8%** | -7.8% | 0.1693 | 0.1388 | 199353 | 251000 |
| `val2-stored-6` | 155.04 | 15.75 | **5.54** | 20.96 | 20.73 | 20.92 | +278.1% | +277.3% | +274.0% | 0.1113 | 0.2112 | 114019 | 214062 |
| `val2-mixed-stored-dyn-6` | 82.21 | 14.20 | **10.74** | 16.05 | 15.98 | 15.91 | +49.4% | +48.1% | +48.8% | 0.1355 | 0.1674 | 157599 | 194266 |
| `val2-multimember-large` | 165.82 | 13.62 | **10.98** | 12.03 | 11.99 | 12.00 | +9.5% | +9.3% | +9.2% | 0.1060 | 0.1084 | 70504 | 95219 |
| `val2-short-bypass-1500k` | 35.80 | 16.48 | **15.80** | 15.87 | 16.21 | 15.97 | +0.5% | +1.1% | +2.6% | 0.1816 | 0.1597 | 135436 | 153191 |
| `val2-tiny-48k` *(bypass)* | 28.54 | **11.46** | 29.69* | 11.58 | 11.58 | 11.58 | -61.0% | -61.0% | -61.0% | 0.6348 | 0.1260 | 19941 | 3737 |
| `w3_binary` | 24.05 | 20.21 | 20.28 | 19.67 | **19.43** | 19.71 | -3.0% | -2.8% | **-4.2%** | 0.1197 | 0.1180 | 307015 | 375423 |
| `val2-pylib-10` `[*]` | 17.70 | 16.78 | 16.76 | **14.71** | 15.02 | 15.53 | -12.2% | -7.3% | -10.4% | 0.1487 | 0.1015 | 187463 | 242384 |
| `w3_source` `[*]` *(bypass)* | 28.84 | 10.21 | 19.93* | **9.96** | 9.96 | 9.96 | -50.0% | -50.0% | -50.0% | 0.1285 | 0.0595 | 36282 | 3734 |

*`[*]` Overlapping calibration (excluded from Disjoint-10 tallies). `w6_ht` (`FixedCaller`) disables small-file bypass (`w6disc_cand` enables it: `12.14` on `val2-tiny-48k`, `10.24` on `w3_source`).*  
**Disjoint-10 `stream` W-L vs `w6_stream_ht`:** `w6_cand` `Ir 6-4, D1m 7-3, DLmr 8-2, LLd/DLmw 1-9, Bcm 3-7`; `w6_sftok` `Ir 6-4, D1m 7-3, DLmr 9-1, LLd/DLmw 2-8, Bcm 3-7`; `w6_pal` `Ir 6-4, D1m 6-4, DLmr 8-2, LLd/DLmw 1-9, Bcm 1-9`.  
**Overlap decomposition:** On `cg_wd-16` and `cg_source-8`, `w6_stream_ht` (`R192K + DirectC0 + M2 + M4(b0)`) scores `13.21` / `15.90 Ir/B` (~flat vs W5 `12.64` / `16.07`). Thus the `-3%..-12%` (`-20%..-24%` cal) `Ir/B` and `-6%..-18%` (`-48%..-51%` cal) `D1m/B` reductions come strictly from **`SF-TOK` and `Palette-Direct`**, not from `R192K` or `DirectC0`.

### 6.3 Fresh Mode — Strictly Disjoint 10 Primary + 2 Flagged (`payonce_compare/SUMMARY.md`, `cb = 262144`)

| Corpus | `W3` Ir/B | `W5` Ir/B | `PayOnce` Ir/B | `w6_cand` Ir/B | `w6_pal` Ir/B | `w6_sf` Ir/B | `cand/PO` | `sf/PO` | `PO` D1m | `cnd` D1m | `PO` LLd | `cnd` LLd | `PO` DLmw | `cnd` DLmw |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `val2-docs-12` | 16.16 | 16.11 | **13.58** | 14.97 | 15.58 | 14.04 | +10.3% | +3.4% | 0.1196 | 0.1193 | **0.0193** | 0.0243 | **253910** | 308429 |
| `val2-jsonl-16` | 16.67 | 16.63 | **14.42** | 15.10 | 15.73 | 14.47 | +4.7% | +0.3% | 0.1443 | 0.1348 | **0.0189** | 0.0228 | **316819** | 364099 |
| `val2-fast-l1-10` | 28.34 | 28.25 | 24.83 | 24.92 | **24.61** | 25.19 | +0.4% | +1.5% | 0.1439 | 0.1418 | **0.0213** | 0.0324 | **233431** | 343466 |
| `val2-dense-l9-10` | 15.35 | 15.31 | **12.78** | 13.89 | 14.34 | 13.23 | +8.6% | +3.5% | 0.1367 | 0.1330 | **0.0195** | 0.0236 | **286127** | 334045 |
| `val2-stored-6` | 154.42 | 148.87 | **1.33** | 18.77 | 18.94 | 17.26 | +1312.3% | +1198.9% | **0.0477** | 0.1767 | **0.0157** | 0.0327 | **98603** | 203561 |
| `val2-mixed-stored-dyn-6` | 81.37 | 78.68 | **14.14** | 14.83 | 15.06 | 14.94 | +4.8% | +5.6% | **0.1245** | 0.1518 | **0.0230** | 0.0339 | **144672** | 208737 |
| `val2-multimember-large` | 203.16 | 197.78 | **6.92** | 13.81 | 13.71 | 13.30 | +99.5% | +92.2% | **0.0576** | 0.1391 | **0.0159** | 0.0357 | **133020** | 288629 |
| `val2-short-bypass-1500k` | 34.77 | 34.00 | 15.66 | 15.34 | 15.68 | **15.24** | -2.0% | -2.6% | 0.1570 | 0.1513 | **0.0228** | 0.0324 | **116416** | 159278 |
| `val2-tiny-48k` | 21.44 | **8.64** | 10.49 | 9.02 | 9.02 | 9.02 | -14.0% | -14.0% | 0.1064 | **0.0724** | 0.0402 | **0.0258** | 1950 | **1256** |
| `w3_binary` | 23.20 | 23.11 | 20.55 | 19.20 | **19.12** | 20.97 | -6.6% | +2.0% | 0.1292 | **0.1140** | **0.0200** | 0.0300 | **333463** | 483041 |
| `val2-pylib-10` `[*]` | 16.72 | 16.65 | **14.12** | 14.39 | 14.52 | 14.55 | +1.9% | +3.1% | 0.1177 | 0.0993 | **0.0205** | 0.0262 | **225161** | 281381 |
| `w3_source` `[*]` | 27.65 | **9.77** | 10.34 | 10.49 | 10.49 | 10.49 | +1.5% | +1.5% | 0.0519 | 0.0503 | 0.0163 | 0.0158 | 23164 | 22468 |

**Disjoint-10 `fresh` W-L vs `pay_once_fresh`:** `w6_cand` `Ir 3-7, D1m 7-3, LLd/DLmr/DLmw 1-9, Bcm 3-7`; `w6_pal` `Ir 3-7, D1m 2-8, LLd/DLmr/DLmw 1-9, Bcm 2-8`; `w6_sftok` `Ir 2-8, D1m 6-4, LLd/DLmr/DLmw 1-9, Bcm 1-9`.  
**Cold-subprocess `os.wait4` memory (`payonce_compare/SUMMARY.md`):** `pay_once_fresh` achieved the lowest `minflt` on **4/4** tested corpora (`4,820` vs W6 `5,836` on `val2-pylib-10`; `6,818` vs `7,683` on `val2-jsonl-16`; `19,781` vs `22,242` on `heldout-docs`; `4,888` vs `6,529` on `val2-stored-6`) and lowest `maxrss` on 3/4. *(Note: `pay_once_fresh` `single` CLI computes `fnv1a_64(&out)` so its `single` `wall_ms` is not comparable to `cg` mode; wall-time comparison uses matched `cg` mode in `audit/AUDIT_REPORT.md`.)*

### 6.4 Adv 3 Pre-Freeze Stress Workloads (5, NOT holdout, `t = 4`)

| Workload | `stream` `w6_ht` | `stream` `w6_cand` | `stream` `w6_sf` | `sf/ht` | `fresh` `PO` | `fresh` `w6_cand` | `fresh` `w6_sf` | `cnd/PO` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `adv1g_utf8_42free` | 19.66 | 18.12 | **18.03** | -8.3% | **16.49** | 17.48 | 16.57 | +6.0% |
| `adv2a_bin256_k10` | 36.09 | 35.66 | **35.51** | -1.6% | **28.95** | 33.77 | 31.80 | +16.6% |
| `adv3a_skew_50L0_50L6` | **12.11** | 12.35 | 12.27 | +1.3% | **10.90** | 11.41 | 10.93 | +4.6% |
| `adv4g_storm_36k` | 12.59 | 11.58 | **11.32** | -10.0% | **10.07** | 11.43 | 10.68 | +13.5% |
| `adv4i_fixed_collapse` | **27.37** | 29.69 | 29.69 | +8.4% | **13.91** | 30.49 | 30.49 | +119.2% |

### 6.5 Mechanism Firing Rates (`UNSEEN_EVAL_RESULTS.json`, `stream`, `t = 4`) & Idle-VM Wall Time

`val2-pylib-10 [*]` (`pal=29.2% conc=1.7% rf=2 coll=1 bail=1`), `val2-fast-l1-10` (`pal=20.2% conc=11.1% rf=3 coll=6 bail=4`), `val2-docs-12` (`pal=4.4% conc=0.0% rf=2 coll=5 bail=4`), `w3_binary` (`pal=0.2% conc=37.1% rf=4 coll=1 bail=0`), `val2-jsonl-16` / `val2-dense-l9-10` / `val2-large-48m` (`pal=0.0% conc=0.0%`), `heldout-docs` (`pal=0.0% conc=69.1%`), `heldout-elf-l9` (`pal=0.0% conc=59.3%`), `val2-bin-elf-10` (`pal=0.0% conc=36.6%`), `val2-stored-6` (`pal=0.0% conc=53.1%`).

Full idle-VM cold-subprocess wall-time medians, IQRs, and `none` baselines (4-vCPU Xeon 8581C cloud VM, indicative only) are in [`audit/AUDIT_REPORT.md`](audit/AUDIT_REPORT.md#3-idle-vm-cold-subprocess-timing-reproduction-timing_auditjson). Headline: in `fresh`, `pay_once_fresh` won **7/7** corpora (`-12%` to `-269%` faster than `w6_cand`); in `stream`, `w6_stream_ht` won **7/7** vs `w6_cand`/`w6_pal` and **5/7** vs `w6_sftok` (with `w6_sftok` winning `w3_binary` `17.76` vs `19.21 ms` and `val2-docs-12` `11.43` vs `11.58 ms`).

---

## 7. Preserved Losses, Failed Predictions & Architectural Lessons

1. **Upstream corpus contamination (`val2-pylib-10` 59.37%, `w3_source` 61.84%):** Disqualified our #1 calibration-adjacent "unseen" `Palette-Direct` win; taught us to always run truncation-tolerant tar-member + CDC overlap checks before trusting split manifests.
2. **`Palette-Direct` 0% firing on synthetic JSONL & large streams:** Random synthetic JSONL (`val2-jsonl-16`, `val2-dense-l9-10`, `val2-large-48m`) kept `|activeDom| > 128` across `262 KiB–1 MiB` chunks, unlike real Wikidata (`cg_wd-16`: `78.7%`) and real source (`cg_source-8`: `64.2%`).
3. **`fresh` `F9` slab `DLmw` & Two-Scope respawn penalty:** Pre-freeze forecast hoped `DirectC0-in-out` + `Palette-Direct` would beat W3/W5 in `fresh` (and it did beat `pay_once_fresh` 3-0 on calibration!). On unseen corpora, `512 KiB` slab write amplification + Two-Scope thread respawn lost `9-1` on `DLmw`/`LLd` and `7-0` on VM wall time against single-scope `pay_once_fresh`.
4. **Missing SWAR stored finder & `M2` worker cap:** `w6_algo_swarm` regressed `+278.1%` (`val2-stored-6`), `+49.4%` (`val2-mixed-stored-dyn-6`), and `+9.5%` (`val2-multimember-large`) vs `w6_stream_ht` (`stream`). Any future streaming candidate must start from `w6_stream_ht`, not replace it.
5. **`Bcm/KiB` and `DLmw` tradeoff on `stream`:** `SF-TOK` cuts `Ir/B` (`-3%..-12%`), `D1m/B` (`-6%..-18%`), and `DLmr` (`9-1` vs `w6_stream_ht`), but raises `DLmw` (`2-8`) and `Bcm/KiB` (`3-7`). Whether net real-world IPC rises or falls cannot be decided on a 4-vCPU cloud VM — it requires physical i9-10900K `perf` counters (see [`PHYSICAL_TEST_HANDOFF.md`](PHYSICAL_TEST_HANDOFF.md)).
6. **Self-killed/reverted experiments:** `inv5`'s Pass-1 `GF(2)` CRC basis (`7.506 Ir/B`) and CP4's `highbit_only_markers` 64-byte skip (`+4.62M Ir` on `cg_wd-16`).

---

## 8. Checkpoint & Provenance Ledger

| Checkpoint | Commit | Content |
|---|---|---|
| Base | `6b02c4e` | `research/cfar-perf-interface` frozen CFAR v2 prices + Lean foundation |
| CP1 | `307b84b` | Charter, failed-mechanism ledger, calibration block ancestry census |
| CP2 | `fd58b16` | 5 independent inventor proposals, enumerators, isolated micro-probes |
| CP3 | `0b9b249` | 3 independent adversarial audits + `DECISION_RECORD.md` |
| CP4 | `c90c559` | Frozen `#![forbid(unsafe_code)]` W6 dual-IR crate + `CALIBRATION_W6_CG.json` |
| CP5a | `eb2292e` | Committed unseen eval JSON/TXT + `cal_cg.py` + `eval_unseen.py` |
| CP5b | *(this commit)* | `w6disc_reconcile/`, `payonce_compare/`, `audit/` (408+470 parity, overlap catch, idle timing), `REPORT.md`, `PHYSICAL_TEST_HANDOFF.md`, dated journal |
