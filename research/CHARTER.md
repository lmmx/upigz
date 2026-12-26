# Proof-Driven Algorithmic Research Charter for `upigz`

*Status: active on `research/w1-charter-semantics` (base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`).*
*Supersedes no frozen registration; extends [`docs/team/research-charter/README.md`](../docs/team/research-charter/README.md) with explicit gates, failure records, and formal boundary semantics.*

## 1. Purpose and Scope

`upigz` targets high-throughput parallel decompression of **single-member** gzip/DEFLATE streams
without a prebuilt index (e.g., Wikidata dumps, zbMATH Open KG tarballs). This charter governs
algorithmic research under `research/` and formal proofs under `lean/`.

It adopts the **experimental discipline** of `lmmx/mibz2` (`METHOD.md`, gates, constructor-first
accounting, and "Records by the book") — **not** its mathematics. The inverse BWT, its LF-mapping,
and its cycle structure do **not** transfer to DEFLATE/LZ77. Nothing in `upigz` transplants BWT
algorithms or data structures; only the methodological rules carry over.

### Operational boundaries

1. **Control preservation:** `src/` is the control implementation during exploration. Research
   prototypes, probes, and semantic twins live under `research/` on their own `research/<line>`
   branches and do not ship directly.
2. **Hand-off format:** A research line hands off a **port spec** (invariant with epistemic label,
   research-host evidence, registered i9 falsifier, build cost, and open obligations), not a merge.
3. **No cloud timings as acceptance evidence:** Every timing measured on a shared cloud VM (such
   as the 4-vCPU Sapphire Rapids-class VM without a hardware PMU) is **indicative only**. Merge
   decisions, default changes, and published rankings are decided exclusively on the i9-10900K
   workstation (10 cores / 20 threads, dual-channel DDR4) via a pre-registered recipe.

---

## 2. Epistemic Labels

Every quantitative or structural claim in a journal entry, report, or port spec **must** carry
exactly one of these labels:

| Label | Meaning | Allowed evidence |
|---|---|---|
| **proved** | Machine-checked proof in Lean 4 with zero `sorry` and standard axioms only (`#print axioms` recorded) | `lake build Upigz` + saved axiom stdout (e.g. `research/CHARTER-AXIONS.txt`) |
| **verified** | Checked exhaustively on a finite/bounded domain or differentially against a reference on synthetic or real streams | `spectest`, `research/semantics_check/`, byte-exact SHA-256 checks |
| **measured** | Native timing, instruction count, RSS, or byte count recorded with its host, build flags, and raw data | Saved `runs/` or `research/.../data/` files + exact command |
| **inferred** | Derived from generated assembly, cost modeling, or controlled variants without direct hardware counters | e.g., estimated ~1.6 B/B vs ~5 B/B DRAM traffic before PMU measurement |
| **refuted** | Falsified by counterexample, proof, or registered rule | Recorded with whether the *construction* or the *idea* failed |
| **open** | Unsettled hypothesis or missing obligation | Must name the cheapest next falsifier |

A theorem about Lean definitions is **proved** for those Lean definitions; the Rust decoder's
agreement with those definitions is **verified**, never **proved**, until the Rust code itself is
formally verified.

---

## 3. Regime Separation (Mandatory)

Measurements and cost models **must** separate two distinct operating regimes and never mix
numbers across them:

1. **Fresh-output (whole-member / allocating):** allocating and first-touching the full decoded
   output (or large unrecycled buffers). Must report whether timing is *call-only* or
   *drop/munmap-included*, and record `minflt` and peak RSS. On Linux 4 KiB pages, first-touch
   page faults and write-allocate DRAM traffic can dominate multicore ceilings regardless of
   decoder compute.
2. **Streaming (bounded-buffer / recycled):** bounded in-flight chunks (e.g., `threads + 2`
   recycled buffers) written sequentially to a sink (`/dev/null`, pipe, or downstream parser),
   with bounded compressed input reading.

Likewise, **safe default** builds and **`unchecked` research** builds must always be labeled and
reported separately. Build-level regressions (e.g. `src/main.rs` eager allocation or whole-file
buffering yielding 1,882 MiB peak RSS on zbMATH) must be reported alongside kernel throughput.

---

## 4. The Five Gates (G1–G5)

Every candidate algorithm or optimization progresses through Gates G1–G5 in order. Skipping a gate
invalidates any claim made downstream.

| Gate | Name | Requirement | Cheapest falsifier |
|---|---|---|---|
| **G1** | **Obligation & Semantics** | State the exact cost being attacked and the mathematical invariant relied on. Label it (`proved` / `verified` / `open`). | Lean 4 theorem or counterexample hunt (`spectest`, `semantics_check`). |
| **G2** | **Census (Host-Independent)** | Measure structural properties on target corpora (Wikidata, source, binary, zbMATH) before building kernels: block types, marker density, `|activeDom(Φ)|`, dead-marker offset, backward reachability, overlap distance distribution. | Pure counting probe (never timed as speedup evidence). |
| **G3** | **Constructor-First Pricing** | Price any new intermediate representation, summary, or Pass-1 **in isolation** against the baseline consumer before crediting the consumer. **Rule:** *the constructor must pay for itself.* If `cost(constructor + consumer) ≥ cost(control)` or fails its break-even ratio in the cost model, close the construction. | Same-binary paired A/B (`round 0` dropped, shuffled order, geometric mean + 95% log-t CI) + `cachegrind` `Ir`/miss counts. |
| **G4** | **End-to-End Bounded Prototype** | Measure the full pipeline in the explicitly named regime (fresh-output or streaming) including discovery, Pass 1, window chaining, Pass 2 / resolve, CRC-32 + combine, ISIZE check, and error handling (truncation and corrupt input parity with zlib). | Byte-exact SHA-256 check + truncation matrix + `spectest` + paired A/B on research host. |
| **G5** | **Registered Workstation Verdict** | Freeze build inputs and decision rule **before** running on the i9-10900K (paired shuffled rounds, A/A noise arm inside `[0.95, 1.05]`, byte-exact validation first). Outcome is strictly `VALID PASS`, `VALID FAIL`, or `INVALID`. | `just submit <recipe>` on the i9-10900K. |

### Closing rules

- A failed prototype closes **its construction**, not necessarily the underlying idea. State
  explicitly which failed and what condition would reopen it (as with single-thread interleaving
  in `docs/journal/2026-11-22-interleaved-inflate.md`).
- **Rule of pre-registration:** decision rules, break-even bars, and stop rules are written before
  data exists and never moved after seeing results. Any bug discovered in a rule is reported under
  the original rule, followed by a new registration.

---

## 5. Records by the Book

Every experiment report (`REPORT.md`, `COST-MODEL.md`, or dated journal entry) must follow three
sections:

1. **The Book (pre-data):** exact commit SHA, host description, corpus digests, build flags
   (safe vs `unchecked`), pre-registered hypotheses, break-even ratios, stop rules, and knowingly
   unrealistic assumptions.
2. **Pre-Screen Checks:**
   - Byte-exact output match against the reference SHA-256 (for all arms).
   - Error/truncation behavior check when touching pipeline framing (`rapidgzip 0.16.2` silently
     exits 0 on truncated streams even with `--verify`; `upigz` must never exit 0 on truncated or
     corrupt input and must eliminate exit-101 panics in favor of defined zlib-class errors — F4).
   - Build-isolation check: research crates under `research/` must **not** depend on
     `csrc/isal_shim.c` or system `libisal-dev`.
   - A/A resolution check (95% CI inside `[0.95, 1.05]` for workstation registrations).
   - Generated-code inspection (`objdump` / `cachegrind`) when claiming a kernel improvement.
3. **Postmortem:** honest verdict (`VALID PASS` / `VALID FAIL` / `INVALID` / advance / close),
   raw data location, anomalies, what changed in understanding, and the exact next gate.

---

## 6. Known Recorded Failure: `i9-race/20261122T160855Z`

The first registered i9 race attempt (`i9-race/20261122T160855Z`, registered under
[`docs/journal/2026-11-22-i9-race-registration.md`](../docs/journal/2026-11-22-i9-race-registration.md))
failed during the build phase before timing any arm.

- **Root cause (`build.rs:1-8`):** the crate root `build.rs` unconditionally compiles
  `csrc/isal_shim.c` and emits `cargo:rustc-link-lib=isal` even when the `isal` comparison arm is
  not needed. On hosts lacking `libisal-dev`, Cargo fails to compile/link the control binary.
- **Status:** `INVALID` (infrastructure/build failure — **no** performance conclusion drawn).
- **Charter rule enacted:**
  1. Comparison-only C shims must be gated behind an optional Cargo feature before re-registering
     an i9 race (tracked outside `research/` when modifying `build.rs`).
  2. All Wave 1+ crates under `research/` are built standalone with **zero** dependency on
     `build.rs`, `csrc/isal_shim.c`, or `libisal-dev`.
  3. An `INVALID` run produces no performance ranking and triggers a clean fix + fresh
     registration.

---

## 7. Formal Boundary Semantics Foundation

`lean/Upigz/Speculative.lean` (unchanged from `#20`) proved the LZ77 naturality core
(`resolve_byte`, `resolve_map`, `speculative_resolve_n`, `speculative_resolve`) against vendored
`kim-em/lean-zip` @ `2f7a63f`.

`lean/Upigz/Composition.lean` extends it to the complete chunk-composition boundary contract
(all **proved**, zero `sorry`, standard axioms only — see `research/CHARTER-AXIONS.txt`):

1. **`WindowSym n` and `WindowMap n` monoid:** `bot | byte b | ref w`, with `id`, associative
   `comp`, `applyFn` (unconditional homomorphism), and `apply`/`applyList` (failing cleanly to
   `none` on `bot`).
2. **`resolve_suffix_window` / `resolveLZ77_suffix_window`:** closes the missing link from `#20`:
   `resolveLZ77 syms (P ++ W) = (P ++ ·) <$> resolveLZ77 syms W` whenever `dist ≤ W.length`.
3. **Necessary & Sufficient Boundary Theorem + `activeDom` + Minimality:** chunk continuation
   depends only on `WindowMap n`; downstream resolution observes only `activeDom Φ`; and any two
   distinct `WindowMap n` values are separated by a valid 1-byte reference continuation.
4. **Zero-Marker Absorption (`dead_marker_invariant`):** once the trailing `n` slots hold only
   `byte`, no literal or valid `dist ≤ n` copy can produce `ref` or `bot`, and `activeDom` is
   empty.
5. **Short-History / Malformed-Distance Exactness:** speculative decode over `bot`-padded short
   history (or `initWindow n`) followed by `apply` matches sequential `resolveLZ77` iff every
   reference has `len ≥ 1` (true for DEFLATE matches `3..=258`). The `len = 0` counterexample is
   explicitly proved (`short_history_len_zero_counterexample`).
6. **Chaining & Fallback Merge Lemma (obligation (b)):** for deterministic `BlockDecoder` steps
   over `stored`/`fixed`/`dynamic` blocks, `endPos = s` certifies `s` is a true boundary,
   `endPos ≠ s` rejects `s` as a false positive, and merging past `s` yields exact sequential
   semantics (`pipeline_soundness_by_induction`).

**Explicit open proof obligations (not claimed as `proved`):**
- Linking `BlockDecoder.step` to lean-zip's bit-level `Deflate.Spec.decode.go` (Huffman headers,
  table construction, `alignToByte`, `maxOutputSize` — obligation (a)1–2).
