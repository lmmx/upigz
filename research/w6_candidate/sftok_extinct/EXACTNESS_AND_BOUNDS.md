# Exactness, Storage Bounds & Early Direct-Transition Conditions

Branch: `research/w6-sftok-extinct` (from `32339d6`). Safe Rust only (`#![forbid(unsafe_code)]`, `0` `unsafe` hits).
Implementation: [`sftok_ext.rs`](../src/sftok_ext.rs), [`tokens.rs`](../src/tokens.rs), [`pipeline.rs`](../src/pipeline.rs).

---

## 1. Problem Statement

Given a speculative DEFLATE chunk starting at bit position `sbp` with unknown 32 KiB input history window $W_{\text{in}} \in \{0,\dots,255\}^W$ ($W = 32768$), the chunk produces output bytes $y[0..N)$.
Pass 1 may switch into 1-pass `Direct-After-Death` (`body_direct_u8::<true, false, false>`) at offset $P \ge W$ **iff** the trailing window $y[P-W .. P)$ is provably independent of $W_{\text{in}}$ (every byte in $[P-W, P)$ has ancestry reaching only literals / stored bytes in $[0, P)$), **and** we materialize the concrete bytes of $y[P-W .. P)$ into `tok.tail_buf[..W]`.

`BridgePhi` (`w6_stream_ht@08209bd`) solves this by maintaining a 192 KiB symbolic `u16` ring (`98,304` `u16`s = `196,608 B`, where `v < 0x8000` is concrete and `v >= 0x8000` is symbolic offset into $W_{\text{in}}$), checking `window_is_concrete_early_exit(&buf[o-W..o])` on every rewind (`rewind_at = 98,304 - 322 = 97,982` `u16`s, stride `65,214` bytes under `R192K`). That check is exact, **but** long-lived dynamic chunks (text/code/JSON/docs) pay symbolic `u16` ring writes for the entire megabyte chunk without ever extinguishing.

`SF-TOK` (`RingFreeTok`, `32339d6`) eliminates `RingLinear` writes completely (`DirectPush`), cutting Pass-1 constructor `Ir/B` by `-38%..-41%` and `D1mr/D1mw` by `-90%..-93%`, **but** lost dynamic `Direct-After-Death` extinction, causing `val2-mixed-stored-dyn-6` `+16.46% Ir/B` and `w3_binary` `+3.25% Ir/B`.

---

## 2. Candidate Summaries: Exactness Proofs & Failure Modes

Let $\text{conc}(i)$ mean $y[i]$ is independent of $W_{\text{in}}$ (concrete). All matches satisfy $1 \le \text{dist} \le W$ and $1 \le \text{len} \le 258$.

### 2.1 `S1` / `S1-inline` (`ScalarClean` / `ScalarCleanInline`)
- **State:** 3 `usize` scalars: `(clean_since, clean_cmd_idx, clean_lit_idx)`, initialized to `(0, 0, 0)` (persisted on `RfExtTracker`; `body_tokens_ringfree_s1` holds 5 hot `usize`s: `base_out`, `clean_abs`, `clean_cmd`, `clean_lit`, `ext_at` = `40 B` on stack/register).
- **Invariant:** Every output byte at position $i \ge \text{clean\_since}$ depends **only** on literals and matches emitted at positions $\ge \text{clean\_since}$, and replaying `tok.cmds[clean_cmd_idx..]` with `tok.lits[clean_lit_idx..]` produces $y[\text{clean\_since} .. P)$ with **zero** back-references below `clean_since` (`dist <= produced` always).
- **Proof by induction:**
  - Base: At $P = 0$, $\text{clean\_since} = 0$, vacuous.
  - Literal / stored byte at $p$: depends on nothing earlier; invariant preserved.
  - Match $(\text{len}, \text{dist})$ at $[p, p+\text{len})$: its source bytes lie in $[p-\text{dist}, p-\text{dist}+\min(\text{len},\text{dist}))$ (for RLE $\text{dist} < \text{len}$, later bytes only repeat bytes from $[p-\text{dist}, p)$).
    - If $p \ge \text{clean\_since} + \text{dist}$: then $p - \text{dist} \ge \text{clean\_since}$, so by IH every source byte is independent of $W_{\text{in}}$ and lies inside $[ \text{clean\_since}, p )$.
    - Else ($p < \text{clean\_since} + \text{dist}$): emit the match command first, then advance $\text{clean\_since} \leftarrow p + \text{len}$, $\text{clean\_cmd\_idx} \leftarrow |\text{cmds}|$, $\text{clean\_lit\_idx} \leftarrow |\text{lits}|$. Every byte strictly after the match is vacuously independent of all earlier bytes. $\square$
