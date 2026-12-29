# Phase 1 Diagnostic Summary — Parallel Replay & Matched Pool (`research/w6-sftok-parplay`)

Branch: `research/w6-sftok-parplay` (from preserved `bbe924e`).
Inputs: strictly `cal` (`/home/antigravity/upigz-perf-corpora/`) + `dev` (`/home/antigravity/upigz-sftok-dev/`, including new `dev_late_extinct.gz` and `dev_dyn_20ch.gz`). Zero `disjoint-v3` validation data touched. Cutoff `384 KiB` fixed (not tuned).
Receipts: [`matched_pool_verification.json`](matched_pool_verification.json), [`phase1_parplay_dev.json`](phase1_parplay_dev.json).

---

## 1. Matched Pool Accounting Verification (`all_pass = True`)

Two fixes eliminated the `±2 MiB` `__memset_avx2_unaligned_erms` artifact observed on `dv2-stored-8` (`bbe924e`):
1. `W6Pools::preinit_matched` (`--matched-pool`, subtracted against `none-matched`): pre-allocates `cap = (threads + 2).max(2)` `TokenSlot`s, `2 MiB` `tail_buf`s in slots & `free_tail_pool`, and `out_buf` capacities of `2 * chunk_bytes` (`len = 0` so deterministic `resize(prefix_len, 0)` still charges real work).
2. Zero-heap defaults on `RfSlabs` (`lits`, `cmds` → `Vec::new()`, resized only when `USE_SLAB == true`) and `RfExtTracker.bitset` (`Vec::new()`, resized only when `ExactBitset`/`Hybrid` mode runs).

| Corpus | `t` | `LL` | `w6_stream_ht` `Ir` (`__memset`) | `probe384k_sel` | `probe384k_all` | `probe384k_bt` |
|---|---:|---|---:|---:|---:|---:|
| `dev_stored_6m` | 4 | `LL20M` | `21,046,187` (`818,389`) | `-0.045%` (`+71`) | `-0.104%` (`+71`) | `+0.048%` (`+71`) |
| `dev_stored_6m` | 4 | `LL256K` | `21,023,406` (`818,389`) | `+0.002%` (`+71`) | `+0.051%` (`+71`) | `+0.001%` (`+71`) |
| `dev_stored_6m` | 10 | `LL20M` | `21,181,355` (`1,120,879`) | `+0.000%` (`+96`) | `+0.453%` (`+96`) | `+0.346%` (`+96`) |
| `dev_stored_6m` | 10 | `LL256K` | `21,238,252` (`1,120,879`) | `+0.110%` (`+96`) | `-0.031%` (`+96`) | `+0.277%` (`+96`) |

*`LL20M` vs `LL256K` `__memset` is now bit-exact; total spread dropped from `2,097,312` Ir to `71` Ir (`t=4`) / `96` Ir (`t=10`).*

---

## 2. Exactness & Safety
- `cargo test --lib`: **`13/13` PASS** (including 64-stream `fuzz_backtrace_and_fwd_phi_exact_vs_bridge` bit-for-bit vs `BridgePhi`, `dist=32767` same-64-bit-word `rem_mask` wraparound test, and `L1`/`L2` late-extinction exactness).
- `unsafe` audit: `#![forbid(unsafe_code)]`, `0` `unsafe` blocks/fns.
- E2E parity gate (`15` `cal + dev` corpora × `7` new arms × `t ∈ {1,2,4,10}` × `{stream, fresh}`): **`840/840` PASS (`0` failures)**.

---

## 3. `BackTracePhi` Decay Profiles (`diagnose-parplay`, `cb = 1M`)

| Corpus | `rf_chunks` | `concrete` | Avg `prefix` | Avg `walked` | Avg `steps` | Sample `(back_bytes:live:active_pos)` |
|---|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | 2 | 0 | 4,440,740 | 4,435,152 | 85,104 | `32K:21524:3947 → 131K:14715:95 → 1M:9785:34` |
| `cg_source-8` | 1 | 0 | 1,958,708 | 1,958,621 | 78,637 | `32K:28833:3048 → 131K:23443:675 → 1M:7693:53` |
| `dev_dyn_16m` | 2 | 0 | 4,829,900 | 4,829,415 | 351,384 | `32K:30124:9544 → 262K:28362:2258 → 1M:28225:951` |
| `dev_dyn_big_60m` | 9 | 0 | 6,225,943 | 6,225,641 | 568,829 | `32K:29967:9686 → 262K:28157:3000 → 1M:27513:1313` |
| `dev_dyn_20ch` | 18 | 0 | 2,643,050 | 2,642,057 | 104,851 | `32K:25291:8283 → 262K:12137:623 → 1M:10285:136` |
| `dev_late_extinct` | 3 | **3** | 6,229,102 | **622,931** | 268,620 | `33318:19:19` (resolved concrete cleanly!) |
| `dev_mixed_sd` | 3 | 1 | 1,048,206 | 862,161 | 47,423 | `33K:292:76 → 263K:288:72` |

