# Independent Adversarial Non-Vacuity Review — Compositional Parallel Closure

**Verdict:** `PASS`
**Branch / Audited Commit:** `research/lean-proof-distillation` @ `b2e52fdf92d2f4f3243474b3bb5f5e12586a4975`
**Base Commit:** `2ea22c7409a11d2beba384b589d9e7afed464957`
**Date:** 2026-12-27

A fresh, strictly read-only independent reviewer audited the diff `2ea22c74..b2e52fdf`, all five new Lean modules (`BoundaryDiscovery`, `MultiMemberPlan`, `CheckpointEncoder`, `RingReplay`, `ParallelSchedule`), `EndToEnd` compositional integration (including direct `extractChunkWindowMap4K?` wiring into `replayTypedBlocks6AAux`), `ALGORITHM-ASSUMPTIONS-AUDIT.md`, `research/semantics_check/src/compositional.rs`, `research/lean_distillation/rfc_diff_vectors.{py,json}`, and all `compositional_*` receipts.

---

## 1. Independent Verification Results

| Check | Result |
|---|---|
| Clean first-party Lean rebuild (`rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip* && lake --dir lean build Zip Upigz`) | `Build completed successfully (553 jobs).`, `0` errors, `0` warnings (`WALL_MS=66255` in `compositional_timings.txt`) |
| `audit.py --repo-root .` vs `compositional_census.json` | Byte-for-byte identical: `17` modules, `19,468` total / `16,647` code lines, `517` public / `236` private / `753` total source theorems, `328` def-like, `5` Mathlib imports, `flags: {}` |
| `AuditEnv.lean` vs `compositional_axioms.txt` and `compositional_signatures.json` | Byte-for-byte identical: `theorems=556`, `def_ind_like=486`, `bad_axioms=0` |
| Signature preservation (`rfc_complete` @ `2ea22c74` → `compositional` @ `b2e52fdf`) | `old_total=799`, `new_total=1042`, `exact_match=799`, `missing=0`, `kind_mismatch=0`, `type_changed=0`, `added=243`; `old_theorems=428`, `new_theorems=556`, `retained_axiom_deltas=0` |
| Per-module empirical heartbeat ceilings (`compositional_timings.txt`) | All 17 `Upigz` modules `<= 50000` (13 `<= 5000`, 2 `<= 10000`, 2 `<= 50000`: `BitDecoder`, `BoundaryDiscovery`), well below the `200000` guideline |
| Rust `research/semantics_check` (`cargo test --release`, `cargo run --release`) | `5 passed; 0 failed` (lib) + `20 passed; 0 failed` (bin) = `25 passed, 0 failed`, `0` warnings; `ALL CHECKS PASSED` across base, `strengthened`, `dynamic_rfc`, and `compositional` |
| Python ↔ Lean `#eval` differential suite (`rfc_diff_vectors.py`) | Byte-equivalent JSON excluding `lean_eval_seconds` (`35.157s` vs `34.021s`): `72` vectors (`56` base + `16` large/compositional), `44/44` valid (`0` mismatches), `28/28` adversarial rejected, `432/432` speculative dispatch, `64/64` compositional dispatch, `16/16` planned, ring W3 `14/14` & W5HT `14/14`, `ckpt4K` `14/14` (max gap `3272 ≤ 4354`), `ckptWin` `2/2`, `ckptTail` `1/1`, probes `2/2`, `heavyAdv` `6/6`, counterexamples `6/6`, `5` documented strictness deltas |
| Scope & vendored `Zip.Spec.LZ77` integrity | `14` files modified/added strictly within `lean/Upigz/`, `lean/lakefile.lean`, `research/lean_distillation/`, `research/semantics_check/`; zero edits to `src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`, `research/qualification/`, `research/cost_model/`, `lean/Upigz/CostSemantics.lean`, or `lean/Zip/Spec/LZ77.lean`. `Zip/Spec/LZ77.lean` SHA-256 unchanged: `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` |
| Forbidden Lean tokens & hygiene scan | `0` code hits across `lean/Upigz/*.lean` and `lean/Zip/Spec/LZ77.lean` for `sorry`, `admit`, `native_decide`, `bv_decide`, `unsafe`, `partial`, `opaque`, `set_option maxHeartbeats`, `Lean.ofReduceBool`, `Lean.trustCompiler`, or custom `axiom`; `0` hygiene / absolute-path hits across changed files, `compositional_*` receipts, and commit messages |
| `ALGORITHM-ASSUMPTIONS-AUDIT.md` module table | All 17 rows match `compositional_census.json` line and public theorem counts (`0` mismatches) |

