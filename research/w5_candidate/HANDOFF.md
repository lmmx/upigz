# Wave 5 Ranked Handoff: Safe-Rust Unified Successor Candidate

**Final Wave 5 Candidate Branch:** `research/w5-integration-candidate` (CP2 code: `c67c19fc33b8054b1e1f41716a71ce210171cbab`; CP3 adds `REPORT.md`, `HANDOFF.md`, `summary.json`, and `cp3_*` evidence)  
**Starting Wave 4 Handoff (untouched):** `research/w4-lowthread-handoff` @ `e614b32f90aecf32a26f4a88488a9517c088a9a6`  
**Untouched Frozen References:**
- `master`: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`
- `bench-data`: `9a76bfdeeed84de68fa05a8dd64de30a084acd74` *(moved externally from `6da6d985d00020f09e12f62fcad7be557b67f45f` at `2026-12-26T21:22:25Z` to restore W3 `source.tar.gz`/`binary.tar.gz`; never edited by Wave 5)*
- `evidence`: `66172b7e6474f88fcaad254f0eb663a89d81fdcb`
- `research/upigz-programme-synthesis`: `5cd0cf1772a5794a69d43cb030642de354328683`
- `research/w3-integration-candidate`: `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`
- `research/w3-final-review`: `03da85a659a4098e01dbe934f48e1be163428c4f`
- `research/i9-qualification-ready`: `ce34024c93dd55e741837eebf7268f596785c3df`
- `research/i9-qualification-review`: `ab5c701e1296ea447db6efc0212c2a7a3efa6791`
- `ready/bench-i9-race` tag: `9b840c08de0b11a959e533c5fa09e1dfc7d12af2`
- PR `#24`, all `research/w4-*` branches, root `src/`, `Cargo.toml`, `build.rs`, `bench/workstation-queue.txt`, and `research/integration_candidate/`

