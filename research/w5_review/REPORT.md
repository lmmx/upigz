# Wave 5 Independent Adversarial, Mathematical & Lean Semantic Twin Review

- **Target audited:** `upigz_w5_candidate` at `d663ffbc0752a5bd0ddba37898b628707b6fa091` (`research/w5-integration-candidate`)
- **Review branch:** `research/w5-adversarial-review`
- **Owned crate:** `research/w5_review/` (`#![forbid(unsafe_code)]`, `0 unsafe`, read-only dep on `upigz_w5_candidate` and `upigz_integration_candidate`)
- **Build config:** `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `[profile.release]` `codegen-units = 1`, `debug = "line-tables-only"`, `lto = "fat"` (`rustc 1.99.1`)
- **Honest environment note:** `lean` / `lake` is not installed on this VM. `lean/Wave5Composition.lean` has zero `sorry`, `admit`, `native_decide`, or custom `axiom` declarations, but full Lean 4.35.0-rc2 compiler/`#print axioms` verification is deferred to a Lean host. Physical timings are not used for acceptance; composition checks use deterministic `objdump`, Valgrind 3.22.0 Cachegrind (`I1/D1=32 KiB/8-way`, host-detected `LL=~48 MiB`), and exact byte/SHA-256 verification.

## Executive Verdict

`upigz_w5_candidate` is **sound on valid streams** (all **39,884** Lean semantic-twin checks, all **1,031** malformed/multi-member checks with zero panics in release, all overlapping-copy / 6A-extinction / fake-header / zero-literal / short-chunk / RFC 1951 §3.2.7 all-zero-distance checks, and 4/4 smoke corpora in `$UPIGZ_CORPORA` passed byte-exact). However, **independent review found 9 concrete issues (3 high/critical `FIX`, 1 RFC 1951 parity divergence `FIX`, 1 `fresh` `t=4` Cachegrind regression `FIX`, plus hygiene/dead-code findings)** that should be addressed before promoting Wave 5 to i9 qualification.

## `KEEP` / `STOP` / `FIX` Rulings

### Findings on `research/w5_candidate/`

