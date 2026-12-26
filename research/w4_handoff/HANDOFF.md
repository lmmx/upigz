# Wave 4 Ranked Handoff: Single-Core & Low-Thread Safe-Rust Decoders

**Base candidate (untouched):** `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`  
**Programme synthesis (untouched):** `research/upigz-programme-synthesis` @ `5cd0cf1772a5794a69d43cb030642de354328683`  
**W3 cold review (untouched):** `research/w3-final-review` @ `03da85a659a4098e01dbe934f48e1be163428c4f`  
**`master` (untouched):** `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`  
**Governance:** `#![forbid(unsafe_code)]` across all 6 crates (`0 unsafe`), `-C target-cpu=x86-64-v3` + `lto = "fat"` + `codegen-units = 1`, zero PGO, zero special-corpus dispatch, zero CLI I/O repair duplication, zero PRs/merges/shared-CI/i9 dispatches, 100% `Louis Maddox <louismmx@gmail.com>` attribution.

*Acceptance notice:* All go/stop decisions rest on deterministic ISA/microarchitectural metrics (`objdump`, Valgrind Cachegrind, DRAM B/B, and calibrated i9-10900K analytical cycle models). Cloud VM wall-clock A/B timings are cited strictly as *indicative sanity checks only*; bare-metal i9-10900K decides final defaults.

---

## 1. Ranked Leaderboard (All 6 Non-Overlapping Peers)

| Rank | Peer & Mechanism | Remote Branch & Verified Head SHA | Verdict | Primary Deterministic Gain | Cold Verification |
|---:|---|---|---|---|---|
| **1** | **Peer 3 — Asymmetric `Split-Direct` 2T** (`f* = 0.57`, 1-pt finder, parallel midpoint replay) | `research/w4-asymmetric-split`<br>`1d73c2f48a74a389b499e96cb5df5ca19c8f8928` | **GO** (clears frozen 2T bar across all gates) | **`-28.9%` to `-55.5%` `Ir/B`** (`stream`), **`-27.0%` to `-61.1%`** (`fresh`) vs `m3a_2t`; **`0.22–0.93 B/B` DRAM**; modeled **`0.686×–0.779×`** `1T direct_u8` | `6/6` cold tests, `545/545` adv, `spectest 600` (`3,000`), `60/60` SHA-256 |
| **2** | **Peer 6 — `6A Direct-After-Death`** (zero-per-symbol rewind + stored ≥32K extinction) | `research/w4-hybrid-extinction-m3a`<br>`03160036583d62093232ed46f05a65e0ba0ec395` | **GO** (`6A` only; `6B`/`6C` **STOP**) | **`-13.69%` (`wd-16`) to `-29.71%` (`binary-8`) `Ir/B`** (`stream 1M`); `DLmr -89.3%..-96.5%`; `tok B/B` **`3.1×–7.4×`** smaller; **`1.04–1.44 B/B` DRAM** | `5/5` cold tests, `545/545` adv, `spectest 1000` (`8,000`), `288/288` SHA-256 |
| **3** | **Peer 4 — `L2` Unified Output-Frame + 2-Tier Copy** (`+ L4` 128–192K ring/CRC for stream) | `research/w4-safe-kernel-bce`<br>`4fca4e5c9be23c05d653992fd8a2af08337e4ee9` | **GO** (`L2` strong, `L4` stream, `L3v2` cond, `L1` **STOP**) | `L2`: **`-9.94%` to `-18.40%` `Ir`** (`6/6` corpora), panics `23 → 6`, `memcpy 6 → 0`, `insns 1,099 → 716`, `D1 -0.19%..-0.59%`; `L4`: **`DLmw -97.4%..-98.7%`** | `5/5` cold tests, `545/545` adv, `spectest 1000` (`7,000`), `96/96` SHA-256 |
| **4** | **Peer 1 — `direct_u8` + OOS Price Model + Matched-Scheduler Ablation + `B(t)`** | `research/w4-price-model-ablation`<br>`a4f9399bd66c02c56598b8cfae945e42745341fb` | **GO** (`direct_u8`, model, `B(t)`; chunk-0 stream redesign) | **`2.83%` OOS `Ir` MAPE** (`direct_u8`, `n=10`); **`1.56%` OOS MAPE** (`m3a`); separates representation (`0.67–0.80×` vs `m1`) from overlap (`0.75–0.91×` `4T`) | Price-model suite **PASS**, `545/545` adv, `18/18` invalid parity, `spectest 1000` (`6,000`), `540/540` SHA-256 |
| **5** | **Peer 2 — Decoupled 2T Functional Pipeline** (`TokensOnlyParser` → `16k/64k` SPSC slab → `ReplayWindow+CRC`) | `research/w4-decoupled-pipeline`<br>`8ef087151640afc682c3f605700476bb4dde9477` | **CONDITIONAL GO** (crossover path; `CRC-offload` **STOP**) | `body_tokens_only_slab`: **`599 insns, 3 panics`** (`-42.4%` vs `fast_bce`); **`-17%` to `-30%` `Ir/B`**, **`14×–26×` less `DLmw`** vs matched `1 MiB` `m3a`; `89×` on stored, `3.25×` on multi-member | `5/5` cold tests, `545/545` adv, `spectest 1000` (`5,000`), `96/96` SHA-256 |
| **6** | **Peer 5 — Huffman Chain-Breakers (`5A`, `5B`, `5C`)** | `research/w4-huffman-chain-breaker`<br>`dd1ac8d223c9ee00527312deab65ccd3a2a5e8b7` | **STOP** (`0/3` primary wins across all 3 variants) | Proved `2l11%` is a Wikidata-only outlier (`48.3–50.4%` vs `0.00–0.63%` non-JSON); `5A` regresses `Ir +2.3%..+17.4%`; `5B` cuts `Bcm -2.4%..-8.6%` (extract single-refill only) | `545/545` adv, `spectest 612` (`3,060`), `70/70` invalid parity, `60/60` SHA-256 |

