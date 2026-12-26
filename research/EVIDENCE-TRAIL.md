# Evidence Trail — `lmmx/upigz` Proof-Driven Research Programme

*Drafted on `research/upigz-programme-synthesis` (Wave 3 slot marked pending `w3-integration-candidate`).*
*Base commit: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` (`master` untouched).*

> **Cloud VM caveat (mandatory):** All wall-clock timings in this programme were recorded on a shared 4-vCPU cloud VM (`Intel(R) Xeon(R) Platinum 8581C CPU @ 2.10GHz`, KVM, no hardware PMU, `-C target-cpu=x86-64-v3`, simulated Valgrind LL cache `264 MiB` vs i9-10900K's `20 MiB` L3). **Cloud VM timings are indicative only and are NOT acceptance evidence.** Deterministic counts (`Ir`, `D1mr`, `DLmr`, `DLmw`, `Bcm`, `minflt`, peak RSS, `objdump`, Lean 4 axioms, `545/545` adversarial checks, SHA-256 digests) are exact for their binaries and corpora.

---

## 1. Verified Remote Branch & SHA Inventory (`git ls-remote origin 'refs/heads/research/*'`)

| Wave | Branch | Verified Remote SHA | Role |
|---|---|---|---|
| Pre | `research/lean-speculative` | `06f145124b6ab607a2b4f7f42f15c5831f278091` | Initial Lean speculative LZ77 core (merged as `#20`) |
| W1 | `research/w1-charter-semantics` | `7e5e949fe532cc818f4c655f1496fec560e7420a` | Charter, `Upigz.Composition` proofs, Rust semantic twin |
| W1 | `research/w1-cost-model` | `464344829532c8e30defff78e9a93930e3ab6ef3` | Initial calibrated i9-10900K cost model (`model.py`) |
| W1 | `research/w1-census-redecode` | `7a77e458fc24cb21bac213dba9e67987d84cc883` | Host-independent census + F2 bounded `u16` ring probe |
| W1 | `research/w1-sparse-direct` | `1359ebaaa6dd0b89c6fd893c9aa99e6cd79abf77` | M2a/M2b/M2c + M4 parallel scan falsifications |
| W1 | `research/w1-token-summary` | `d41332c3b67e5ad2f67494ae3ae2cb23a29a23e6` | M3a/M3b split-lane tokens + `RingLinear` + stripe CRC |
| W1 | `research/w1-audit-control` | `973972cb5e0f1a0dd309f90abf29f202c4b3fd2c` | Control diagnosis (F3, `main.rs:531`) + `545`-check suite + W1 audit |
| W2 | `research/w2-m3a-e2e` | `1d5f599b3acfe3fff6e2d5cf7f1436ad90a94618` | Safe `#![forbid(unsafe_code)]` E2E M3a-lin (`R160K`/`R192K`) |
| W2 | `research/w2-m3c-jump-phi` | `096e08240f96e40569073d449e291bf5424b991e` | M3c falsification (`rev4k`/`rev8k`) + hardened E2E M1-lin |
| W2 | `research/w2-kernel-finder` | `bdfbd2fda454baef6b985a88947a53f3b0367b5e` | Repaired M0 resolve, safe BCE, `2-lit` stop, `lut16_nib` finder |
| W2 | `research/w2-fresh-memory` | `feac57df9df0a4d385e43f1ccd5b833d6f8b0353` | Fresh-output `4K` / `MADV_HUGEPAGE` / `MaybeUninit` / streaming `zcat` |
| W2 | `research/w2-proof-refinement` | `92988db978d32a0ad7b300e5579937da3d01ce9b` | 4 new Lean modules (71 theorems) + W2 `semantics_check` |
| W2 | `research/w2-bench-cost-audit` | `bc3180e4ded217ea6eac370b48582d2e01e257c3` | Unified W2 head-to-head (`w2_bench`) + recalibrated `cost_model/` |
| W3 | `research/w3-integration-candidate` | `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` | Single safe-Rust candidate combining winning W1+W2 components |
| W3 | `research/upigz-programme-synthesis` | *THIS BRANCH (verify via `git ls-remote origin research/upigz-programme-synthesis`)* | Final charter, evidence trail, cost model, qualification plan & helpers |
| W3 | `research/w3-final-review` | *Reviewed independently after push (not cited circularly)* | Independent cold audit (`research/FINAL-REVIEW.md`) |

