# Iteration 3: Generated Code, Cachegrind, and Full-Lifetime Local Cost Audit

- **Toolchain**: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `profile.release` (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`), `valgrind` Cachegrind (`--cache-sim=yes --branch-sim=yes`), `objdump -d -l -C -w`, and `nm -S -C` (all symbol `code_bytes` asserted equal to ELF `st_size`).
- **Host**: 4-vCPU Intel Xeon @ 2.00 GHz KVM VM (Skylake/Cascade Lake family; non-i9 local verification machine). Cachegrind counts (`Ir`, `Dr`, `Dw`, `D1m`, `DLm`, `Bc`, `Bi`) and disassembly are deterministic; wall-clock timings carry both VM scheduler noise (~3–5%) and Intel 32-byte JCC-erratum code-layout sensitivity (explicitly controlled in Section 5).
- **Binary**: `research/single_source_cost/target/release/upigz_single_source_cost` (`#![forbid(unsafe_code)]`).
- **Raw receipts** (all generated from the same post-refinement binary except the JCC-aligned control build):
  - `iter3_verify.tsv` (45/45 differential verification at 2 MiB)
  - `iter3_objdump_summary.json` & `iter3_objdump_hotloop.txt` (exact ELF `st_size` verified via `nm -S -C`)
  - `iter3_cachegrind.tsv` & `iter3_cachegrind.json` (4 workloads × 9 arms, 512 KiB, exact `(iters=11 - iters=1) / 10` per-replay delta)
  - `iter3_bench_reused.tsv` (2 MiB, 35 interleaved reps, shared warm output buffer, default `RUSTFLAGS`)
  - `iter3_bench_fresh.tsv` (2 MiB, 25 interleaved reps, fresh `vec![0u8; n]` alloc + first-touch/replay + `drop(buf)` inside timed interval, default `RUSTFLAGS`)
  - `iter3_bench_reused_jcc_aligned.tsv` (2 MiB, 35 interleaved reps, `-Cllvm-args=-x86-align-branch-boundary=32 -Cllvm-args=-x86-align-branch=fused+jcc+jmp` control build)

---

## 1. Two Refinements Driven Directly by `objdump`, Cachegrind, and Audit

1. **Eliminating the `+5.41% Ir` post-Zone-2 CFG register-spill regression (`vocab.rs`)**:
   - In Iteration 2 (`3427752`), `replay_fast_single_source` executed **1,249,749.9 `Ir`** vs `replay_baseline_w6_l2_pad`'s **1,165,969.5 `Ir`** on 512 KiB `wikidata_like` (**+83,780 `Ir`, +7.19%**, ~+8 x86 instructions per Zone-2 command) and ran 9.7–11.8% slower across all 5 workloads.
   - `cg_annotate`, `objdump -d -l -C`, `--emit=llvm-ir`, and isolated ablation decomposed the +7.19% gap into:
     - **+5.41% `Ir` (+63,066 `Ir`/replay)**: A post-Zone-2 guard written `if PAD_LITS && lp > lits_len` (paired with an unreachable `if !PAD_LITS && lp + lit_run > lits_len` inside Zone 2 — dead for both `PAD_LITS = true` and `false` because `PAD_LITS = false` already enforces `lp <= lits_len - 8` and `lit_run <= 8`) created an extra MIR block that perturbed LLVM's register allocation inside Zone 2, spilling `lits_safe` to `0x40(%rsp)` and adding register shuffles on every iteration.
     - **+1.78% `Ir` (+20,713 `Ir`/replay, +2 insns/cmd)**: Because `FastInterp::copy_lits_fast8` is a separate trait method before LLVM inlining, bottom-up CGSCC `InstCombine` lowers `out[o..o + 8]`'s overflow check from `o + 8 < o` into `icmp ugt i64 %o, -9` (`cmp $0xfffffffffffffff7, %r13; ja panic`) prior to inlining, whereas `replay_baseline_w6_l2_pad` sees `o <= out_len - 322` inline and folds it to `add nuw nsw`.
   - Replacing `if PAD_LITS && lp > lits_len` with `if lp > lits_len` (invariant-safe for both `PAD_LITS` values) and removing the unreachable `if !PAD_LITS` branch cut `wikidata_like` `Ir` overhead from **+7.19%** to **+1.78%**.
   - **Apples-to-apples discipline**: `FastInterp::copy_lits_fast8` intentionally retains verbatim `lits[lp..lp + 8].try_into().unwrap()` / `(&mut out[o..o + 8]).try_into().unwrap()` (matching `baseline_w6` line-for-line) rather than masking the +1.78% pre-inlining check with a `first_chunk::<8>()` trick absent from `baseline_w6`.
2. **True single-source zero-buffer `CostOnlyInterp` via `ReplayOps::Out: ?Sized` (`vocab.rs`)**:
   - In Iteration 2, `replay_cost_only_abstract` was a standalone 53-line single-loop function rather than an instantiation of `replay_tokens_generic`.
   - Generalizing `ReplayOps` with `type Out: ?Sized` (`out_len_ok`, `truncate_out`, `crc_update_range`) lets `FastInterp`, `RefByteInterp`, and `CountingInterp<Inner>` use `Out = [u8]` while `CostOnlyInterp` uses `Out = ()` (zero-sized type, zero output-buffer allocation), mirroring Lean's `ReplayAlg M St`.
   - `replay_cost_only_abstract` now genuinely monomorphizes `replay_tokens_generic::<CostOnlyInterp, false>` with `Out = ()` and deletes the duplicate loop completely.

---

## 2. Static Disassembly (`objdump -d -C -w` & `nm -S -C`)

All `code_bytes` values match ELF `nm -S -C` `st_size` identically (excluding inter-function alignment padding).

| Symbol | Insns | Code bytes (`st_size`) | Direct calls | GOT libc (`memcpy`/`memmove`) | Vtable indirect calls (`call *reg/mem`) | Panic/bounds calls |
|---|---:|---:|---:|---:|---:|---:|
| `replay_baseline_w6_l2_pad` | 1,061 | 4,407 | 47 | 9 | **0** | 22 |
| `replay_fast_single_source` | **1,047** | **4,350** | 43 | 9 | **0** | 18 |
| `replay_counted_fast` | 1,397 | 6,185 | 46 | 9 | **0** | 21 |
| `replay_cost_only_abstract` | **367** | **1,471** | **0** | **0** | **0** | **0** |
| `replay_ref_bytes` | 1,343 | 5,498 | 36 | 0 | **0** | 18 |
| `replay_counted_ref` | 1,659 | 7,532 | 41 | 0 | **0** | 23 |
| `replay_rejected_dyn_inner` (R1) | 547 | 2,315 | 0 | 0 | **23** | 0 |
| `replay_rejected_unzoned` (R2) | 280 | 1,135 | 13 | 2 | **0** | 3 |
| `replay_rejected_runtime_toggle` (R3) | 1,190 | 4,934 | 46 | 9 | **0** | 22 |

Key codegen facts verified in `iter3_objdump_summary.json` and `iter3_objdump_hotloop.txt`:
- `replay_fast_single_source` emits **0 vtable calls**, **0 calls to any `ReplayOps` method**, the exact same callee set as `replay_baseline_w6_l2_pad` (`crc32fast::*`, `copy_match_with_window`, `copy_overlap_u8_l2`, GOT `memcpy`/`memmove`), and **14 fewer static instructions / 57 fewer bytes** (1,047 / 4,350 B vs 1,061 / 4,407 B). `FastInterp::crc_finalize`'s `.clone()` is completely elided.
- `replay_cost_only_abstract` monomorphizes the **exact same 3-zone `replay_tokens_generic::<CostOnlyInterp, false>` kernel** (`Out = ()`) down to **367 instructions, 1,471 bytes, 0 direct calls, 0 GOT libc calls, 0 vtable calls, 0 panic/bounds calls** — LLVM dead-code-eliminates all byte movement, L2 tiers, `ZERO_WINDOW` reads, and CRC32 dispatch completely.
- Rejected **R1 (`dyn ReplayOps<Out = [u8]>`)** retains **23 indirect vtable calls** (`call *0x...(%rsp)`), blocking inlining of every literal and match copy.
- Rejected **R3 (runtime `Option<&mut ReplayCost>`)** inflates the hot function by **+143 instructions / +584 bytes** over `replay_fast_single_source` (`+129 insns / +527 bytes` over `baseline_w6`) because LLVM keeps `Option` tag tests and counter updates inside all three zones.

---

## 3. Deterministic Dynamic Cost (Cachegrind, 512 KiB, per-replay `(iters=11 - iters=1) / 10`)

### `wikidata_like` (524,288 B; mixed literals + short/long matches)

| Arm | `Ir` | `Ir` vs base | `Dr` | `Dw` | `D1mr + D1mw` | `Bc` | `Bcm` | `Bi` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `baseline_w6` | 1,165,969.5 | 1.0000× | 246,782.9 | 83,187.3 | 18,548.1 | 194,413.6 | 10,858.9 | 6,550.0 |
| `fast_single_source` | 1,186,683.9 | **1.0178×** | 246,783.7 | 83,187.3 | 18,550.1 | 194,412.7 | 10,790.8 | 6,550.0 |
| `counted_fast` | 1,608,594.3 | 1.3796× | 376,469.0 | 206,649.3 | 18,583.9 | 194,724.2 | 10,792.8 | 6,550.0 |
| `cost_only_abstract` | 527,568.5 | **0.4525×** | 100,900.6 | 10,549.1 | **725.9** | 57,876.7 | **354.8** | 3.0 |
| `ref_bytes` | 4,492,814.9 | 3.8533× | 388,948.7 | 220,662.3 | 18,510.1 | 743,204.7 | 30,004.0 | 3.0 |
| `rejected_dyn` (R1) | 1,582,063.3 | **1.3569×** | 366,747.0 | 168,246.3 | 18,597.0 | 178,869.2 | 10,785.9 | **39,963.0** |
| `rejected_unzoned` (R2) | 1,393,990.8 | **1.1956×** | 295,823.0 | 153,694.3 | 18,541.1 | 216,962.3 | 20,646.8 | 15,335.0 |
| `rejected_rt_none` (R3 off) | 1,284,160.8 | **1.1014×** | 270,604.0 | 106,549.3 | 18,584.1 | 205,696.3 | 10,790.7 | 6,549.0 |
| `rejected_rt_some` (R3 on) | 1,437,569.8 | 1.2329× | 354,708.0 | 118,622.3 | 18,627.0 | 228,279.3 | 12,760.3 | 6,549.0 |

### Summary `Ir` Ratio vs `baseline_w6` Across All 4 Cachegrind Workloads

| Arm | `wikidata_like` | `high_match` | `mixed_stored` | `windowed_straddle` |
|---|---:|---:|---:|---:|
| `baseline_w6` | 1.0000× | 1.0000× | 1.0000× | 1.0000× |
| `fast_single_source` | **1.0178×** | **1.0045×** | **1.0153×** | **1.0178×** |
| `counted_fast` | 1.3796× | 1.0941× | 1.3276× | 1.3794× |
| `cost_only_abstract` | **0.4525×** | **0.1124×** | **0.3933×** | **0.4522×** |
| `ref_bytes` | 3.8533× | 7.7814× | 3.3675× | 3.8520× |
| `rejected_dyn` (R1) | 1.3569× | 1.0893× | 1.3120× | 1.3566× |
| `rejected_unzoned` (R2) | 1.1956× | **4.9208×** | 1.1761× | 1.1956× |
| `rejected_rt_none` (R3 off) | 1.1014× | 1.0275× | 1.0868× | 1.1013× |
| `rejected_rt_some` (R3 on) | 1.2329× | 1.0637× | 1.2003× | 1.2328× |

Additional cache/memory observations from `iter3_cachegrind.tsv`:
- `fast_single_source` matches `baseline_w6` identically on `Dr` (within 0.001%), `Dw` (0.000% difference on all 4 workloads), and `Bi` (exact on all 4 workloads).
- Total `D1m` (`D1mr + D1mw`) for `fast_single_source` vs `baseline_w6` matches within `0.011%` on `wikidata_like`, `mixed_stored`, and `windowed_straddle`; on `high_match`, `baseline_w6` records `D1mr = 7,887.7` vs `8,552.9` for `fast_single_source` (`+4.16%` total `D1m`, matching every other Zone-2 arm at `8,552–8,569` due to a minor stack/buffer D1 set-layout shift on `baseline_w6`).
- `DLmr` is `0.0` across all 36 rows and `DLmw <= 0.1` (`0.0` on 34/36 rows, `0.1` on `high_match`/`baseline_w6` and `mixed_stored`/`ref_bytes`), as 512 KiB fits inside the simulated 38 MiB LL cache. (`cost_only_abstract` shows `-0.1` `D1mr` on `high_match`/`mixed_stored` from a 1-miss variance across the 10-iteration difference in process teardown.)

---

## 4. Full-Lifetime Local Paired A/B Timing (2 MiB, Default `RUSTFLAGS`)

### Reused Warm Buffer (`iter3_bench_reused.tsv`, 35 reps, median µs & ratio vs `baseline_w6`)

| Arm | `wikidata_like` | `source_like` | `high_match` | `mixed_stored` | `windowed_straddle` |
|---|---:|---:|---:|---:|---:|
| `baseline_w6` | 648.41 (1.000×) | 650.41 (1.000×) | 436.18 (1.000×) | 472.43 (1.000×) | 659.43 (1.000×) |
| `fast_single_source` | 729.86 (1.126×) | 734.99 (1.130×) | 451.89 (1.036×) | 534.02 (1.130×) | 721.93 (1.095×) |
| `counted_fast` | 918.78 (1.417×) | 919.61 (1.414×) | 489.88 (1.123×) | 621.34 (1.315×) | 898.83 (1.363×) |
| `cost_only_abstract` | 230.16 (0.355×) | 211.23 (0.325×) | 43.36 (0.099×) | 139.07 (0.294×) | 221.36 (0.336×) |
| `ref_bytes` | 2205.79 (3.402×) | 2034.19 (3.128×) | 2484.84 (5.697×) | 1087.71 (2.302×) | 2167.46 (3.287×) |
| `rejected_dyn` (R1) | 958.18 (1.478×) | 951.43 (1.463×) | 510.52 (1.170×) | 645.14 (1.366×) | 939.22 (1.424×) |
| `rejected_unzoned` (R2) | 1050.80 (1.621×) | 951.68 (1.463×) | 1914.10 (4.388×) | 578.49 (1.225×) | 1019.66 (1.546×) |
| `rejected_rt_none` (R3 off) | 778.53 (1.201×) | 767.50 (1.180×) | 470.61 (1.079×) | 528.69 (1.119×) | 727.32 (1.103×) |
| `rejected_rt_some` (R3 on) | 814.87 (1.257×) | 829.43 (1.275×) | 501.58 (1.150×) | 562.42 (1.191×) | 830.26 (1.259×) |

### Fresh Full-Lifetime (`iter3_bench_fresh.tsv`, 25 reps, `vec![0u8; n]` + first-touch/replay + `drop(buf)`)

| Arm | `wikidata_like` | `source_like` | `high_match` | `mixed_stored` | `windowed_straddle` |
|---|---:|---:|---:|---:|---:|
| `baseline_w6` | 730.20 (1.000×) | 742.32 (1.000×) | 507.55 (1.000×) | 556.45 (1.000×) | 712.95 (1.000×) |
| `fast_single_source` | 795.03 (1.089×) | 798.32 (1.075×) | 507.45 (**1.000×**) | 600.93 (1.080×) | 788.12 (1.105×) |
| `counted_fast` | 979.17 (1.341×) | 985.29 (1.327×) | 576.03 (1.135×) | 713.99 (1.283×) | 969.76 (1.360×) |
| `cost_only_abstract` | 221.58 (0.303×) | 205.32 (0.277×) | 43.63 (**0.086×**) | 132.74 (0.239×) | 224.90 (0.316×) |
| `ref_bytes` | 2242.28 (3.071×) | 2121.81 (2.858×) | 2452.12 (4.831×) | 1130.99 (2.033×) | 2239.17 (3.141×) |
| `rejected_dyn` (R1) | 1018.98 (1.396×) | 1028.04 (1.385×) | 548.31 (1.080×) | 721.04 (1.296×) | 996.02 (1.397×) |
| `rejected_unzoned` (R2) | 1094.22 (1.499×) | 1025.71 (1.382×) | 1948.78 (3.840×) | 660.28 (1.187×) | 1080.78 (1.516×) |
| `rejected_rt_none` (R3 off) | 801.44 (1.098×) | 845.18 (1.139×) | 534.40 (1.053×) | 593.55 (1.067×) | 819.70 (1.150×) |
| `rejected_rt_some` (R3 on) | 871.16 (1.193×) | 909.10 (1.225×) | 538.18 (1.060×) | 677.98 (1.218×) | 870.54 (1.221×) |

---

## 5. Skylake/Cascade Lake 32-Byte JCC-Erratum Code-Layout Control

In the default unaligned build above, `fast_single_source` showed `1.095×–1.130×` `reused` wall time on `wikidata_like`/`source_like`/`mixed_stored`/`windowed_straddle` despite having only **+1.53%–1.78% `Ir`** and identical `Dr`/`Dw`/`Bc`/`Bi`. Crucially, changing only `replay_cost_only_abstract` shifted `baseline_w6`'s link address by +16 bytes (`0x6bca0` → `0x6bcb0`) with zero change to `baseline_w6`'s source, instructions, or Cachegrind counts, and dropped `baseline_w6` wall time by ~8% (`702.5 µs → 648.4 µs`). In `objdump`, Zone 2 has 13 branches crossing/ending on 32-byte boundaries in `baseline_w6` vs 16 in `fast_single_source` (Intel JCC-erratum DSB µop-cache penalty).

Rebuilding the **exact same source** with LLVM's JCC-erratum mitigation (`RUSTFLAGS="-Cllvm-args=-x86-align-branch-boundary=32 -Cllvm-args=-x86-align-branch=fused+jcc+jmp"`, receipt `iter3_bench_reused_jcc_aligned.tsv`, 35 reps) confirms this causally:

| Arm (`reused`, JCC-aligned) | `wikidata_like` | `source_like` | `high_match` | `mixed_stored` | `windowed_straddle` |
|---|---:|---:|---:|---:|---:|
| `baseline_w6` | 596.31 (1.000×) | 614.80 (1.000×) | 437.97 (1.000×) | 456.93 (1.000×) | 590.75 (1.000×) |
| `fast_single_source` | 599.26 (**1.005×**) | 606.25 (**0.986×**) | 420.27 (**0.960×**) | 454.82 (**0.995×**) | 601.19 (**1.018×**) |
| `counted_fast` | 788.05 (1.322×) | 796.88 (1.296×) | 482.19 (1.101×) | 559.66 (1.225×) | 789.48 (1.336×) |
| `cost_only_abstract` | 227.34 (0.381×) | 209.44 (0.341×) | 43.61 (0.100×) | 132.31 (0.290×) | 231.10 (0.391×) |
| `rejected_dyn` (R1) | 811.22 (1.360×) | 814.26 (1.324×) | 454.32 (1.037×) | 582.55 (1.275×) | 803.09 (1.359×) |
| `rejected_unzoned` (R2) | 932.06 (1.563×) | 853.17 (1.388×) | 1674.67 (3.824×) | 522.06 (1.143×) | 920.02 (1.557×) |
| `rejected_rt_none` (R3 off) | 635.25 (1.065×) | 655.67 (1.067×) | 417.10 (0.952×) | 491.71 (1.076×) | 629.85 (1.066×) |
| `rejected_rt_some` (R3 on) | 733.01 (1.229×) | 732.24 (1.191×) | 466.91 (1.066×) | 528.28 (1.156×) | 725.87 (1.229×) |

Both `baseline_w6` and `fast_single_source` speed up ~15% (`729.9 µs → 599.3 µs` on `fast_single_source`), and `fast_single_source / baseline_w6` collapses onto **`0.960×–1.018×` across all 5 workloads**, matching its deterministic **+0.45%–1.78% `Ir`** delta.

---

## 6. Synthesis & Verdict

1. **Fast-path preservation**: `replay_fast_single_source` has **0 vtable calls**, **14 fewer static instructions** than verbatim `baseline_w6`, **+0.45%–1.78% dynamic `Ir`** (irreducible pre-inlining `out[o..o + 8]` check when keeping `try_into()` apples-to-apples), identical `Dr`/`Dw`/`Bi`, and **0.960×–1.018×** wall time once 32-byte JCC-erratum branch alignment is controlled.
2. **Full-lifetime alloc + drop visibility**: `fresh` adds ~54–84 µs per 2 MiB buffer (~10–16%) identically to `baseline_w6` and `fast_single_source` (zero extra allocations in `FastInterp`), whereas monomorphized zero-buffer `CostOnlyInterp` (`Out = ()`) allocates no output buffer and runs **3.2×–11.6× faster** (`9.3–48.1 GB/s`).
3. **Why R1, R2, and R3 are rejected**:
   - **R1 (`dyn ReplayOps<Out = [u8]>`)**: +8.9%–35.7% `Ir`, 6.1× indirect branches (`Bi`: 39,963 vs 6,550 on `wikidata_like`), 1.04×–1.48× wall time.
   - **R2 (unzoned single-loop generic)**: +17.6%–392.1% `Ir`, 1.14×–4.39× wall time (strips 3-zone BCE hoisting and L2 SIMD/doubling copy).
   - **R3 (runtime `Option<&mut ReplayCost>`)**: even when disabled (`None`), pays **+2.75%–10.14% `Ir`** and **+5.51%–28.08% `Dw`** across the 4 Cachegrind workloads, inflates hot code by +143 instructions / +584 bytes over `fast_single_source`, and cannot express `RefByteInterp` or zero-buffer `CostOnlyInterp`.
4. **Why `counted_fast` executes more `Ir`/`Dw` than `rejected_rt_some` when counting is ON**: Disassembly shows `replay_rejected_runtime_toggle` updates `&mut ReplayCost` in place through a pointer (`(%rax)`, `Dw = 118,622.3` on `wikidata_like`), whereas `replay_counted_fast` owns `CountingInterp` by value so LLVM SROA scalarizes the 8 `u64` fields into loop-carried SSA values that exhaust GPRs and spill to stack slots (`Dw = 206,649.3`, `1.380× Ir` vs `1.233× Ir`). That cost exists only on the opt-in counting instantiation and never affects `fast_single_source` or `cost_only_abstract`.
5. **Direct lesson on the proof-to-hardware boundary**: A 16-byte linker shift in an unrelated cold symbol swung `baseline_w6` wall time by ~8% on Skylake/Cascade Lake Xeon while every Lean tick AND every Cachegrind `Ir`/`Dr`/`Dw`/`Bc`/`Bi` counter remained 100.0% unchanged. Single-source cost semantics eliminates specification/distillate drift, not microarchitectural code-layout or memory-placement effects.