---

## 2. Exact Incremental Checkpoint SHAs (All Verified on `origin`)

- **`research/w4-price-model-ablation`:** CP1 `ce373deadc0c1faaa54be5d612c94ada770611ff` → CP2 `cf43b83a365a5817e1b12d5df0b4bcade67f6074` → CP3 `a4f9399bd66c02c56598b8cfae945e42745341fb`
- **`research/w4-decoupled-pipeline`:** CP1 `d23f5674e7fffced80ad6cfb1fbf2bfc12da06a9` → CP2 `4b9e1e7ba362909aec604f7a994499c70dddd4cc` → CP3 `8ef087151640afc682c3f605700476bb4dde9477`
- **`research/w4-asymmetric-split`:** CP1 `1d787f8bd30a503ed4f5e4d13454fb691bc8ee82` → CP2 `4f4b190896b6e24c8015f6aa1746bebb9c066ecf` → CP3 `1d73c2f48a74a389b499e96cb5df5ca19c8f8928`
- **`research/w4-safe-kernel-bce`:** CP1 `175cf80df7e13fd4869f415a205506c693f07efa` → CP2 `fb44cb9e2da146cdc7dcc055c1503be2cf0e0d3f` → CP3 `4fca4e5c9be23c05d653992fd8a2af08337e4ee9`
- **`research/w4-huffman-chain-breaker`:** CP1 `957525a23b8a7d9dc96f2eeb07753ca94ba0a652` → CP2 `8a37b1498ea6838495033b82800ce52e22d7f196` → CP3 `dd1ac8d223c9ee00527312deab65ccd3a2a5e8b7`
- **`research/w4-hybrid-extinction-m3a`:** CP1 `cb16be08cbbc7ac0d4545d4464602a01a6e99bd4` → CP2 `f4ae25a6bc076d7330b2c6192cf32f7da765cc11` → CP3 `c5218b8ee8e9f7f2798a58651cc0be6c20a0d555` → Hygiene `03160036583d62093232ed46f05a65e0ba0ec395`

---

## 3. Matched-Scheduler & Barrier Ablation Synthesis (Resolving W2/W3 Confounds)

Peer 1 eliminated the `ca4c8a7` scheduler confound (where `m3a` streamed with an extra calling writer thread + Condvar while `m1`/`m0` used barrier batches) and separated **pure representation** from **pipeline overlap**:

- **Pure representation (`strict barrier`, identical `cap = t + 2`, strict `t` threads):**
  - `m3a_lin_composed / m1_lin_composed`: **`0.671–0.802`** (`20–33%` genuine win across compressible streams).
  - `m3a_lin_composed / m0_branchless_composed`: **`0.623–0.725`** (`28–38%` genuine win on Wikidata; `0.952–1.021` near parity on low-ratio binary).
- **Pure async overlap (`pipelined_t / barrier`, strict `t` threads, `t = 4`):** **`0.746–0.913`** (`+9.5%` to `+34%`).
- **Hidden `(t+1)`-th writer thread (`pipelined_t_plus_1 / pipelined_t`):** **net penalty (`1.00–1.17×` slower)** on fast memory sinks due to oversubscription/wakeup overhead. Always use strict `t`-thread `pipelined_t`.
- **Single-thread CLI context (VM indicative, tiny Python parent):** `igzip 2.31.0` reaches `0.628 GB/s` (`wd-64`), `0.662 GB/s` (`wd-256`), `0.696 GB/s` (`source-32`), `0.299 GB/s` (`binary-32`) at `10.4 MiB` RSS; `libdeflate-gunzip 1.19` reaches `0.474 / 0.546 / 0.491 / 0.295 GB/s` at `41–295 MiB` RSS. Peer 1's `direct_u8` (`1T stream`) already clears `igzip` on the same VM (`0.659–0.705 GB/s` `wd-64`, `0.652 GB/s` `source-32`, `6.315 GB/s` `heldout-stored`) *even before adding Peer 4's `L2` (`-10%` to `-18% Ir`)!*