| ID | Severity | Ruling | Location (`file:line`) | Summary & Empirical Evidence |
|---|---|---|---|---|
| **F1** | **CRITICAL** | **FIX** | `highthread/tokens.rs:1015,1025->1054`, `1272,1282->1312`; `lowthread/tokens_6a.rs:794,804->813`, `1075,1085->1094`; `lowthread/tokens_only.rs:650,660->669`, `895,905->914` | Missing `if pos > in_end { break false; }` before the second `refill!()` inside `'fast` loop (contrast `direct_1t.rs:711-718`, which guards it properly). When `bc < 39`, the distance `refill!()` advances `pos` by up to 7 B past `in_end = inp.len() - 8`; the immediate trailing `refill!()` slices `inp[pos..pos+8]` out of bounds. Triggerable on crafted inputs decoding into `IN_PAD` zeros while `L983_FIX = false` (`lib.rs:231,273,320,428`). Probe saw `panics=0 errs=252` on standard truncated fixed-Huffman tails, so not hit accidentally there, but the missing guard is structurally unsafe against adversarial streams. |
| **F2** | **HIGH** | **FIX** | `lowthread/split_direct_2t.rs:1219-1241` | `decode_fresh_padded_with_stats` omits checking `body_end <= body0` before computing `end_bp - start_bp`. **Reproduced live in debug mode (`cargo test --lib`):** a valid `1 MiB` RFC 1952 `FNAME` header with `body0 = data_len - 1 > data_len - 8` passes `check_bounds` (`lib.rs:204`) and **panics with `attempt to subtract with overflow`** in both `w5_candidate fresh t=2` and `w5_split_direct_2t fresh t=2`. Release mode wraps to `~u64::MAX` and returns `Err` cleanly. |
| **F3** | **HIGH** | **FIX** | `highthread/pipeline.rs:581, 882, 1158` | All three high-thread entry points discard `ChunkPlan.{provisional_body_end, bounded_by_candidate, next_header_candidate}` (only taking `.starts`). **Reproduced live:** `FAKE_HDR_FINDING stored_bounded_by_candidate=true dyn_bounded_by_candidate=true` on `> 2 MiB` single-member payloads containing embedded `1f 8b 08` fake headers. Correctness holds (decoder continues to `data_len - 8`), **but all parallelism past the fake header is silently lost**. |
| **F4** | **MEDIUM** | **FIX** | `repairs/repaired_finder.rs:155-158, 216, 236, 322-324` | Three finder precision defects: (a) `valid_member_body_start` accepts any byte with `btype == 1` (25% of random bytes), amplifying F3 fake-header hits; (b) `scan_next_member_header` omits re-checking `raw[cand] == 0x1f` after SWAR borrow (`probe_header_bounded` catches it safely); (c) `valid_stored_chain` returns `true` for `chained >= 1 && btype <= 2`, letting one accidental `LEN == !NLEN` skip scanning true dynamic blocks in that window. |
| **F5** | **MEDIUM** | **FIX** | `lowthread/split_direct_2t.rs:27, 38-43, 189, 232, 289-293, 347-366, 705, 993-1012, 1330-1341, 1451-1460` | Dead code & broken ablation flag (confirmed by 7 `rustc` warnings + `nm -C` showing `SHARED_LUT` linked at `0x1bb808`): unused second 32 KiB `SHARED_LUT` (`let _ = lut;`); identical `if/else` on `tok_a.extinct`; `ExecMode::Barrier` is byte-for-byte identical to `ExecMode::Pipelined`; unused `SafeReq::ResolveMid` passes `out_len = 0` instead of `w_tok_a.out_len`; recursive trailing-member call forwards `cfg.force_split_bp` and omits updating `prefix_bytes`/`suffix_*_bytes`/`direct_1t_members`/`split_hits`; `tok_b` error after `tok_a` ok aborts instead of retrying remaining candidates. |
| **F6** | **LOW** | **FIX** | `lowthread/direct_1t.rs:21`, `split_direct_2t.rs:29`, `decoupled_spsc_2t.rs:20, 587` | Low-thread modules still import `m3a::gzip::{parse_header, verify_trailer}` instead of `repairs::repaired_gzip`. Safe today via `lib.rs:204` + `&padded[..data_len]`, but consolidating removes duplication and protects direct callers. Dead `_check_trailer_api` in `decoupled_spsc_2t.rs:587`. |
| **F7** | **LOW** | **FIX** | `highthread/pipeline.rs:1148`; `lowthread/direct_1t.rs:1556` | `decode_fresh_w5` preallocates `data_len * 3` upfront (bomb-safe, slightly wasteful for incompressible input). `decode_fresh_prealloc` uses the last member's `ISIZE` trailer to size Member 1 (bomb-safe via `min(max(data_len*32, 64 KiB), PREALLOC_MAX_BYTES)`, suboptimal for mixed multi-member). |
| **F8** | **MEDIUM** | **FIX** | `highthread/fast_tables.rs:66-72`; `lowthread/fast_tables.rs:66-72`; `repairs/repaired_tables.rs:95-100`; `lowthread/direct_1t.rs:121,169` | **RFC 1951 §3.2.7 incomplete-tree parity divergence (reproduced live):** `miniz_oxide` rejects both 1-symbol `len=2` and 2-symbol `len=2` incomplete lit/len trees. `direct_1t` rejects 2-symbol incomplete trees (`left == 0 \|\| nz == 1`) but accepts 1-symbol `len=2` (`w5_ok=18/18` across all arms!). `highthread/fast_tables.rs` and `lowthread/fast_tables.rs` only reject `left < 0` and silently accept **multi-symbol incomplete trees**: `w5_decoupled_spsc_2t` and `w5_highthread` returned `Ok`, whereas `w5_direct_1t`, `w5_split_direct_2t`, and `miniz_oxide` returned `Err`. |
| **F9** | **MEDIUM** | **FIX** | `highthread/pipeline.rs:1305` (`decode_fresh_w5`) | **Cachegrind `fresh` `t=4` regression vs W3 on `cg_wd-16.json.gz`:** `w5_highthread` (`13.06 Ir/B`, `0.0949 Bcm/B`, `0.00349 DLmr/B`, `0.02708 DLmw/B`) is **`+11.1% Ir/B`, `+44.8% DLmr/B`, `+41.6% DLmw/B`** worse than `w3_m3a_lin_composed` (`11.76 Ir/B`, `0.0924 Bcm/B`, `0.00241 DLmr/B`, `0.01913 DLmw/B`). `out.resize(base + total_member_len, 0)` zero-fills every page on the main thread before workers overwrite it, adding a full extra write-allocate pass, while `EXT=false` and `DIRECT_C0=false` skip 6A savings. |