All Wave 1–2 commits are authored and committed as `Louis Maddox <louismmx@gmail.com>` with zero AI attribution and `src/` untouched at `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`.

---

## 2. Formal Proofs (`lean/Upigz/`) & Axiom Audit

Re-verified on `research/upigz-programme-synthesis`: `export PATH="$HOME/.elan/bin:$PATH" && lake build Upigz` → **`Build completed successfully (9 jobs)`**, zero warnings, zero `sorry`/`admit`/`axiom`/`native_decide`. Complete `#print axioms` outputs are preserved verbatim in [`research/CHARTER-AXIONS.txt`](CHARTER-AXIONS.txt) (43 theorems) and [`research/PROOF-W2-AXIOMS.txt`](PROOF-W2-AXIOMS.txt) (71 theorems).

| Module | Lines | Audited | Axioms Used | Key Main Theorems |
|---|---:|---:|---|---|
| `Upigz.Speculative` | 179 | 4 | `propext`, `Quot.sound` | `resolve_byte`, `resolve_map`, `speculative_resolve_n`, `speculative_resolve` |
| `Upigz.Composition` | 1,518 | 39 | none, `propext`, `Quot.sound`, `Classical.choice` | `WindowMap.{comp_assoc,id_comp,comp_id,apply_comp}`, `resolveLZ77_suffix_window`, `continuation_depends_only_on_windowMap`, `activeDom_necessary`, `windowMap_minimal`, `dead_marker_invariant`, `short_history_exactness`, `short_history_len_zero_counterexample`, `chaining_certifies_boundary`, `false_positive_rejected`, `fallback_merge_resolve_exact`, `pipeline_soundness_by_induction` |
| `Upigz.TokenReplay` | 876 | 16 | `propext`, `Quot.sound`, `Classical.choice` | `unpackCmd_packCmd`, `packCmd_unpackCmd`, `flushAllLits_spec`, `sentinel_{510,511,512,1024}_*`, `sentinel_multi_overflow`, `replayTokens_eq_resolveLZ77`, `replayTokens_encodeSymbols`, `replayTokensSym_map` |
| `Upigz.RingLinear` | 441 | 13 | `propext`, `Quot.sound`, `Classical.choice` | `rewindIfFull_bounds`, `rewind_ref_in_bounds`, `copyWithin_matches_rewind`, `pushStoredRing_tailN`, `runRing_tailN_eq_resolve`, `runRing_extractWindow_eq`, `runRing_short_chunk_exact`, `ringLinear_{160k,192k}_sound`, `ringLinear_{160k,192k}_byte_sound` |
| `Upigz.BackwardPhi` | 520 | 13 | `propext`, `Quot.sound`, `Classical.choice` | `remap_match_lt`, `traceBack_eq_forward`, `traceBack_phi_eq_extractWindow`, `traceBack_eq_resolve`, `traceBack_short_history`, `traceBack_checkpoint_jump` |
| `Upigz.StreamIntegrity` | 550 | 29 | none, `propext`, `Quot.sound`, `Classical.choice` | `crcBitStep_xor`, `crcRaw_append`, `crc32_combine_eq_append`, `crcCombine_assoc`, `crc32_combine_fold`, `isize_append`, `isize_wraparound_example`, `parseTrailer_encodeTrailer`, `verifyTrailer_eq_true_iff`, `decodeAllMembers_list_exact`, `decodeAllMembers_rejects_{trailing_garbage,truncated}` |

Executable Rust semantic twin (`research/semantics_check/`): **11/11 unit tests PASS** (`cargo test --release`), including 50,012 word-bijection checks, 645,613 `remap_match_lt` strict-decrease checks, 1,447 rewind events, 400 CRC combine + 500 CRC associativity checks, 510 truncated & 12 trailing-garbage rejections (full table in [`research/PROOF-W2-REPORT.md`](PROOF-W2-REPORT.md)).

---

## 3. Host-Independent Structural Census (`research/w1-census-redecode`)

Exact counts across speculative chunks `k >= 1` (`389/389` chunks 3-way verified, `0` finder false positives, `precheck` rejects `99.94%–99.96%` of bits):

