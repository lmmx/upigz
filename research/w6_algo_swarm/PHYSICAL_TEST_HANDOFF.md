# Physical i9-10900K Test Handoff — Wave 6 Algorithmic Swarm (`research/w6-algo-swarm`)

> **STATUS: HANDOFF ONLY — NOT QUEUED IN `bench/workstation-queue.txt`.**  
> No `ready/*` tags created. No duplicate of `bench-i9-race` or `bench-i9-physical`. No production code modified.

---

## 1. Purpose & Scope

This handoff specifies the **minimal, defensible** physical Intel i9-10900K (10C/20T, `256 KiB` L2/core, `20 MiB` shared L3, DDR4-3200) experiment needed to resolve the remaining hardware question from the Wave 6 algorithmic swarm ([`REPORT.md`](REPORT.md), [`audit/AUDIT_REPORT.md`](audit/AUDIT_REPORT.md)):

- Does the deterministic instruction and L1-miss reduction of **`SF-TOK` (`RingFreeTok`)** strictly above **`w6_stream_ht` (`08209bd`)** translate to higher real throughput / IPC on physical DDR4-3200 and a real Skylake/Comet Lake branch predictor despite higher simulated `DLmw` and `Bcm/KiB`?
- **Conditionally only (secondary):** On a **genuinely disjoint** real structured-text/code corpus (NOT `val2-pylib-10`, which shares `59.37%` with `cg_source-8`!), does **`Palette-Direct`** beat `w6_stream_ht + SF-TOK` on real hardware?

---

## 2. Pinned Comparison Arms (Exact SHAs)

| Role | Arm | Branch / Commit | Binary / Crate |
|---|---|---|---|
| Baseline A | W3 `m3a_lin_composed` | `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` | `research/integration_candidate` |
| Baseline B | W5 `w5_candidate` | `cc8d264347bedfdbda8453a08cd823c16d9fecdf` | `research/w5_candidate` |
| Streaming anchor | `w6_stream_ht` (`FixedCaller`) | `research/w6-discovery@08209bd1478342d597150a85cb1ff57b4b100088` | `research/w6_candidate` |
| Fresh anchor | `pay_once_fresh` | `research/fresh-output-pay-once@3eeefa07072ec2613aacb803f56a82b57c83ab63` | `research/fresh_output_pay_once` |
| Primary surviving reference | `w6_sftok` (`SF-TOK` only) | `research/w6-algo-swarm@c90c559761ae90a319c90d8e42732aa94c77a5c6` | `research/w6_algo_swarm/w6_candidate` |
| Secondary conditional reference | `w6_palette` (`Palette-Direct` only) | `research/w6-algo-swarm@c90c559761ae90a319c90d8e42732aa94c77a5c6` | `research/w6_algo_swarm/w6_candidate` |

### Explicitly DROPPED Routes (Do NOT Spend Physical i9 Cycles)
- **`w6_candidate`, `w6_palette`, `w6_sftok` standalone in `fresh` mode (`t >= 3`):** Decisively beaten by `pay_once_fresh` (`7-3 Ir/B`, `9-1 LLd/DLmr/DLmw`, `7-0` idle-VM wall, `4-0 minflt`, `13×` stored, `2×` multimember).
- **Standalone `w6_candidate` / `w6_palette` as a drop-in replacement for `w6_stream_ht` in `stream` mode:** Lacks `W6-M4(b0)` SWAR stored finder (`+278.1%` on `val2-stored-6`, `+49.4%` on `val2-mixed-stored-dyn-6`) and `W6-M2` worker cap/wakeups (`+9.5%` on `val2-multimember-large`).
- **Pre-freeze killed designs:** `DIOP-IBP`, `Adaptive TailPhi`, `FD-PR u8` ring, Pass-1 `GF(2)` CRC basis, `highbit_only_markers` 64-byte skip.

---

## 3. Recommended Composition Path (Post-Validation Only)

If standalone physical i9 testing confirms `SF-TOK` wins on real dynamic streaming corpora, compose on a **new dedicated branch** (do NOT edit frozen `c90c559`):
1. **Base:** `w6_stream_ht` (`08209bd`, retaining `W6-M1` `R192K`, `W6-M2` targeted wakeups + per-member worker cap, `W6-M4(b0)` SWAR stored finder, `W6-M5` zero-copy `DirectC0`).
2. **Primary graft (`stream`):** `body_tokens_ringfree` + `is_ringfree_chunk` (`SF-TOK` wave-boundary & last-chunk `RingFreeTok`) replacing `RingLinear` on `RingFreeTok` chunks.
3. **Optional low-priority graft (`fresh`):** `RingFreeTok` inside `pay_once_fresh` (`3eeefa0`)'s **single-scope recycled `TokenBuf`** ONLY (do NOT bring back Two-Scope respawn or `512 KiB` slabs).
4. **Optional conditional graft (`stream`):** `Palette-Direct` (`palette.rs` + `body_clean_slice` + `PAL_COLL = 1<<12`) **only if** it beats `w6_stream_ht + SF-TOK` on genuinely disjoint real structured-text/code corpora below.

---

## 4. Physical i9-10900K Protocol

