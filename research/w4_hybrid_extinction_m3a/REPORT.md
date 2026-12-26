# Wave 4 Peer 6 Report: Hybrid Extinction & Token Constructor (`research/w4_hybrid_extinction_m3a/REPORT.md`)

100% safe-Rust (**`#![forbid(unsafe_code)]`**, zero `unsafe` anywhere in `src/`) evaluation of three mechanisms attacking `m3a_lin_composed`'s (`ca4c8a7`) constructor and token tax on `source`, `binary`, and held-out corpora.

> **Qualification caveat (indicative wall-clock only):** Cloud VM wall-clock timings were recorded on a shared 4-vCPU VM (`Intel Xeon @ 2.30 GHz`, AVX2+BMI2 `x86-64-v3`) and are **indicative only**. Physical acceptance evidence rests on deterministic `objdump`, Valgrind Cachegrind (`Ir`/`Dr`/`Dw`/`D1mr`/`D1mw`/`DLmr`/`DLmw`/`Bc`/`Bcm`), DRAM `B/B`, and the calibrated i9-10900K analytical cycle model.

---

## 1. Executive Verdicts (Reconciled CP1 → CP3)

| Mechanism | CP1 (Price-First) | CP3 (Measured) | Final Disposition |
|---|---|---|---|
| **6A — Zero-Per-Symbol Rewind + Stored≥32K Extinction (`Direct-After-Death`)** | `GO` | **`-28.3%` to `-29.7%` `Ir`** (`-27.7%` to `-30.3%` modeled `cyc/B`) on dying streams at `1M` chunks; **`-13.7%` `Ir`** on `wd-16` (`1M`), **`-2.3%`** (`256K`); streaming DRAM `1.04–1.44 B/B` (`<= 2.2 B/B`) | **`GO` — QUALIFY** (recommend `1M` / `>= 256K` compressed chunks; note `64K` caveat below) |
| **6B — Slice-Backed Token Constructor (`[u8; 512]` / `[u32; 256]`)** | `GO` (complementary) | **`+0.22%` to `+2.40%` `Ir`** and **`+3.0%` to `+5.0%` `D1mr`** on 5/6 dynamic corpora (`-0.51%` only on `heldout-docs`!) | **`STOP`** (empirical reversal; safe-Rust double-write + register spill beats `Vec::push` removal) |
| **6C — Compact 16-bit Short-Match Command Packing** | `STOP` (price-first) | Not implemented (counterexample in [`CP1_PRICE_MODEL.md`](CP1_PRICE_MODEL.md)) | **`STOP`** (`0.078 B/B` best raw save, `0.021 B/B` w/ 6A; `29–39%` tag transitions swamp DRAM savings) |

---

## 2. Formal Invariant Proof — `Direct-After-Death` (`6A`)

1. **Symbolic state:** Every cell in `RingLinear` `buf[0..o]` stores `v ∈ {0..255} ∪ {256 + j : 0 ≤ j < 32768}`, where `0..255` denotes a concrete byte independent of the initial chunk window `W_in ∈ [0..255]^32768`, and `256 + j` denotes symbolic reference `W_in[j]`.
2. **Base invariant (at switch position `p`):**
   - *Rewind trigger:* At `o >= rewind_at` (`97,982` for `R192K`), `window_is_concrete_early_exit(&buf[o - 32768 .. o])` returns `true` iff every `u16` entry satisfies `(v & 0xFF00) == 0`, i.e., `0 ≤ v ≤ 255`. Thus `W_p` contains zero markers `≥ 256` and is independent of `W_in`.
   - *Stored-block trigger:* When a stored block `S` of length `|S| ≥ 32768` completes at `p`, RFC 1951 sets `W_p = S[|S|-32768 .. |S|]`, consisting solely of literal bitstream bytes independent of `W_in`.
