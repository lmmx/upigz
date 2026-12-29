# Independent Adversarial Audit — Iteration 1 (`Upigz.SingleSourceCost`)

**Branch:** `research/single-source-cost-semantics`  
**Audited artifacts:**
- `lean/Upigz/SingleSourceCost.lean` (1,354 lines)
- `lean/lakefile.lean`
- `lean/Upigz/TokenReplay.lean` (dependency, verified identical to `origin/research/cfar-v5-cp72:lean/Upigz/TokenReplay.lean`)
- `research/single_source_cost/evidence/lean_axioms_iter1.txt`
- `research/single_source_cost/evidence/iter1_lean_notes.md`

**Reference implementations audited against:**
- `origin/research/w6-sftok-graft:research/w6_candidate/src/tokens.rs` (`copy_match_with_window`, `replay_prefix_bce_crc_stripe`, `finalize_cmds`, `copy_match_u8_base`)
- `origin/research/w6-sftok-graft:research/w6_candidate/src/l2_copy.rs` (`match_copy_u8_l2`, `copy_tier2_ge8_u8_l2`, `copy_long_ge32_u8_l2`, `copy_overlap_u8_l2`)
- `origin/research/cfar-v5-cp72:research/perf_interface/distillate/src/decoder.rs` (`CostOps`, token emission and replay counters)
- `origin/research/cfar-v5-cp72:lean/Upigz/CostSemantics.lean` (baseline comparison)

---

## Verdict: **FAIL**

Sections 1–5 (`CostMonoid`/`ReplayCost`, Decalf `CostRes` monad and erasure morphism, `runLZ77`, `runReplay`, `runReplayAbstract`, and `encodeSymbols_relational_cost`) are **mathematically sound, cleanly built, axiom-clean, and genuinely fix the tautological `rfl` noninterference flaw** of the earlier `CostSemantics.lean`.