### 4.1 Five Distinct Boundaries (Keep Strictly Separate)
1. `streaming` (`cb = 262144` primary, `1048576` secondary for large corpora; sink write, `W6StreamScratch` / pool reuse noted separately from cold first call)
2. `fresh_4k_call` (4 KiB pages, call time only — `pay_once_fresh` vs W3/W5)
3. `fresh_4k_drop` (4 KiB pages, `call + drop` — `pay_once_fresh` vs W3/W5)
4. `fresh_thp_call` (transparent huge pages, call time only)
5. `fresh_thp_drop` (transparent huge pages, `call + drop`)

### 4.2 Thread Counts & Corpora
- **Thread counts:** `t ∈ {1, 2, 4, 10, 20}` (`t = 10` = 1 thread/physical core; `t = 20` = 2 SMT siblings sharing `256 KiB` L2).
- **Mandatory strictly-disjoint dynamic corpora:**
  - `val2-docs-12.tar.gz` (real UTF-8 docs, `0.000%` overlap)
  - `val2-fast-l1-10.tar.gz` (real L1 tar, `20.2%` Palette, `0.021%` CDC overlap)
  - `w3_binary.tar.gz` (real binary, `37.1%` concrete, `0.000%` overlap)
  - `heldout-docs.tar.gz` (`33.7 MiB` raw, `69.1%` concrete, `0.000%` overlap)
  - `val2-jsonl-16.json.gz` & `val2-dense-l9-10.json.gz` (`0%` Palette — pure `SF-TOK` test)
  - `val2-large-48m.json.gz` (`50.3 MiB` raw, `0.000%` overlap — L3/DRAM saturation test)
  - `heldout-wd-tail` (from `w6-discovery`, real disjoint Wikidata JSON for conditional `Palette-Direct` test)
  - **New corpus prerequisite for `Palette-Direct` decision:** build a **true disjoint Python 3.12 stdlib tarball** excluding `/usr/include` (fixing `build_v2_validation_corpora.py:143`). Verify `0.00%` tar-member and `< 0.5%` CDC overlap against all 5 calibration corpora before running.
- **Guardrail corpora (verify zero regression after composition):** `val2-stored-6.gz`, `val2-mixed-stored-dyn-6.gz`, `val2-multimember-large.gz`.
- **Excluded from unseen scoring:** `val2-pylib-10.tar.gz` (`59.37%` overlap with `cg_source-8`), `w3_source.tar.gz` (`61.84%` overlap with `source-small`).

### 4.3 Execution & Counter Methodology
- **Cold-subprocess paired interleaved runs:** 1 warmup + `>= 11` alternating rounds per `(corpus, mode, t)`, reversing arm order on odd rounds. **No in-process glibc `M_MMAP_THRESHOLD` recycling** on `fresh` arms. Report raw `total_ms`, `none_ms`, and `net_ms` (median + IQR + `p95/p50`) separately so `none`-subtraction cannot mask short-decode differences.
- **Hardware `perf stat` counters:** `instructions`, `cycles`, `IPC` (`instructions/cycles`), `L1-dcache-load-misses`, `LLC-loads`, `LLC-load-misses`, `branch-misses`, `context-switches`, `minor-faults`, plus `max_rss` via `/usr/bin/time -v` / `wait4`.
- **Pre-timing exactness gate:** SHA-256 + byte length match against `gzip -dc` on every `(corpus, arm, mode, t)` cell.

---

## 5. Falsification Thresholds (Adopt / Graft / Discard)

| Candidate | ADOPT / GRAFT Criterion (on i9-10900K `t = 10`, `stream`) | DISCARD Criterion |
|---|---|---|
| **`SF-TOK` graft onto `w6_stream_ht`** | Geomean wall speedup **`>= 3%`** (or `>= 5%` on `val2-jsonl-16`/`val2-dense-l9-10`/`val2-docs-12`) with `p95/p50 <= 1.08`, zero regression `> 1%` on stored/mixed/multimember, and real `instructions` drop matching Cachegrind within `±3 pp`. | Geomean wall delta `<= 0%` (i.e., real `branch-misses` / `LLC-load-misses` / DRAM writeback erase the `-3%..-12%` `Ir` win), OR `t = 20` SMT regresses `> 3%`. |
| **`Palette-Direct` conditional graft** | Requires **>= 5% wall speedup over `w6_stream_ht + SF-TOK`** on at least 2 **genuinely disjoint** real structured-text/code corpora (`heldout-wd-tail`, true Python stdlib, `val2-fast-l1-10`) at `t = 10`, with `<= 2%` regression on non-collapsing corpora (`val2-jsonl-16`, `val2-large-48m`, `w3_binary`). | Fires `< 5%` or loses on wall time on disjoint real structured text/code, OR `LLC-load-misses` / `branch-misses` regression cancels instruction gains. |
| **`SF-TOK` optional `fresh` graft onto `pay_once_fresh`** | Strictly beats `pay_once_fresh` on `fresh_4k_call` geomean by `>= 2%` with `minflt` non-increasing and `p95/p50` non-worsening. | Regresses `minflt`, `max_rss`, `fresh_4k_drop`, or `wall_ms` on any dynamic/stored/multimember corpus. |

---

## 6. Explicit Non-Actions

- `bench/workstation-queue.txt` was **not** modified.
- No `ready/*` tag was created or pushed.
- No production `src/`, `Cargo.toml`, `Justfile`, `research/perf_interface/`, or `lean/` file was touched.
- No run from this handoff overlaps with `bench-i9-race` (upigz vs rapidgzip/igzip) or `bench-i9-physical` (M3a vs repaired M0).
