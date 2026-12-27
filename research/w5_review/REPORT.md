# Wave 5 Independent Adversarial, Mathematical & Lean 4.35.0-rc2 Closure Review

- **Exact audited head (`REV_SHA`):** `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`research/w5-integration-candidate`, CP4)
- **Prior audited head:** `d663ffbc0752a5bd0ddba37898b628707b6fa091` (original F1–F9 findings)
- **Review branch:** `research/w5-adversarial-review`
- **Owned crate:** `research/w5_review/` (`#![forbid(unsafe_code)]`, `0 unsafe`, read-only deps on `upigz_w5_candidate` and `upigz_integration_candidate`)
- **Lean toolchain:** **`leanprover/lean4:v4.35.0-rc2`** (`Lake 5.0.0-src+11acb17`) — **fully compiled & axiom-audited**
- **Build config:** `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `[profile.release]` `codegen-units = 1`, `debug = "line-tables-only"`, `lto = "fat"`

## Executive Verdict

**PASS — ALL 9 FINDINGS (F1–F9) CLOSED ON EXACT HEAD `cc8d264347bedfdbda8453a08cd823c16d9fecdf`.**

- **Rust tests (debug AND release):** `10 passed; 0 failed` in both modes (`data/review_exact_head.txt`), including **39,884** executable Lean semantic-twin checks, **1,031** malformed/multi-member parity checks, **545/545** adversarial suite checks, explicit F2/F3/F5/F8/F9 closure assertions, and `6/6` `$UPIGZ_CORPORA` smoke checks (including W3 `source.tar.gz` and `binary.tar.gz`).
- **Lean 4.35.0-rc2 verification:** `lake build Zip Upigz` succeeded cleanly with **0 errors, 0 warnings** (`11 jobs`, `data/lean_build.txt`). All **23/23** theorems in `Upigz.Wave5Composition` depend strictly on standard axioms `[propext, Classical.choice, Quot.sound]` (`data/lean_axioms.txt`), with zero `sorry`, zero `admit`, zero `native_decide`, and zero custom `axiom` declarations.
- **Note on `F9` (`fresh` high-thread):** `decode_fresh_w5` removed the upfront `data_len * 3` allocation and worker-slot blowup (dropping `cg_wd-16` from `+11.1% Ir / +41.6% DLmw` down to `-1.92% Ir / +1.12% DLmw`), but still regressed `DLmw` on `cg_heldout-docs-8` (`+5.49%`), `cg_heldout-elf-l9-8` (`+4.84%`), and W3 `source.tar.gz` (`+14.66%`). Per the frozen closure gate, `decode_fresh_w5_candidate` cleanly **retains W3 `m3a_lin_composed` (guarded by `repaired_gzip` header bounds)** for `SelectedPath::HighThread` while keeping `Arm::W5HighThread` only as an explicit ablation arm.

## F1–F9 Exact-Head Closure Table (`cc8d264347bedfdbda8453a08cd823c16d9fecdf`)

| ID | Original Severity | Status | Evidence on `cc8d264347bedfdbda8453a08cd823c16d9fecdf` |
|---|---|---|---|
| **F1** | CRITICAL | **CLOSED** | Missing `if pos > in_end { break ...; }` guards added before trailing `refill!()` across `highthread/tokens.rs`, `lowthread/tokens_6a.rs`, and `lowthread/tokens_only.rs` (e.g. `tokens_only.rs:466,714`); `F1_DOUBLE_REFILL_PROBE panics=0 errs=252`. |
| **F2** | HIGH | **CLOSED** | `decode_fresh_padded_with_stats` checks `body_end <= body0` and `direct_1t::body_u8` guards `safe_in < 32`. Verified in **both debug and release** (`CLOSURE_CHECKS_OK f2_panics=0` on `>= 1 MiB` valid `FNAME` header with truncated body). |
| **F3** | HIGH | **CLOSED** | `ChunkPlan.{provisional_body_end, bounded_by_candidate, next_header_candidate}` + monotonic `find_chunks_repaired_after` wired into `decode_stream_pipelined_w5` (mutex-releasing `PipeItem::ExtendPlan`), `decode_stream_barrier_w5`, and `decode_fresh_w5`. Verified `f3_chunks=7/7/7` (`>= 4` required) at `t=4` with embedded valid `1f 8b 08` + stored blocks; real multi-member boundaries stop cleanly at real member headers. |
| **F4** | MEDIUM | **CLOSED** | `repaired_finder.rs` adds bounded 16-symbol RFC 1951 §3.2.6 `fixed_huff_prefix_ok` check for `btype == 1` plus SWAR byte check and `min_chain = 2` stored-chain validation. |
| **F5** | MEDIUM | **CLOSED** | Dead `SHARED_LUT`, `_drop_marker`, `resolve_mid_window`, and `resolve_end_window` removed (`nm -C` confirms 0 `SHARED_LUT` symbols). `SafeReq::PhaseB` receives `a_out_len` and `a_end_bp` directly (no read of emptied `w_tok_a`). `ExecMode::Barrier` genuinely resolves `W(mid)` synchronously and serializes Phase B replay (`f5_pip_bs=0 f5_bar_bs=1/1` in both `fresh` and `stream`). Trailing-member `SplitStats` aggregated and `tail_cfg.force_split_bp = None`. `tok_b` errors retry when budget remains. `shared_lut()` pre-warmed before `std::thread::scope`. |
| **F6** | LOW | **CLOSED** | All active W5 paths (`direct_1t`, `split_direct_2t`, `decoupled_spsc_2t`, `highthread/pipeline`, `highthread/controls`) consolidated onto `repairs::repaired_gzip`. `rg "m3a::gzip" research/w5_candidate/src/` returns **0 hits**. |
| **F7** | LOW | **CLOSED** | Removed `Vec::with_capacity(data_len * 3)` in `decode_fresh_w5` (exact `vec![0u8; total_member_len]` after Pass 1), removed `out.resize(need, 0)` double zero-fill in `direct_1t`, and made `CandidatePools` lazy (`Option<...>`). |
| **F8** | MEDIUM | **CLOSED** | Dead `build_slow` removed from active W5 paths (`nm -C` confirms 0 W5 `build_slow` symbols). All W5 paths delegate to `repaired_tables::build_opt_inline_rfc` (`allow_empty = false` for precode & litlen, `true` for dist). Verified live: `RFC1951_INCOMPLETE_LIT_LEN2 miniz_ok=false w5_panics=0 w5_ok=0 w5_err=18` and `RFC1951_INCOMPLETE_2SYM` returns `Err` on all 5 W5 arms (while all-zero and 1-symbol `len=1` `dist` return `Ok`). |
| **F9** | MEDIUM | **CLOSED (W3 retained)** | `decode_fresh_w5` switched to worker-local Pass 1 (`TokenDecoder` + `RingLinear`) and exact output alloc. Because `DLmw` still regressed on `cg_heldout-docs-8` (`+5.49%`), `cg_heldout-elf-l9-8` (`+4.84%`), and W3 `source.tar.gz` (`+14.66%`), `decode_fresh_w5_candidate` retains W3 `m3a_lin_composed` (guarded by `repaired_gzip`) for `SelectedPath::HighThread` (`f9_parity=ok`). |

## Compiled Lean 4.35.0-rc2 Verification (`research/w5_review/lean/`)

Standalone Lake project pinned to `leanprover/lean4:v4.35.0-rc2` with verbatim W1/W2 dependencies copied from `5cd0cf1772a5794a69d43cb030642de354328683`:

| File | SHA-256 (matches `5cd0cf17`) |
|---|---|
| `lean-toolchain` | `8dc8d6f560141069d9073e370611716ef77ada0da8ffa37e2149f44b2e63ac7a` |
| `Zip/Spec/LZ77.lean` | `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` |
| `Upigz/Speculative.lean` | `af724798be180dfe75ca89682ce2b8466777efb031025fd7c53345d1ec75c61c` |
| `Upigz/Composition.lean` | `59b8642eb1a2e77099111fd5c21c52b890db2b88bc9d8bae91ae18c810e04868` |
| `Upigz/TokenReplay.lean` | `ec94a5a710d66fbc39c2398cf4e3a64f2d364e5f19cf81706a783e1a3c97cf42` |
| `Upigz/RingLinear.lean` | `5e042e7299b07c30d01db7032de8489487861d872a687a58604c353f12f10f62` |
| `Upigz/BackwardPhi.lean` | `dd7d3c93d98af2d73990f683a6f53f300ad23c82149adda948a4ce3f5a056c5b` |
| `Upigz/StreamIntegrity.lean` | `06f8064fe3bd211db13b299773ee21710e2b46f4a88216d637e75f339a7e49c2` |

- Build log: [`data/lean_build.txt`](data/lean_build.txt) — `✔ [10/11] Built Upigz.Wave5Composition (2.6s)` / `Build completed successfully (11 jobs).`
- Axiom audit: [`data/lean_axioms.txt`](data/lean_axioms.txt) — **23/23 theorems** use strictly `[propext, Classical.choice, Quot.sound]` (subset).
- Changes made to `Wave5Composition.lean` strictly for Lean 4.35.0-rc2 compilation: moved `import` declarations before module docstring; added 4 private `List.getD` helper lemmas (`getD_eq_getElem'`, `getD_eq_default'`, `getD_append_left'`, `getD_append_right'`, `getD_take'`, `getD_drop'`); minor tactic syntax updates (`subst i`, `Nat.mul_add`, `calc` for mod equality, `_hd_pos`). Zero theorem statements weakened; zero `sorry`/`admit`/`native_decide`/custom `axiom`.

## Verification Receipts

- Exact-head debug + release Rust tests: [`data/review_exact_head.txt`](data/review_exact_head.txt)
  - `SEMANTIC_TWIN_SUMMARY direct_after_death=10000 split_direct=5500 l2_copy=19384 zero_pad_lits=5000 total=39884`
  - `STRESS_OK multimember_and_malformed_parity checks=1031`
  - `F1_DOUBLE_REFILL_PROBE panics=0 errs=252`
  - `CLOSURE_CHECKS_OK f2_panics=0 f3_chunks=7/7/7 f5_pip_bs=0 f5_bar_bs=1/1 f9_parity=ok`
  - `RFC1951_INCOMPLETE_LIT_LEN2 miniz_ok=false w5_panics=0 w5_ok=0 w5_err=18`
  - `ENV_CORPORA_SMOKE verified=6` (includes W3 `source.tar.gz` and `binary.tar.gz`)
  - Both debug and release: `10 passed; 0 failed`
- Zero AI attribution, zero hardcoded host paths, zero `unsafe` code (`#![forbid(unsafe_code)]`).