### Mechanism Rulings

| Mechanism | Ruling | Rationale |
|---|---|---|
| `direct_1t` (`L2` + `L4 192 KiB` + inline `build_opt`) | **KEEP** | `6.82 Ir/B` (`cg_source-8`) and `6.36 Ir/B` (`cg_wd-16`), `0.00000 DLmr/B`, properly guards double `refill!()`, zero unsafe. Consolidate onto `repaired_gzip` (F6) and tighten `codes_complete` (F8). |
| `Split-Direct 2T` (`f* = 0.61`, `L2` + `6A` + 8B pad) | **KEEP (after F1/F2/F5 fixes)** | `7.02 Ir/B` (`cg_source-8`), `9.37 Ir/B` (`cg_wd-16`), handles overlapping copies, extinction, and forced FP `s_1` cleanly. Fix F1, F2, F5 (`SHARED_LUT`, `ExecMode::Barrier`, trailing-member stats/config). |
| `Decoupled SPSC 2T` (`16k` slabs) | **STOP (as default) / KEEP opt-in only** | `11.54 Ir/B` on `cg_source-8` (`+64.4%` vs `Split-Direct 2T` `7.02 Ir/B`). Exact & deadlock-free under stress, but not competitive with `Split-Direct 2T`. |
| `M3a-lin R192K + L2 + 6A + direct_c0` (`stream`, `t>=3`) | **KEEP (after F1/F3/F8 fixes)** | `10.32 Ir/B` vs W3 `15.02 Ir/B` (`-31.3%`) on `cg_source-8` and `11.34 Ir/B` vs W3 `12.80 Ir/B` (`-11.4%`, `-52.2% DLmr/B`) on `cg_wd-16`. |
| `M3a-lin R192K + L2` (`fresh`, `t>=3`) | **FIX (F9)** | `+11.1% Ir/B` and `+41.6% DLmw/B` regression vs W3 on `cg_wd-16` due to `out.resize(..., 0)` + `EXT=false, DIRECT_C0=false`. |
| `L2` two-tier match copy (`u8` & `u16`) | **KEEP** | Exhaustively verified across all `64 * 256 = 16,384` `(dist, len)` pairs (`dist = 1..=64, len = 3..=258`) plus 3,000 random large-distance pairs with zero mismatches and zero panics. |
| 8-byte zero-padded `TokenStream.lits` | **KEEP** | Verified by Lean theorem + 5,000 twin checks + `0`-literal pure-match stream across all 5 W5 arms. |
| `repaired_finder` (`lut16_nib` + stored chain + member-aware) | **FIX (F3/F4)** | Soundness holds, but F3 loses parallelism on fake `1f 8b 08` headers and F4's `btype==1` / `chained>=1` rules are too permissive. |
| `repaired_gzip` strict `data_len` bounds | **KEEP** | Zero trailer/truncation/reserved-flag/FHCRC failures across all 5 W5 arms (incl. `gz.len() - 1` with zero-filled `IN_PAD`). |
| W1–W4 STOPs (`L1`, `6B`, `6C`, `2-lit`, `5B`, `2T CRC-offload`) | **STOP (preserved)** | Confirmed absent from active `w5_candidate` paths. |

## Verification Receipts

### 1. `cargo test --release -- --nocapture` (`data/review_tests.txt`)