| Corpus (`chunk`) | Spec/Tot | `sym/B` | Marker density | Run len (mean/p50/p90) | Body win refs (mean) | `\|activeDom(Φ_k)\|` (mean/p50/p90) | `dead_before_phi` | Reachable out B | Reachable tokens | `tok` B/B (W1) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` (`256 KiB`) | 152/153 | 0.1192 | 54.7% | 5.47 / 2 / 11 | 4,899 | 165.3 / 140 / 429 | 0/152 | 7.36% | 4.29% | — |
| `wd-256` (`1 MiB`) | 38/39 | 0.1195 | 41.3% | 3.91 / 2 / 7 | 4,612 | **44.2 / 21 / 156** | 0/38 | **2.92%** | **1.70%** | **0.2280** |
| `wd-64` (`1 MiB`) | 9/10 | 0.1217 | 31.4% | 3.00 / 2 / 6 | 4,411 | **14.8 / 9 / 31** | 0/9 | **1.86%** | **1.51%** | **0.2347** |
| `source` (`256 KiB`) | 1/2 | 0.1201 | 26.2% | 2.16 / 1 / 4 | 3,694 | 9.0 / 9 / 9 | 0/1 | 14.12% | 17.71% | 0.4169 (`64K`) |
| `binary` (`512 KiB`) | 9/10 | 0.2028 | 4.6% | 2.38 / 1 / 5 | 1,987 | **0.0 / 0 / 0** | **9/9 (100%)** | 3.44% | 3.34% | 0.4108 (`256K`) |

*Corpus disambiguation:* Shared `source.tar.gz` (`1,423,360 B` raw / `387,871 B` gz = `3.670×`) is distinct from the earlier session-1 64 MiB source corpus (`67,108,864 B` raw, `sym/B = 0.237`, marker death median `1.6 MiB`).

---

## 4. Safety & Control Bugs Found and Fixed

| # | Bug / Defect | Where Found | Impact | Status in W2/W3 Safe Prototypes |
|---|---|---|---|---|
| 1 | `build.rs` unconditionally compiles `csrc/isal_shim.c` + `-lisal` | `i9-race/20261122T160855Z` (`build.rs:1-8`) | Build failure (`INVALID`) on hosts without `libisal-dev` | Research crates isolated; root fix required before i9 dispatch (Section 3 of `QUALIFICATION-PLAN.md`) |
| 2 | `main.rs:531` `want_len + (1 << 17)` vs `fast.rs:601` `1 << 20` margin | `w1-audit-control` | `2×` buffer doubling at `99.65%` completion: `+65,557 minflt`, `295.5 → 551.6 MiB` RSS, `491 → 650 MB/s` when fixed (`887 MB/s` / `40.6 MiB` streaming!) | Eliminated (exact single alloc or bounded streaming) |
| 3 | `fast::decode` `limit <= OUT_MARGIN (322)` overflow/panic | `w1-audit-control` (`src/fast.rs:873,904`) | Panic in safe mode; **silent heap buffer overflow** in `unchecked` (Valgrind Memcheck: `Invalid write of size 8`) | Fixed (`limit <= OUT_MARGIN \|\| pos > in_end \|\| o >= out_end`) |
| 4 | Silent `FHCRC` acceptance | `w1-audit-control` (`src/main.rs:45-47`) | Corrupt `FHCRC` exits `0` (`igzip` exits `1`) | Fixed in `gzip.rs` (strict CRC-16 check) |
| 5 | `dynamic_header` omits `hlit > 286 \|\| hdist > 30` check | `w1-audit-control` (`src/fast.rs:696`) | Malformed code counts accepted into header decode | Fixed across all W2 decoders |
| 6 | F4: chunks `< 32 KiB`, multi-member (`"[\n"`, empty lead), finder FP recovery | `w1-audit-control` (`ADVERSARIAL-SUITE.md`) | `par::decompress` errors/panics (`9 known_gap`, `1 panic` out of `545`) | Fixed: **`545/545 pass, 0 fail, 0 panic, 0 known_gap`** |
| 7 | `par.rs:236-238` accidental hard branch in Pass-2 resolve | `w1-audit-control` (`CONTROL-DIAGNOSIS.md`) | `47.2%` of cold `par_t1` `Ir` (`682.3M`) and **`66.8%` of ALL `Bcm` (`9.96M`)** | Fixed in `resolve_m0_fastskip_8x` (fair M0 control arm) |
| 8 | `RingLinear` `320.6 KiB` spilled i9's `256 KiB` L2 | `w1-audit-control` Audit of W1 `token-summary` | Fits VM's 2 MiB L2, exceeds i9's 256 KiB L2 by `+64.6 KiB` | Fixed: `R192K` (`196,608 B` exact) and `R160K` (`163,840 B` exact) |
| 9 | `ring.rs` `(e >> 16) as u16` missing `& 0xff` mask | W1 `census-redecode` & `sparse-direct` | `LIT = 1 << 31` leaked bit 15 (`+32768`) into literals | Fixed before all timings |
| 10 | `resolve_m0_branchless_8x_gp` LLVM stripe-loop codegen cliff | W2 `w2_bench` | Isolated `1.43×` AVX2 win collapsed to `0.81×` serial SSE `vpinsrw`/`vpinsrb` on 64 KiB stripe slices | Replaced by `m0_fastskip` as production M0 control |
| 11 | `rapidgzip 0.16.2` silent `rc=0` on truncated streams even with `--verify` | `docs/journal/2026-11-22-truncation.md` | Silent truncation acceptance | `upigz` prototypes return defined `Err` (no panic, never `rc=0`) |

---

## 5. Stopped / Refuted Mechanisms (Preserved Permanently)

| Mechanism | Primary Measured Failure | Pre-Registered Bar Violated | Branch / Report |
|---|---|---|---|
| `M2a` (direct byte + 1-bit bitmap + `u16` idx) | Ctor `3.477× u8_direct` (`1.638× M0` total; `+696M D refs`) | `> 1.15× M0` total | `research/w1-sparse-direct` |
| `M2b` (dead-marker switch) | `0.00%` fires on `wd-64`/`source`; `+13.9%` ctor overhead | `0%` fires & `> 3%` overhead | `research/w1-sparse-direct` |
| `M2c` (sparse span patch log) | Mean run `2.995 < 4.0`; `1.839–2.258 B/B`; `+6.21M` indirect branches | `run < 4.0`, `B/B > M2a` | `research/w1-sparse-direct` |
| `M3a-Ring64k` (64 KiB modulo ring) | `0.603 GB/s` vs `RingLinear` `0.928 GB/s` (`35–50%` slower) | Dominated by `RingLinear` | `research/w1-token-summary` |
| `M3c` (`rev4k`/`rev8k` jump-backward `Φ_k`) | `1.100×` (`wd-64`), `1.176×` (`wd-256`), `3.098×` (`source`), `1.456×` (`binary`) vs `m3a_lin_ctor_192k` | 95% CI wholly `> 1.00` on all 4 corpora | `research/w2-m3c-jump-phi` |
| `M4` parallel tree scans (1 MiB chunks) | `0.45–0.83×` vs `serial_dense` (`serial_dense` = `0.37 ms` = `0.25%`) | `< 1.50×` speedup | `research/w1-sparse-direct` |
| `2-lit` multi-literal Huffman entries | `1.1545× [1.1043, 1.2069]` slower on `wd-64` (`2.46×` build, `+2.71M Bcm`) | Net wall-time regression | `research/w2-kernel-finder` |
| `unsafe` `MaybeUninit` fresh-output buffer | `1.072 [0.937, 1.226]` vs safe `calloc` (0% gain) | No gain over safe `vec![0u8; n]` | `research/w2-fresh-memory` |

---

## 6. Wave 2 Unified Fair Head-to-Head Results (`w2_bench`, VM Indicative Only)

Same `#![forbid(unsafe_code)]` binary, pre-padded input, `cap = threads + 2` streaming, single contiguous `Vec<u8>` fresh (`drop_ms` separate), round 0 dropped, 11 shuffled rounds. Full CSV/JSON in `w2-bench-cost-audit/research/w2_bench/data/`.