**Governance:** `#![forbid(unsafe_code)]` across every Wave 5 crate (`0 unsafe`), `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, zero PGO, zero special-corpus dispatch, zero PRs/merges/releases/shared-CI/i9 dispatch, 100% `Louis Maddox <louismmx@gmail.com>` attribution.

---

## 1. Exact Verified Remote SHAs (All 7 Wave 5 Branches)

| Role | Remote Branch | Checkpoints (exact 40-char SHAs) | Final Head SHA |
|---|---|---|---|
| **Durable Corpora** | `research/w5-bench-data` | orphan root | `e4875289d69f1dace3f9d8d820a028c2993c0756` |
| **Peer 1 (Low-Thread)** | `research/w5-lowthread-comp` | CP1 `1ec1c46ece101fee8257c9c4bf6818438d7f54b1` → CP2 `9bec32dcde11cd28251f7f00f97b108943ea8146` → CP3 `1d046b20c9268c5d99257cadf7d6f81fdd10c17d` | `1d046b20c9268c5d99257cadf7d6f81fdd10c17d` |
| **Peer 2 (High-Thread)** | `research/w5-highthread-comp` | CP1 `c2dc1748e1febb6eca0765cc167ffea35c7a98f8` → CP2 `c57481767401b52e36422c92ff1e9d0fced5b210` → CP3 `2f635393508fd44d7cfdbb72147711e3213bddf8` | `2f635393508fd44d7cfdbb72147711e3213bddf8` |
| **Peer 3 (Repairs)** | `research/w5-crosscutting-repairs` | CP1 `4e3cd6c57cb64cef79e92663f9663ad58f8053ae` → CP2 `7e26364b6e0aceee31f229819bc71a77a0a0356a` → CP3 `8e23c7c7458ad7835157212a9022a34611287677` | `8e23c7c7458ad7835157212a9022a34611287677` |
| **Peer 4 (Pricing)** | `research/w5-independent-pricing` | CP1 `44077ddda33b06e6d4c70c0c9a4498ac352faec0` → CP2 `8f808e68a25159b2e8201d260dc5ecd5b0ba4190` → CP3 `449f26f8e65a3fdd079a31722210dc8a2baae579` | `449f26f8e65a3fdd079a31722210dc8a2baae579` |
| **Peer 5 (Review/Lean)** | `research/w5-adversarial-review` | CP1 `e2feb43e26314ba1954ba3844c1e44d46da2d177` → CP2 `5517950352d724acd2d5247ff11f0daa9a45f676` → CP3 `e78d546dbb69473de0b9a7f69339b8881aa0a288` | `e78d546dbb69473de0b9a7f69339b8881aa0a288` |
| **Candidate (Unified)** | `research/w5-integration-candidate` | CP1 `d663ffbc0752a5bd0ddba37898b628707b6fa091` → CP2 `c67c19fc33b8054b1e1f41716a71ce210171cbab` → CP3 *(this commit)* | *(see `git ls-remote origin refs/heads/research/w5-integration-candidate`)* |

---

## 2. Frozen Stream-Agnostic Dispatch Rule (`src/lib.rs::select_path`)

Zero corpus sniffing — parameterized strictly by `(threads t, compressed_bytes C, chunk_bytes)` and execution mode (`stream` vs `fresh`):

| Regime | Condition | Selected Path | Active Configuration |
|---|---|---|---|
| `t = 1` | Always (`B(1) = +∞`) | `direct_1t` | `L2` copy + inline `build_opt` + `L4 192 KiB` ring + stripe CRC-32 (`stream`) / bomb-safe `ISIZE` `prealloc` (`fresh`) |
| `t = 2` | `C < 1 MiB` (`B(2) = 1 MiB`) | `direct_1t` | Bypasses thread spawn & finder overhead |
| `t = 2` | `C >= 1 MiB` | `Split-Direct 2T` | **`f* = 0.61`**, `6A` suffix extinction, `L2`, inline `build_opt`, 8B zero-pad, persistent worker, reusable slots, `global_lut16_nib()` (single `OnceLock`), `repaired_finder` (`dyn_budget = 16 KiB`). `decoupled_spsc_2t_16k` retained strictly as opt-in alternative/diagnostic. |
| `t >= 3` | `C < 2 × chunk_bytes` | `direct_1t` | Cleanly bypasses parallel machinery below 2-chunk floor |
| `t >= 3` | `C >= 2 × chunk_bytes` (`stream`) | `M3a-lin R192K` | `EXT = true (6A)`, `L2 = true`, `PAD_LITS = true`, `L983_FIX = false`, `DIRECT_C0 = false`, `dyn_budget = 16 KiB`, strict `t`-thread `pipelined_t` (`cap = t + 2`, no extra writer thread), strict `data_len` RFC 1952 bounds |
| `t >= 3` | `C >= 2 × chunk_bytes` (`fresh`) | `M3a-lin R192K` | `EXT = false` (`6A` gated OFF per `LL=16–20 MiB` eviction cliff), `L2 = true`, `PAD_LITS = true`, `L983_FIX = false`, `DIRECT_C0 = false`, `vec![0u8; total_member_len]` on single-member `base == 0` |

---

## 3. Complete Failed / Stopped Mechanisms Ledger (Waves 1–5)

Do **not** revive any mechanism below without a materially new algorithmic premise clearing a frozen price bar:

| Wave | Mechanism | Failure Mode / Reason Stopped | Record Branch |
|---|---|---|---|
| W1–W3 | `M2a`, `M2b` (per-symbol `live_markers`), `M2c` | Representation / replay overhead exceeded savings vs `M3a-lin` | `research/upigz-programme-synthesis` |
| W1–W3 | `M3a-Ring64k`, `M3c` (`rev4k`/`rev8k`), `M4` (tree scan @ 1 MiB) | Window eviction / tree-scan overhead exceeded M3a-lin 1 MiB steady state | `research/upigz-programme-synthesis` |
| W4 | `L1` (`first_chunk::<32>()` cursor) | Eliminated last 6 panics (`6 → 0`), regressed `+0.67M..+2.89M Ir` via register/stack spills | `research/w4-safe-kernel-bce` |
| W4 | `5A` (branchless 2-lit wild-store) | `2l11%` is Wikidata-only (`0.00%–0.63%` elsewhere); build `Ir 1.89×`, `+2.3%..+17.4% Ir` | `research/w4-huffman-chain-breaker` |
| W4 | `5B` (2-step sign-bit + single-refill) | 2-step lit refill regressed `docs +7.92% Ir` | `research/w4-huffman-chain-breaker` |
| W4 | `5C` (`lit+len` 2-symbol entry) | `LIT_LEN` dispatch exploded `Bcm +2.8%..+17.2%`, `+6.6%..+7.5% Ir` | `research/w4-huffman-chain-breaker` |
| W4 | `6B` (slice-backed token ctor) | Safe `extend_from_slice` double-write + register spill: `+3–5% D1mr`, `+0.22–2.40% Ir` | `research/w4-hybrid-extinction-m3a` |
| W4 | `6C` (16-bit short-match packing) | Price-first STOP (0 code): tag entropy fails `wd-64` (`+2.6%..+4.1% Ir`) | `research/w4-hybrid-extinction-m3a` |
| W4 | `2T CRC-offload` | `0.950×–0.977×` modeled, slower in live A/B | `research/w4-decoupled-pipeline` |
| W4 | `direct_chunk0_bypass` (separate `thread::scope`) | Extra mini-barrier regressed `stream` (`0.98×–1.19×` vs `m3Pt`) | `research/w4-price-model-ablation` |
| **W5** | **`UNCOND_DIST_REFILL` / `L983_FIX`** | Unconditional 2nd refill in 3-step loop cuts `Bcm`, **adds `+1.1%..+12.1% Ir`**, loses `cyc/B` on `9/9` slices | `w5-lowthread-comp`, `w5-highthread-comp` |
| **W5** | **`6A Direct-After-Death` in `fresh` mode** | `LL = 16–20 MiB` eviction cliff: `DLmr 1.54×–2.80×`, `DLmw 1.31×–1.90×`, DRAM `3.00–4.64 B/B` | `w5-highthread-comp`, `w5-independent-pricing` |
| **W5** | **`DIRECT_C0` inside shared `Condvar` (`stream`)** | `tail_buf` alloc/copy regressed `cg_source-8` **`+12.86% Ir`, `+81% DLmw`**, live `wd-256`/`source-32` (`1.093×–1.145×`); turned OFF in CP2 | `w5-independent-pricing`, `w5-integration-candidate` |
| **W5** | **`dyn_budget_bytes = 0` (stored-probe-first default)** | Normal dynamic finder `Ir` regressed `1.29×–2.44×` vs W3; raised to `16 KiB` in CP2 | `w5-independent-pricing`, `w5-integration-candidate` |
| **W5** | **Duplicate `SHARED_LUT` `OnceLock` in `split_direct_2t`** | Wasted `+2.13M Ir` constructor initialization; redirected to `global_lut16_nib()` in CP2 | `w5-independent-pricing`, `w5-adversarial-review` |
| **W5** | **`Decoupled SPSC 2T` as default `2T` path** | Safe & lowest `DLmw` (`3.218 Ir/B` stored), but `+4.7%..+64.4%` more `Ir/B` than `Split-Direct 2T` on normal corpora | `w5-independent-pricing`, `w5-adversarial-review` |

---

## 4. Benchmark Corpus Availability & W3 Gap Disclosure

- **Durable Wave 5 corpus set (18 verified items):** Fetchable and SHA-256 verified deterministically via `research/w5_candidate/scripts/w5_corpus.py`, backed by orphan branch `research/w5-bench-data` (`e4875289d69f1dace3f9d8d820a028c2993c0756`) for the 4 non-rebuildable OS-derived archives (`source-32.tar.gz`, `binary-32.tar.gz`, `heldout-docs.tar.gz`, `heldout-elf-l9.tar.gz`), `origin/bench-data` for `wd-256.json.gz`, `git archive 7e092a6ea42377f0f127aa970f9f35c1b10dabfc src docs lean | gzip -6 -n` for `source-small.tar.gz`, and deterministic PRNG seeds for synthetic controls (`heldout-logs-l1`, `heldout-stored`, etc.).
- **W3 qualification archives (verified in CP3b):** Originally absent at Phase 0, W3's `source.tar.gz` (`387,871 B`, gz SHA-256 `c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446`, raw `1,423,360 B` `273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d`) and `binary.tar.gz` (`4,914,340 B`, gz SHA-256 `5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96`, raw `17,428,480 B` `bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6`) were added externally to `origin/bench-data` @ `9a76bfdeeed84de68fa05a8dd64de30a084acd74`. Both passed `w5_corpus.py fetch-w3` digest verification, `zcat` SHA-256 checks (`t=1,2,4`), and identical-condition Cachegrind (`REPORT.md` §3C, `data/cp3_w3_qual_cachegrind.json`).

---

## 5. Zero-Copy Restart & Reproduction Instructions

No machine-specific paths or manual copying required. From any clean clone of `lmmx/upigz`:

```bash
# 1. Fetch candidate & corpus branch (single-branch clones need explicit refspecs)
git fetch --no-tags origin \
  refs/heads/research/w5-integration-candidate:refs/remotes/origin/research/w5-integration-candidate \
  refs/heads/research/w5-bench-data:refs/remotes/origin/research/w5-bench-data