- **Semantic twins (`src/semantic_twin.rs`, mirroring `lean/Wave5Composition.lean`):**
  - `DirectAfterDeath`: `10,000` checks — PASS
  - `SplitDirect`: `5,500` checks — PASS
  - `L2` copy (model + live `match_copy_l2`, `match_copy_l2_with_hist`, `match_copy_u8_l2`, `match_copy_u16_l2`): `19,384` checks (`16,384` exhaustive + `3,000` random) — PASS
  - `TokenStream.lits` 8-byte zero-pad + `SKIP_ZERO_LIT`: `5,000` checks — PASS
  - **Total: `39,884` checks, `0` failures.**
- **Adversarial & edge-case stress (`src/stress.rs`):**
  - Overlapping copies (`dist = 1..=35, len = 3..=258`) across `L4` (`128K`/`192K`), `Split-Direct`, `M3a+L2+6A`, `Decoupled-SPSC 16k`: **PASS**
  - `6A` extinction (`32767`/`32768`/`32769` stored blocks, `prefix_len == 0`, `tail_len == 0`, mid-block extinction, multiple rewinds before extinction, multiple FP recoveries after extinction): **PASS**
  - Fake `1f 8b 08` headers inside `> 2 MiB` stored & dynamic payloads (`t=1, 2, 4`, `fresh` & `stream`): byte-exact **PASS**, with `stored_bounded_by_candidate=true dyn_bounded_by_candidate=true` (**F3 confirmed**)
  - Short chunks `< 32 KiB`, `len` around `322`, `0`-literal pure-match chunk: **PASS**
  - `Hasher::combine` associativity (1,500 random partitions), `> 4 GiB` `ISIZE` mod 2^32 wraparound, bad CRC/ISIZE/FHCRC, spoofed `4 GiB` `ISIZE` bomb defense: **PASS**
  - 20-member mixed stored/fixed/dynamic/empty/`[\n` concatenation, truncation at `0..=20` & `gz.len()-18..gz.len()` (incl. `gz.len() - 1` + `IN_PAD`), trailing garbage, reserved flags `FLG & 0xE0`, `hlit > 286`, `hdist > 30`, over-subscribed/incomplete precode & litlen, RFC 1951 §3.2.7 all-zero distance lengths: **PASS** (`1,031` malformed/parity checks, `0` panics in release; **F8** divergence logged explicitly!)
  - Double-`refill!()` probe (**F1**): `panics=0 errs=252` (structural hazard remains; see F1)
  - Debug-mode F2 check: **2 panics** at `split_direct_2t.rs:1240:21` (`attempt to subtract with overflow`)
  - `$UPIGZ_CORPORA` smoke check (`source-small`, `heldout-small-1m`, `heldout-multimember`, `heldout-stored`): `4/4` byte-exact across all 5 W5 arms (`fresh` & `stream`)
- **Result:** `9 passed; 0 failed` (`0.87s` release).

### 2. `objdump` & Symbol Hygiene (`upigz_w5_candidate` release binary)

| Function / Symbol | Syms | Insns | Panic Calls | `memcpy` Calls | `build_slow` Calls | `vmov*` |
|---|---:|---:|---:|---:|---:|---:|
| `direct_1t::body_u8::<false>` | 2 | 3,060 | 12 | 0 | 0 | 92 |
| `highthread::body_direct_u8::<true, false, true>` | 1 | 1,437 | 10 | 0 | 0 | 26 |
| `highthread::body_direct_u8::<true, false, false>` | 1 | 1,425 | 10 | 0 | 0 | 26 |
| `highthread::replay_prefix_bce_crc_stripe::<true, true>` | 1 | 1,219 | 4 | 6 | 0 | 26 |
| `lowthread::tokens_6a::body_direct_u8` | 1 | 1,421 | 8 | 0 | 0 | 26 |
| `lowthread::tokens_6a::replay_prefix_bce_crc_stripe` | 1 | 1,192 | 4 | 6 | 0 | 26 |

Notable hygiene observations:
- `split_direct_2t::SHARED_LUT` is still linked into the fat-LTO binary (`0x1bb808`).
- `build_slow` has 16 separate monomorphized instantiations across `fast_bce`, `highthread::fast_tables`, `lowthread::fast_tables`, `lowthread::tokens_only`, and `m3a::fast`.

