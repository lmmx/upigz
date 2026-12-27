# Frozen Pre-Holdout Forecast & STOP Rules — SF-TOK Graft (`CP1-Freeze`)

Written strictly **before** building or reading any holdout corpus. No code edits to `research/w6_candidate/src/` are permitted after this checkpoint.

## 1. Frozen Scope & Architecture

- **Baseline:** `w6_stream_ht` (`origin/research/w6-discovery@08209bd`), preserving `W6-M1` (`R192K`), `W6-M2` (per-member worker cap + split-CV targeted wakes, `notify_all == 1`), `W6-M4(b0)` (SWAR stored finder, `dyn_budget_bytes = 0`), and `W6-M5` (`DirectC0`).
- **Primary Grafted Arm:** `w6_stream_ht_sftok_direct` (`DirectPush` + `SelectiveDirect`).
- **Zero-Stall Control Arm:** `w6_stream_ht_sftok_last_direct` (`DirectPush` + `LastOnlyDirect`).
- **Explicitly Separate / Excluded:**
  - `Palette-Direct` remains conditional and is **excluded** from this graft.
  - `pay_once_fresh` (`3eeefa0`) remains a **separate** `fresh`-boundary architecture.
  - `SlotSlab4K` and `AllSpecDirect` are **rejected** on calibration evidence (`SlotSlab4K` lost 6/6 isolated; `AllSpecDirect` regressed `cg_binary-8 cb=1M` by `+11.41% Ir/B` and `+561.8% DLmr_20M`).

## 2. Frozen Calibration Cost Equation

From [CALIBRATION_PRICING.md](CALIBRATION_PRICING.md) (Valgrind 3.22.0 Cachegrind, `--fair-sched=yes --cache-sim=yes --branch-sim=yes`, `none`-subtracted):

For each speculative chunk `k >= 1` assigned to `RingFreeTok (DirectPush)` instead of `BridgePhi`:

$$\Delta \text{Cost}_k = \underbrace{\Delta \text{Ctor}_k}_{\text{RingFree vs RingLinear+phi}} + \underbrace{\Delta \text{Replay}_k}_{\text{advance\_window vs resolve\_phi + lost dynamic extinction}}$$

- **Non-extinct dynamic chunk** (`ext_bridge = 0`, typical text/code/JSON/docs):
  - $\Delta \text{Ctor}_k \approx -38\% \text{ to } -41\%$ `Ir/B`, $-90\% \text{ to } -93\%$ `D1mr/D1mw`, $-50\%$ `DLmw_256K`.
  - $\Delta \text{Replay}_k \approx -0.5\% \text{ to } -2.6\%$ `Ir/B`.
  - Net per-chunk: **$-25.2\%$ to $-28.2\%$ `Ir/B`**.
- **Dynamic-extinct chunk** (`ext_bridge = 1`, typical high-entropy/binary compressed at high density, e.g. `cg_binary-8 cb=1M`):
  - $\Delta \text{Ctor}_k \approx -21\%$ `Ir/B`, $-68\%$ `DLmw_256K`.
  - $\Delta \text{Replay}_k \approx +5.2\text{ Ir/B}$ (loses `Direct-After-Death` Pass-2 bypass).
  - Net per-chunk: **up to $+18.8\%$ `Ir/B`**.
- **Stored-only / `DirectC0` / bypassed chunks:**
  - `DirectC0` (`k=0`) and `W6-M4(b0)` stored extinction (`stored >= 32 KiB`) are preserved identically → expected **$\approx 0\%$ delta** (`±0.5%`).

## 3. Pre-Holdout Predictions (by Disjoint Corpus Class, `cb = 1048576`)

1. **Dynamic text / docs / code / JSON (non-extinct, `>= 2` chunks, `t = 4`):**
   - `w6_stream_ht_sftok_direct`: **`-2.5%` to `-12%` `Ir/B`**, **`-3%` to `-12%` `DLmw_256K`**, **`-5%` to `-35%` `D1mw`**, `notify_all == 1`, `direct_c0 == 1`.
   - `w6_stream_ht_sftok_last_direct`: identical when `n_chunks <= t + 2`; slightly smaller `Ir/B` gain when `n_chunks > t + 2` (fewer interior `rf` chunks).
