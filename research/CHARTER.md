# Proof-Driven Algorithmic Research Charter for `upigz`

*Status: programme synthesis on `research/upigz-programme-synthesis` (base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`, Lean proofs branched from `research/w2-proof-refinement` @ `92988db978d32a0ad7b300e5579937da3d01ce9b`).*
*Extends [`docs/team/research-charter/README.md`](../docs/team/research-charter/README.md) with explicit gates, failure records, formal boundary semantics, and Wave 1–3 synthesis verdicts.*

> **Evidence caveat:** Every wall-clock timing measured on the shared 4-vCPU cloud VM (`Intel Xeon Platinum 8581C`, 2.10 GHz, KVM, no hardware PMU, simulated Valgrind LL cache `264 MiB` vs i9-10900K's `20 MiB` L3) is **indicative only**. Merge decisions, default changes, and published rankings are decided exclusively on the bare-metal i9-10900K workstation (`10C/20T`, dual-channel DDR4) via a pre-registered recipe (`research/QUALIFICATION-PLAN.md`).

---

## 1. Purpose and Scope

`upigz` targets high-throughput parallel decompression of **single-member** gzip/DEFLATE streams without a prebuilt index (e.g., Wikidata JSON dumps, zbMATH Open KG tarballs). This charter governs algorithmic research under `research/` and formal proofs under `lean/`.

It adopts the **experimental discipline** of `lmmx/mibz2` (`METHOD.md`, Gates G1–G5, constructor-first accounting, and "Records by the book") — **not** its mathematics. The inverse BWT, its LF-mapping, and its cycle structure do **not** transfer to DEFLATE/LZ77. Nothing in `upigz` transplants BWT algorithms or data structures; only the methodological rules carry over.

### Operational boundaries

1. **Control preservation:** `src/` is the untouched control implementation during exploration. Research prototypes, probes, and semantic twins live under `research/` on `research/<line>` branches and do not ship directly.
2. **Hand-off format:** A research line hands off a **port spec** and frozen synthesis (invariant with epistemic label, research-host evidence, registered i9 falsifier, build cost, and open obligations), not an unreviewed merge.
3. **No cloud timings as acceptance evidence:** All shared cloud VM timings are indicative only.

---

## 2. Epistemic Labels

Every quantitative or structural claim must carry exactly one of these labels:

| Label | Meaning | Allowed evidence |
|---|---|---|
| **proved** | Machine-checked proof in Lean 4 with zero `sorry`/`admit`/`native_decide` and standard axioms only (`#print axioms` recorded) | `lake build Upigz` + saved axiom stdout (`research/CHARTER-AXIONS.txt`, `research/PROOF-W2-AXIOMS.txt`) |
| **verified** | Checked exhaustively on a finite/bounded domain or differentially against a reference on synthetic or real streams | `spectest`, `research/semantics_check/`, `545`-check adversarial suite, byte-exact SHA-256 checks |
| **measured** | Native timing, instruction count, RSS, or byte count recorded with its host, build flags, and raw data | Saved `runs/` or `research/.../data/` files + exact command |
| **inferred** | Derived from generated assembly, cost modeling, or controlled variants without direct hardware counters | e.g., i9-10900K DDR4 traffic and `mmap_lock` scaling budgets before bare-metal PMU capture |
| **refuted** | Falsified by counterexample, proof, or pre-registered stop rule | Recorded with whether the *construction* or the *idea* failed |
| **open** | Unsettled hypothesis or missing obligation | Must name the cheapest next falsifier |

A theorem about Lean definitions is **proved** for those Lean definitions; the Rust decoder's agreement with those definitions is **verified**, never **proved**, until the Rust code itself is formally verified.

---

## 3. Regime Separation (Mandatory)

Measurements and cost models **must** separate two distinct operating regimes and never mix numbers across them:

1. **Fresh-output (whole-member / allocating):** allocating and first-touching the full decoded output. Must report *call-only* and *drop/`munmap`-included* separately, alongside `minflt`, `AnonHugePages`, and isolated peak RSS. On Linux 4 KiB pages, first-touch faults and write-allocate DRAM traffic dominate multicore ceilings regardless of decoder compute.
2. **Streaming (bounded-buffer / recycled):** bounded in-flight chunks (`cap = threads + 2` recycled buffers) written sequentially to a sink (`/dev/null`, pipe, or downstream parser), with bounded compressed input reading.

Likewise, **safe default** builds and **`unchecked` research** builds must always be labeled and reported separately. Build-level defects (e.g., `src/main.rs:531` eager doubling bug yielding 552 MiB RSS and 515 MB/s) must never be credited as algorithmic wins.

---

## 4. The Five Gates (G1–G5)

| Gate | Name | Requirement | Cheapest falsifier |
|---|---|---|---|
| **G1** | **Obligation & Semantics** | State the exact cost being attacked and the mathematical invariant relied on (`proved` / `verified` / `open`). | Lean 4 theorem or counterexample hunt (`spectest`, `semantics_check`). |
| **G2** | **Census (Host-Independent)** | Measure structural properties on target corpora before building kernels: block types, marker density, `|activeDom(Φ)|`, dead-marker offset, backward reachability, overlap distribution. | Pure counting probe (never timed as speedup evidence). |
| **G3** | **Constructor-First Pricing** | Price any new intermediate representation, summary, or Pass-1 **in isolation** against the baseline consumer. *The constructor must pay for itself.* | Same-binary paired A/B (`round 0` dropped, shuffled order, GM + 95% log-t CI) + `cachegrind`. |
| **G4** | **End-to-End Bounded Prototype** | Measure the full pipeline in the named regime including discovery, Pass 1, window chaining, Pass 2 / replay, CRC-32 + combine, ISIZE, and error/truncation parity with zlib. | Byte-exact SHA-256 + `545/545` adversarial suite + truncation matrix + paired A/B. |
| **G5** | **Registered Workstation Verdict** | Freeze build inputs and decision rule **before** running on bare-metal i9-10900K (paired shuffled rounds, A/A `[0.95, 1.05]`, byte-exact first). Outcome: `VALID PASS`, `VALID FAIL`, or `INVALID`. | Louis running the frozen recipe once `mibz2` frees workstation capacity. |

---

## 5. Known Recorded Failure: `i9-race/20261122T160855Z`

The first registered i9 race attempt (`i9-race/20261122T160855Z`, [`docs/journal/2026-11-22-i9-race-registration.md`](../docs/journal/2026-11-22-i9-race-registration.md)) failed during build before timing any arm.

- **Root cause (`build.rs:1-8`):** root `build.rs` unconditionally compiles `csrc/isal_shim.c` and emits `cargo:rustc-link-lib=isal` even when the `isal` arm is unused. On hosts without `libisal-dev`, Cargo fails to build the control binary.
- **Status:** `INVALID` (infrastructure/build failure — zero performance conclusion drawn).
- **Fix required before i9 qualification:** Gate `csrc/isal_shim.c` behind an optional Cargo feature `isal` (off by default); keep the `igzip` CLI binary as the ISA-L benchmark arm. All `research/` crates build standalone with zero dependency on `csrc/isal_shim.c` or `libisal-dev`.

---

## 6. Formal Proof Foundation (`lean/Upigz/`)

All 6 Lean `4.35.0-rc2` modules compile cleanly (`lake build Upigz`, 9 jobs, **zero warnings**, **zero `sorry`**, **zero `admit`**, **zero `native_decide`**, standard axioms only — see `research/CHARTER-AXIONS.txt` and `research/PROOF-W2-AXIOMS.txt`):

| Module | Lines | Audited Theorems | What is **proved** |
|---|---:|---:|---|
| `Upigz.Speculative` | 179 | 4 | LZ77 naturality core (`resolve_byte`, `resolve_map`, `speculative_resolve_n`, `speculative_resolve`) against vendored `lean-zip` @ `2f7a63f`. |
| `Upigz.Composition` | 1,518 | 39 | `WindowSym`/`WindowMap` monoid, `resolve_suffix_window`, Necessary & Sufficient Boundary + `activeDom` + minimality, `dead_marker_invariant`, short-history exactness (+ `len=0` counterexample), chaining & fallback merge (`pipeline_soundness_by_induction`). |
| `Upigz.TokenReplay` | 876 | 16 | Split-lane `9b \| 8b \| 15b` pack/unpack bijection, `510/511/512/1024` sentinel flushing, `replayTokens_eq_resolveLZ77`, truncation & naturality. |
| `Upigz.RingLinear` | 441 | 13 | Bounded rewind ring soundness (`copy_within` equivalence, stored-block handling, short chunks, instantiated at `160 KiB` and `192 KiB` exact). |
| `Upigz.BackwardPhi` | 520 | 13 | Modular overlap remap strict decrease, backward-trace equality to `execForward`/`extractWindow`/`resolve`, checkpoint jump soundness. |
| `Upigz.StreamIntegrity` | 550 | 29 | IEEE 802.3 CRC-32 `GF(2)` linearity, `crc32_combine_eq_append`, associativity & fold, `ISIZE` mod `2^32`, trailer round-trip, multi-member concatenation + strict EOF/garbage/truncation rejection. |
| **Total** | **4,084** | **114** | **Standard axioms only (`propext`, `Quot.sound`, `Classical.choice`; 3 axiom-free).** |

**Explicitly NOT claimed as `proved`:**
- Bit-level `BlockDecoder.step` equivalence to `lean-zip`'s `Deflate.Spec.decode.go` (Huffman headers, table build, `alignToByte`, `maxOutputSize`).
- Rust/LLVM codegen equivalence to the Lean models (currently **verified** by `research/semantics_check/`, `spectest`, and the `545`-check adversarial suite, not **proved**).

---

## 7. Wave 1–2 Verdicts & Postmortems (Wave 3 Pending Integration)

| Line / Mechanism | Wave | Verdict | Key Evidence / Postmortem |
|---|---|---|---|
| **M3a-lin** (`RingLinear <= 192 KiB` + split-lane tokens + `replay_u8_fast` + stripe-fused CRC-32) | W1 → W2 | **ADVANCE** | Cleared every G1–G4 bar. `0.2347 B/B` tokens (`wd-64`), `1.62–2.12 B/B` DRAM vs M0's `5.66 B/B`. Won **24/24** Wave 2 `w2_bench` cells (every 95% CI `< 1.00` vs `m1_lin`, `m0_fastskip`, `m0_master`, `m0_branchless_gp`): `2.226 GB/s` streaming / `1.700 GB/s` fresh (`1.587` drop-inc) at 4T `wd-256` (indicative VM). |
| **Safe BCE + `build_opt` (1-lit)** (`w2-kernel-finder`) | W2 | **ADVANCE** | Fixes `limit <= 322` bug; cuts panic calls `-22%` to `-49%`; `replay_bce` hits `2.843 GB/s` (`-35.8% Ir`); cuts safe-vs-unchecked `Ir` tax roughly in half (`+49.2% → +32.5%` `u8`, `+72.6% → +37.1%` `u16`). |
| **`lut16_nib` 32 KiB L1d finder + stored fallback** | W2 | **ADVANCE** | Exact `Option<u64>` parity across all corpora + `stored_4m`; `0.795–0.799×` (~`1.25×` faster) 1T across all 4 corpora; stays inside 32 KiB L1d (`0.6K` vs `21.7K D1mr` on `wd-64`). Overlapped finder+Pass-1 cuts 4T critical path to `0.812×` `source`, `0.931×` `binary`, `0.979×` `wd-256`. |
| **M1-lin** (`RingLinear <= 192 KiB` re-decode control) | W1 → W2 | **KEEP (control)** | `545/545` adversarial PASS, `24/24` corpus SHA-256 exact, zero `unsafe`. Loses `16–26%` 1T compute to `M3a-lin`; kept as clean low-DRAM (`1.73 B/B`) qualification arm for i9 `t=4..20`. |
| **M0 `resolve_m0_fastskip_8x`** (repaired control) | W2 | **KEEP (control)** | Cuts `M0` `Ir` by `-17.4%` (`1.112B`) without `resolve_m0_branchless_8x_gp`'s LLVM stripe-loop codegen cliff (serial 4-way SSE `vpinsrw`/`vpinsrb` chain in `w2_bench`). |
| **M2a** (direct byte + 1-bit bitmap + `u16` index stream) | W1 | **STOP** | Patch `2.48×` faster than M0, memory `1.753 B/B`, **but** constructor alone is `3.477× u8_direct` (`1.638× M0` total) due to per-byte bookkeeping on fragmented Wikidata runs (median 2 B). |
| **M2b** (dead-marker fast switch) | W1 | **STOP** | Fired on `0.00%` of chunks/bytes on `wd-64` and `source.tar.gz`; added `+13.9%` constructor overhead (`3.960× u8_direct`). |
| **M2c** (sparse span patch log) | W1 | **STOP** | Mean run `2.995 < 4.0` on `wd-64` 1 MiB; `1.839–2.258 B/B > M2a`; `3.505× u8_direct` ctor; `+6.21M` indirect branches. |
| **M3a-Ring64k** (strict 64 KiB modulo ring) | W1 | **STOP** | Dominated by `RingLinear` by `35–50%` (`s_m1_linring / s_m1_ring64k = 0.50–0.66×`). |
| **M3c** (`rev4k` / `rev8k` jump-backward `Φ_k`) | W2 | **STOP** | Honest falsification despite `-31%` to `-33%` fewer D1 misses: Poisson page dilution touches `72.8%–80.3%` of 4 KiB pages (`49.8%–54.5%` cmds) on Wikidata; pointer chasing collapses effective IPC from `13.56–13.73 GIr/s` (`RingLinear`) to `8.81–8.85 GIr/s` (`1.100×` `wd-64`, `1.176×` `wd-256`, `3.098×` `source`, `1.456×` `binary` vs `m3a_lin_ctor_192k`). |
| **M4** (parallel tree `WindowMap` scans at 1 MiB) | W1 | **STOP** | `serial_dense` = `0.37 ms` (`0.25%` of `wd-64` 1 MiB decode). 4T `blelloch`/`chunked` ran `0.45–0.83×` vs `serial_dense` across `n ∈ {16, 64, 256, 512}`. |
| **`2-lit` multi-literal Huffman entries** | W2 | **STOP** | Despite `65.1%` literal hit rate on `wd-64`, `promote_two_lit` slows tree build `2.46×` and `LIT2` dispatch adds `+2.71M Bcm` → **`1.1545×` regression** vs `u8_ctrl`. |
| **`unsafe` `MaybeUninit` fresh-output buffer** | W2 | **STOP** | `1.072 [0.937, 1.226]` vs safe `calloc` (0% gain: Linux `MAP_ANONYMOUS` is already demand-zero). Keep safe `vec![0u8; exact_len]`. |

| **W3 Integration Candidate (`m3a_lin_composed`)** | W3 | **QUALIFICATION-READY (VM-screened)** | Standalone `#![forbid(unsafe_code)]` crate (`ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`): `R192K + fast_bce + build_opt + replay_bce + lut16_nib + strict gzip + Kraft-complete header_ok`. Passes `545/545` adversarial (`0 known_gap`), `10,000/10,000` `spectest 2000`, `120/120` corpus checks. Wins **24/24** cells vs all 5 arms (`22/24` CIs `< 1.00` vs `m3a_lin_base`): `2.279 GB/s` stream / `1.828` (`1.685` drop-inc) fresh @ 4T `wd-256`, `-26.3%` to `-27.8%` `Ir` vs base (`-34.4%` to `-41.1%` vs `m0_master`). CLI `candidate zcat stream 4T`: `1.485 GB/s`, `124.2 MiB` RSS. |

---

## 8. Open Questions Requiring Bare-Metal i9-10900K

1. **Fresh-output `4 KiB` vs `MADV_HUGEPAGE` vs pre-reserved `MAP_HUGETLB`:** resolves the **`6.83 / 13.65 / 40.96 GB/s`** `4K` fault-lock uncertainty and `7.62 [6.71, 8.54] GB/s` (`10T`) / `8.17 [6.83, 9.15] GB/s` (`20T`) `fresh_4k_drop_included` envelope (and whether bare-metal Linux avoids the cloud VM's bimodal `MADV_HUGEPAGE` `sys` cliff).
2. **`R160K` vs `R192K` `RingLinear` inside i9's real `256 KiB` L2:** cloud VM has 2 MiB L2 per core; i9 has 256 KiB L2 per core.
3. **Full `t ∈ {1, 2, 4, 8, 10, 16, 20}` multicore ceilings** vs `rapidgzip 0.16.2 --verify`, `igzip 2.31.0`, `libdeflate-gunzip 1.19`, and repaired `upigz-master-control` on pinned `wikidata` (`1.34 GB`) and `zbmath` (`10.77 GB`).
4. **Root `build.rs` optional `isal` feature merge:** apply `research/integration_candidate/build-rs-optional-isal.patch` on the qualification branch before running master-control builds on hosts without `libisal-dev` (fixing `i9-race/20261122T160855Z`).
5. **CLI `std::fs::read` replacement & optional `unchecked` delta:** replace upfront `std::fs::read` in the CLI wrapper with streaming `read()` (`candidate zcat stream 1T` currently `88.2 MiB` RSS vs `igzip` `14.0 MiB`); optionally A/B a B5-reviewed `unchecked` feature (`13.11 → 16.29 GB/s` streaming projected) only after safe-default qualification.