---

## 2. Deep Non-Vacuity & Honesty Findings

1. **Actual ring replay output (`RingReplay`, `EndToEnd`) — PASS:**
   - `RingReplay.runRingItemsEmit` (`RingReplay.lean:204-218`) and `RingReplay.replayTokensOnRing` (`:242-261`) genuinely emit output bytes from ring steps.
   - `EndToEnd.replayChunkTokenRing` (`EndToEnd.lean:859-873`) genuinely returns ring-emitted `seg` and folds `crc32 seg` / `seg.length` (no silent bypass). Its legacy fallback to unbounded `replayTokens` when `¬ distsWithinB window c` is explicitly documented.
   - `EndToEnd.replayTypedBlocks6AAux` (`:2249-2275`), `replayTypedBlocksSplit2T` (`:2435-2451`), `replayTypedBlocksWithMode` (`:2523-2533`), and `decodeMemberCompositional` (`:2569-2586`) carry only bounded `(ring, crc, sz)` from `[]` (no unbounded `acc`, no `replayTokens` fallback) across all 6 dispatch paths.
2. **Direct `CheckpointEncoder` / `traceBackChecked` wiring (`CheckpointEncoder`, `EndToEnd`) — PASS:**
   - `EndToEnd.extractChunkWindowMap4K?` (`:783-785`) directly executes `CheckpointEncoder.encodeCheckpoints4K` → `extractWindowViaCheckpoints` → `traceBackCheckedWithCheckpoints` → `BackwardPhi.traceBackChecked`.
   - Wired directly into `EndToEnd.replayTypedBlocks6AAux` (`:2258`), proved in `decodeMemberCompositional_checkpoint_and_windowMap` (`:2826-2896`) and `compositional_parallel_closure` (`:2705-2792`), and kernel-executed on both marker-retaining (`isAllBytesB = false`) and marker-extinct (`isAllBytesB = true`) cases in `checkpoint_window_extract_kernel` (`:2902-2910`).
3. **Speculative boundary discovery & counterexamples (`BoundaryDiscovery`) — PASS:**
   - `prefilterDynamicBits`, `probeStoredBlock`, `runWithBoundedRetryAux`, suffix independence (`decodeDeflateBlockStep_suffix_only`, `decodeUntilStop_suffix_only`), and `genuine_start_exact_cursor` are sound and non-vacuous.
   - All 3 counterexamples are genuine witnesses: `prefilter_not_complete_counterexample`, `prefilter_false_positive_counterexample` (bit offset `40`), and `retry_cap_exhaustion_counterexample` (arbitrary `maxRetries : Nat`). No false completeness or FP-density claims appear.
4. **Multi-member fake-header immunity (`MultiMemberPlan`) — PASS (prose caveat noted below):**
   - `probeHeaderCandidate`, `reconcileChunkPlan`, `embeddedFakeHeaderMember_triggers_probe` (`probe(15) = some 25`), and `fake_embedded_header_cannot_commit` are sound.
   - `embedded_fake_header_dyn_stored_probe` in `rfc_diff_vectors.json` places a valid fake header at byte `140` inside `scanStart = 18 ≤ 140 < 203` and is genuinely scanned and reconciled.
