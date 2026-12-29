# Frozen Forecast & Decision Rules (`pay_once_fresh`, Committed Pre-Prototype)

**Status:** FROZEN BEFORE ANY PROTOTYPE CODE IS WRITTEN, COMPILED, OR MEASURED.  
**Date:** 2026-12-27  
**Branch:** `research/fresh-output-pay-once`  
**Baseline compared against:** Unmodified W3 fresh path retained by W5 `cc8d2643` (`w3_m3a::decode_fresh_padded_composed_stats` for `t >= 3`, `w5_split_direct_2t` for `t = 2`, `w5_direct_1t` for `t = 1`), inside the same release binary (`-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `#![forbid(unsafe_code)]`).

> **Discipline:** No number in this file may be edited after prototype code is compiled or measured. Any deviation between forecast and measurement is scored and reported verbatim in `REPORT.md` and the dated journal. Streaming (`stream_reused`) is measured strictly separately to verify zero regression and is NEVER counted as a fresh-output gain.

---

## 1. Frozen Deterministic Predictions (Cachegrind, `strace`, Faults, Peak RSS)

Measured against exact `data/cachegrind_cliff.json`, `data/census_w3_fresh.json`, and `data/strace_audit.json` baselines:

| Metric / Corpus (`t=4` unless noted) | Baseline (`w3_m3a_lin_composed`) | Frozen Prediction (`pay_once_fresh`) | Predicted Ratio / Delta |
|---|---:|---:|---|
| **`cg_wd-16` (`16.71 MB`) `Ir`** (`t=4`) | `198.4M` (`11.88 Ir/B`) | **`156M – 184M`** (`9.3 – 11.0 Ir/B`) | **`0.79x – 0.93x`** (`-7%..-21%`) |
| **`cg_wd-16` `Dw`** (`t=4`) | `35.1M` | **`15.5M – 22.5M`** | **`0.44x – 0.64x`** (`-36%..-56%`) |
| **`cg_wd-16` `256 KiB` L2 `R+W`** (`t=4`) | `38.1 MB` (`w5_ht`: `76.7 MB`) | **`25.0 – 32.0 MB`** | **`0.66x – 0.84x`** vs W3 (`0.33x–0.42x` vs `w5_ht`) |
| **`cg_wd-16` `2 MiB` L3-share `R+W`** (`t=4`) | `29.8 MB` | **`19.5 – 25.0 MB`** | **`0.65x – 0.84x`** (removes `2M` L3 cliff!) |
| **`cg_binary-8` (`8.39 MB`) `Ir`** (`t=4`) | `243.5M` (`29.03 Ir/B`) | **`195M – 225M`** (`23.2 – 26.8 Ir/B`) | **`0.80x – 0.92x`** (`-8%..-20%`) |
| **`cg_binary-8` `2 MiB` L3-share `R+W`** (`t=4`) | `23.2 MB` | **`13.0 – 18.0 MB`** | **`0.56x – 0.78x`** |
| **`wd-256` (`268.4 MB`) `minflt`** (`t=4`) | `82,345` (`+16,821` extra) | **`66,500 – 70,500`** (`+1.0k..+5.0k` extra) | **`-70% to -94%` of extra faults** |
| **`wd-256` Peak RSS (`HWM`)** (`t=4`) | `358.4 MiB` | **`304 – 322 MiB`** | **`-36 to -54 MiB`** (`-10%..-15%` total, `-62%..-93%` bloat) |
| **`wd-256` `strace` `mremap`** (`t=4`) | `124` (`109` moved, `162 MB`) | **`<= 4`** (`0` token doublings) | **`>= 96%` reduction** |
| **`wd-256` `strace` `munmap`** (`t=4`) | `89` (`571.1 MB`) | **`<= 24`** (`<= 330 MB`) | **`>= 73%` fewer `munmap`s** |
| **`wd-64` (`67.1 MB`) `minflt`** (`t=4`) | `22,034` (`+5,652` extra) | **`17,200 – 19,500`** | **`-45% to -85%` of extra faults** |
| **`wd-64` `t=2` `strace` / `call_ms`** | `w5_split_2t` eager-zero (`75.7 ms`) | `0` eager `memset`, `minflt <= 18,500` | **`0.55x – 0.75x`** vs `w5_split_2t` & **`0.62x – 0.80x`** vs `w3_m3a` |
| **`mm-lead2b-wd64` (`67.1 MB`) `minflt` / `eager0`** | `24,685` / `67.1 MB` eager-0 | **`17,200 – 19,500` / `0.0 MB` eager-0** | Matches single-member `wd-64` within **`±5%`** |
| **`mm-10x-wd` (`67.1 MB`) `minflt` / `mremap`** | `23,663` / `6` (`262 MB`) | **`16,450 – 17,200` / `<= 2`** | **`0` token allocs, `0` `O(M^2)` copies** (`1-pass` direct!) |
| **`mm-bgzf-64k` (`8.39 MB`) `minflt` / wall** | `2,220` / `828.9 ms` VM | **`2,060 – 2,350` / `< 10 ms` VM** | **`> 80x` faster** (`1-pass` parallel direct!) |
| **`heldout-stored` (`4.19 MB`) `minflt` / wall** | `2,388` / `38.1 ms` VM | **`1,030 – 1,250` / `< 3.0 ms` VM** | **`> 12x` faster** (`0` tokens, exact `1,024` `out` floor!) |

---

## 2. Frozen Indicative Cloud-VM Wall-Time Bands (`call_ms` & `drop_inc_ms` Ratio `pay_once / w3_m3a`, Paired Shuffled, Fresh Subprocess or Interleaved Fresh Calls, `t=4`)

*(VM ratios are indicative sanity checks only; NOT bare-metal i9-10900K acceptance claims.)*

| Corpus | `t` | Frozen `call_ms` Ratio (`pay_once / w3_m3a`) | Frozen `drop_inc_ms` Ratio |
|---|---:|---:|---:|
| **`wd-256`** (268.4 MB) | 4 | **`0.72 – 0.90`** | **`0.74 – 0.91`** |
| **`wd-64`** (67.1 MB) | 4 | **`0.72 – 0.90`** | **`0.74 – 0.91`** |
| **`wd-64`** (67.1 MB) | 2 | **`0.62 – 0.80`** (vs `w3_m3a`) / **`0.55 – 0.75`** (vs `w5_split_2t`) | **`0.64 – 0.82`** |
| **`binary`** (17.4 MB) | 4 | **`0.70 – 0.90`** | **`0.71 – 0.91`** |
| **`heldout-docs`** (33.7 MB) | 4 | **`0.62 – 0.85`** | **`0.64 – 0.86`** |
| **`heldout-stored`** (4.19 MB) | 4 | **`0.02 – 0.10`** (`10x – 50x` faster) | **`0.02 – 0.10`** |
| **`mm-lead2b-wd64`** (67.1 MB) | 4 | **`0.35 – 0.55`** (matches `wd-64`) | **`0.37 – 0.57`** |
| **`mm-10x-wd`** (67.1 MB) | 4 | **`0.10 – 0.25`** (`4x – 10x` faster) | **`0.11 – 0.26`** |
| **`mm-bgzf-64k`** (8.39 MB) | 4 | **`0.003 – 0.015`** (`> 65x` faster) | **`0.004 – 0.016`** |
| **Separate Streaming Control** (`w5_candidate` stream, untouched) | 4 | **`0.98 – 1.02`** (code untouched; strictly separate!) | N/A (`drop = 0`) |

---

## 3. Frozen Provisional i9-10900K Forecasts (NOT Measured Here — Awaiting Future Registered Bare-Metal i9 Run)

- **`wd-256` (`t=10`, `calloc_4k`):** `call` **`7.25 – 7.65 GB/s`** (`+26%..+33%` vs `832366c2` `5.76 GB/s`), `drop_inc` **`5.15 – 5.45 GB/s`** (`+17%..+24%` vs `4.40 GB/s`); CFAR v2 unrefitted mid `call` `3.95 – 4.35 GB/s` (vs `3.33`).
- **`wd-64` (`t=10`, `calloc_4k`):** `call` **`7.30 – 7.70 GB/s`** (`+24%..+31%` vs `5.89 GB/s`), `p95/p50` tail **`<= 8%`** (down from `26.2%`), `drop_inc` **`5.10 – 5.35 GB/s`** (`+15%..+20%` vs `4.44 GB/s`).
- **`binary` (`t=10`, `calloc_4k`):** `call` **`5.30 – 6.00 GB/s`** (`+93%..+118%` vs `2.75 GB/s`).
- **`mm-lead2b-wd64` (`t=10`, `calloc_4k`):** within **`±2%`** of `wd-64` (`~7.2 – 7.6 GB/s` call).
- **`mm-10x-wd` (`t=10`, `calloc_4k`):** **`9.5 – 11.0 GB/s`** call / **`6.0 – 6.7 GB/s`** drop_inc (`~10x` vs W3).
- **`heldout-stored` (`t=10`, `calloc_4k`):** **`9.3 – 12.0 GB/s`** call (`~100x` vs W3).

---

## 4. Frozen Pass / Stop / Kill Decision Rules

The opt-in prototype is declared **VIABLE (KEEP FOR FUTURE i9 REGISTRATION)** if and only if **ALL** of the following pass:
1. **R1 — Safety & Exactness (Hard Gate):** `#![forbid(unsafe_code)]` (`0 unsafe`), `100%` byte-exact + CRC-32 + ISIZE parity across all 18 pinned W3/W5 corpora + 3 multi-member stress corpora at `t = 1, 2, 4, 10`, plus `>= 545` adversarial/malformed error-parity checks, `spectest` random streams, AND synthetic edge cases (wrong/small `ISIZE` spill, huge bomb `ISIZE`, `0`-byte member, embedded fake `1f 8b 08` inside stored/dynamic payload, cross-member bad distance rejection, trailing garbage, truncated trailer).
2. **R2 — Deterministic Traffic & Memory Gate (Hard Gate):**
   - `cg_wd-16` `t=4` fresh: `Ir` `<= 0.95x` W3, `Dw` `<= 0.70x` W3, `2 MiB` L3-share `R+W` `<= 0.85x` W3 (`<= 25.3 MB`), `256 KiB` L2 `R+W` `<= 0.85x` W3 (`<= 32.4 MB`).
   - `wd-256` `t=4` fresh: `minflt` `<= 71,000` (`>= 67%` of extra faults eliminated), `HWM` `<= 325 MiB` (`>= 33 MiB` RSS saved), `mremap` `<= 5` (down from `124`).
   - `mm-lead2b-wd64` `t=4`: `0` eager-zero bytes (`minflt <= 20,000`), within `<= 1.10x` of `wd-64`.
3. **R3 — Indicative VM Wall-Clock Sanity Gate:** Paired shuffled `call_ms` ratio strictly `< 0.93` on `wd-256`, `wd-64`, `binary`, `heldout-docs` (`t=4`), `< 0.85` on `wd-64` (`t=2`), `< 0.55` on `mm-lead2b-wd64`, `< 0.25` on `mm-10x-wd`, `< 0.15` on `heldout-stored`, and `< 0.02` on `mm-bgzf-64k`, with zero regression on `source` (`<= 1.05x`).
4. **R4 — Separation & Independent Review Gate:** Streaming baseline untouched and separately reported; independent reviewer audit returns `PASS` or `PASS WITH WARNINGS` (`0` blockers).

**Kill condition:** Any R1 failure, or failure on R2 deterministic `Ir`/`2M L3`/`minflt`/`RSS` gates, triggers immediate **STOP / REPAIR** (never move frozen bounds after seeing data!).
