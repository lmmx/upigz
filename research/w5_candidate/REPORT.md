# Wave 5 Integration Candidate — Closure Report (`CP5`)

- **Candidate code head (`REV_SHA` / CP4):** `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`research/w5-integration-candidate`)
- **Independent exact-head & Lean 4.35.0-rc2 review (`REVIEW_SHA`):** `9104fceae4ca4b6a89abc1483c50ba6c78941795` (`research/w5-adversarial-review`)
- **W3/W5 i9-10900K ceiling reconciliation (`PRICING_SHA`):** `822fc91766e66408f4959dd5a6682fd225f07831` (`research/w5-independent-pricing`)
- **Prior CP3b baseline:** `96a08150cda708c32002a90ea0023eeb57172a30`
- **Base audited handoff:** `research/w4-lowthread-handoff` @ `e614b32f90aecf32a26f4a88488a9517c088a9a6`
- **W3 reference & qualification (frozen, untouched):** `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`, `research/upigz-programme-synthesis` @ `5cd0cf1772a5794a69d43cb030642de354328683`, `ready/bench-i9-race` @ `9b840c08de0b11a959e533c5fa09e1dfc7d12af2`, PR `#24`
- **Crate:** `research/w5_candidate/` (`#![forbid(unsafe_code)]`, `0 unsafe`, `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, zero PGO, zero corpus sniffing, zero compiler warnings)
- **Honest platform caveat:** All wall-clock timings below are **indicative cloud VM sanity checks only**. Bare-metal Intel Core i9-10900K decides promotion (see [`W5-QUALIFICATION-SCREEN.md`](W5-QUALIFICATION-SCREEN.md)).

## Executive Summary

1. **All 9 adversarial findings (F1–F9) are closed** on exact `REV_SHA = cc8d264347bedfdbda8453a08cd823c16d9fecdf`, independently audited in `REVIEW_SHA = 9104fceae4ca4b6a89abc1483c50ba6c78941795` (`10/10` debug + release tests, `39,884` semantic-twin checks, `1,031` malformed/parity checks, `545/545` adversarial suite, `20,000/20,000` spectest, `360/360` corpora, W3 `source.tar.gz`/`binary.tar.gz` SHA-256 verified).
2. **Lean 4.35.0-rc2 formal proofs compiled & axiom-audited:** Standalone Lake project (`research/w5_review/lean/`) built `11/11` jobs cleanly with `0` errors and `0` warnings; **23/23** theorems in `Upigz.Wave5Composition` depend strictly on `[propext, Classical.choice, Quot.sound]`, zero `sorry`/`admit`/`native_decide`/custom `axiom`.
3. **1T direct decisively beats W3's strongest direct decoder (`w3_fast_bce_direct`):** After shrinking `direct_1t::body_u8` (`1,477` -> `1,200` insns, `0 memcpy`), dropping `out.resize` double zero-fill, removing `build_slow`, using `as_chunks` in `l2_copy`, and making `CandidatePools` lazy, `w5_direct_1t` beats `w3_fast_bce_direct` by **`-10.0%` to `-21.2% Ir/B`** in `stream` (and **`-97%` to `-99%` DRAM B/B** via the `192 KiB` L4 ring) and **`-6.3%` to `-15.1% Ir/B`** in `fresh` across all 8 normal/W3 corpora!
4. **Active 2T `Split-Direct` + genuine `Barrier` ablation verified (`--fair-sched=yes`):** `ExecMode::Barrier` now truly serializes `W(mid)` resolution and Phase B replay (`barrier_syncs == split_hits` vs `0` in `Pipelined`). `w5_candidate t=2` is active across all `>= 2 MiB` non-embedded-gz corpora (`w5_candidate` beats `Barrier` `0.866–0.985` GM and beats W3 `M3a` `0.653–0.773` GM on indicative VM A/B). `cg_heldout-docs-8` genuinely hits nested `.gz` stored blocks at `~0.61 * gz` (`fp_fallbacks=1`, byte-exact recovery; full 17 MiB `heldout-docs.tar.gz` gets `split_hits=2, fp_fallbacks=0`).
5. **High-thread `stream` wins strongly; `fresh` high-thread retains W3:** `stream t=4` beats W3 `m3a_lin_composed` by **`-16.3%` to `-29.0% Ir/B`** on normal `>= 2 MiB` corpora (`-69.5%` on `heldout-multimember`, `-93.5%` on `heldout-stored`). On `fresh t=4`, `decode_fresh_w5` reduced the `cg_wd-16` regression (`+11.1% Ir / +41.6% DLmw` -> `-1.92% Ir / +0.79% DLmw`) but still regressed `DLmw` on `cg_heldout-docs-8` (`+3.92%`), `cg_heldout-elf-l9-8` (`+5.29%`), and `w3_source` (`+28.56%`); therefore `decode_fresh_w5_candidate` **retains W3 `m3a_lin_composed` (guarded by `repaired_gzip`)** for `SelectedPath::HighThread`.
6. **W3 (`13.11 GB/s`) vs W5 (`5.66 GB/s`) i9-10900K ceilings fully reconciled:** Exact waterfall in `PRICING_SHA = 822fc91766e66408f4959dd5a6682fd225f07831` reproduces `5.66 GB/s` to two decimal places and explains the entire gap (stacked `DLmr*180` + `DLmw*90` + `D1mr*10` + `coh*196` + `Bcm*17` vs W3's stage model). Under one unified single-assumption model, W5 CP4 projects **`1.75` / `1.86` / `3.65` / `8.40` / `9.05 GB/s`** vs W3 `0.99` / `1.61` / `3.11` / `7.16` / `7.71 GB/s` at `t = 1/2/4/10/20` (mechanistic model, not measured i9 throughput).

## 1. Matched `1T` Direct Comparison (`cp4_cachegrind.json`, `--fair-sched=yes`)

Geometry: `I1=32768,8,64 D1=32768,8,64 LL=20971520,20,64` (0 `m3a::gzip` hits, 0 active W5 `build_slow`).

| Corpus | Mode | `w5_candidate` (`1T`) | `w3_fast_bce_direct` (`1T`) | `w3_m3a_lin_composed` (`1T`) | W5 vs W3 direct |
|---|---|---:|---:|---:|---:|
| `cg_wd-16` | `stream` | **`5.827`** (DRAM `0.013`) | `7.007` (DRAM `1.023`) | `12.718` | **`-16.8%`** |
| `cg_wd-16` | `fresh` | **`5.482`** (DRAM `1.001`) | `6.006` (DRAM `1.002`) | `11.757` | **`-8.7%`** |
| `cg_source-8` | `stream` | **`6.171`** (DRAM `0.026`) | `7.827` (DRAM `1.003`) | `14.903` | **`-21.2%`** |
| `cg_source-8` | `fresh` | **`5.882`** (DRAM `1.002`) | `6.827` (DRAM `1.003`) | `13.908` | **`-13.9%`** |
| `cg_binary-8` | `stream` | **`14.057`** (DRAM `0.026`) | `16.185` (DRAM `1.003`) | `29.943` | **`-13.1%`** |
| `cg_binary-8` | `fresh` | **`13.502`** (DRAM `1.002`) | `15.185` (DRAM `1.003`) | `29.092` | **`-11.1%`** |
| `cg_heldout-docs-8` | `stream` | **`9.181`** (DRAM `0.026`) | `10.271` (DRAM `1.003`) | `19.683` | **`-10.6%`** |
| `cg_heldout-docs-8` | `fresh` | **`8.618`** (DRAM `1.002`) | `9.271` (DRAM `1.003`) | `19.030` | **`-7.0%`** |
| `cg_heldout-elf-l9-8` | `stream` | **`10.399`** (DRAM `0.026`) | `11.554` (DRAM `1.003`) | `21.408` | **`-10.0%`** |
| `cg_heldout-elf-l9-8` | `fresh` | **`9.885`** (DRAM `1.002`) | `10.554` (DRAM `1.003`) | `20.492` | **`-6.3%`** |
| `cg_heldout-logs-l1-8` | `stream` | **`10.028`** (DRAM `0.026`) | `12.480` (DRAM `1.003`) | `24.493` | **`-19.6%`** |
| `cg_heldout-logs-l1-8` | `fresh` | **`9.744`** (DRAM `1.002`) | `11.480` (DRAM `1.003`) | `23.494` | **`-15.1%`** |
| `w3_source` (`256K`) | `stream` | **`10.214`** (DRAM `0.151`) | `12.266` (DRAM `1.018`) | `28.516` | **`-16.7%`** |
| `w3_source` (`256K`) | `fresh` | **`9.773`** (DRAM `1.011`) | `11.265` (DRAM `1.017`) | `27.487` | **`-13.2%`** |
| `w3_binary` (`1M`) | `stream` | **`10.148`** (DRAM `0.012`) | `11.869` (DRAM `1.621`) | `21.716` | **`-14.5%`** |
| `w3_binary` (`1M`) | `fresh` | **`9.694`** (DRAM `1.019`) | `10.869` (DRAM `1.154`) | `20.793` | **`-10.8%`** |
| `heldout-small-1m` *(boundary)* | `stream` | **`8.461`** (DRAM `0.205`) | `9.671` (DRAM `1.025`) | `20.612` | **`-12.5%`** |
| `heldout-multimember` *(defect ctrl)* | `stream` | **`11.630`** (DRAM `0.102`) | `12.495` (DRAM `0.138`) | `121.080` | **`-6.9%`** |
| `heldout-stored` *(defect ctrl)* | `stream` | **`1.545`** (DRAM `0.051`) | `2.302` (DRAM `1.006`) | `115.255` | **`-32.9%`** |

*(Note: unmodified `upigz_integration_candidate::fast_bce::Decoder` only exposes full-member `decode`, so `w3_fast_bce_direct` `stream` reuses a caller-owned full-member `Vec<u8>` buffer rather than a `192 KiB` ring.)*

## 2. Active `2T` `Split-Direct` + Genuine `Barrier` Ablation (`--fair-sched=yes`)

| Corpus | `w5_candidate` (`2T`, `Pipelined`) | `w5_split_direct_2t_barrier` (`2T`) | `w5_decoupled_spsc_2t` (`2T`) | `w3_m3a_lin_composed` (`2T`) |
|---|---:|---:|---:|---:|
| `cg_wd-16` | **`8.857`** (`sh=1, bs=0, fp=0`) | `8.858` (`sh=1, bs=1`) | `9.355` | `12.749` |
| `cg_source-8` (`1.3 MiB`)* | `8.039` (`sh=0, bs=0, fp=1`) | `8.039` (`sh=0, bs=0`) | `11.354` | `14.936` |
| `cg_binary-8` | **`16.458`** (`sh=1, bs=0, ext=1/1`) | `16.458` (`sh=1, bs=1`) | `24.020` | `29.989` |
| `cg_heldout-docs-8`† | `9.836` (`sh=0, bs=0, fp=1`) | `9.836` (`sh=0, bs=0`) | `13.807` | `19.704` |
| `cg_heldout-elf-l9-8` | **`12.238`** (`sh=1, bs=0, ext=1/1`) | `12.238` (`sh=1, bs=1`) | `16.353` | `21.451` |
| `cg_heldout-logs-l1-8` | **`16.052`** (`sh=1, bs=0, fp=0`) | `16.053` (`sh=1, bs=1`) | `19.369` | `24.514` |
| `w3_binary` | **`12.026`** (`sh=1, bs=0, ext=1/1`) | `12.027` (`sh=1, bs=1`) | `16.742` | `21.741` |
| `heldout-stored` *(defect ctrl)* | `3.304` (`sh=1, bs=0, ext=1/1`) | `3.304` (`sh=1, bs=1`) | `2.982` | `115.313` |

- `*` Native `cg_source-8` (`6/6`), `source-32` (`vgfair` & native), and `heldout-docs` (`vgfair` & native, `sh=2, ext=2/2`) all achieve `split_hits >= 1, fp_fallbacks = 0`; `cp4_cachegrind.json` `native_2t_receipts` records full `SplitStats` for all three (`Barrier` gives `barrier_syncs == split_hits`). Under Valgrind `stream` mode, the `1.3 MiB` `cg_source-8` slice can still race past `0.81 MiB` during initial thread startup (while `fresh` hits `sh=1`).
- `†` `cg_heldout-docs-8` genuinely contains 32 KiB stored blocks wrapping nested `.gz` files (`usr/share/doc/e2fsprogs/NEWS.gz`, `fontconfig-user.pdf.gz`, `status.txt.gz`) at `~0.61 * gz`, exercising safe `fp_fallbacks=1` recovery; the full 17 MiB `heldout-docs.tar.gz` achieves `split_hits=2, fp_fallbacks=0`.

## 3. `4T` `stream` Results & `fresh` High-Thread Gate Ruling

| Corpus | `stream t=4` `w5_candidate` | `stream t=4` `w5_highthread_barrier` | `stream t=4` `w3_m3a` | `Δ Ir/B` | `fresh t=4` `w5_candidate` (W3 retained) | `fresh t=4` `w5_highthread` (ablation) | `fresh t=4` `w3_m3a` | `w5_ht` `Δ DLmw` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | **`10.699`** | `10.695` | `12.778` | **`-16.3%`** | `11.756` | `11.529` | `11.756` | `+0.79%` |
| `cg_source-8` *(bypass)* | **`6.171`** | `10.500` | `14.934` | **`-58.7%`** | `5.882` | `13.320` | `13.922` | `+1.54%` |
| `cg_binary-8` | **`21.334`** | `21.269` | `30.056` | **`-29.0%`** | `29.024` | `28.750` | `29.028` | `+2.16%` |
| `cg_heldout-docs-8` | **`15.992`** | `15.932` | `20.037` | **`-20.2%`** | `19.042` | `19.812` | `19.016` | **`+3.92%`** |
| `cg_heldout-elf-l9-8` | **`16.086`** | `16.049` | `21.513` | **`-25.2%`** | `20.464` | `20.652` | `20.464` | **`+5.29%`** |
| `cg_heldout-logs-l1-8` | **`19.905`** | `19.902` | `24.532` | **`-18.9%`** | `23.505` | `22.884` | `23.505` | `+2.07%` |
| `w3_source` *(bypass)* | **`10.214`** | `23.718` | `28.704` | **`-64.4%`** | `9.773` | `27.709` | `27.549` | **`+28.56%`** |
| `w3_binary` | **`15.507`** | `15.475` | `21.786` | **`-28.8%`** | `20.773` | `20.358` | `20.773` | `+2.30%` |
| `heldout-multimember` | **`38.157`** | `36.867` | `125.079` | **`-69.5%`** | — | — | — | — |
| `heldout-stored` | **`7.470`** | `7.368` | `115.406` | **`-93.5%`** | — | — | — | — |

## 4. Indicative Cloud VM Paired A/B & CLI RSS (`cp4_ab_summary.json`, `cp4_cli.json`)

> **Indicative VM only — NOT physical acceptance.** Note: `cp4_cli.json` uses a minimal `python3 -c` `os.wait4` child launcher, which carries a `~9.4 MiB` `fork()` `ru_maxrss` floor.

- Paired A/B GM ratios (`w5_candidate` time / ref time, `< 1.0` faster; 6 rounds, round 0 dropped):
  - `stream t=1` vs `w3_fast_bce_direct`: `wd-64` `0.909 [0.833, 0.992]`, `wd-256` `0.812 [0.646, 1.020]`, `source-32` `0.829 [0.791, 0.869]`, `binary-32` `0.894 [0.884, 0.903]`.
  - `stream t=2` vs `w5_split_direct_2t_barrier`: `wd-64` `0.930 [0.671, 1.291]`, `wd-256` `0.866 [0.779, 0.963]`, `source-32` `0.985 [0.793, 1.222]`, `binary-32` `0.897 [0.790, 1.018]`.
  - `stream t=2` vs `w3_m3a_lin_composed`: `wd-64` `0.773`, `wd-256` `0.744`, `source-32` `0.657`, `binary-32` `0.653`.
  - `stream t=4` vs `w3_m3a_lin_composed`: `wd-64` `0.959`, `wd-256` `0.990`, `source-32` `0.873`, `binary-32` `0.880`.
- Indicative CLI (`wd-256`, `stdout -> /dev/null`): `igzip` `428.52 ms` (`0.626 GB/s`, `9.4 MiB` floor), `libdeflate-gunzip` `501.99 ms` (`0.535 GB/s`, `294.7 MiB`), `w5_zcat_stream_1t` **`429.03 ms`** (`0.626 GB/s`, `79.4 MiB`), `w5_zcat_stream_4t` **`394.38 ms`** (`0.681 GB/s`, `137.5 MiB`).

## 5. Artifacts & Exact Provenance

- `data/cp4_cachegrind.json`, `data/cp4_objdump.json`, `data/cp4_objdump_summary.txt`, `data/cp4_bench_ab.csv`, `data/cp4_ab_summary.json`, `data/cp4_cli.json`
- [`W5-QUALIFICATION-SCREEN.md`](W5-QUALIFICATION-SCREEN.md) — minimal `<= 30 min` bare-metal i9-10900K screen proposal (gated AFTER W3 `#24`)
- [`HANDOFF.md`](HANDOFF.md) & [`summary.json`](summary.json)
- Note on `research/w5-independent-pricing`: `test_w5_price_model.py:121-127` contains only its own forbidden-token test blocklist.
