# Wave 6 Algorithmic Inventor Swarm: Charter, Baselines & Failed-Mechanism Record

## 1. Starting Point & Frozen Interface

- **Base commit:** `research/cfar-perf-interface@6b02c4e` (`6b02c4ee8e006a8476ddfbaa388c2ecc29035eae`)
- **Working branch:** `research/w6-algo-swarm`
- **Lean foundation (`lean/Upigz/`):**
  - `Upigz.Speculative` — LZ77 speculative decoding soundness against `lean-zip`'s `resolveLZ77`
  - `Upigz.Composition` — `WindowSym n`, `WindowMap n` endomorphism monoid, `resolveLZ77_suffix_window`, `windowMap_minimal`, `activeDom`, `dead_marker_invariant`, `short_history_exactness`, `pipeline_soundness_by_induction`
  - `Upigz.RingLinear` — bounded linear rewind ring soundness (`192 KiB` / `160 KiB`)
  - `Upigz.TokenReplay` — split-lane `TokenCmd` (`lit_run:9 | len-3:8 | dist-1:15`) pack/unpack and replay equivalence
  - `Upigz.BackwardPhi` — backward-reachability semantics for `Φ_k`
  - `Upigz.StreamIntegrity` — CRC-32 combine homomorphism and RFC 1952 trailer invariants
  - `Upigz.Wave5Composition` — 6A `DirectAfterDeath` suffix independence, `SplitDirect2T`, `L2` copy, zero-padded `lits`
  - `Upigz.CostSemantics` — exact `CostOps` commutative monoid, `ParCost` work-span algebra, `m3a_vs_m0_aux_traffic_delta`, `directAfterDeath_cost_saving`, `streaming_vs_fresh_page_bound`
- **Frozen CFAR v2 prices:** `research/perf_interface/evidence/frozen_primitive_prices_v2.json` (`calibration_only: true`, `validation_v1_touched: false`, `validation_v2_touched: false`, `0` hardcoded shared primitives).
- **Reference baselines:**
  - **W3:** `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (`m3a_lin_composed`, `m1_lin_composed`, `m0_branchless_composed`, `w3_fast_bce_direct`)
  - **W5:** `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`w5_candidate`: `direct_1t` at `t=1`/small, `split_direct_2t` at `t=2`, `w5_highthread` at `t>=3` stream, retained W3 `m3a_lin_composed` at `t>=3` fresh)

## 2. Objective & Non-Goals