- **Trigger:** When $P \ge \text{clean\_since} + W$, call `tok.finalize_cmds()` (flushing `pending_lit_run`), replay `[clean_cmd_idx..]` into `tok.tail_buf` (resized via `ensure_tail_cap` with a `262,144 B` floor) with `zero_dummy_win = false` (asserting `dist <= produced`!), copy trailing $W$ bytes to `tok.tail_buf[..W]`, and switch to `body_direct_u8`.
- **Soundness:** Exact sufficient condition (zero false positives). Conservative (may fire late or miss when a single match reaches across `clean_since`).
- **Mid-block check (`S1-inline`):** Storing `ext_at = clean_since + W` in a register and checking `base_out + written >= ext_at` at the top of `'fast: loop` and after each match eliminates post-block `tok.cmds` scanning and triggers mid-block within 3 bytes of exact independence.

### 2.2 `S2a` (`Taint64`, 1 KiB buckets) & `S2b` (`Taint128`, 512 B buckets)
- **State:** `taint64: u64` (33 bits, 1 KiB/bit) + `last_b10: usize`; `taint128: u128` (65 bits, 512 B/bit) + `last_b9: usize`.
- **Soundness:** Bit $k$ represents bucket `last_b - k`; initialized to all `1`s for buckets $< 0$ and `0` for bucket $0$ (bucket $0$ starts clean until a match reads $p < \text{dist}$ and sets bit $0$). Any tainted match marks every destination bucket it overlaps. When all buckets covering $[P-W, P)$ are `0`, every byte in $[P-W, P)$ is concrete.
- **Empirical Failure Mode (Intra-bucket Self-Poisoning):** On `cg_binary-8` (`cb = 1M` and `262K`), **both `S2a` and `S2b` captured `0/3` and `0/8` extinctions** (`0%`!). A single tainted byte poisons its entire 512 B / 1 KiB bucket; subsequent matches targeting *concrete* bytes in the same bucket propagate taint forward indefinitely. **Rejected.**

### 2.3 `S3` / `S3-cut` (`ExactBitset`, 4 KiB circular bitset)
- **State:** `[u64; 512]` = `4,096 B` circular 1-bit/byte ring indexed by `p & 32767`, initialized to `u64::MAX` (all `< 0` tainted).
- **Soundness:** Exact equivalence with symbolic vs concrete status in `RingLinear`.
  - Literal clears `p & 32767` to `0`.
  - Match copies bit `(p + i - dist) & 32767` → `(p + i) & 32767` for $i \in [0, \text{len})$.
  - Edge case `p + i < dist < W`: wrapped index lies in $(p+i, W)$, not yet overwritten, so still holds initial `1`.
  - Edge case `dist == W`: wrapped index equals `p + i`, preserving initial `1` (or taint of `p + i - W`).
  - RLE `dist < len`: sequential byte-by-byte propagation handles overlap exactly.
- **Early cutoff (`S3-cut`):** `s3_dead` permanently halts scanning once `out_pos > cutoff`, cutting `cg_wd-16` cost from `+11.37%` (`S3`) to `-22.93%` (`S3-cut(512K)`).
- **Still loses on `cg_binary-8`:** `s3_cut_512k` pays `+13.56% Ir/B` because maintaining the bitset + materializing `690 KiB` from `(0, 0)` costs more than `BridgePhi`'s single `u16` pass.