**Key insight:** Even when `active_pos` collapses to `34–136`, a handful of surviving slots keep `backtrace_phi` scanning backward through **all `2M–6M` bytes of `tok.cmds`**!

---

## 4. Isolated Pricing (`price-parplay`, `LL20M` `Ir/B` vs `bridge`, `phi` stage overhead, `LL256K` `DLmw`)

| Corpus | `rf_none` | `probe_384k` | `probe_384k_bt` (M1) | `bt_budget` (M2) | `fwdphi` (M3) | `bt_late` (L1) | `s1late` (L2+M1) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | -24.9% / -14.1% | **-22.2% / -8.1%** | +26.3% (`phi=+3.58`) | -14.6% (`phi=+0.57`, ab=2) | +28.5% (`phi=+3.74`) | +55.8% | +27.2% |
| `cg_source-8` | -21.7% / -39.9% | **-16.6% / -9.2%** | +38.1% (`phi=+2.01`) | -0.2% (`phi=+0.61`, ab=1) | +31.5% (`phi=+1.77`) | +46.9% | +38.4% |
| `cg_binary-8` | +17.4% / -4.5% | **-0.1% / +0.1%** | -0.1% (`phi=+0.00`) | -0.1% | -0.1% | -0.1% | -0.1% |
| `dev_dyn_16m` | -24.9% / -10.4% | **-22.5% / -5.8%** | +45.4% (`phi=+5.77`) | -13.6% (`phi=+0.76`, ab=2) | +28.9% (`phi=+4.36`) | +72.1% | +46.2% |
| `dev_late_extinct` | +17.0% / +4.9% | +10.7% / +17.5% | +25.2% (`phi=+1.03`) | +15.7% (`phi=+0.36`, ab=1) | +55.6% (`phi=+3.23`) | +53.0% | +26.0% |
| `dev_mixed_sd` | -22.1% / -35.8% | **-9.7% / -12.3%** | -5.8% (`phi=+0.88`) | -7.0% (`phi=+0.63`, ab=3) | -7.3% (`phi=+0.52`) | -2.1% | -5.8% |
| `dev_bin_like_l6` | +6.8% / +14.3% | **-0.3% / +0.0%** | -0.3% (`phi=+0.00`) | -0.3% | -0.3% | -0.3% | -0.3% |

**Decisive negative results retained:**
- `M1` (`backtrace_phi`), `M2` (`bt_budget`), `M3` (`forward_replay_phi`), and `L1` (`bt_late` sparse 512K) **all lose on `Ir/B` and wall time** because reconstructing `phi` outside Pass 1 (`+1.77..+5.77 Ir/B`) costs **more** than maintaining `BridgePhi` inline (`+1.83..+2.65 Ir/B`) on long-lived dynamic chunks.
- `L2` (`s1_check_trailing` at 512K block boundaries) added only **`+0.0%..+0.9%` isolated overhead** on top of `M1` (cheap!), and has not yet been tested standalone without `M1`.
- Note `late_ext == 0` on both `L1` and `L2` during mid-chunk checks (the 64 KiB lookback aborted before reaching the extinction point in `dev_late_extinct`), though `M1` proved all 3 chunks concrete at chunk end (`bt_extinct = 3`).

---

## 5. End-to-End `--matched-pool` Cachegrind & Indicative Idle-VM Wall Time (`1w + 7r`, `load1 = 0.56..0.59`)

### `t = 4` (`Ir/B / DLmw_256K` vs `w6_stream_ht`; `rw` = `rf_waits`, `ph` = `phi_hits`)