- **Verification gate:** `545/545` adversarial (`0 fail, 0 panic, 0 known_gap`), `2,000/2,000` `spectest 500`, `120/120` corpus checks PASS.
- **Result:** `m3a_lin` won **24/24** `(mode, corpus, threads)` cells with every 95% CI wholly `< 1.00` vs `m1_lin`, `m0_fastskip`, `m0_master`, and `m0_branchless_gp`:

| Mode | Corpus | `t` | `m3a_lin` (GB/s) | `m1_lin` (GB/s) | `m0_fastskip` (GB/s) | `m0_master` (GB/s) | `m3a_lin / m1_lin` `[95% CI]` |
|---|---|---:|---:|---:|---:|---:|---|
| Stream | `wd-256` (`268.4 MB`) | 1 | 0.574 | 0.483 | 0.412 | 0.412 | `0.8421 [0.8316, 0.8528]` |
| Stream | `wd-256` (`268.4 MB`) | 4 | **2.226** | 1.555 | 1.186 | 1.165 | **`0.6986 [0.6702, 0.7282]`** |
| Stream | `wd-64` (`67.1 MB`) | 4 | **1.976** | 1.508 | 1.307 | 1.290 | `0.7633 [0.7249, 0.8037]` |
| Stream | `binary` (`17.4 MB`) | 4 | **1.177** | 0.850 | 0.831 | 0.761 | `0.7221 [0.6884, 0.7575]` |
| Stream | `source` (`1.42 MB`) | 4 | **0.234** | 0.208 | 0.196 | 0.194 | `0.8888 [0.8615, 0.9169]` |
| Fresh (call/tot) | `wd-256` (`268.4 MB`) | 1 | 0.502 / 0.495 | 0.413 / 0.409 | 0.257 / 0.255 | 0.261 / 0.258 | `0.8239 [0.7946, 0.8542]` |
| Fresh (call/tot) | `wd-256` (`268.4 MB`) | 4 | **1.700 / 1.587** | 0.992 / 0.957 | 0.636 / 0.620 | 0.624 / 0.608 | **`0.5834 [0.5587, 0.6092]`** |
| Fresh (call/tot) | `wd-64` (`67.1 MB`) | 4 | **1.503 / 1.411** | 0.920 / 0.887 | 0.619 / 0.601 | 0.629 / 0.611 | `0.6122 [0.5664, 0.6616]` |