- **Objective:** Invent, analyze, price, adversarially test, and implement a **substantial new algorithmic decoder mechanism** for single-member parallel DEFLATE decoding (`#![forbid(unsafe_code)]`, byte-exact + CRC-32/ISIZE + malformed-input parity) that **materially reduces instructions (`Ir/B`) AND intermediate memory traffic (`D1m`, `LLd`, DRAM `B/B`)** against BOTH W3 and W5 across streaming AND fresh-output parallel modes.
- **Explicit non-goals:**
  - No scheduler/chunk-size/pinning tuning (another campaign investigates scheduling).
  - No physical workstation dispatch, no `bench/workstation-queue.txt` edits, no `ready/*` tags, no merge to `master`, no heavy CI.
  - No `unsafe` code (`#![forbid(unsafe_code)]`).
  - Strict double zero-leakage: design, block census, micro-probing, and price modeling use ONLY the 5 calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`, `source-small`, `cal_wd-2`) and synthetic calibration micro-probes. All `validation` (v1) and `validation_v2` corpora remain strictly untouched until final end-to-end evaluation.

## 3. Baseline Gap Anatomy (Why Parallel Decoding Pays ~2× Direct `Ir/B`)

From `frozen_primitive_prices_v2.json` and `w5_candidate/REPORT.md` (Cachegrind `I1=32K D1=32K LL=20M`):

| Corpus | `w5_direct_1t` (stream / fresh) | `w3_m3a_lin_composed` 4T (stream / fresh) | `w5_highthread` 4T (stream / fresh) | Gap vs `direct_1t` |
|---|---:|---:|---:|---:|
| `cg_wd-16` | `5.83 / 5.48 Ir/B` | `12.78 / 11.76 Ir/B` | `10.70 / 11.53 Ir/B` | **1.84× – 2.19×** |
| `cg_source-8` | `6.17 / 5.88 Ir/B` | `14.93 / 13.92 Ir/B` | `10.50* / 13.32* Ir/B` | **1.70× – 2.42×** |
| `cg_binary-8` | `14.06 / 13.50 Ir/B` | `30.06 / 29.03 Ir/B` | `21.33 / 28.75 Ir/B` | **1.52× – 2.14×** |

*(W5 `w5_candidate` at `fresh t>=3` retains W3 `m3a_lin_composed` due to F9 `DLmw` regression from `tail_buf -> out` double-write; W5 `highthread` `RewindSize::R192K` also allocated `196,608` `u16` entries = `384 KiB`, exceeding 256 KiB i9 L2.)*

Key frozen CFAR v2 primitive prices (`Ir`):
- Shared micro-probes: `stored+crc = 1.5079 Ir/B`, `dyn_blk = 12,118.4 Ir`, `fix_blk = 19,175.1 Ir`, `finder_w3 = 157.15 Ir/B`, `finder_repaired = 67.21 Ir/B`.
- `w5_direct_1t`: `21.68 Ir/lit`, `87.50 Ir/match`, `0.71 Ir/match_byte`, `82.2K Ir` call base.
- `w3_m3a_lin_composed`: `32.12 Ir/lit`, `196.30 Ir/match`, `2.90 Ir/match_byte`, `0.63 Ir/token_cmd`, `645K Ir/worker`, `489K Ir/extra_chunk`, `1.41M Ir` call base.
- `w5_highthread`: `24.05 Ir/lit`, `130.58 Ir/match`, `0.345 Ir/match_byte`, `61.81 Ir/token_cmd` (pre-extinction only), `539K Ir/ring_rewind`, `607K Ir/worker`, `736K Ir/extra_chunk`, `3.53M Ir` call base.

## 4. Complete Failed-Mechanism Record (W1–W5) — Do NOT Repeat

Every inventor MUST read and respect these refuted mechanisms and their exact failure modes:

| ID | Mechanism | Wave | Exact Failure Mode / Quantitative Counterexample |
|---|---|---|---|
| **M0** | Full-chunk `u16` symbolic array + resolve | W1–W3 | `5.66 B/B` DRAM (hits 6.19 GB/s DDR4 wall at 8–10T); `232M Ir` cold zeroing; `13.74 Ir/match_byte` |
| **M1** | `u16` RingLinear Pass 1 + full Huffman re-decode Pass 2 | W1–W3 | Pays Huffman decode twice (`47.94 Ir/lit`, `205.69 Ir/match`, `5.24 Ir/match_byte`), 16–26% slower than M3a |
| **M2a** | Direct `u8` + per-byte marker bitmap + `u16` marker index stream | W1 | `3.477× u8_direct` constructor (`1.638× M0` total): per-byte bitset ops inside hot match loop crush IPC; `marker_idx` is `2*m B/B + 0.125 B/B` bitmap (exceeds M0 at high `m`) |
| **M2b** | `M2a` + per-byte `live_markers` refcount dead-switch | W1 | `3.960× u8_direct` (`+13.9%` over M2a): `+185M Ir`, `+357M D refs` from RMW refcount updates; fired `0.00%` on `wd-64` 1 MiB |
| **M2c** | Direct `u8` + sparse span patch log | W1 | `3.505× u8_direct`: mean marker run length on `wd-64` is `2.995 < 4.0`, making 8B/12B span descriptors larger (`1.84–2.26 B/B`) than dense index stream (`1.75 B/B`) + `+6.21M` indirect branches |
| **M3a-Ring64k** | Wrapping 64 KiB `u16` power-of-2 ring (`& 0x7FFF`) | W2 | 35–50% slower than linear rewind ring (`RingLinear`) due to per-byte wrap masking |
| **M3b** | Tokens-only Pass 1 + full-stream backward `Φ_k` | W1 | Tokens-only Pass 1 is fast (`0.778× u8_direct`, `-23% Ir`, `-42% D1m` vs `m3a_lin_ctor`), but demand `Φ_k` visits `99.84%` of `cmds` (`0.575× u8_direct`) and tiny corpora pay 32K init overhead |
| **M3c** | Tokens-only + 4K/8K page checkpoints + jump-backward `Φ_k` (`rev4k`) | W2 | Decisively slower (`1.10–3.10×` vs `m3a_lin_ctor_192k`) despite `-31..33% D1m`: (1) pointer-chasing & data-dependent branches collapse IPC (`8.85` vs `13.56 GIr/s`); (2) Poisson page dilution touches `73–80%` of 4K pages and scans `50–55%` of `cmds` even at `1.5%` reachable tokens; (3) checkpointing costs `+5–9.5%` |
| **M4** | Parallel Blelloch / chunked tree `WindowMap` compose | W1 | `serial_dense` compose takes only `41.6 µs` (`0.25%` of `wd-64`); parallel compose runs `0.45–0.83×` slower |
| **5A** | Branchless 2-literal Huffman wild-store | W4 | `2l11%` collapses outside Wikidata (`0.00–0.63%`); table build `1.89× Ir`, `1.76× Bcm`, net `+2.3–17.4% Ir` |
| **5B** | 2-step sign-bit lit loop | W4 | Regresses `docs +7.92% Ir` vs 3-step loop (keep single-refill inside 3-step loop only) |
| **5C** | `lit+len` 2-symbol Huffman entry | W4 | `LIT_LEN` dispatch explodes `Bcm +2.8–17.2%`, `+6.6–7.5% Ir` |
| **6B** | Slice-backed token constructor | W4 | Safe `extend_from_slice` double-write + register spill (`+188 insns`): `+3–5% D1mr`, `+0.22–2.40% Ir` |
| **6C** | 16-bit short-match token packing | W4 | Price-first STOP: saves `0.009–0.078 B/B`, `29–39%` tag entropy mispredicts cost `+2.6–4.1% Ir` |
| **L1** | `first_chunk::<32>()` safe cursor | W4 | Eliminates 6 panics but regresses `+0.67M–2.89M Ir` via register spills |
| **W5 F9 (fresh 6A)** | `6A Direct-After-Death` into `tok.tail_buf` then copy to contiguous `out` | W5 | Double-writes entire concrete tail (`DLmw +3.9..5.3%` on docs/elf, `+14.7%` on source), forcing W5 to retain W3 `m3a_lin_composed` for fresh `t>=3` |
| **2T CRC-offload** | Separate thread for CRC-32 | W4 | Lost in live A/B (`0.272` vs `0.297 GB/s`) due to cross-core cache line transfers |
| **Hidden `(t+1)` writer** | Extra writer thread beyond `t` | W4 | Net penalty `1.00–1.17×` on fast sinks from oversubscription/wakeup |
| **unsafe `MaybeUninit` fresh** | Uninitialized fresh output buffer | W2 | `1.072×` slower than safe `calloc` (OS zero-page CoW vs eager writes) |
| **Outlining `transition_direct`** | `#[cold] #[inline(never)]` on 6A transition | W4 | Regressed `+0.86M–1.14M Ir` from register spills across call boundary |

## 5. Fundamental Structural Questions for Wave 6 Inventors

Any new mechanism must survive **constructor-first pricing** on real calibration blocks AND **isolated Cachegrind measurement** of every novel primitive:
1. **Can we eliminate the `u16` RingLinear AND/OR Pass-2 full replay WITHOUT incurring M2a's per-byte bitmap tax or M3c's pointer-chasing IPC collapse?**
2. **Can we solve `fresh` high-thread (`F9`) natively — zero double-write of concrete output — while ALSO beating W5 `highthread` on `stream`?**
3. **Can we compute `Φ_k` (and resolve chunk output) with strictly less work and traffic than `RingLinear(u16) + TokenStream + Replay` across BOTH early-extinct (binary/docs/elf) AND slow/non-extinct (Wikidata JSON / logs-l1) streams?**
4. **Every novel primitive must be measured in isolation via Cachegrind (`Ir`, `D1mr`, `D1mw`, `DLmr`, `DLmw`, `Bcm`) AND native micro-benchmark (IPC / ns/op) before forecasting net savings.**