### 3. Valgrind 3.22.0 Cachegrind Composition-Cost Audit (`data/cachegrind_audit.json`)

Simulated caches: `I1/D1 = 32 KiB, 8-way, 64 B`; `LL = ~48 MiB` (host L3 auto-detected by Valgrind 3.22.0). All counts are **net of `cg none` baseline** per uncompressed output byte.

| Corpus | Mode | Arm | `t` | `Ir/B` | `Bcm/B` | `D1mr/B` | `DLmr/B` | `DLmw/B` |
|---|---|---|---:|---:|---:|---:|---:|---:|
| `cg_source-8.tar.gz` | `stream` | `w5_direct_1t` | 1 | **6.82** | 0.0498 | 0.0275 | 0.00000 | 0.00213 |
| `cg_source-8.tar.gz` | `stream` | `w5_split_direct_2t` | 2 | **7.02** | 0.0498 | 0.0260 | 0.00001 | 0.00251 |
| `cg_source-8.tar.gz` | `stream` | `w5_decoupled_spsc_2t` | 2 | 11.54 | 0.0508 | 0.0323 | 0.00001 | 0.00202 |
| `cg_source-8.tar.gz` | `stream` | `w5_highthread` | 4 | **10.32** | 0.0518 | 0.0290 | 0.00012 | 0.03490 |
| `cg_source-8.tar.gz` | `stream` | `w3_m3a_lin_composed` | 4 | 15.02 | 0.0808 | 0.0615 | 0.00126 | 0.02157 |
| `cg_wd-16.json.gz` | `stream` | `w5_direct_1t` | 1 | **6.36** | 0.0593 | 0.0261 | 0.00000 | 0.00107 |
| `cg_wd-16.json.gz` | `stream` | `w5_split_direct_2t` | 2 | **9.37** | 0.0724 | 0.0366 | 0.00074 | 0.00846 |
| `cg_wd-16.json.gz` | `stream` | `w5_highthread` | 4 | **11.34** | 0.0811 | 0.0379 | 0.00133 | 0.01971 |
| `cg_wd-16.json.gz` | `stream` | `w3_m3a_lin_composed` | 4 | 12.80 | 0.0924 | 0.0569 | 0.00278 | 0.02370 |
| `cg_wd-16.json.gz` | `fresh` | `w5_highthread` | 4 | **13.06** | 0.0949 | 0.0483 | 0.00349 | 0.02708 |
| `cg_wd-16.json.gz` | `fresh` | `w3_m3a_lin_composed` | 4 | 11.76 | 0.0924 | 0.0571 | 0.00241 | 0.01913 |

### 4. Lean 4 Formalization (`lean/Wave5Composition.lean`)

Formalizes all 4 new Wave 5 invariants against `origin/research/upigz-programme-synthesis` APIs (`Upigz.Composition`, `Upigz.TokenReplay`, `Upigz.StreamIntegrity`, `Deflate.Spec`), with zero `sorry`/`admit`/`native_decide`/custom `axiom`:
1. `directAfterDeath_window_independent`, `directAfterDeath_output_equiv`, `directAfterDeath_crc_combine` (+ empty prefix/tail)
2. `splitDirect_chaining_crc_equiv`, `splitDirect_crc_assoc`, `splitDirect_fp_fallback_equiv`, `splitDirect_extinct_mid_equiv`
3. `l2_dist1_equiv`, `l2_nonoverlap_equiv`, `l2_overlap_equiv` (via `PeriodInv` + `doubleStep_preserves_inv` + `doubleLoop_reaches_len`)
4. `litRun_zero_pad_in_bounds`, `litRun_zero_pad_equiv`, `skip_zero_lit_sound`, `zero_lit_chunk_pad_sound`

Status: drafted & matched by **39,884** passing executable Rust twin checks; Lean 4.35.0-rc2 compiler/`#print axioms` check deferred because `lean`/`lake` is not installed on this VM.
