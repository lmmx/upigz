# Trace Validation & Instrumentation Distortion Report (CP2)

Validates the `upigz` CFAR performance interface across all three reference implementations
(`master` `7e092a6e`, frozen W3 `ca4c8a7c`, W5 `96a08150`) before running the full projector
suite, reconciling W3/W5 forecasts, or building Lean cost semantics.

Raw retained evidence:
- `evidence/validation/check_a_simulator.json`
- `evidence/validation/check_b_semantic_vs_lackey.json`
- `evidence/validation/check_c_distortion.json`
- `evidence/vm_probe.tsv`

## Check A — Cache Simulator Accuracy (`projectors cache` vs Cachegrind 3.22)

Valgrind Lackey (`--trace-mem=yes --basic-counts=yes`) was streamed directly into
`upigz_distillate lackey` (zero raw text traces written to disk) and replayed through
`projectors cache --machine cg --virtual` at identical geometries (`D1=32768,8,64`,
`LL=262144,4,64` and `LL=20971520,20,64`).

| Case | Lackey `I` | CG `Ir` | `Ir` diff | CG `D1m` | Proj `D1m` | `D1` diff | CG `LLdm` (256K) | Proj `LLdm` | `LL256K` diff | `LL20M` diff |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `master_fast_u8_src_small` | 12,299,666 | 12,295,213 | +0.036% | 65,892 | 65,798 | -0.143% | 50,430 | 50,369 | -0.121% | +0.005% |
| `w3_m3a_stream_t1_src_small` | 21,074,296 | 21,071,233 | +0.015% | 174,782 | 174,785 | +0.002% | 74,250 | 73,953 | -0.400% | +0.015% |
| `w5_direct_1t_stream_src_small` | 11,303,995 | 11,302,180 | +0.016% | 79,778 | 79,794 | +0.020% | 35,794 | 35,221 | -1.601% | +0.018% |
| `w5_direct_1t_stream_cal_wd2` | 13,053,614 | 13,051,789 | +0.014% | 120,198 | 120,212 | +0.012% | 37,683 | 37,351 | -0.881% | +0.013% |
| `w3_m3a_stream_t1_cal_wd2` | 30,213,066 | 30,209,537 | +0.012% | 308,022 | 308,000 | -0.007% | 123,893 | 123,647 | -0.199% | +0.009% |

**Verdict:** **PASS on 5/5 cases.**
- Instruction counts agree to **+0.012% to +0.036%** (bar: ±0.5%).
- D1 misses agree to **−0.143% to +0.020%** (bar: ±1.5%).
- LL data misses agree to **−1.601% to −0.121%** at 256 KiB (bar: ±3%; residual explained by
  `LLi` instruction-cache lines sharing Cachegrind's unified LL, which data-only `dstl 1` excludes)
  and **+0.0055% to +0.0175%** at 20 MiB (i9 L3 capacity, where instruction conflicts vanish).

## Check B — Semantic Distillate vs Real Compiled Binary (Lackey `decode` Stage)

Volatile marker stores isolated the exact `decode` stage inside the compiled binaries
(`isolated=True` on 5/5 cases).

| Case | Isolated | Semantic lines | Lackey lines | Line delta | Sem pages | Lk pages | Sem line acc | Lk line acc |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `master_fast_u8_src_small` | True | 17,320 | 32,915 | -47.38% | 273 | 535 | 706,964 | 2,959,692 |
| `w3_m3a_stream_t1_src_small` | True | 17,320 | 34,151 | -49.28% | 273 | 631 | 706,964 | 8,787,932 |
| `w5_direct_1t_stream_src_small` | True | 6,953 | 7,161 | -2.90% | 112 | 181 | 706,964 | 2,255,820 |
| `w5_direct_1t_stream_cal_wd2` | True | 7,540 | 7,748 | -2.68% | 121 | 190 | 972,438 | 3,059,154 |
| `w3_m3a_stream_t1_cal_wd2` | True | 35,074 | 51,969 | -32.51% | 551 | 910 | 972,438 | 14,271,806 |

**Key physical discoveries & residual attribution:**
1. **W5 `direct_1t` streaming (`L4 192 KiB` ring):** Folding `out_buf` onto the 192 KiB ring
   matches the real compiled binary's footprint within **−2.90%** (`source-small`: 6,953 vs 7,161 lines)
   and **−2.68%** (`cal_wd-2`: 7,540 vs 7,748 lines). Remaining ~200 lines (~13 KiB) are compiled
   stack frames, `Decoder` struct fields, and `crc32fast` lookup/state lines.
2. **`master` `fast_u8` (`source-small`):** Semantic distillate touches 17,320 lines vs 32,915 real
   lines (**−47.4%**) because `master`'s `src/main.rs:531` allocates `want_len + 128 KiB` with
   contiguous `buf` + `write_all` + `libisal` runtime/stack overhead in `zcat`.
3. **`w3` `m3a_lin_composed` at `t=1`:** Real binary touches 34,151 lines (`source-small`) and
   51,969 lines (`cal_wd-2`) vs 17,320 / 35,074 in the idealized single-chunk distillate, exposing
   W3's `StreamPools` pre-allocation, full contiguous chunk output buffer (vs W5's 192 KiB ring),
   and `once_lock` / `lut_finder` tables. **At `t=1`, W5 `direct_1t` reduces real working set by
   4.77× (`source-small`) to 6.71× (`cal_wd-2`) relative to W3 `m3a_lin_composed`.**