---

## 4. Stream-Agnostic Speculative-Bypass & Architecture Selection Rule

Zero corpus sniffing — parameterized strictly by `(threads t, compressed_bytes C, chunk_bytes)`:

| Thread Regime | Condition | Selected Safe-Rust Path | Why |
|---|---|---|---|
| **`t = 1`** | Always (`B(1) = +∞`) | **`direct_u8` + `L2` copy + `L4` (`128–192 KiB` ring + stripe CRC-32)** | Zero finder, zero tokens, zero `u16` ring, `DLmw → 3.4K` (`-98%`), `2.2–3.5×` faster than `m3a` |
| **`t = 2`** | `C < 512 KiB` | **`direct_u8` + `L2` + `L4`** | Below break-even; avoids thread spawn and finder cost |
| **`t = 2`** | `C >= 512 KiB` | **`Split-Direct 2T` (`f* = 0.57`)** *(upgraded with `L2` + inline `build_opt` + `6A` on suffix)* | Clears `<= 0.78×` `1T direct_u8` and cuts `Ir/B` `-29%..-56%` vs `m3a_2t` at `0.22–0.93 B/B` DRAM. *(Lock-free atomic SPSC `Decoupled 2T` is an optional fallback for stored-heavy/multi-member streams.)* |
| **`t >= 4`** | `C < 2 × chunk_bytes` (`2 MiB` @ `1 MiB` chunks) | **`direct_u8` + `L2` + `L4`** | Analytic `B(4) = 22–36 KiB`, dominated by the 2-chunk floor |
| **`t >= 4`** | `C >= 2 × chunk_bytes` | **`m3a_lin_composed` (`1 MiB` chunks) + `6A` (`Direct-After-Death`) + `L2` + `lp > lits_safe` fix + strict `pipelined_t`** | Combines M3a's parallel DRAM ceiling with `-14%..-30%` `Ir` extinction savings and `3–7×` smaller tokens |

---

## 5. High-Value Cross-Cutting Bugs Discovered (Fix in Wave 5 Composition)

1. **`m3a` Pass-2 `lp > lits_safe` scalar-tail cliff (`research/integration_candidate/src/m3a/tokens.rs:1596`, found by Peer 1):** Literal-depleted chunks exit the AVX2 fast loop into the 1 B/iter scalar tail (`38.0×` slower on `match_d1_len258`, `15.9×` on `match_d4_len64`/`d16_len64`). **Fix:** 8-byte zero-pad `TokenStream.lits` (or guard `lp <= lits_safe` only when `lit_run > 0`).
2. **`lut16_nib` finder scan cost (`176.05 Ir/B`, `2.93 Bcm/B`, found by Peers 1 & 6):** Drives `49%` of `m3a` `Ir` / `69%` of `Bcm` on `cg_source-8`, **`97.4×`** blowup on `heldout-stored`, and **`11.0×`** blowup on `heldout-multimember` (62 FP chunks across member boundaries). **Fix:** stored-block fast path + member-boundary awareness in the finder.
3. **`DirectDecoder::build_opt` overflow delegation (`+0.67` to `+1.04 Ir/B`, found & fixed by Peer 3):** Codes with `len > 11` fell through to `build_slow`; replacing with single-pass inline subtable fill recovered ~1 `Ir/B`.
4. **Chunk-size confound in shared `ca4c8a7_cachegrind.json` (found by Peer 2):** `cg_wd-16` ran at `1 MiB`, `cg_source-8` at `64 KiB`, `cg_binary-8` at `256 KiB` (matched `1 MiB` cuts `cg_source-8` `27.10 → 14.91 Ir/B` and `cg_binary-8` `34.58 → 29.96 Ir/B`). Always pin identical chunk sizes in comparisons.
5. **Truncated trailer padding read (`gz.len() - 1`, found & fixed by Peer 5):** Enforce strict `data_len` bounds (not `padded.len()`) on all trailer checks.

---

## 6. Out-of-Sample Price-Model Validation Summary (Peer 1, Zero Post-Hoc Refit)