git worktree add ../upigz-w5 origin/research/w5-integration-candidate
cd ../upigz-w5

# 2. Fetch & verify all 18 pinned corpora (+ W3 source.tar.gz/binary.tar.gz from origin/bench-data)
python3 research/w5_candidate/scripts/test_w5_corpus.py
python3 research/w5_candidate/scripts/w5_corpus.py fetch ./target/w5-corpus --all
python3 research/w5_candidate/scripts/w5_corpus.py fetch-w3 ./target/w5-corpus
python3 research/w5_candidate/scripts/w5_corpus.py check ./target/w5-corpus --all

# 3. Build & run unit, adversarial, spectest, and 12-corpus SHA-256 verification gates
cd research/w5_candidate
cargo test --release && cargo build --release
./target/release/upigz_w5_candidate verify ../../target/w5-corpus
./target/release/upigz_w5_candidate spectest 2000

# 4. Reproduce identical-condition W5 vs W3 objdump, Cachegrind, paired A/B, and CLI tables
#    (requires valgrind, objdump; optional igzip & libdeflate-gunzip for CLI table)
UPIGZ_CORPORA=../../target/w5-corpus CARGO_TARGET_DIR=./target \
  python3 scripts/repro_w5_vs_w3.py
```

### Recommended Next Step (Wave 6 / Bare-Metal Qualification)

1. Leave PR `#24` and the frozen W3 i9 qualification untouched until `mibz2` completes.
2. Optionally apply the small post-CP2 cleanups listed in `REPORT.md` §8 (`copy_long_ge32` bounds-check removal, remaining `build_slow` removal in `highthread`/`tokens_6a`/`tokens_only`, F3 `provisional_body_end` wiring, F5/F6/F7 hygiene, stale `direct_c0` doc comment, and Lean 4.35.0-rc2 compilation of `research/w5_review/lean/Wave5Composition.lean` on a Lean host).
3. Run bare-metal i9-10900K qualification comparing `w5_candidate` against `w3_m3a_lin_composed`, `igzip`, and `libdeflate-gunzip` (fixing CLI RSS measurement to run in a fresh minimal launcher rather than after large in-process Python loads).