4. **Line-access ratio:** Real Lackey logs 3.2×–14.7× more line accesses than semantic `dstl 1`
   because compiled code generates L1-hitting stack spills, loop counters, and bounds-check reads
   not emitted by a logical memory-region distillate.

## Check C — Instrumentation Distortion (Uninstrumented vs Traced Binaries)

### Cachegrind Counter Distortion

| Case | Uninst `Ir` | Traced `Ir` | `ΔIr` | `ΔD1m` | `ΔLLdm` |
|---|---:|---:|---:|---:|---:|
| `w3_m3a_stream_t1_wd16` | 214,401,933 | 213,123,113 | -0.5965% | -0.0546% | -0.0383% |
| `w3_m3a_fresh_t1_wd16` | 198,356,303 | 197,077,164 | -0.6449% | -0.0345% | -0.2688% |
| `w5_direct_1t_stream_wd16` | 106,546,125 | 106,906,259 | +0.3380% | +0.0334% | -0.0734% |
| `w5_ht_stream_t4_wd16` | 184,354,343 | 186,314,154 | +1.0631% | +0.0217% | +0.0036% |
| `w5_direct_1t_stream_src8` | 57,550,045 | 57,697,714 | +0.2566% | -0.0230% | -0.0251% |
| `w5_direct_1t_stream_bin8` | 128,561,891 | 128,591,887 | +0.0233% | -0.0139% | +0.0033% |

### Shuffled Paired Wall-Clock A/B (7 rounds, round 0 dropped)

| Case | Uninst med (ms) | Traced med (ms) | Traced / Uninst | Event `call_us` | Event `drop_us` |
|---|---:|---:|---:|---:|---:|
| `w3_m3a_stream_t1_wd16` | 28.11 | 29.86 | 1.0624× | 24851.16 | 0.0 |
| `w3_m3a_stream_t4_wd16` | 20.08 | 20.21 | 1.0066× | 15564.02 | 0.0 |
| `w5_direct_1t_stream_wd16` | 14.68 | 15.81 | 1.0771× | 12215.62 | 0.0 |
| `w5_split_2t_stream_wd16` | 15.82 | 16.71 | 1.0559× | 12242.15 | 0.0 |
| `w5_ht_stream_t4_wd16` | 23.51 | 23.71 | 1.0083× | 18052.83 | 0.0 |
| `w5_ht_fresh_t4_wd16` | 20.34 | 20.74 | 1.0194× | 16403.91 | 444.55 |

Note: `UPIGZ_EVENTS=1` adds two `Instant::now()` calls, two `SeqCst` atomic marker stores, and one
`stderr` summary print per decode (`0.13–1.75 ms` traced minus uninstrumented wall delta on 15–30 ms decodes, i.e., **+0.7% to
+7.7%** on `cg_wd-16` wall time, and **≤1.06% `Ir` / ≤0.055% `D1m` / ≤0.27% `LLdm`**). On
`w5_ht_fresh_t4_wd16`, `drop_us = 444.55 µs` is cleanly separated from `call_us = 16,403.91 µs`
(2.7% drop overhead on 16 MiB fresh output).

## Interface Resolution Floor

| Layer | Resolution floor | Rationale |
|---|---|---|
| Cache simulator (`projectors cache` vs CG) | **±1.6%** (256K LL) / **±0.2%** (20M LL) | Check A measured max residual |
| Semantic distillate footprint (`direct_1t` ring) | **±3.0%** | Check B residual vs isolated Lackey |
| Semantic distillate footprint (pooled multi-thread) | **±15–50%** (additive pool/runtime offset) | Use real Lackey for absolute pool size; distillate for deltas |
| Traced vs uninstrumented Cachegrind counters | **±1.1% `Ir` / ±0.3% `LL`** | Check C measured distortion |
| Unpinned VM wall timing (A/B) | **±8.5%** | Consistent with `mibz2` branch-alignment / VM noise floor |

Differences smaller than the applicable layer's resolution floor are reported as ties, never wins.