3. **Inductive step (`q ≥ p`):** Assume all output bytes in `[p - 32768, q)` are concrete and independent of `W_in`.
   - Literal / stored byte `b ∈ [0..255]`: concrete, independent of `W_in`.
   - Match `(len, dist)` with `1 ≤ dist ≤ 32768`: for each `i ∈ [0..len)` in increasing order, source index `q + i - dist ≥ p - 32768` is already concrete and independent of `W_in` (covers self-overlapping matches `dist < len`).
4. **Consequences:** By strong induction on `q`, all bytes at `q ≥ p` match symbolic Pass 1 + Pass 2 bit-for-bit. False-positive recovery continuations at `bp ≥ p` stay directly in `tail_buf` without touching `RingLinear`. At chunk end, `Φ_k` contains zero markers and equals `tail_buf[end - 32768 .. end]` (skipping `resolve_phi_valid`). By GF(2) linearity of CRC-32, `CRC-32(prefix || tail) = combine(CRC-32(prefix), CRC-32(tail), |tail|)`.

---

## 3. Build Hygiene, `objdump` Parity & Verification Gate

- **Safety & profile:** `#![forbid(unsafe_code)]` on `src/lib.rs` and `src/main.rs`; `0 unsafe` code tokens in `src/` (doc comments only); `x86-64-v3`, `codegen-units = 1`, `lto = "fat"`, `debug = "line-tables-only"`.
- **`objdump` ([`data/objdump_summary.txt`](data/objdump_summary.txt)):**
  - `body_tokens::<false, false>`: **`1,520 insns` | `18 vmovdqu` | `8 bzhi` | `15 shrx` | `14 cmov`** — exact parity with `ca4c8a7`.
  - `body_tokens::<true, false>` (`6A`): `1,937 insns` | `34 vmovdqu` | `8 bzhi` | `15 shrx` | `16 cmov`.
  - `body_tokens::<false, true>` (`6B`): `1,708 insns` | `34 vmovdqu` | `8 bzhi` | `16 shrx` | `14 cmov`.
  - `body_tokens::<true, true>` (`6AB`): `2,157 insns` | `50 vmovdqu` | `8 bzhi` | `15 shrx` | `16 cmov`.
  - `body_direct_u8`: `1,712 insns` | `22 vmovdqu` | `8 bzhi` | `16 shrx` | `26 cmov`.
  - `window_is_concrete_early_exit`: **`167 insns` | `0 panics` | `2 vpor` | `1 vmovdqu`**.
  - *(Negative optimization note: outlining `transition_and_decode_direct` as `#[cold] #[inline(never)]` shrank `body_tokens::<true, false>` to `1,549 insns`, but **worsened** `cg_wd-16` `1M` from `193.16M -> 194.29M Ir` (`+1.14M`) and `64K` from `260.91M -> 261.77M Ir` (`+0.86M`) due to register spills across the call boundary. Reverted cleanly so committed source matches `data/cachegrind.json`.)*
- **Verification ([`data/verify.txt`](data/verify.txt)):**
  - **`cargo test --release --lib`:** **5/5 PASS** (`sha256_empty_and_abc`, `window_or_scan_exact`, `extinction_midblock_and_stored_boundaries` incl. `32767`/`32768` stored boundaries across `16K/64K/1M` × `1/2/4T`, `fp_recovery_after_extinction_preserves_tail` incl. `21` FP recoveries inside a 40K stored block + `prefix_len == 0`, `rfc1952_invalid_stream_parity_all_w4_arms` incl. `FHCRC`, reserved flags, truncation, trailing garbage, bad CRC/ISIZE, `hlit > 286`, `hdist > 30`, over-subscribed codes).
  - **Adversarial suite:** **`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`**.
  - **`spectest 1000` (all 4 W4 arms × `fresh`/`stream`, stored/fixed/dynamic, `< 32 KiB`, overlaps, multi-member):** **`SPECTEST_SUMMARY streams=1000 short_lt32k=600 checks=8000 failures=0`**.
  - **Exact SHA-256 + CRC-32 + ISIZE on all 12 calibration & held-out corpora (`1/2/4T` × `fresh`/`stream` × 4 arms):** **`CORPUS_SUMMARY checks=288 status=PASS`**. Real-world token-stream reductions (`tok_B/B` vs CP1 baseline): `binary-32` `0.629 -> 0.180` (`3.5×`), `heldout-elf-l9` `0.483 -> 0.065` (`7.4×`), `heldout-docs` `0.564 -> 0.183` (`3.1×`, `fp=13`), `heldout-stored` `1.000 -> 0.000` (`fp=5`).