**Deterministic Cachegrind (`wd-64` `stream` / `fresh`):** `m3a_lin` cuts `DLmw` by **`2.9×–3.4×`** vs all M0 arms (`0.53M / 1.19M` vs `1.55M / 4.05M`), and cuts `Bcm` by **`56.2%`** vs `m0_master` (`6.48M` vs `14.79M`) and **`20.2%`** vs `m1_lin` (`8.12M`).

**Separate CLI baselines (`wd-256.json.gz → /dev/null`, uncontaminated RSS from tiny Python parent):** `igzip 2.31.0` `967.1 MB/s` (`10.1 MiB`), repaired `upigz-stream-P1` `887.0 MB/s` (`40.6 MiB`), `libdeflate-gunzip 1.19` `755.6 MB/s` (`294.7 MiB`), `rapidgzip 0.16.2 -P1` `728.5 MB/s` (`77.8 MiB`), `rapidgzip -P4` `643.0 MB/s` (`321.8 MiB`), unmodified `upigz-unmod-P1` `491.1 MB/s` (`552.0 MiB`).

---

## 7. Recalibrated Cost Model (`research/cost_model/`)

Copied from `research/w2-bench-cost-audit` (`bc3180e4ded217ea6eac370b48582d2e01e257c3`), updated with Wave 3 `M3a_lin_w3_composed` (`ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`), preserving all 8 stopped mechanisms, and adding explicit `i9_4k_fault_lock_uncertainty` (`6.83 / 13.65 / 40.96 GB/s` `pess / mid / opt`). `python3 research/cost_model/test_model.py` passes **17/17** tests (repo validation **16/16**).

Inferred i9-10900K ceilings (`wikidata_6`, `M3a_lin_w3_composed`, DDR4 `35 GB/s` mixed R+W):

| Regime | `t=10` GB/s `[low, high]` | `t=20` GB/s `[low, high]` | DRAM (B/B) | Bound |
|---|---:|---:|---:|---|
| `streaming_reused` | **`13.11 [11.54, 14.68]`** | **`14.40 [11.68, 16.13]`** | 2.12 | cpu |
| `fresh_4k_call_only` | `10.39 [6.83, 11.64]` | `11.42 [6.83, 12.79]` | 2.12 | cpu |
| `fresh_4k_drop_included` | `7.62 [6.71, 8.54]` | `8.17 [6.83, 9.15]` | 2.12 | cpu |
| `fresh_thp_2m` *(bimodal VM caveat)* | `12.13 [10.68, 13.59]` | `13.33 [11.68, 14.93]` | 1.97 | cpu |