5. **Parallel scheduling & deadlock freedom (`ParallelSchedule`) — PASS:**
   - Credit reservation (`st.dispatched - st.nextWrite < cfg.cap`) and `1 ≤ cfg.cap` are genuinely load-bearing in `pipe_deadlock_free`.
   - `naive_pool_deadlock_counterexample` genuinely reaches stuck non-terminal `⟨0, [1]⟩` in 1 step at `poolCap = 1, numChunks = 2`.
   - Fair scheduling, SC interleaving, and non-refinement of Rust weak-memory / `Mutex`/`Condvar` / `std::thread::scope` / OS starvation are explicitly stated. `split2T_pipelined_eq_barrier` and `split2T_matches_pipe_terminal` are exact.
6. **RFC validity vs project rejection policy & Layer 1–4 separation — PASS.**

---

## 3. Blocking Findings

None.

---

## 4. Non-Blocking Caveats & Observations

1. **Fake-header scan window note (`MultiMemberPlan.lean:917-918` docstring; fixed in `ALGORITHM-ASSUMPTIONS-AUDIT.md:167`):** `buildMemberChunkPlan` starts scanning at `scanStart = max (bodyByte + 8) skipCandUpto`, which for `hdrEnd = 10` is `18 > 15`. Therefore, in `embedded_fake_header_reconciled_vector`, byte `15` is **skipped** by the scanner rather than encountered and rejected (`findNextHeaderCandidate bs 18 65 = some 48`, whereas `findNextHeaderCandidate bs 11 65 = some 15`; `compositional.rs:971` likewise starts scanning at `18`). The theorem statement itself is true and kernel-checked, and `embedded_fake_header_dyn_stored_probe` (`fake_hdr_offset = 140`, `scanStart = 18 ≤ 140 < 203`) exercises in-window scanning and reconciliation. `MultiMemberPlan.lean:917-918`'s prose docstring is left untouched here to avoid altering Lean sources after the audited build.
2. **Stale docstring in `EndToEnd.lean:61-63`:** Item 3 of the module header still states that bounded queues (`cap = t + 2`) and `Pipelined` vs `Barrier` interleavings are not modeled, predating `ParallelSchedule.lean`.
3. **`EndToEnd.replayTypedBlocksSplit2T` (`:2441-2451`):** Discards `crcP, szP, crcA, szA` returned by `replayChunkOnBoundedRing` and recomputes them via `ParallelSchedule.runSplit2TPipelined` on `(pOut, aOut, bOut)`; does not invoke `extractChunkWindowMap4K?` / `directSuffixDecode` (unlike legacy `replayChunksSplitDirect2T`).
4. **`EndToEnd.replayTypedBlocksWithMode` (`:2526-2527`):** Routes `.direct1T` and `.fallbackDirect` through `RingReplay.replayBlocksOnBoundedRing w3RewindAt` (equivalent to `resolveLZ77`, though distinct from legacy `replayChunksWithMode`).
5. **`EndToEnd.compositional_vectors_kernel` (`:2800-2818`):** Uses payloads `< 32 KiB`, so the `window ≤ ring'.length` checkpoint/6A switch inside `replayTypedBlocks6AAux` is not triggered there; that code path is directly kernel-checked by `checkpoint_window_extract_kernel` (`:2902-2910`).
6. **Legacy vs compositional coexistence:** `BoundaryDiscovery.prefilterDynamicBits` / `probeStoredBlock` are standalone probes while `EndToEnd.lean` retains `prefilterDynamicBlock` (`:153-158`) and legacy `decodeMemberSpeculative` (`:1263-1279`, using unbounded `acc`, `replayTokens` fallback when `¬ distsWithinB`, `extractChunkWindowMap?`, and total `traceBack`). All preserved for exact backward compatibility with `2ea22c74`.
7. **`MultiMemberPlan.fake_embedded_header_cannot_commit` (`:871`):** Leaves `_hfake` unused because `selfDelimiting` proves the stronger unconditional non-early-commit statement.
8. **`ALGORITHM-ASSUMPTIONS-AUDIT.md:111`:** Aligned from `36.34s` to `34.02s` alongside this review to match the regenerated `rfc_diff_vectors.json` receipt.