| Corpus | `sel` | **`half` (`M4a`)** | `all` | `bt` (`M1`) | `btB` (`M2`) | `fwd` (`M3`) |
|---|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | -3.19% / -3.4% (`rw=0`) | **-16.17% / -10.3%** (`rw=1`) | -16.11% / -10.8% (`rw=1`) | +10.05% (`rw=0,ph=1`) | -13.61% (`rw=1`) | +12.54% (`rw=0,ph=1`) |
| `dev_dyn_16m` | -4.37% / -2.4% (`rw=0`) | **-17.12% / -8.7%** (`rw=1`) | -17.12% / -8.5% (`rw=1`) | +18.79% (`rw=0,ph=1`) | -13.72% (`rw=1`) | +11.21% (`rw=0,ph=1`) |
| `dev_dyn_big_60m` | -2.97% / -1.9% (`rw=1`) | **-11.44% / -8.2%** (`rw=4`) | -22.70% / -16.2% (`rw=8`) | +45.49% (`rw=0,ph=8`) | -16.51% (`rw=8`) | +26.02% (`rw=0,ph=8`) |
| `dev_dyn_20ch` | -2.79% / -4.2% (`rw=3`) | **-7.87% / -11.2%** (`rw=9`) | -14.92% / -21.1% (`rw=17`) | +46.82% (`rw=0,ph=17`) | -5.98% (`rw=17`) | +34.01% (`rw=0,ph=17`) |
| `dev_late_extinct` | -0.04% / +2.3% (`rw=0`) | **+1.53% / +1.5%** (`rw=1`) | +6.52% / +2.3% (`rw=3`) | +18.24% (`rw=0,ph=3`) | +10.51% (`rw=1,ph=2`) | +43.09% (`rw=0,ph=3`) |
| `dev_mixed_sd` | -2.55% / -4.9% (`rw=0`) | **-6.88% / -7.9%** (`rw=2`) | -8.13% / -9.2% (`rw=2`) | -6.08% (`rw=0,ph=2`) | -6.74% (`rw=2`) | -6.83% (`rw=0,ph=2`) |
| `cg_binary-8` | +0.02% / +0.2% | -0.02% / +0.6% | -0.02% / +0.9% | -0.03% | -0.07% | -0.04% |
| `dev_stored_6m` | -0.13% / -1.5% | -0.07% / -1.8% | -0.01% / -2.0% | -0.03% | -0.11% | -0.13% |

### Net Wall Time vs `w6_stream_ht` (`1w + 7r`, 4-vCPU Xeon 8581C cloud VM, ALL `12/12` runs `load1 < 0.60`, indicative only)

| `t` | Corpus | `w6` net (ms) | `sel` | **`half` (`M4a`)** | `2/3` (`M4b`) | `all` | `bt` (`M1`) | `btB` (`M2`) | `fwd` (`M3`) | `btL` (`L1`) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4 | `dev_dyn_big_60m` | 35.33 | **-4.9%** | +9.4% | +21.1% | +33.1% | +43.4% | +34.9% | +30.9% | +63.7% |
| 4 | `dev_dyn_20ch` | 51.12 | **-7.3%** | **-3.8%** | -7.3% | -0.6% | +48.7% | +10.0% | +45.1% | +74.0% |
| 4 | `dev_late_extinct` | 25.40 | +6.4% | **+4.9%** | +14.6% | +27.8% | +5.7% | -7.6% | +9.8% | +19.4% |
| 4 | `cg_wd-16` | 17.70 | +2.2% | +0.7% | +1.0% | -2.1% | +26.0% | +7.9% | +27.9% | +38.7% |
| 4 | `cg_binary-8` | 13.45 | +12.7% | **-3.4%** | -6.6% | -1.2% | -8.6% | -8.8% | -5.5% | +2.6% |
| 4 | `dev_stored_6m` | 4.04 | +2.5% | -9.1% | -13.5% | -5.4% | -2.1% | -17.9% | -14.1% | +1.2% |
| 10 | `dev_dyn_big_60m` | 47.24 | **-13.6%** | **-6.2%** | +11.3% | +15.1% | +16.9% | +10.8% | +14.6% | +42.5% |
| 10 | `dev_dyn_20ch` | 67.77 | -6.3% | **-11.1%** | +0.4% | +5.4% | +27.5% | +15.0% | +38.8% | +48.7% |
| 10 | `dev_late_extinct` | 29.21 | -11.7% | +5.0% | +24.2% | +20.7% | +7.8% | +6.3% | +3.4% | +13.8% |
| 10 | `cg_wd-16` | 18.34 | +0.2% | **-2.0%** | -0.2% | -3.2% | +18.3% | +4.5% | +28.6% | +36.7% |
| 10 | `cg_binary-8` | 13.38 | -4.3% | +6.5% | +0.4% | -2.8% | +5.5% | +1.0% | -0.7% | -0.7% |
| 10 | `dev_stored_6m` | 4.71 | +9.2% | -7.9% | +1.5% | +20.1% | +16.5% | +0.7% | -18.0% | -15.1% |