2. **Binary / mixed dynamic-extinct (`cb = 1048576`, `t = 4`):**
   - `w6_stream_ht_sftok_direct`: **`-1%` to `+3%` `Ir/B`**, `DLmw_256K` flat-to-better (`<= +2%`).
   - Mild risk of `+1%..+3%` wall-time overhead if the single `last` chunk loses dynamic extinction.
3. **Stored-only / single-chunk / tiny / multi-member small members:**
   - **`±0.5%` `Ir/B`**, **`±2%` `DLmw_256K`** (no regression vs `w6_stream_ht`).
4. **`fresh` noninterference (`w6_stream_ht_sftok_*` vs `w6_stream_ht`):**
   - Within **`±0.2%` `Ir/B`** on every corpus.

## 4. Frozen Quantitative SURVIVE vs STOP Rules (Zero Refit on Holdout)

Evaluate strictly against `w6_stream_ht` on the **16 truly disjoint holdout corpora** (after exact SHA-256, truncation-tolerant tar-member `0.000%`, and ~4 KiB Gear CDC `< 0.50%` overlap audits; `val2-pylib-10` and `w3_source` excluded):

- **Hard Exactness Gate (Mandatory):** `384/384` SHA-256 parity checks pass (`0` failures, `0` hangs, `notify_all == 1` on single-member runs).
- **SURVIVE (as recommended composable `stream` graft):** ALL of:
  1. **Dynamic-class win:** On non-bypassed dynamic disjoint corpora (`t = 4`, `cb = 1M`), median `Ir/B` delta `<= -3.0%` AND wins `>= 80%` of dynamic corpora on `Ir/B` and `DLmw_256K`.
  2. **Non-dynamic safety:** On stored-only and multi-member disjoint corpora (`t = 4`, `cb = 1M`), `Ir/B` regression `<= +1.5%` AND `DLmw_256K` regression `<= +5.0%`.
  3. **Binary/mixed guard:** On every disjoint corpus (`t = 4`, `cb = 1M`), `Ir/B` regression `<= +3.5%` AND `DLmw_256K` regression `<= +5.0%`.
  4. **`fresh` noninterference:** All tested `fresh` checks within `±0.2%` `Ir/B`.
  5. **Wall-time check (indicative 4-vCPU cloud VM):** Does not show systematic `> +5%` median net wall-time regression across dynamic disjoint corpora (physical workstation validation still required before production adoption).
- **CONDITIONAL / NARROW:** Passes rules (1), (2), (4) but fails (3) or (5) due to lost `Direct-After-Death` extinction on binary/mixed or `waiting_rf_window` stalls → keep only as research branch pending dynamic-extinction-aware `RingFreeTok` or physical-workstation timing.
- **STOP (reject graft honestly):** Fails exactness, OR fails rule (1) (median dynamic `Ir/B` saving `< 3.0%` / vanishes on truly disjoint corpora), OR regresses stored/multi-member by `> +3%` `Ir/B`.

## 5. Frozen Binary Identity

- **Binary:** `research/w6_candidate/target/release/upigz_w6_candidate`
- **SHA-256:** `a9727b7c1c4332f119f2242983f706c206c3a8fd0ac8a3df8d4a0c5fcbeaea0a`
- **Calibration Parity:** `280/280` checks vs `gzip -dc` SHA-256 (`0` failures)
- **Safety:** `#![forbid(unsafe_code)]`, `0` `unsafe` hits, `6/6` unit tests, `545/545` W3 adversarial, `1411/1411` W6 adversarial, `5200/5200` spectest
- **Noninterference (`LL20M`):** `w6_stream_ht` `Off` vs `ref-w6disc@08209bd`: `+0.0117%` (`cg_wd-16`), `-0.0181%` (`cg_binary-8`); `fresh` across SF-TOK arms: `-0.0005%..-0.0001%` (`cg_wd-16`).