- **3–5 GB/s fresh-output:** comfortably cleared by safe `M3a_lin_w3_composed` (`7.62–8.17 GB/s` drop-inc projected).
- **8–10 GB/s streaming:** cleared with margin (`13.11–14.40 GB/s` projected).
- **8–10 GB/s fresh-output `4 KiB`:** call-only clears (`10.39–11.42 GB/s`), **but** drop-included (`munmap` `~0.035 ns/B`) and pessimistic `mmap_lock` contention (`6.83 GB/s` at `600 ns/4K`) squeeze `fresh_4k_drop_included` to `6.71–9.15 GB/s`. Bare-metal `calloc_4k` vs `MADV_HUGEPAGE` vs pre-reserved `MAP_HUGETLB` testing in `QUALIFICATION-PLAN.md` settles this directly.

---

## 8. Wave 3 Integration Candidate Results (`research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`)

Standalone `#![forbid(unsafe_code)]` crate (`zero unsafe`, `zero csrc/isal_shim.c`, root `src/`/`Cargo.toml`/`build.rs` untouched; non-applied `build-rs-optional-isal.patch` verified via `git apply --check`).

**Integration bug caught & fixed:** `fast_bce::header_ok` originally delegated to `dynamic_header` (allowing incomplete codes via `build_slow`) instead of `dynamic_header_strict` with `codes_complete` checks, causing false-positive incomplete chunk starts that hurt `t=2,4` in `lut16_nib` arms. Fixing this flipped `m3a_lin_composed` to **24/24 faster than `m3a_lin_base`**.

**Verified gates (`data/verify.txt`):**
- `cargo test --release`: **6/6 PASS** (`limit<=322`, `FHCRC`/flags/truncation/trailing-garbage, 3-member concat, `stored_4m` `lut16_nib`, overlaps `dist=1..12 len=258`, `545/545` adversarial).
- Adversarial suite (all 5 arms × `fresh`+`stream` + `fast_bce` + `lut16_nib`): **`545/545` (`0 fail, 0 panic, 0 known_gap`)**.
- `spectest 2000` (levels `0..=10`, `1,200` `< 32 KiB`, all 5 arms): **`10,000/10,000` (`0 failures`)**.
- 4-corpus exactness (`wd-256`, `wd-64`, `binary`, `source` × 5 arms × `{1, 2, 4}`T × `{fresh, stream}`): **`120/120 PASS`**.
- `python3 bench_repro.py --smoke`: **PASS**.

### 8A. Track B — Streaming Bounded-Memory (`cap = t + 2`, reusable pool, VM Indicative Only)

| Corpus | `t` | **`m3a_lin_composed`** (GB/s) | `m3a_lin_base` | `m1_lin_composed` | `m0_branchless_composed` | `m0_master` | `composed / base` `[95% CI]` |
|---|---:|---:|---:|---:|---:|---:|---|
| `wd-256` | 1 | **0.657** | 0.594 | 0.501 | 0.425 | 0.395 | `0.9041 [0.8635, 0.9465]` |
| `wd-256` | 2 | **1.265** | 1.084 | 0.913 | 0.732 | 0.680 | `0.8569 [0.8195, 0.8960]` |
| `wd-256` | 4 | **2.279** | 2.091 | 1.544 | 1.123 | 1.035 | **`0.9175 [0.8592, 0.9797]`** |
| `wd-64` | 4 | **2.157** | 1.898 | 1.426 | 1.179 | 1.131 | `0.8799 [0.8647, 0.8954]` |
| `binary` | 4 | **1.146** | 1.078 | 0.786 | 0.754 | 0.659 | `0.9409 [0.8938, 0.9904]` |
| `source` | 4 | **0.252** | 0.217 | 0.212 | 0.206 | 0.180 | `0.8642 [0.8372, 0.8920]` |

### 8B. Track A — Fresh-Output Whole-Member (`call-only / drop-inc`, `drop_ms` separate, VM Indicative Only)