### 2.4 `ProbeBridgeToRf(W_probe)` (Bounded Symbolic Ancestry Probe)
- **State:** Reuses existing `TokenSlot`'s `RingLinear` (`R192K`) and `phi` **unchanged** — **`0` extra algorithmic heap bytes, `0` extra tracker words** (`tok.probe_active: bool` + `tok.ringfree: bool`).
- **Semantics:**
  1. Start chunk on `BridgePhi` (`body_tokens_probe`), identical to `w6_stream_ht`.
  2. On each cold `o >= rewind_at` boundary:
     - First check exact `window_is_concrete_early_exit(&buf[o-W..o])`. If concrete → switch straight to 1-pass `body_direct_u8` (**`0` materialization**, window already concrete in `ring.buf`!).
     - Else if `base_total + written >= W_probe` (with `W_probe = 384 KiB`; under `R192K`'s `65,214 B` rewind stride, `6 × 65,214 = 391,284 B`, firing at the **7th rewind ≈ `456,498 B` / `445.8 KiB`**) → **drop `RingLinear` permanently**, set `tok.ringfree = true`, and continue decoding the rest of the **same block** and all remaining blocks via `DirectPush` `body_tokens_ringfree::<false>`!
  3. On `ContinueFront` (false-positive continuation), `tok.probe_active` guarantees resumption via `run_continue_probe_rf::<false>` both before and after switching.
  4. On chunk end:
     - If `tok.extinct`: exact 1-pass direct tail handoff (`tail_buf`).
     - Else if `!tok.ringfree` (chunk ended before `W_probe` without extinction): exact `ring.finish(phi)` → `resolve_phi_valid`, **zero `waiting_rf_window` stall**!
     - Else (`tok.ringfree == true`): `advance_window` handoff after Pass-2 replay of `tok.prefix_len`.
- **Soundness:** Identical to `BridgePhi` before `W_probe`, identical to `RingFreeTok` after `W_probe`, and preserves `W6-M4(b0)` stored `>= 32 KiB` extinction in both phases.

---

## 3. Storage Bounds per `TokenSlot`

| Mechanism | Extra Algorithmic Heap / Slot | Hot Register/Stack State | Materialization Buffer |
|---|---:|---:|---:|
| `BridgePhi` (`w6_stream_ht`) | `196,608 B` (`R192K`) + `65,536 B` (`phi`) = `262,144 B` | `o`, `rewind_at` | None (`tail_buf` resized to `262,144 B` floor on `extinct`) |
| `RF-None` (`32339d6`) | `0 B` (unused `R192K`/`phi` can be omitted in standalone port) | `0 B` | None |
| `S1-inline` | `0 B` | `40 B` (5 `usize`s) | Reuses `tail_buf` (`ensure_tail_cap` floor `262,144 B`) |
| `S2a` / `S2b` | `0 B` | `16–32 B` | Reuses `tail_buf` (`262,144 B` floor) |
| `S3` / `S3-cut` | `4,096 B` (`[u64; 512]`) | `24 B` + `s3_dead` | Reuses `tail_buf` (`262,144 B` floor) |
| **`ProbeBridgeToRf(384K)`** | **`0 B`** extra (uses `R192K` + `phi` only up to `~446 KiB`, then stops touching them) | `1 B` (`probe_active`) | **None (`0 B`!)** (`tail_buf` `262,144 B` floor on `extinct`) |

*Note on current prototype struct allocation:* In `research/w6_candidate`, `TokenSlot::new` currently calls `RfSlabs::default()` unconditionally, eagerly allocating `4,096 B` (`lits`) + `4,096 B` (`cmds`) + `4,096 B` (`bitset`) = **`12,288 B` (12 KiB)** per `TokenSlot` even when unused by `ProbeBridgeToRf` and `S1-inline`. A standalone portable graft omits `RfSlabs` completely (`0 B` extra heap). For a decoder targeting minimal RSS without `R192K`/`phi` at all, `S1-inline` is the zero-ring alternative (`0 B` ring, `40 B` hot state).

---

## 4. Actual Conditions & Break-Even Inequality for Early Direct Transition

Let $P$ be the prefix output bytes before dynamic extinction, $M \le P$ be bytes replayed to materialize the concrete window, and $N$ be total chunk output bytes ($N = P + T$). From isolated calibration pricing (`LL20M`, `Ir/B` relative to `RF-None`):
- `RingLinear` + `phi` write overhead: $\alpha_{\text{ring}} \approx +1.83\text{ to } +2.65\text{ Ir/B}$ (non-extinct dynamic chunks)
- `S1-inline` tracking overhead: $\alpha_{s1i} \approx +0.68\text{ to } +0.75\text{ Ir/B}$
- `materialize_window_ring` replay cost: $\beta_{\text{mat}} \approx +2.2\text{ to } +2.6\text{ Ir/B}$ over $M$ bytes
- Pass-2 replay saved by direct tail: $\gamma_{\text{rep}} \approx +1.1\text{ to } +6.3\text{ Ir/B}$ over $T$ bytes

**Four necessary & sufficient conditions for a net-winning early direct transition:**
1. **Independence condition:** Every byte in $[P-W, P)$ has ancestry strictly inside $[0, P)$.
2. **Concrete window materialization:** The exact bytes of $[P-W, P)$ are placed in `tail_buf[..W]` without reading $W_{\text{in}}$.
3. **Suffix economic condition (for pure ring-free):** $\alpha_{\text{track}} \cdot P + \beta_{\text{mat}} \cdot M < \alpha_{\text{ring}} \cdot P$.
   - For `S3 + materialize(P)` ($M = P$): $\beta_{\text{mat}} \cdot P$ alone matches $\alpha_{\text{ring}} \cdot P$, so adding $\alpha_{S3}$ guarantees a **loss** on fast-dying `cg_binary-8` (`+13.56% Ir/B`).
   - For `S1-inline`: when $M \ll P$ (e.g. `dev_bin_like_l6`: $M = 192\text{K}, P = 1.9\text{M}$), it **wins** (`-2.48% Ir/B`, `-22.0% DLmw_256K`); when scalar resets delay $P$ past `BridgePhi` (`cg_binary-8`: $P = 3.5\text{M}$ vs `1.0M`), Pass-2 replay explodes (`+15.54% Ir/B`).
4. **Bounded-probe domination (`ProbeBridgeToRf(W_probe)`):** Paying `RingLinear` **only** up to $W_{\text{probe}} \approx 384\text{ KiB}$ (triggered at the 7th `R192K` rewind ≈ `445.8 KiB`; $M = 0$, $\beta_{\text{mat}} = 0$) satisfies:
   - If $P_{\text{exact}} \le W_{\text{probe}}$ (binary, high-entropy, stored): **exact tie/win** (`-0.11%..-0.38% Ir/B`, `0.0% DLmw_256K`, `0` materialization).
   - If chunk survives past $W_{\text{probe}}$ (long-lived text/code/JSON): saves $\alpha_{\text{ring}} \cdot (N - W_{\text{probe}})$ — **76–90% of `RF-None`'s maximum possible savings** (`-19.39%..-24.61%` on speculative chunks: `76.8%` on `cg_source-8`, `89.4%` on `cg_wd-16`, `89.9%` on `dev_dyn_16m`).

The empirical distribution across calibration & dev corpora shows a stark **bimodal split**: fast-dying chunks extinguish within `<= 7` `R192K` rewinds (`~446 KiB`), whereas long-lived chunks almost never extinguish dynamically across the entire multi-megabyte chunk. `ProbeBridgeToRf(384K)` exploits that exact phase separation with zero extra algorithmic data structures.
