# Trace Validation & Instrumentation Distortion Report (CP7)

Validates the `upigz` CFAR performance interface across all three reference implementations:
- `master` `7e092a6e`
- frozen W3 `ca4c8a7c`
- corrected W5 closure candidate **`cc8d2643`** (reconciled from CP2's `96a08150`)

All Check A and Check B runs use **exact `chunk_bytes`** matching the real binary and **zero trace
truncation** (`--max-recs 0`, `truncated: false` on every row).

Raw retained evidence:
- `evidence/validation/check_a_simulator.json` (`check-a-simulator-v2`)
- `evidence/validation/check_b_semantic_vs_lackey.json` (`check-b-semantic-vs-lackey-v2`)
- `evidence/validation/check_c_distortion.json`
- `evidence/vm_probe.tsv`

## Check A — Cache Simulator Accuracy (`projectors cache` vs Cachegrind 3.22)

Valgrind Lackey (`--trace-mem=yes --basic-counts=yes`) was streamed directly into
`upigz_distillate lackey` (zero raw text traces written to disk) and replayed through
`projectors cache --machine cg --virtual` at identical geometries (`D1=32768,8,64`,
`LL=262144,4,64` and `LL=20971520,20,64`).

| Case | Lackey `I` | CG `Ir` | `Ir` diff | CG `D1m` | Proj `D1m` | `D1` diff | CG `LLdm` (256K) | Proj `LLdm` | `LL256K` diff | `LL20M` diff |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `master_fast_u8_src_small` | 12,299,666 | 12,295,237 | +0.036% | 65,892 | 65,798 | -0.143% | 50,430 | 50,369 | -0.121% | +0.006% |
| `w3_m3a_stream_t1_src_small` | 21,073,502 | 21,071,310 | +0.010% | 174,782 | 174,785 | +0.002% | 74,250 | 73,953 | -0.400% | +0.015% |
| `w3_fast_bce_direct_stream_src_small` | 11,383,870 | 11,381,759 | +0.019% | 69,098 | 69,096 | -0.003% | 56,164 | 56,139 | -0.045% | +0.033% |
| `w5_direct_1t_stream_src_small` | 9,679,808 | 9,677,605 | +0.023% | 64,383 | 64,388 | +0.008% | 20,518 | 19,968 | -2.681% | +0.064% |
| `w5_direct_1t_stream_cal_wd2` | 11,315,564 | 11,313,370 | +0.019% | 104,603 | 104,694 | +0.087% | 22,236 | 22,014 | -0.998% | +0.033% |
| `w3_m3a_stream_t1_cal_wd2` | 30,212,952 | 30,209,614 | +0.011% | 308,022 | 307,993 | -0.009% | 123,893 | 123,641 | -0.203% | +0.009% |
| `w5_ht_stream_t1_cal_wd2` | 26,420,556 | 26,418,728 | +0.007% | 234,209 | 234,303 | +0.040% | 156,810 | 156,705 | -0.067% | +0.006% |

**Verdict:** **PASS on 7/7 cases.**
- Instruction counts agree to **+0.007% to +0.036%** (bar: ±0.5%).
- D1 misses agree to **−0.143% to +0.087%** (bar: ±1.5%).
- LL data misses agree to **−2.681% to −0.045%** at 256 KiB (bar: ±3%; residual explained by
  `LLi` instruction-cache lines sharing Cachegrind's unified LL, which data-only `dstl 1` excludes;
  largest on the tiny-footprint `w5_direct_1t_stream_src_small` where `cg_LLi=2,212` is >10% of
  `cg_LLdm=20,518`) and **+0.006% to +0.064%** at 20 MiB (i9 L3 capacity).

## Check B — Semantic Distillate vs Real Compiled Binary (Lackey `decode` Stage)

Volatile marker stores isolated the exact `decode` stage inside the compiled binaries
(`isolated=True` and `truncated=False` on 7/7 cases).

| Case | `chunk_bytes` | Sem lines | Lackey lines | CP7 diff | CP2 diff | Sem pages | Lk pages | Sem line acc | Lk line acc |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `master_fast_u8_src_small` | 1,048,576 | 34,856 | 32,915 | **+5.90%** | -47.38% | 547 | 535 | 823,469 | 2,959,692 |
| `w3_m3a_stream_t1_src_small` | 1,048,576 | 36,591 | 34,151 | **+7.14%** | -49.28% | 576 | 631 | 1,509,593 | 8,787,876 |
| `w3_fast_bce_direct_stream_src_small` | 1,048,576 | 17,320 | 17,651 | **-1.88%** | — | 273 | 346 | 792,493 | 3,360,918 |
| `w5_direct_1t_stream_src_small` | 1,048,576 | 6,953 | 7,157 | **-2.85%** | -2.90% | 112 | 182 | 789,555 | 2,119,944 |
| `w5_direct_1t_stream_cal_wd2` | 1,048,576 | 7,540 | 7,744 | **-2.63%** | -2.68% | 121 | 191 | 1,169,830 | 2,973,607 |
| `w3_m3a_stream_t1_cal_wd2` | 131,072 | 54,992 | 51,969 | **+5.82%** | -32.51% | 864 | 910 | 2,350,459 | 14,271,731 |
| `w5_ht_stream_t1_cal_wd2` | 131,072 | 57,800 | 58,766 | **-1.64%** | — | 908 | 955 | 1,259,321 | 10,406,831 |

**What changed from CP2 (`63f6fc5`) to CP7:**
1. **`master_fast_u8_src_small` (−47.38% → +5.90%):** Modelling `src/fast.rs:601`'s 2× `out.resize`
   buffer allocation reproduces the 32,915-line footprint to within +5.90% (547 vs 535 4K pages).
2. **`w3_m3a_stream_t1` (−49.28% / −32.51% → +7.14% / +5.82%):** Modelling `always_token_pipeline()`
   at `t=1, ci==0`, cold `M3aStreamScratch` pool slot allocation (`cap = threads + 2`), and exact
   `chunk_bytes` eliminates the 32–49% deficit. Remaining ~6–7% over-count reflects unused worst-case
   token/scratch capacity provisioned by the distillate model.
3. **`w5_ht_stream_t1_cal_wd2` (−1.64%):** Reconciling W5 `cc8d2643`'s `RewindSize::R192K`
   (`buf_bytes() = 393,216 B` / 384 KiB, stride `163,518`, vs W3's 192 KiB / stride `65,214`) and
   cold `W5StreamScratch` pool slots matches the real binary's 58,766 lines to **−1.64%** (908 vs 955
   pages; `load_L3miss` 4,545 vs 4,454 on `i9`).
4. **`w3_fast_bce_direct` (−1.88%) & `w5_direct_1t` (−2.85% / −2.63%):** W5's 192 KiB L4 ring folds
   `out_buf` inside ~112–121 semantic 4K pages vs ~273 pages for `w3_fast_bce_direct`.
5. **Line-access ratio (remaining structural gap):** Compiled Lackey logs 2.5×–8.3× more line
   accesses than semantic `dstl 1` because compiled code emits L1-hitting stack spills, loop
   counters, and bounds-check reads absent from a logical memory-region distillate.

## Check C — Instrumentation Distortion (Uninstrumented vs Traced Binaries, `w5=cc8d2643`)

### Cachegrind Counter Distortion

| Case | Uninst `Ir` | Traced `Ir` | `ΔIr` | `ΔD1m` | `ΔLLdm` |
|---|---:|---:|---:|---:|---:|
| `w3_m3a_stream_t1_wd16` | 214,402,363 | 213,123,190 | -0.5966% | -0.0541% | -0.0271% |
| `w3_m3a_fresh_t1_wd16` | 198,356,307 | 197,077,227 | -0.6448% | -0.0345% | -0.2688% |
| `w5_direct_1t_stream_wd16` | 97,966,695 | 97,966,040 | -0.0007% | +0.0639% | +0.0749% |
| `w5_cand_stream_t4_wd16` | 179,055,030 | 179,052,807 | -0.0012% | +0.0314% | +0.0163% |
| `w5_cand_fresh_t4_wd16` | 197,198,157 | 196,964,212 | -0.1186% | -0.1440% | +0.5202% |
| `w5_ht_stream_t4_wd16` | 179,055,193 | 179,053,715 | -0.0008% | +0.0365% | +0.0026% |
| `w5_direct_1t_stream_src8` | 52,263,881 | 52,263,241 | -0.0012% | +0.0689% | +0.1091% |
| `w5_direct_1t_stream_bin8` | 118,656,687 | 118,656,047 | -0.0005% | +0.1031% | +0.1037% |

Note: `w5_cand_stream_t4_wd16` (`179,055,030 Ir`) matches `w5_ht_stream_t4_wd16` (`179,055,193 Ir`),
while `w5_cand_fresh_t4_wd16` (`197,198,157 Ir`) matches `w3_m3a_fresh_t1_wd16` scale because
`cc8d2643` retains W3 `m3a_lin_composed` for fresh high-thread output.

### Shuffled Paired Wall-Clock A/B (7 rounds, round 0 dropped)

| Case | Uninst med (ms) | Traced med (ms) | Traced / Uninst | Event `call_us` | Event `drop_us` |
|---|---:|---:|---:|---:|---:|
| `w3_m3a_stream_t1_wd16` | 35.19 | 36.32 | 1.0320× | 30,353.01 | 0.0 |
| `w3_m3a_stream_t4_wd16` | 24.94 | 25.75 | 1.0325× | 18,785.72 | 0.0 |
| `w5_direct_1t_stream_wd16` | 19.40 | 19.63 | 1.0120× | 14,538.20 | 0.0 |
| `w5_split_2t_stream_wd16` | 22.53 | 22.41 | 0.9946× | 16,533.76 | 0.0 |
| `w5_ht_stream_t4_wd16` | 27.50 | 27.77 | 1.0098× | 20,707.13 | 0.0 |
| `w5_ht_fresh_t4_wd16` | 23.39 | 23.83 | 1.0188× | 17,819.17 | 629.09 |

`UPIGZ_EVENTS=1` adds **−0.5% to +3.25%** on `cg_wd-16` wall time, and **≤0.64% `Ir` / ≤0.14% `D1m`
/ ≤0.52% `LLdm`** on Cachegrind (`≤0.0012% Ir` on W5 streaming!). On `w5_ht_fresh_t4_wd16`,
`drop_us = 629.09 µs` is cleanly separated from `call_us = 17,819.17 µs` (3.5% drop overhead on
16 MiB fresh output).

## Interface Resolution Floor

| Layer | Resolution floor | Rationale |
|---|---|---|
| Cache simulator (`projectors cache` vs CG) | **±2.7%** (256K LL) / **±0.1%** (20M LL) | Check A measured max residual across 7 cases |
| Semantic distillate footprint (direct / W5 HT pool) | **±3.0%** | Check B residual vs isolated Lackey (`−1.64%` to `−2.85%`) |
| Semantic distillate footprint (W3 M3a pool / master) | **±7.5%** (up from ±15–50%) | Check B residual vs isolated Lackey (`+5.82%` to `+7.14%`) |
| Traced vs uninstrumented Cachegrind counters | **±0.65% `Ir` / ±0.15% `D1` / ±0.55% `LL`** | Check C measured distortion |
| Unpinned VM wall timing (A/B) | **±8.5%** | Consistent with `mibz2` branch-alignment / VM noise floor |

Differences smaller than the applicable layer's resolution floor are reported as ties, never wins.