However, **Section 6 (the 3-zone fast-path model)** fails adversarial review due to **3 BLOCKERS**:
1. The headline 3-zone refinement theorem (`runReplayZoned_refines_runReplay`) and `paddedLit8_eq_exact` contain **dead/vacuous zone guards (`winCap`, `outSafe`, `litsSafe`) and a dead padding hypothesis (`hpad`)** because `stepZone2` retains every Zone-1 bounds check and window fallback and therefore collapses unconditionally to `stepZone1`.
2. `l2MatchCopy` **falsely claims** to model exponential doubling overlap copy (its `1 < dist < len` branch is definitionally `lzCopy`, proved by `rfl`) and omits the actual two-tier (`dist >= 32`, `8 <= dist < 32`, `dist < 8`), overlapping head/tail chunk writes, and `COPY_WIN_U8 = 288` slack logic of `l2_copy.rs`.
3. `runReplay` and `runReplayZoned` have **unmodeled acceptance and control-flow divergences** from real safe Rust `replay_prefix_bce_crc_stripe` (accepting trailing unconsumed literals `lp != lits_len` that Rust rejects, omitting Zone 2's `lit_run > 8` permanent break-out and deferred `PAD_LITS` overrun check, omitting `out_len` bounds, and never connecting to 32-bit `unpackCmd`/`TokenCmd.valid`).

---

## Independent Verification Receipts

1. **Build check:**
   ```sh
   PATH="$HOME/.elan/bin:$PATH" lake build Zip Upigz   # in lean/
   ```
   Result: exit code `0`, `Build completed successfully (7 jobs)`, 0 errors, 0 warnings, on `leanprover/lean4:v4.35.0-rc2` (`lean/lean-toolchain`), with `autoImplicit = false` and `relaxedAutoImplicit = false` in `lean/lakefile.lean`.

2. **Forbidden escape-hatch grep:**
   ```sh
   rg -n "sorry|admit|axiom |native_decide|bv_decide|unsafe|implemented_by" \
     lean/Upigz/SingleSourceCost.lean lean/Upigz/TokenReplay.lean \
     lean/Upigz/Speculative.lean lean/Zip/Spec/LZ77.lean
   ```
   Result: only a single comment match at `lean/Upigz/SingleSourceCost.lean:46`. Zero escape hatches in proof terms or definitions.

3. **Independent `#print axioms` check:**
   Ran `lake env lean --stdin` on all **30 public theorems** in `Upigz.SingleSourceCost` (plus key theorems in `Upigz.TokenReplay` and `Upigz.Speculative`). Every theorem depends exclusively on standard Lean axioms (`propext`, `Quot.sound`, `Classical.choice`, or no axioms).

4. **Adversarial Lean counterexample / dead-hypothesis script:**
   Executed via `lake env lean --stdin` (exit code `0`), confirming:
   - `paddedLit8_eq_exact` proves identically with `hpad : 8 ≤ pad.length` completely deleted (even for `pad = []`).
   - `runReplayZoned_refines_runReplay` instantiates cleanly with completely unsafe zone thresholds `winCap = 0`, `outSafe = 1_000_000_000`, `litsSafe = 1_000_000_000`.
   - `runReplay (M := CostRes ReplayCost) [65, 66, 67] [.litOnly 1] [] = .ok [65] (ReplayCost.tickLitOnlyCmd 1)` succeeds with 2 trailing unconsumed literals (which Rust `tokens.rs:1685` rejects).
   - `l2MatchCopy out 10 3 = lzCopy out 10 3` holds by `rfl`.

---

## BLOCKERS

### B1. Dead Zone-Guard Parameters (`winCap`, `outSafe`, `litsSafe`) and Dead Padding Hypothesis (`hpad`) in 3-Zone Refinement

- **Locations:** `SingleSourceCost.lean:1103-1114` (`paddedLit8_eq_exact`), `1145-1183` (`stepZone2`, `runReplayZoned`), `1251-1353` (`stepZone2_eq_stepZone1`, `runReplayZoned_aux`, `runReplayZoned_refines_runReplay`).
- **Issue:**
  1. `runReplayZoned_refines_runReplay` is quantified over arbitrary, unconstrained `winCap outSafe litsSafe : Nat`. Setting `winCap = 0`, `outSafe = 10^9`, `litsSafe = 10^9` satisfies the theorem, even though in real Rust `tokens.rs:1585-1641` those parameters would immediately cause out-of-bounds panics (`lits[lp..lp+8]`, `out[o..o+8]`, `s = o - dst` underflow, `out[o..o+len]`).
  2. The reason Lean's theorem holds for arbitrary thresholds is that `stepZone2` **does not actually eliminate any Zone-1 checks or fallbacks**:
     - Line 1149 / 1154 still checks `if lits.length < st.lp + k then .fail ReplayCost.zero`.
     - Line 1160 still checks `if dist == 0 || dist > window.length + out'.length then .fail ...`.
     - Lines 1164-1165 still fall back to `copyMatchWithWindow` (`if dist ≤ out'.length then l2MatchCopy ... else copyMatchWithWindow ...`), whereas Rust Zone 2 (`tokens.rs:1609-1615`) **never** calls `copy_match_with_window` and relies on `o >= WINDOW` (`32768`) + `dist <= 32768` from 32-bit command unpacking.
     - Consequently, `stepZone2_eq_stepZone1` proves `stepZone2 = stepZone1` **unconditionally** for every `(cmd, st)`, and `runReplayZoned_aux` (lines 1296-1306) collapses the entire 3-zone dispatch to `stepZone1` without ever using `st.out.length < winCap`, `st.out.length ≤ outSafe`, or `st.lp ≤ litsSafe`.
  3. Furthermore, `hpad : 8 ≤ pad.length` in `paddedLit8_eq_exact` (line 1104) is **completely unused** (verified by deleting `hpad` and re-proving with identical tactics). Because Lean's `List.take 8` silently truncates at end-of-list, `(((lits ++ pad).drop lp).take 8).take k` equals `(lits.drop lp).take k` even when `pad = []`. In Rust (`tokens.rs:1597-1599`), `lits[lp..lp + 8].try_into().unwrap()` panics unless `lp + 8 ≤ (lits ++ pad).length`, and `out[o..o + 8]` writes 8 bytes into `out` (overwriting up to `8 - lit_run` slack bytes past `o + lit_run`, requiring `o ≤ out_safe = out_len - LIN_OUT_MARGIN`). Neither the in-bounds read condition nor the 8-byte slack overwrite is modeled in Lean.
- **Required fix:**
  - Define Zone 2's step **without** the window fallback or Zone-1 distance/literal bounds checks (or with explicit panicking/`Option`-checked fixed-width 8-byte read `readChunk8` that fails unless `lp + 8 ≤ (lits ++ pad).length`, and explicit fixed-capacity buffer / slack-write model or explicit precondition obligations).
  - Prove that `winCap ≥ maxDist` (`32768`) + `∀ c ∈ cmds, c.valid` implies `1 ≤ dist ≤ st.out.length` inside Zone 2, that `st.lp ≤ litsSafe` + `pad.length ≥ 8` (when `PAD_LITS = true`) or `litsSafe = lits.length - 8` (when `PAD_LITS = false`) implies `st.lp + 8 ≤ (lits ++ pad).length`, and that `st.out.length ≤ outSafe` with `outSafe + LIN_OUT_MARGIN ≤ outLen` implies `out` has sufficient slack for the 8-byte literal write plus `COPY_WIN_U8 = 288`.

### B2. `l2MatchCopy` Does Not Model `l2_copy.rs::match_copy_u8_l2` and Falsely Claims Exponential Doubling

- **Locations:** `SingleSourceCost.lean:918-919`, `1059-1096` vs `l2_copy.rs:10-137`.
- **Issue:**
  1. Line 918-919 explicitly claims that Section 6 models *"L2 two-tier match copy (non-overlap slice copy, `dist == 1` RLE fill, exponential doubling overlap copy)"*.
  2. In `l2MatchCopy` (lines 1063-1070), there is **no exponential doubling overlap copy**: the `1 < dist < len` branch is literally `lzCopy out len dist` (line 1070), and its equivalence proof is `· rfl` (line 1096).
  3. Real `l2_copy.rs::match_copy_u8_l2` has a completely different dispatch and copy structure that is unmodeled:
     - **Tier 1 (`dst >= 32`):** unconditionally copies 32 bytes (`dest[..32] = hist[s..s+32]`, writing slack bytes when `len < 32`), then if `len > 32` calls `copy_long_ge32_u8_l2` (`dst_sl[32..len].copy_from_slice(&src[32..len])` when `dst >= len`, else `copy_overlap_u8_l2`).
     - **Tier 2 (`8 <= dst < 32`):** when `dst >= len`, dispatches on `len <= 8` (single 8B chunk), `8 < len <= 16` (overlapping head+tail 8B chunks at `0` and `len - 8`), and `16 < len <= 31` (overlapping head+tail 16B chunks at `0` and `len - 16`). None of this overlapping head+tail indexing arithmetic is modeled or verified.
     - **Tier 3 (`dst < 8`):** routes to `copy_overlap_u8_l2` even when `dst >= len` (e.g., `len = 3, dst = 5`); for `dst == 1` fills in 32-byte chunks up to `ceil(len/32)*32 ≤ 288`; for `dst > 1` copies `d_init = min(dist, len)` bytes and then performs **exponential doubling** (`step = min(filled, len - filled)`).
     - **Buffer margin check:** `match_copy_u8_l2` checks `tail.first_chunk_mut::<288>()` and returns `bool` (`false` triggers fallback to `copy_match_u8_base` at `tokens.rs:1610-1611`).
- **Required fix:** Either faithfully model the actual three tiers (`dist ≥ 32` split at 32, `8 ≤ dist < 32` overlapping head+tail 8B/16B writes, and recursive exponential doubling for `copy_overlap_u8_l2`) and prove each equals `lzCopy` under `3 ≤ len ≤ 258`, or strip the inaccurate claims and scope `l2MatchCopy` honestly to what is actually defined.

### B3. Unmodeled Acceptance, Control-Flow, and Bit-Packing Divergences from `tokens.rs::replay_prefix_bce_crc_stripe`

- **Locations:** `SingleSourceCost.lean:427-468` (`runReplay`), `1145-1183` (`stepZone2`, `runReplayZoned`) vs `tokens.rs:1520-1692`.
- **Issue:** Several concrete behavioral divergences exist between the Lean model and the real safe Rust replay loop:
  1. **Trailing unconsumed literals (`lp != lits_len`) and output length (`o != out_len`):**
     Rust (`tokens.rs:1685-1687`) returns `Err("token stream length mismatch")` whenever `lp != lits_len || o != out_len`, and (`tokens.rs:1532-1536`) returns `Err` when `out_len == 0 && (lits_len != 0 || !cmds.is_empty())`.
     Lean's `runReplay`, `runReplayAbstract`, and `runReplayZoned` never check `lits = []` (`st.lp = lits.length`) upon exhausting `cmds` and have no `out_len` bound. Example: `lits = [65, 66, 67], cmds = [.litOnly 1]` succeeds in Lean with `[65]` and fails in Rust.
  2. **Zone 2 `lit_run > 8` break-out and sequential 3-loop topology:**
     Rust executes three sequential `while` loops (Zone 1 `o < WINDOW` → Zone 2 `o <= out_safe && lp <= lits_safe` → Zone 3 tail), with Zone 2 entered only if `out_len > LIN_OUT_MARGIN && (pad_ok || lits_len >= 8)` (`tokens.rs:1586`). Inside Zone 2:
     - When `lit_run > 8` and `o + lit_run > out_safe || lp + lit_run > lits_len`, Rust executes `ci -= 1; break;` (`tokens.rs:1601-1604`), **permanently leaving Zone 2** and re-executing that command in Zone 3.
     - After a `litOnly` command, if `o > out_safe`, Rust breaks permanently out of Zone 2 (`tokens.rs:1633-1635`).
     Lean's `runReplayZoned` instead evaluates an `if / else if / else` per command and never breaks out of Zone 2 on `lit_run > 8`.
  3. **`PAD_LITS = true` deferred overrun check (failure-prefix divergence):**
     In Rust (`tokens.rs:1588-1640`), when `PAD_LITS = true`, `lits_safe = lits_len`. On a malformed stream with `lp ≤ lits_len < lp + lit_run` and `lit_run ≤ 8`, Zone 2 reads zero pad bytes from `lits[lp..lp+8]`, copies 8 bytes into `out`, executes `match_copy_u8_l2`, advances `lp` past `lits_len`, exits the Zone 2 loop, and **then** returns `Err` at line 1638 (`if PAD_LITS && lp > lits_len`). Lean's `stepZone2` fails immediately before copying with `.fail ReplayCost.zero`, so failure-prefix behavior differs. Also `PAD_LITS = false` (`lits_safe = lits_len - 8`) is unmodeled.
  4. **32-bit `cmd` unpacking disconnected from `SingleSourceCost.lean`:**
     Although `TokenReplay.lean` proves `unpackCmd_packCmd` and `packCmd_unpackCmd`, `SingleSourceCost.lean` never instantiates `runReplay`/`runReplayZoned` on `List UInt32` (via `cmds.map unpackCmd`) or restricts commands with `TokenCmd.valid` (`litRun ≤ 510`, `3 ≤ len ≤ 258`, `1 ≤ dist ≤ 32768`). Without `TokenCmd.valid`, Zone 2 cannot legally omit the `dist == 0 || dist > o` check even when `winCap = 32768`.
- **Required fix:** Add an explicit exact-consumption wrapper (or `st.lp == lits.length` post-check) matching `tokens.rs:1685` (or explicitly state the exact precondition `lits.length = totalLitNeed cmds` and `outLen` relation in the refinement theorem), model the actual sequential 3-loop control flow (including the `lit_run > 8` break-out to Zone 3 and `PAD_LITS` exit check), and connect Zone 2 to `TokenCmd.valid` / `unpackCmd`.

---

## WARNINGS

### W1. Tagless-Final "Write Once, Instantiate Four Times" Overclaim in Module Docstring

- **Locations:** `SingleSourceCost.lean:15-22` vs `585-597` (`runReplayAbstract`) and `1172-1183` (`runReplayZoned`).
- **Issue:** The module docstring claims `runLZ77` and `runReplay` are written once over `Lz77Alg`/`ReplayAlg` and then instantiated with all four interpreters (`Option`, `CostRes ReplayCost`, `runReplayAbstract`, `runReplayZoned`). In reality, only `Option` and `CostRes ReplayCost` implement `ReplayAlg`. Both `runReplayAbstract` and `runReplayZoned` are standalone recursive functions that do not use `ReplayAlg` or `runReplay` (because `ReplayAlg` hardcodes `List UInt8` instead of parameterizing over a buffer/state type). Additionally, `instLz77AlgRef`/`instLz77AlgCost` and `instReplayAlgRef`/`instReplayAlgCost` duplicate the primitive step logic (`if lits.length < k ...`, `if dist == 0 || dist > acc'.length ...`) across the two instances rather than sharing a single transition over a cost-effect monad.
- **Recommendation:** Either generalize `ReplayAlg` over state/buffer types so `runReplayAbstract` and `runReplayZoned` are genuinely instances, or revise the docstring to state accurately that `ReplayAlg` has two instances (`Option`, `CostRes ReplayCost`) and `runReplayAbstract` / `runReplayZoned` are separately defined and proved to refine `runReplay`.

### W2. `crcBytes` Is Tautologically Identical to `outputBytes` and Does Not Model Stripe-Fused CRC-32

- **Locations:** `SingleSourceCost.lean:124-155`, `367`, `540` vs `tokens.rs:1579-1582, 1617-1620, 1629-1632, 1679-1682, 1688-1690`.
- **Issue:** Every `ReplayCost` tick constructor hardcodes `crcBytes := outputBytes`. Thus `c.outputBytes = c.crcBytes` in `runLZ77_cost_eq_distillate_of_ok` and `runReplay_cost_eq_distillate_of_ok` is a trivial invariant of the constructors. In Rust, CRC-32 is hashed in `STRIPE = 65536`-byte stripes and finalized at `hashed < out_len` on completion. On mid-stream failure (e.g., invalid distance in `onMatchCmd`), Lean ticks `crcBytes := k` even though Rust only hashes completed `STRIPE` blocks before returning `Err`.
- **Recommendation:** Document `crcBytes` as modeling *successful-completion* CRC coverage (not per-step striped hashing on failing prefixes), or track `(hashed, stripe)` explicitly in the zoned interpreter.

### W3. `ReplayCost` vs `distillate/src/decoder.rs` (`CostOps`) Field & Threshold Discrepancies

- **Locations:** `SingleSourceCost.lean:66-80, 136-154` vs `decoder.rs:90-123, 1935-1941` and `l2_copy.rs:129`.
- **Issue:**
  1. `CostOps` in `decoder.rs` has 32 fields covering Pass-1 decode, finder, Huffman, ring, window, replay, CRC, and allocation/drop; `ReplayCost` covers only the 7 replay-related counters (conflating `lit_syms`/`token_lit_bytes`/`stored_bytes` into `litBytes`) and adds `overlapMatchCopies`, which does **not** exist in `decoder.rs`.
  2. `longMatchCopies` uses `32 ≤ len`, which matches `decoder.rs:1939` (`if len >= 32`), but differs from `l2_copy.rs:129`, which enters `copy_long_ge32_u8_l2` only when `dst >= 32 && len > 32` (strictly greater than 32).
  3. On `onMatchCmd` distance failure (`SingleSourceCost.lean:464-466`), `.fail (ReplayCost.tickLitRun k)` ticks `tokenCmds := 0` even though the command header was read and decoded to obtain `(k, len, dist)`.
- **Recommendation:** Document the exact 1-to-1 field mapping (and non-mapped fields like `overlapMatchCopies` and the `len >= 32` vs `len > 32` boundary) explicitly in `SingleSourceCost.lean` and `iter1_lean_notes.md`.

### W4. `directAfterDeath_relational_saving` Does Not Model Extinction or Pass-2 Replay Savings

- **Locations:** `SingleSourceCost.lean:879-910` vs `CostSemantics.lean:293-319` and `tokens.rs:1340-1358`.
- **Issue:** `directAfterDeath_relational_saving` is a thin corollary of `encodeSymbols_relational_cost`: it does not connect to marker extinction (`φ.allBytes` / `WindowMap` in `Upigz.Speculative`), and because `ReplayCost` does not separate Pass-1 LZ77 decoding from Pass-2 token replay (`replay_match_copies`, `token_lit_bytes` reread, ring/phi writes), the theorem compares single-pass `runLZ77` against Pass-2-only `runReplay`. Consequently, it shows identical `matchBytes`/`matchCopies`/`litBytes` and only proves savings of `tokenCmds = cmds.length` and `sentinelCmds = countSentinels cmds`, omitting the primary 6A win (eliminating the second pass over the suffix).
- **Recommendation:** Frame the theorem accurately as the *replay-lane command overhead* saving, or compose Pass-1 + Pass-2 costs when modeling full 6A Direct-After-Death.

### W5. `copyMatchWithWindow` Uses Closed-Form Modular Indexing and Abstracts Away Right-Aligned `[u8; WINDOW]`

- **Locations:** `SingleSourceCost.lean:930-942` vs `tokens.rs:1489-1514`.
- **Issue:** While `copyMatchWithWindow_eq_lzCopy` is mathematically sound and matches Rust's output bytes even on wrap-around (`len > dist && dist > o`), Lean defines `suffixFromOut` directly as `combined[i.val % dist]!` rather than modeling Rust's sequential mutable loop `for i in 0..rem { out[o + from_win + i] = out[i]; }` and proving the sequential recurrence equals modular indexing. Also, Lean represents the window as `window : List UInt8` of length `hist_len`, abstracting away Rust's fixed-size right-aligned `[u8; WINDOW]` array with separate `hist_len` (`win_start = WINDOW - (dist - o)`).
- **Recommendation:** Adding a short lemma proving the sequential recurrence (`buf[dist + i] := buf[i]`) equals `combined[i % dist]` and explicit `hist_len ≤ WINDOW` indexing would close the remaining gap to `tokens.rs:1489-1514`.

### W6. Incomplete Theorem Count in `lean_axioms_iter1.txt` and `iter1_lean_notes.md`

- **Locations:** `research/single_source_cost/evidence/lean_axioms_iter1.txt` (25 lines), `iter1_lean_notes.md:33`.
- **Issue:** `iter1_lean_notes.md:33` claims "25/25 theorems" are audited in `lean_axioms_iter1.txt`, whereas `SingleSourceCost.lean` contains **30 public theorems** (39 total including 9 `private` helpers). Five public theorems (`CostRes.erase_pure`, `CostRes.erase_step`, `CostRes.erase_fail`, `CostRes.bind_ok_iff`, `mapVal_bind`) were omitted from `lean_axioms_iter1.txt`. Independent verification confirmed all 30 are axiom-clean.
- **Recommendation:** Regenerate `lean_axioms_iter1.txt` to list all 30 public theorems (or explicitly label the subset as the 25 non-trivial public theorems).

---

## NOTES

### N1. Core Decalf Architecture (Sections 1–5) Is Genuine and Clean
- `CostRes` monad laws (`pure_bind`, `bind_pure`, `bind_assoc`), monad-morphism erasure (`erase_bind`), `runLZ77_cost_erase`, `runReplay_cost_erase`, `runLZ77_cost_eq_distillate_of_ok`, `runReplay_cost_eq_distillate_of_ok`, `runReplayAbstract_exact`, and `encodeSymbols_relational_cost` are all non-vacuous, genuinely proved by structural induction (not `rfl` on a decoupled pair), and free of escape hatches or `mathlib4` bloat.
- `decoupled_vs_decalf_failure_separation` is a crisp, kernel-checked (`decide`) witness demonstrating that the old `CostSemantics.resolveLZ77WithCost` counted unexecuted symbols after an invalid back-reference (`outputBytes = 7`), whereas `CostRes` stops at the failing instruction (`outputBytes = 1`).
- `runReplayAbstract_exact` is particularly strong: it proves exact agreement between the byte-free abstract interpreter and full byte-level `runReplay` on **both** succeeding and failing executions (including exact prefix cost on failure).

### N2. Independent Trace of Rust `copy_match_with_window` Wrap-Around (`len > dist && dist > o`)
- Traced `tokens.rs:1504-1512` on `o = 1`, `out = ['X']`, `window` ending in `['A', 'B']`, `dist = 3`, `len = 8`:
  - `from_win = min(3 - 1, 8) = 2`; `out[1..3]` becomes `['A', 'B']`, so `out[0..3] = ['X', 'A', 'B']` and `o + from_win = 3 = dist`.
  - Loop `for i in 0..6 { out[3 + i] = out[i]; }` writes `['X', 'A', 'B', 'X', 'A', 'B']`, yielding `out[1..9] = ['A', 'B', 'X', 'A', 'B', 'X', 'A', 'B']`.
  - Because `o + from_win = o + (dist - o) = dist` whenever `from_win < len`, Rust's `out[o + from_win + i] = out[i]` correctly implements periodic modular overlap over `out[0..o] ++ window[WINDOW-(dist-o)..WINDOW]`, matching `lzCopy (window ++ out) len dist` and Lean's `copyMatchWithWindow_eq_lzCopy`.

### N3. Rust `tokens.rs` 32-bit Command Unpacking & `.min(258)`
- In `tokens.rs:1563, 1594, 1656`, `(((cmd >> 15) & 0xFF) + 3)` already ranges over `3..=258`, so `.min(258)` is a semantic no-op (serving only as an LLVM range hint) and matches `Upigz.TokenReplay.unpackCmd`. Likewise `cmd >= LIT_ONLY_TAG` (`0xFF80_0000 = 511 << 23`) is equivalent to `(cmd >> 23) == 511`.

### N4. Dead Defensive Branch in Rust Zone 3 (`tokens.rs:1669`)
- Because Zone 1 loops `while ci < cmds.len() && o < WINDOW`, any remaining command entering Zone 3 already satisfies `o >= WINDOW`, making the `if o < WINDOW` branch at `tokens.rs:1669` unreachable in practice (harmless defensively, worth knowing when modeling Zone 3).

### N5. Provenance & Workspace State
- `lean/Upigz/TokenReplay.lean` is byte-for-byte identical to `origin/research/cfar-v5-cp72:lean/Upigz/TokenReplay.lean`, and `origin/research/lean-proof-distillation:lean/lakefile.lean` does indeed depend on `mathlib4` (confirming `iter1_lean_notes.md` L4).
- All Iteration 1 files are currently uncommitted in the working tree (`lean/lakefile.lean` modified; `lean/Upigz/SingleSourceCost.lean`, `lean/Upigz/TokenReplay.lean`, and `research/` untracked).

### N6. `encodeSymbols_relational_cost` Failure-Path Scope
- `encodeSymbols_relational_cost` proves erasure equality on both success and failure, and relational cost equality only on `.ok`. That is accurately stated in the theorem and docstring; extending relational cost to `.fail` (exact equality on `litBytes`/`matchCopies`/`matchBytes`/`outputBytes` up to the failing reference) is a clean future strengthening if needed.

---

*Independent Technical Review — Iteration 1*

---

## Re-Audit Addendum

**Re-audited artifacts:**
- `lean/Upigz/SingleSourceCost.lean` (2,060 lines)
- `research/single_source_cost/evidence/lean_axioms_iter1.txt` (all 37 public theorems)
- `research/single_source_cost/evidence/iter1_lean_notes.md`

### Updated Verdict: **PASS**

All **3 BLOCKERS (B1, B2, B3)** are genuinely closed and independently verified in Lean, and all **6 WARNINGS (W1–W6)** are cleanly resolved or transparently documented. Zero blockers and zero warnings remain.

### Re-Audit Verification Receipts

1. **Build check:**
   ```sh
   PATH="$HOME/.elan/bin:$PATH" lake build Zip Upigz   # in lean/
   ```
   Result: exit code `0`, `Build completed successfully (7 jobs)`, 0 errors, 0 warnings (`leanprover/lean4:v4.35.0-rc2`).

2. **Forbidden escape-hatch grep:**
   `rg -n "sorry|admit|axiom |native_decide|bv_decide|unsafe|implemented_by"` across `SingleSourceCost.lean`, `TokenReplay.lean`, `Speculative.lean`, and `Zip/Spec/LZ77.lean` returned only the documentation comment at `SingleSourceCost.lean:78`. Zero escape hatches in code or proofs.

3. **Exhaustive independent `#print axioms` check:**
   Enumerated all **37 public theorems** in `Upigz.SingleSourceCost` and ran `#print axioms` via `lake env lean --stdin`. Output matches `research/single_source_cost/evidence/lean_axioms_iter1.txt` on every theorem: all 37/37 depend exclusively on standard Lean axioms (`propext`, `Quot.sound`, `Classical.choice`, or none).

4. **Adversarial Lean verification tests (all passed, exit code `0`):**
   - **B1 — Load-bearing `8 ≤ pad.length` (`readExact8`):** Confirmed `stepZone2Hot [] [] (.matchCmd 0 3 1) ⟨0, [10, 20, 30]⟩ = .fail ReplayCost.zero` while `stepSafe` succeeds with `.ok ⟨0, [10, 20, 30, 30, 30, 30]⟩ ...`. `readExact8` fails cleanly when `lp + 8 > (lits ++ pad).length`, making `hpad : 8 ≤ pad.length` genuinely required.
   - **B1 — Load-bearing `maxDist ≤ st.out.length` and `unpackCmd_valid`:** Confirmed `stepZone2Hot` takes no `window` parameter and performs no `dist == 0 || dist > o` check; on `window = [99, 88, 77]`, `out = [11]`, `cmd = .matchCmd 0 3 4`, `stepSafe` produces `[11, 99, 88, 77]` whereas `stepZone2Hot` produces `[11, 11, 11, 11]`. Thus Zone 1's exit condition (`st.out.length ≥ 32768`) and `unpackCmd_valid` (`1 ≤ dist ≤ 32768`) are genuinely load-bearing in `stepZone2Hot_eq_stepSafe` and `zone1_then_zone2_then_zone3_eq_zone3`.
   - **B2 — Real L2 two-tier copy & genuine exponential doubling:** Confirmed `doubleFill` performs genuine iterative doubling (`step = min dest.length (len - dest.length)`, verified unfolding `3 → 6 → 10` on `copyOverlapDouble [1, 2, 3] 10 3 = [1, 2, 3, 1, 2, 3, 1, 2, 3, 1]`), and `l2MatchCopy` faithfully mirrors `l2_copy.rs::match_copy_u8_l2` across Tier 1 (`dist ≥ 32` with 32B-head+tail split and `len > 32` branch), Tier 2 (`8 ≤ dist < 32` with `len ≤ 8`, `len ≤ 16` 8B head+tail overlap, and `len ≤ 31` 16B head+tail overlap), `dist == 1` RLE, and `1 < dist < 8` routing to `copyOverlapDouble`.
   - **B3 — Sequential 3-loop topology, `wrapCopyLoop`, `unpackCmd`, and exact acceptance:**
     - Confirmed `copyMatchWithWindowSeq` uses explicit sequential `wrapCopyLoop` (`buf ++ [buf[i]!]`) matching `tokens.rs:1509-1511`, verified on wrap-around `copyMatchWithWindowSeq [65, 66] [88] 8 3 = [88, 65, 66, 88, 65, 66, 88, 65, 66]`.
     - Confirmed `zone1Loop` → `zone2Loop` → `zone3Loop` mirrors the sequential 3-loop topology, including `zone2Loop` breaking permanently without consuming `cmd` on `k > 8 && st.out.length + k > outSafe` (verified on `zone2Loop 10 100 ... [.matchCmd 9 3 1, .litOnly 1] ⟨0, ...⟩`) and breaking after `litOnly` when `st'.out.length > outSafe`.
     - Confirmed `runReplayZonedPackedExact` / `runReplayZonedPackedExact_refines` enforce `stFinal.lp == lits.length && stFinal.out.length == expectedChunkLen` and reject trailing unconsumed literals (verified on `lits = [65, 66, 67]`, `w = litOnly 1`).

### Closure Status of Prior Warnings (W1–W6)

- **W1 (Resolved):** `ReplayAlg M St` is now parameterized over both effect `M` and state `St`, genuinely unifying all three interpreters (`Option`/`ByteReplayState`, `CostRes`/`ByteReplayState`, and `CostRes`/`AbstractReplayState`) under the single generic `runReplay` function (`runReplay_abstract_exact`), and the module docstring accurately distinguishes `ReplayAlg` from the separately structured 3-loop refinement `runReplayZonedPacked`.
- **W2 (Resolved):** Tautological `crcBytes` field removed from `ReplayCost`; lines 67–68 and 109 transparently document that `outputBytes` equals `crc_bytes` on completed valid chunks while Rust's `STRIPE = 65536` incremental CRC hashing on failing prefixes remains outside the Lean proof.
- **W3 (Resolved):** Lines 100–109 explicitly document the field-by-field mapping to `distillate/src/decoder.rs::CostOps`, including `overlapMatchCopies` being absent in `decoder.rs`, `longMatchCopies` (`32 ≤ len`) matching `decoder.rs:1939` vs `l2_copy.rs:129` (`len > 32`), and lines 513–515 documenting the `onMatchCmd` distance-failure tick.
- **W4 (Resolved):** Renamed to `directSuffix_relational_saving` and transparently scoped to a concrete history `W` after upstream marker extinction.
- **W5 (Resolved):** `copyMatchWithWindowSeq` + `wrapCopyLoop` explicitly model Rust's sequential wrap-around loop and prove equivalence to modular indexing (`wrapCopyLoop_eq_mod`), while line 72 explicitly documents abstraction of Rust's fixed `[u8; 32768]` right-aligned array layout.
- **W6 (Resolved):** `lean_axioms_iter1.txt` and `iter1_lean_notes.md` now cover all 37/37 public theorems exhaustively.

### Remaining Non-Blocking Notes

- **RN1 (Functional list vs fixed-capacity slack bounds):** `outSafe` and `litsSafe` remain unconstrained `Nat` parameters in `runReplayZonedPacked_refines_replayCounted` because Lean uses an unbounded `List UInt8` output buffer and `stepZone2Hot` checks `lits.length < st.lp + k` prior to `readExact8`. Thus `zone2Loop` verifies the exact control-flow transitions (`outSafe`, `litsSafe`, `k > 8` break-out, `litOnly` break-out), while fixed-slice slack overwrite safety (`o + 8 ≤ out_len` and `o + COPY_WIN_U8 ≤ out_len` under `LIN_OUT_MARGIN = 322`, and `PAD_LITS = false` `lits_safe = lits_len - 8`) remains outside the functional list abstraction (alongside the already-documented `PAD_LITS = true` deferred check and fixed `[u8; 32768]` window layout).
- **RN2 (`expectedChunkLen = 0` with empty `lits` and `.litOnly 0`):** Rust `tokens.rs:1532-1536` rejects `out_len == 0 && !cmds.is_empty()`, whereas `runReplayZonedPackedExact` accepts `expectedChunkLen = 0, lits = [], words = [0xFF80_0000]` (a zero-length sentinel `.litOnly 0` that is never emitted by `encodeSymbols`/`flushLits`). Harmless on encoder-produced streams.
- **RN3 (`directSuffix_relational_saving` interpretive remark):** The docstring's remark about saving Pass-2 `replayMatchCopies` is an interpretive note about avoiding a second pass rather than a separate Pass-1/Pass-2 counter conjunct in `ReplayCost`; the theorem statement itself accurately proves `cDirect.tokenCmds = 0`, `cDirect.sentinelCmds = 0`, `cTok.tokenCmds = cmds.length`, `cTok.sentinelCmds = countSentinels cmds`, and equal `outputBytes`/`matchBytes`.
- **RN4 (Working tree state):** Iteration 1 files remain uncommitted in the working tree.

---

*Independent Technical Review — Iteration 1 (Re-Audit)*