---

## 4. Deterministic Cachegrind Delta Matrix (`data/cachegrind.json`, `t = 1`, delta over `none`)

Modeled i9-10900K (4.9 GHz, 4-wide, 256 KiB L2, 20 MiB L3): `cyc = Ir / 3.0 + 18·Bcm + 6·max(0, D1mr - DLmr) + 90·DLmr`, `DRAM B/B = (DLmr + DLmw) × 64 / raw_bytes`.

### 4A. Matched-Scheduler Ablation — `stream`, `1M` chunks (Primary)

| Slice | Arm | `Ir/B` (`Δ%`) | `Bcm/B` (`Δ%`) | `D1mr/B` | `DR_rd` | `DR_wr` | `DR_tot` | `cyc/B` (`Δ%`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `m3a_lin_composed` | 13.40 (`+0.0%`) | 0.092 (`+0.0%`) | 0.056 | 0.041 | 0.610 | 0.651 | 6.51 (`+0.0%`) |
| `cg_wd-16` | **`m3a_6a_only`** | **11.56 (`-13.7%`)** | **0.078 (`-14.9%`)** | **0.042** | 0.043 | 1.243 | **1.285** | **5.57 (`-14.5%`)** |
| `cg_wd-16` | `m3a_6b_only` | 13.48 (`+0.7%`) | 0.093 (`+0.5%`) | 0.059 | 0.064 | 0.615 | 0.679 | 6.60 (`+1.3%`) |
| `cg_wd-16` | `m3a_6ab` | 11.54 (`-13.9%`) | 0.079 (`-14.6%`) | 0.044 | 0.066 | 1.244 | 1.309 | 5.61 (`-13.9%`) |
| `cg_source-8` | `m3a_lin_composed` | 15.43 (`+0.0%`) | 0.081 (`+0.0%`) | 0.061 | 0.081 | 1.012 | 1.093 | 7.07 (`+0.0%`) |
| `cg_source-8` | **`m3a_6a_only`** | **10.95 (`-29.0%`)** | **0.060 (`-25.7%`)** | **0.035** | 0.036 | 1.272 | **1.309** | **4.99 (`-29.4%`)** |
| `cg_source-8` | `m3a_6b_only` | 15.72 (`+1.9%`) | 0.081 (`+0.0%`) | 0.064 | 0.127 | 1.015 | 1.141 | 7.24 (`+2.5%`) |
| `cg_source-8` | `m3a_6ab` | 11.05 (`-28.4%`) | 0.060 (`-25.6%`) | 0.036 | 0.036 | 1.265 | 1.301 | 5.03 (`-28.9%`) |
| **`cg_binary-8`** | `m3a_lin_composed` | 30.06 (`+0.0%`) | 0.160 (`+0.0%`) | 0.081 | 0.222 | 0.853 | 1.075 | 13.69 (`+0.0%`) |
| **`cg_binary-8`** | **`m3a_6a_only`** | **21.13 (`-29.7%`)** | **0.143 (`-11.1%`)** | **0.042** | 0.024 | 1.059 | **1.083** | **9.90 (`-27.7%`)** |
| **`cg_binary-8`** | `m3a_6b_only` | 30.33 (`+0.9%`) | 0.162 (`+0.8%`) | 0.085 | 0.220 | 0.841 | 1.061 | 13.82 (`+1.0%`) |
| **`cg_binary-8`** | `m3a_6ab` | 21.15 (`-29.7%`) | 0.143 (`-11.0%`) | 0.043 | 0.010 | 1.028 | 1.038 | 9.89 (`-27.7%`) |
| **`cg_heldout-docs-8`** | `m3a_lin_composed` | 20.19 (`+0.0%`) | 0.092 (`+0.0%`) | 0.064 | 0.231 | 1.336 | 1.567 | 9.07 (`+0.0%`) |
| **`cg_heldout-docs-8`** | **`m3a_6a_only`** | **14.48 (`-28.3%`)** | **0.071 (`-22.4%`)** | **0.032** | 0.019 | 1.423 | **1.442** | **6.32 (`-30.3%`)** |
| **`cg_heldout-docs-8`** | `m3a_6b_only` | 20.09 (`-0.5%`) | 0.092 (`+0.8%`) | 0.066 | 0.298 | 1.334 | 1.632 | 9.15 (`+0.9%`) |
| **`cg_heldout-docs-8`** | `m3a_6ab` | 14.07 (`-30.3%`) | 0.071 (`-22.4%`) | 0.032 | 0.012 | 1.057 | 1.069 | 6.17 (`-31.9%`) |
| **`cg_heldout-elf-l9-8`** | `m3a_lin_composed` | 21.63 (`+0.0%`) | 0.100 (`+0.0%`) | 0.069 | 0.143 | 1.090 | 1.233 | 9.62 (`+0.0%`) |
| **`cg_heldout-elf-l9-8`** | **`m3a_6a_only`** | **15.24 (`-29.6%`)** | **0.085 (`-15.2%`)** | **0.036** | 0.005 | 1.039 | **1.044** | **6.83 (`-29.0%`)** |
| **`cg_heldout-elf-l9-8`** | `m3a_6b_only` | 21.67 (`+0.2%`) | 0.101 (`+1.1%`) | 0.071 | 0.158 | 1.050 | 1.208 | 9.69 (`+0.7%`) |
| **`cg_heldout-elf-l9-8`** | `m3a_6ab` | 14.76 (`-31.8%`) | 0.085 (`-15.1%`) | 0.036 | 0.004 | 0.629 | 0.633 | 6.67 (`-30.6%`) |
| `cg_heldout-logs-l1-8` | `m3a_lin_composed` | 24.92 (`+0.0%`) | 0.083 (`+0.0%`) | 0.104 | 0.034 | 0.813 | 0.847 | 10.48 (`+0.0%`) |
| `cg_heldout-logs-l1-8` | **`m3a_6a_only`** | **20.35 (`-18.4%`)** | **0.071 (`-15.3%`)** | **0.074** | 0.036 | 1.358 | **1.394** | **8.55 (`-18.5%`)** |
| `cg_heldout-logs-l1-8` | `m3a_6b_only` | 25.52 (`+2.4%`) | 0.084 (`+0.5%`) | 0.110 | 0.034 | 0.809 | 0.843 | 10.72 (`+2.3%`) |
| `cg_heldout-logs-l1-8` | `m3a_6ab` | 20.82 (`-16.5%`) | 0.071 (`-15.1%`) | 0.077 | 0.067 | 1.347 | 1.414 | 8.76 (`-16.4%`) |
| `heldout-stored` | `m3a_lin_composed` | 119.61 (`+0.0%`) | 2.196 (`+0.0%`) | 0.200 | 0.553 | 0.880 | 1.433 | 81.33 (`+0.0%`) |
| `heldout-stored` | `m3a_6a_only` | 118.93 (`-0.6%`) | 2.196 (`0.0%`) | 0.175 | 0.006 | 1.044 | **1.050** | 80.24 (`-1.4%`) |

*(All `m3a_6a_only` streaming DRAM totals lie in `1.04–1.44 B/B`, strictly `<= 2.2 B/B`. `DLmw` is elevated on short cold-scratch `cg_*` runs because `tail_buf` is allocated and zero-initialized once per pool slot on first use; steady-state pools reuse `tail_buf` without `clear()`/`memset(0)`.)*

### 4B. `fresh`, `1M` chunks (`m3a_6a_only` vs `m3a_lin_composed`)

| Slice | `ΔIr` | `ΔBcm` | `DLmr` (base → 6A) | `DLmw` (base → 6A) | `cyc/B` (`Δ%`) |
|---|---:|---:|---:|---:|---:|
| `cg_wd-16` | `-10.78%` | `-14.85%` | 24,684 → 12,398 | 315,330 → 482,231 | 6.27 → 5.47 (`-12.75%`) |
| `cg_binary-8` | **`-26.27%`** | `-11.03%` | 38,953 → **43** | 199,351 → 305,898 | 13.52 → 10.09 (`-25.38%`) |
| `cg_heldout-docs-8` | **`-23.32%`** | `-22.29%` | 35,973 → **44** | 188,982 → 326,140 | 8.92 → 6.56 (`-26.43%`) |
| `cg_heldout-elf-l9-8` | **`-25.16%`** | `-15.12%` | 28,524 → **497** | 182,171 → 289,798 | 9.42 → 7.00 (`-25.66%`) |

*(Honest `fresh` trade-off: `DLmw` rises ~`1.5–1.7×` because Pass 1 writes `tail_buf` and Pass 2 copies it into the contiguous `out` vector; `DLmr` collapses `98–99.9%` because `(lits, cmds)` are gone.)*

### 4C. Chunk-Size Sensitivity (`stream`, `m3a_6ab` vs `m3a_lin_composed`)

| Chunk | `cg_wd-16` `ΔIr` | `cg_binary-8` `ΔIr` | `cg_heldout-docs-8` `ΔIr` | `cg_heldout-elf-l9-8` `ΔIr` |
|---|---:|---:|---:|---:|
| **`64K`** | `+0.50%` (`6A-only`: `+1.04%`*) | `-1.59%` (`tail=0.91M`) | `-3.43%` (`tail=1.43M`) | `-1.61%` (`tail=0.39M`) |
| **`256K`** | **`-2.29%`** (`tail=1.82M`) | **`-12.67%`** (`tail=3.79M`) | **`-16.85%`** (`tail=4.92M`) | **`-13.75%`** (`tail=3.69M`) |
| **`1024K`** (`6A-only`) | **`-13.69%`** (`tail=7.76M`) | **`-29.71%`** (`tail=7.28M`) | **`-28.32%`** (`tail=8.19M`) | **`-29.55%`** (`tail=7.61M`) |

*`cg_wd-16` at `64K` `6A-only` showed `+1.04%` (`+2.67M Ir`) via `cg_annotate`: `+1.74M` in `body_direct_u8` on the 1 dying chunk (`490K` tail), `+0.75M` cold `tail_buf` `raw_vec` growth, and minor LLVM register-layout delta in `body_tokens::<true, false>`. At `256K` and `1024K`, `6A` is strictly negative (`-2.3%` and `-13.7%`). On `64K` compressed chunks, dying streams emit only `128–189 KiB` of output per chunk — barely crossing one `63.7 KiB` rewind — so `>= 256K` (`1M` preferred) is required to hit the `>= 15%` bar.

---

## 5. Indicative Shuffled Paired A/B (`data/bench_ab.csv`, 11 Rounds, Round 0 Dropped)

**Cloud VM indicative only — NOT physical acceptance evidence.** `ratio < 1.00` means faster than `m3a_lin_composed`.

| Mode | Corpus | `t=1` `6AB/base` (`6A` GB/s) | `t=2` `6AB/base` (`6A` GB/s) | `t=4` `6AB/base` (`6A` GB/s) |
|---|---|---|---|---|
| `stream` | `binary-32` | **`0.805 [0.740, 0.875]`** (`0.198`) | **`0.855 [0.750, 0.974]`** (`0.306`) | `0.905 [0.774, 1.057]` (`0.369`) |
| `stream` | `heldout-docs` | **`0.813 [0.753, 0.879]`** (`0.316`) | **`0.868 [0.786, 0.959]`** (`0.334`) | **`0.876 [0.803, 0.955]`** (`0.340`) |
| `stream` | `heldout-elf-l9` | `0.920 [0.737, 1.150]` (`0.211`) | **`0.742 [0.621, 0.887]`** (`0.269`) | **`0.714 [0.641, 0.796]`** (`0.378`) |
| `stream` | `source-32` | **`0.830 [0.770, 0.894]`** (`0.367`) | **`0.848 [0.808, 0.891]`** (`0.665`) | `0.923 [0.727, 1.172]` (`0.537`) |
| `stream` | `wd-64` | `0.971 [0.887, 1.062]` (`0.367`) | `0.956 [0.832, 1.099]` (`0.710`) | `1.019 [0.909, 1.142]` (`0.680`) |
| `stream` | `heldout-logs-l1` | `0.930 [0.740, 1.170]` (`0.208`) | `1.102 [0.961, 1.265]` (`0.249`) | `1.007 [0.890, 1.140]` (`0.319`) |
| `stream` | `heldout-stored` | `0.912 [0.799, 1.040]` (`0.018`) | `1.044 [0.873, 1.249]` (`0.025`) | `0.898 [0.744, 1.085]` (`0.037`) |
| `fresh` | `binary-32` | **`0.821 [0.721, 0.934]`** (`0.157`) | `0.887 [0.763, 1.032]` (`0.257`) | `0.896 [0.796, 1.009]` (`0.309`) |
| `fresh` | `heldout-elf-l9` | `0.827 [0.637, 1.072]` (`0.137`) | **`0.864 [0.774, 0.966]`** (`0.262`) | `0.907 [0.796, 1.033]` (`0.307`) |
| `fresh` | `heldout-docs` | `0.939 [0.862, 1.024]` (`0.208`) | **`0.893 [0.799, 0.999]`** (`0.240`) | `0.920 [0.832, 1.019]` (`0.259`) |
| `fresh` | `wd-64` | `0.964 [0.907, 1.025]` (`0.317`) | `0.994 [0.946, 1.043]` (`0.575`) | `0.942 [0.876, 1.014]` (`0.550`) |

---

## 6. Reconciliation & Open Follow-Up

1. **CP1 vs CP3 for `6A`:** CP1 predicted `-35%` to `-46%` `Ir` on full `1M` corpora (`binary-32`, `heldout-elf-l9`, `heldout-docs`). Measured Cachegrind on the `8 MiB` `cg_*` slices delivered **`-28.3%` to `-29.7%` `Ir`** (`-27.7%` to `-30.3%` modeled `cyc/B`), ~2× the `15%` frozen bar! The gap vs CP1 comes from fixed per-invocation overhead (`lut16_nib` finding + `build_opt` tables + cold `tail_buf` zero-fill) taking a larger share of `8 MiB` slices than full `32 MiB` corpora, plus `body_direct_u8` being slightly larger than `fast_bce::body::<u8>` due to dynamic `tail_buf` stripe checks.
2. **CP1 vs CP3 for `6B`:** CP1 predicted `-1.3%` to `-5.9%` `Ir`, overlooking the extra L1d write+read copy of `extend_from_slice` and register pressure in safe Rust. Measured `m3a_6b_only` regressed `D1mr` by **`+3.0%` to `+5.0%`** and `Ir` by **`+0.2%` to `+2.4%`** on 5/6 dynamic corpora — cleanly **STOPPED**.
3. **Important held-out finding (`heldout-stored`):** On a pure 4 MiB stored-block gzip stream, **`lut16_nib` spends `~497M Ir` and `9.2M Bcm` scanning for dynamic headers** before falling back to stored blocks (`0.02–0.04 GB/s` across ALL arms). Fast-pathing stored-block detection in the finder is the single biggest remaining win for level-0 streams (outside Peer 6's scope).
4. **Qualification recommendation:** Integrate **`6A` only** (dropping `6B` and `6C`) on top of `m3a_lin_composed` with `1 MiB` (or `>= 256 KiB`) default compressed chunk size, and qualify on bare-metal i9-10900K.