- Linking the production Rust decoders in `src/` to the Lean spec (currently **verified** by
  `spectest` and `research/semantics_check/`, not **proved**).

---

## 8. Research-Host Baseline Snapshot (Indicative Only)

Quoted from existing journals (`measured` on the 4-vCPU cloud VM; **not** acceptance evidence):

| Finding | Value | Label | Source |
|---|---|---|---|
| Wikidata 1.34 GB, `-P4`, safe | 1.15 GB/s (`0.750` [0.698, 0.807] vs rapidgzip -P4) | measured (cloud) | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| Wikidata 1.34 GB, `-P4`, unchecked | 1.21 GB/s (`0.677` [0.616, 0.744] vs rapidgzip -P4) | measured (cloud) | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| One-thread `par` vs byte kernel | 0.47 vs 1.03 GB/s | measured (cloud) | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| Wikidata marker survival | Never die in 16 MiB span; 7–48% symbols; 1–6K distinct window bytes | measured | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| Source / binary marker death | Median 1.6 / 4.4 MiB; p90 8.5 / 10.2 MiB | measured | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| zbMATH 10.77 GB (1 member), `-P4`, safe | 1.49 GB/s (`0.766` vs rapidgzip -P4, `0.972` vs igzip 1T), RSS 1882 MiB | measured (cloud) | `docs/journal/2026-11-22-zbmath-corpus.md` |
| Truncated input exit codes | rapidgzip 0 (even `--verify`); gzip/igzip 1; upigz 101 (panic) | measured | `docs/journal/2026-11-22-truncation.md` |
| Re-decode vs marker-resolve DRAM | ~1.6 B/B vs ~5 B/B | inferred | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| `spectest 6000` | 16,046 block starts (7,556 with history < 32 KiB), 0 counterexamples | verified | `docs/journal/2026-11-22-speculative-theorem.md` |
| `Upigz.Speculative` | 4 theorems, `propext` + `Quot.sound` | proved | `docs/journal/2026-11-22-lean-speculative.md` |
| `Upigz.Composition` | 35+ theorems/lemmas, standard axioms only, zero `sorry` | proved | `research/CHARTER-AXIONS.txt` |