| Corpus | `t` | **`m3a_lin_composed`** (drop) | `m3a_lin_base` | `m1_lin_composed` | `m0_branchless_composed` | `m0_master` | `composed / base` `[95% CI]` |
|---|---:|---|---|---|---|---|---|
| `wd-256` | 1 | **0.548 / 0.540** (`6.9 ms`) | 0.495 / 0.488 | 0.421 / 0.416 | 0.259 / 0.256 | 0.245 / 0.243 | `0.9023 [0.8677, 0.9383]` |
| `wd-256` | 2 | **0.953 / 0.908** (`14.3 ms`) | 0.860 / 0.822 | 0.663 / 0.649 | 0.403 / 0.395 | 0.386 / 0.379 | `0.9019 [0.8563, 0.9499]` |
| `wd-256` | 4 | **1.828 / 1.685** (`12.9 ms`) | 1.627 / 1.505 | 0.956 / 0.920 | 0.615 / 0.600 | 0.597 / 0.582 | **`0.8901 [0.8447, 0.9379]`** |
| `wd-64` | 4 | **1.576 / 1.456** (`3.4 ms`) | 1.395 / 1.293 | 0.858 / 0.826 | 0.581 / 0.565 | 0.545 / 0.528 | `0.8856 [0.8578, 0.9143]` |
| `binary` | 4 | **1.019 / 1.019** (`0.0 ms`) | 0.964 / 0.964 | 0.828 / 0.827 | 0.822 / 0.822 | 0.735 / 0.735 | `0.9466 [0.9314, 0.9620]` |
| `source` | 4 | **0.229 / 0.229** (`0.0 ms`) | 0.200 / 0.200 | 0.207 / 0.207 | 0.201 / 0.201 | 0.177 / 0.176 | `0.8714 [0.8411, 0.9029]` |

*(Full 24-cell table in `research/integration_candidate/REPORT.md`: `m3a_lin_composed` wins **24/24** cells vs all 5 arms, and beats `m3a_lin_base` in **24/24** cells with **22/24** 95% CIs strictly `< 1.00`.)*

### 8C. Separate CLI Table (`wd-256.json.gz → /dev/null`, `os.wait4` median of 5, VM Indicative Only)

| Tool | Wall (ms) | GB/s | Peak RSS (MiB) | `minflt` |
|---|---:|---:|---:|---:|
| **`candidate zcat stream 4T`** | **180.78** | **1.485** | **124.2** | **31,797** |
| `candidate zcat fresh 4T` | 225.44 | 1.190 | 396.5 | 102,103 |
| `upigz unmod zcat 4T` | 246.52 | 1.089 | 258.5 | 66,057 |
| `igzip 2.31.0` | 267.02 | 1.005 | **14.0** | **718** |
| `rapidgzip 0.16.2 -P4 --verify` | 358.51 | 0.749 | 320.2 | 83,101 |
| `libdeflate-gunzip 1.19` | 366.92 | 0.731 | 294.7 | 66,298 |
| `rapidgzip 0.16.2 -P1 --verify` | 372.04 | 0.721 | 77.8 | 19,465 |
| `candidate zcat stream 1T` | 483.84 | 0.555 | 88.2 | 22,484 |
| `upigz unmod zcat 1T` (`main.rs:531` bug) | 532.76 | 0.504 | 552.0 | 141,113 |

### 8D. Deterministic Cachegrind (`t = 1`, delta over `none`)

| Scenario | `m3a_lin_composed` `Ir` | `m3a_lin_base` `Ir` (`Δ`) | `m0_master` `Ir` (`Δ`) | `DLmw` (`comp` / `m0_m`) | `Bcm` (`comp` / `m0_m`) |
|---|---:|---:|---:|---:|---:|
| `wd-64 / stream` | **`885.7M`** | `1,201.4M` (`-26.3%`) | `1,349.9M` (`-34.4%`) | `529.2K` / `1,546.5K` (`2.9×`) | `6.49M` / `14.86M` (`-56.3%`) |
| `wd-64 / fresh` | **`822.0M`** | `1,138.1M` (`-27.8%`) | `1,396.7M` (`-41.1%`) | `1,197.2K` / `4,045.2K` (`3.4×`) | `6.49M` / `14.86M` (`-56.3%`) |
| `source / stream` | **`73.6M`** | `95.6M` (`-23.0%`) | `100.6M` (`-26.9%`) | `39.5K` / `196.4K` (`5.0×`) | `861.4K` / `1,126.5K` (`-23.5%`) |