Calibrated strictly on calibration micro-probes + `{cg_wd-16, cg_source-8, cg_binary-8}` (`heldout_touched: false` frozen at CP1 `ce373de`):
- **`direct_u8` OOS `Ir` MAPE (`n = 10` non-degenerate held-out cells):** **`2.83%`** (PASS vs `<= 8.0%` target). Individual signed errors: `docs` `+5.19%..+5.37%`, `elf-l9` `-0.16%..+0.07%`, `logs-l1` `-1.76%..-1.58%`, `small-1m` `+0.87%..+1.46%`, `multimember/stream` `+1.82%` (`fresh` `-10.04%` from `ISIZE`-hint retry).
- **`m3a_lin_composed` OOS `Ir` MAPE (`3` held-out `cg_*` slices, `include_finder_scan=True`, zero refit):** **`1.56%`** (`+0.93%`, `+1.24%`, `-2.50%`).
- **Degenerate stored outlier (`heldout-stored`):** `+52.4%..+53.3%` explained cleanly by probe double-counting CRC + slide on `stored_direct_ir_per_byte` (actual `1.55 Ir/B` vs `0.70 Ir/B` corrected estimate).

---

## 7. STOPPED / Negative Results Preserved Permanently

| Mechanism | Failure Mechanism / Counterexample | Branch |
|---|---|---|
| Peer 4 `L1` (`first_chunk::<32>()` cursor) | Eliminates last 6 panics (`6 → 0`), **but regresses `+0.67M..+2.89M Ir`** via stack spills (`win`/`inp.ptr`/`inp.len`/`pos` live simultaneously) | `research/w4-safe-kernel-bce` |
| Peer 5 `5A` (branchless 2-lit wild-store) | `2l11%` collapses outside Wikidata JSON (`0.00%–0.63%`); build `Ir 1.89×`, `Bcm 1.76×` on `wd-16`; `+2.33%..+17.35%` `Ir` | `research/w4-huffman-chain-breaker` |
| Peer 5 `5B` (2-step sign-bit + single-refill) | Cuts `Bcm -2.39%..-8.56%` on 5/6 slices, **but 2-step lit refill regresses `docs +7.92% Ir`**; keep single-refill inside 3-step loop only | `research/w4-huffman-chain-breaker` |
| Peer 5 `5C` (`lit+len` 2-symbol entry) | `LIT_LEN` dispatch explodes `Bcm +2.79%..+17.20%`, `+6.6%..+7.5% Ir` | `research/w4-huffman-chain-breaker` |
| Peer 6 `6B` (slice-backed token ctor) | Safe `extend_from_slice` double-write + register spill (`+188 insns`): **`+3–5% D1mr`, `+0.22–2.40% Ir`** on 5/6 dynamic corpora | `research/w4-hybrid-extinction-m3a` |
| Peer 6 `6C` (16-bit short-match packing) | Price-first STOP (0 code): saves `0.078 B/B` raw (`0.009–0.021 B/B` with `6A`), `29–39%` tag entropy fails `wd-64` (`+2.6–4.1% Ir`) | `research/w4-hybrid-extinction-m3a` |
| Peer 2 `2T CRC-offload` | `0.950×–0.977×` modeled, slower in live A/B (`0.272` vs `0.297 GB/s` `wd-64`) | `research/w4-decoupled-pipeline` |
| Peer 1 `direct_chunk0_bypass` (`stream`) | Separate `thread::scope` prefetch creates mini-barrier (`0.98–1.19×` vs `m3Pt`); won in `fresh 4T` (`0.74–0.90×`); fold inside shared `Condvar` | `research/w4-price-model-ablation` |

---

## 8. Recommended Wave 5 Single Integration & i9-10900K Qualification Step

Compose ONE clean, `#![forbid(unsafe_code)]` integration candidate combining only the proven GO winners + bug fixes:
1. **`L2` unified output-frame + 2-tier match copy** (Peer 4) + **inline `build_opt` subtable fix** (Peer 3) + **3-step-preserving single-refill `L983` cleanup** (Peer 5 finding) + **strict `data_len` trailer check** (Peer 5 finding) + **`lp > lits_safe` 8-byte pad fix** (Peer 1 finding).
2. **`t = 1` / small-member bypass:** `direct_u8` + `L2` + `L4` (`128–192 KiB` ring + stripe CRC-32) (Peers 1 & 4).
3. **`t = 2`:** `Split-Direct 2T` (`f* = 0.57`) with reusable `Option<Box<[u16; WINDOW]>>` slots, persistent worker thread across super-chunks, and `6A` extinction on suffix (Peers 3 & 6).
4. **`t >= 4`:** `m3a_lin_composed` (`1 MiB` chunks) + **`6A Direct-After-Death`** + strict `pipelined_t` scheduler (no extra writer thread) + direct Chunk 0 inside shared `Condvar` + stored-block fast path in `lut16_nib`.
5. Run the existing bare-metal i9-10900K qualification plan (`QUALIFICATION-PLAN.md`) once `mibz2` frees workstation capacity.
