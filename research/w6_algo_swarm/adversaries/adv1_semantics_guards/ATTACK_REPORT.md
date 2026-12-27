# Wave 6 Adversarial Audit Report — Semantics, Edge Cases, Correctness & Formal-Proof Invariants (`adv1_semantics_guards`)

**Audit Scope:** Ruthless red-team review of all five Wave 6 inventor proposals (`inv1_palette_u8`, `inv2_direct_output`, `inv3_window_ancestry`, `inv4_token_ir`, `inv5_unified_crc_mem`) across four core algorithmic families under `#![forbid(unsafe_code)]`, `x86-64-v3`, and W5 ground-truth invariants (`lean/Upigz/`, commit `cc8d2643`).

**Zero-Leakage Discipline:** Every counterexample, adversarial stress test, and isolated Cachegrind/disassembly probe in this directory uses **strictly** synthetic adversarial streams plus calibration corpus `cg_wd-16.json.gz` (`corpus_split.json`, `split == "calibration"`). Zero validation v1 or v2 corpora were accessed.

**Reproducible Artifacts in This Directory:**
- `redteam_suite/src/bin/adv_counterexamples.rs` & `adv_counterexamples_output.txt` — Executable `#![forbid(unsafe_code)]` counterexample reproducer & adversarial stress suite (Tests 1–7).
- `redteam_suite/src/bin/probe_body_pal_coll.rs` & `pal_coll_cg_probe.txt` — Isolated Cachegrind (`--cache-sim=yes --branch-sim=yes --I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`) + `objdump` register-spill audit of W5 `body_direct_u8::<false>` vs `body_direct_u8::<true>` (full 4-site `PAL_COLL = 1 << 12`) on calibration `cg_wd-16.json.gz` Chunk 1.

---

## 1. Executive Verdict Table

| Mechanism / Variant | Inventors | Verdict | Primary Regime | Fatal Bugs / Mandatory Pre-Implementation Guards |
|---|---|---|---|---|
| **In-Band Byte-Palette Direct** (`PAL_COLL = 1<<12` + Immutable `512 KiB` Recycled Slabs + Single-Pass SIMD/LUT) | `inv1` `PDAC`, `inv4` `DAC-IR`, `inv5` `PALETTE-SLAB` | **`CONDITIONAL-GO`** *(stream)* / **`KILL`** *(>LLC fresh)* | `stream` (text/JSON/source + 6A binary) | **8 mandatory guards** (§2): Fix `inv1`/`inv4` one-way `patch_lit_table`, fix `inv4` subtable `COLLIDE`-as-`EOB` & stored-block skip, kill `inv5` 2-pass aliasing kernel, fix `inv1`/`inv3`/`inv4` SIMD remainder & partial-`K` bugs, keep open slab across `ContinueFront`, replace `assert!` with `Err` on short-history `.bot`, wire `FallbackTokenU16` window stitching, and prove 4 Lean theorems. **Cachegrind probe (§6) CLEARS the `body_direct_u8` spill risk (`-4.31% Ir`, `0` extra `DLmw`, identical `0x68` stack frame!).** |
| **`inv2` `IBP-Direct` (`ALIAS_COLLISION = 1<<14`)** | `inv2` | **`KILL` (bit-14 spec)** — merge into unified Palette | Superseded | Spec line 47 collides `ALIAS_COLLISION = 1 << 14` with W5 `SUB = 1 << 14`, routing colliding literals into garbage subtable lookup (Test 3a). |
| **`inv3` `GhostU8` (Header-Only Non-Trapped Palette)** | `inv3` | **`KILL`** | Superseded | Avoids Huffman trapping, forcing fallback to `Tokens` on **every** `BTYPE=01` fixed block (Test 7b: `20/20` fallbacks vs `0` for `PAL_COLL`!) and rare-byte dynamic headers; microprobe kernels contain 3 silent corruption bugs (Tests 2a, 2b). Cachegrind proves `PAL_COLL` has **zero** hot-loop cost (§6), removing `GhostU8`'s only rationale. |
| **`inv2` `DIOP-IBP` (Direct-Into-`out` Placement)** | `inv2` | **`KILL`** | `fresh` | **5 concrete failure modes proven by counterexample (Tests 4a–4e):** (a) within-partition Left-before-Right clobber; (b) `0 < \|U_k - G_k\| < 64K` forward-SIMD reverse-stripe self-clobber + safe-Rust borrow impossibility; (c) overflow-boundary `cap_k` compaction corruption; (d) multi-member/inflated `ISIZE` virgin-page DoS (`99.5 MiB` copied for `1 MiB` member) + lost tail data + `ExtendPlan` breakdown; (e) 9:1 tar single-threaded Step 4a bridge blowup (`0.80–1.60 B/B`, `2.20–3.00 B/B` cold writes). Pass 2 was never implemented or byte-verified by `inv2`. |
| **`inv4` `SF-TOK` (Selective-`Φ` Ring-Free L1-Slab Token IR)** | `inv4` | **`GO`** *(with 3 fixes)* | **Universal** (`fresh` primary + `stream` partner) | Fix `probe_dstr.rs` `total` truncation bug on `lit_run > 510` & pre-stored literals (Test 5: loses 512 B!), harden `in_end`/slow-tail/strict `raw_end` (remove prototype `.unwrap()`), gate "last chunk = `RingFreeTok`" on `!bounded_by_candidate` (`ExtendPlan`), cap consecutive `RingFreeTok` runs to avoid heterogeneous-ratio Pass-2 bubbles. |
| **`inv5` `FD-PR` (Frontier-Direct-into-`out` + Slabbed Tokens + `u8` Palette-Ring)** | `inv5` | **`CONDITIONAL-GO`** *(FD+Slabs = `GO`; `u8` Ring & `Adapt` = `CONDITIONAL`)* | `fresh` (solves `F9` natively) | Frontier-Direct + bomb-safe `ISIZE` prealloc + zero-doubling `TokenSlabVec` are semantically clean (must spill cleanly on `ISIZE` lie / `>4 GiB` / multi-member, never truncate prior members). `u8` Palette-Ring inside `body_tokens` is **unmeasured** for W4-`6B` register spills; `FD-PR-Adapt` (`alpha >= 0.45`) requires >LLC `F9` `DLmw` verification. |
| **`inv3` `Adaptive TailPhi`** | `inv3` | **`CONDITIONAL-GO`** *(niche secondary)* | `fresh` dense-binary `≥ 512 KiB` `BridgePhi` | Core Stage-2 + Stage-3 backward max-heap **PASSED** exhaustive RLE / `dist<=lr` / merge-chain / short-chunk stress (Test 6a–6b). **Must fix** `u32` overflow at `≥ 4 GiB - 32K` (Test 6c: wraps `vpos` into `< 32768`, faking `W_in` markers!), cap `buckets` memory (`4–64 MiB`/worker on zero bombs), handle `ContinueFront` sentinel anchors, and measure `m3b_ctor` anchor-slab integration. Lower strategic priority than `SF-TOK` + `FD-PR`. |

---

## 2. Detailed Red-Team Findings: Confirmed Bugs & Counterexamples

Every bug below was reproduced directly from the inventors' actual Rust code and specifications in `redteam_suite/src/bin/adv_counterexamples.rs`.

### Bug Class 1 — Multi-Pass SIMD Aliasing Corruption (`inv5` `micro_probe.rs`)
- **Location:** `inv5_unified_crc_mem/probe_crate/src/bin/micro_probe.rs` lines 124–147 (`resolve_multipass_8way_16k_crc`) and `micro_probe_results.json` lines 39–71 (`fused_m16_16k = 1.622 Ir/B`).
- **False Invariant Claimed:** Line 125 comments *"Correct because codes P are disjoint from concrete replacement values `vals[i]`!"*
- **Why It Breaks:** Palette codes $P$ are disjoint from concrete bytes occurring in **Chunk $k$**, NOT from concrete bytes $H[w_r]$ inherited from **Chunk $k-1$**! If Chunk $k-1$ contained UTF-8/binary byte `0xFE` while Chunk $k$ is ASCII with $P = \{\texttt{0xF0}..\texttt{0xFF}\}$, then `codes[0] = 0xF0` can map to `vals[0] = 0xFE`, while `codes[14] = 0xFE` maps to `vals[14] = b'Z'`.
- **Reproduced Output (Test 1):**
  `input=0xF0, true=0xFE, got=0x5A ('Z')! SILENT CORRUPTION!`
- **Note:** `inv5` later acknowledged this hazard in `PROPOSAL.md` §3 Theorem 3 and cited an unpreserved "run 1" single-pass `fused_m16_select_16k = 1.486 Ir/B`, yet left the broken multi-pass kernel in `micro_probe.rs`.
- **Mandatory Guard:** **Ban multi-pass sequential resolution unconditionally** (unless `inv4`'s explicit $O(m)$ runtime disjointness guard `∀ w ∈ A, W_in[w] ∉ codes(B)` is checked, which is already slower natively than single-pass `lut256`!). Use strictly single-pass kernels testing against the unmodified input byte `x`: `m=1`, `m<=4`, `m<=8`, `m<=16`, and single-pass `lut256`.

### Bug Class 2 — Tiered SIMD Remainder-Loop & Partial-`K` Silent Corruption (`inv1`, `inv3`, `inv4`)
- **Locations:**
  - `inv3/microprobe/src/main.rs` lines 58–64 (`g_k8_cmp_inplace`), 82–88 (`g_k16_cmp_inplace`), 281–294 (`g_k4_cmp_inplace`), plus `enum_tool/src/main.rs` lines 628–639 (`all_hi_bit`).
  - `inv4/micro_probe.rs` lines 59–175 (`dac_resolve_simd_cmp4/8/16/32`, `cmp16_copy`) and `micro_probe_v2.rs` lines 19–82.
  - `inv1/pdac_sim/src/main.rs` lines 557, 571 (`can_contig_high`) + `probe_xlate.rs` lines 74–100 (`xlate_eqor_inplace::<K>`).
- **Three Distinct Bugs Reproduced (Tests 2a–2c):**
  1. **Dropped Remainder Bytes (Test 2a):** `inv3`'s `g_k4_cmp_inplace` (and `k32_cmp`, `k16_cmp_copy`) and `inv4`'s `micro_probe.rs` `cmp4/8/16/32` iterate only `chunks_exact_mut(32)` with **no remainder loop**. On `len = 35`, bytes `[32..35]` stay unresolved (`0x80`).
  2. **Remainder Loop Corrupts Concrete UTF-8 `>= 0x80` (Test 2b):** `inv3`'s `g_k8_cmp_inplace` and `g_k16_cmp_inplace` remainder loops execute `if x >= 0x80 { *b = vals[(x & 7) as usize]; }`. On a UTF-8 stream where `0x80..0x87` are free (so `all_hi_bit == true`) but concrete UTF-8 lead byte `0xC3` appears, the main 32B loop preserves `0xC3` while the remainder loop **silently corrupts `0xC3` → `vals[3]` (`0x33`)**! Furthermore, `inv3` `enum_tool` sets `all_hi_bit = true` whenever assigned ghost bytes are `>= 0x80` — even if they are **non-contiguous** (e.g. `0x80` is used concrete, ghosts are `0x81..0x84`), breaking `g_k4/k8/k16`'s hardcoded `0x80 | i` comparison!
  3. **Partial-`K` Zero-Padding Corrupts Concrete Bytes `0x80+K..0x80+Tier` (Test 2c):** `inv1`'s `allocate_palette` sets `can_contig_high = true` checking ONLY `(0..k)` (`0x80..0x80+k`). For `K = 5` in a UTF-8 stream containing concrete byte `0x85`, `xlate_eqor_inplace::<8>` tests `i = 0..8`; unless `pal[5..8]` are initialized to identity `[0x85, 0x86, 0x87]`, it corrupts `0x85` → `0x00`! (Hidden in `inv1`'s `pdac_sim` because `pdac_sim` line 1573 verified via `lut[256]`, never calling `xlate_eqor_inplace::<8>`!)
- **Mandatory Guard (Optimal Unified Resolver):** Use explicit arbitrary-code single-pass kernels `resolve_cmp{4,8,16}(buf, codes, vals)` (as in `inv4` `probe_dstr.rs` lines 983–1026), padding unused slots `j..tier` with `(codes[0], vals[0])` (idempotent, works for **arbitrary non-contiguous codes** on dense UTF-8 without needing `high_bit_clean` or `0x80..` contiguity!), and ALWAYS run the exact same `codes[i]` comparison loop over `chunks.into_remainder()`. For `K >= 17`, use un-unrolled `for b in stripe { *b = lut[*b as usize]; }` — measured at **`2.219 Ir/B` (`4.34–4.58 GB/s`)** by `inv1`/`inv3` vs `3.19–3.38 Ir/B` (`3.7 GB/s`) when manually 8×-unrolled!

### Bug Class 3 — Huffman `PAL_COLL` Bit-Layout, Subtable & One-Way Patch Bugs (`inv1`, `inv2`, `inv4`)
- **Ground Truth (`cc8d2643:research/w5_candidate/src/repairs/repaired_tables.rs`):**
  `LIT = 1 << 31`, `EXC = 1 << 15`, `SUB = 1 << 14`, `EOB = 1 << 13`, `INVALID = EXC`. Bit 12 (`1 << 12`) is the ONLY free flag bit orthogonal to `SUB`/`EOB`/`INVALID` and the `l <= 11` / `sub_bits <= 4` bitfields (`bits 11..8`).
- **Three Confirmed Bugs Reproduced (Tests 3a–3c):**
  1. **`inv2` Bit-14 `SUB` Collision (Test 3a):** `inv2/PROPOSAL.md` line 47 defines `ALIAS_COLLISION: u32 = 1 << 14`, which IS `SUB`! Root entry `0x0080_C808` has `e & SUB != 0`, sending a colliding literal into the subtable lookup (`lit[128 + ...]`) instead of the collision handler!
  2. **`inv1` & `inv4` One-Way `patch_lit_table` / `patch_collide` (Test 3b):** Both `inv1/pdac_sim/src/bin/probe_xlate.rs` (lines 245–255) and `inv4/probe_dstr.rs` (lines 276–286) ONLY flip `LIT -> EXC | PAL_COLL` (`if (v as i32) < 0`). They **never restore `EXC | PAL_COLL -> LIT`** when a code is reclaimed, remapped, promoted to `K = 0`, or bailed out to `Tokens` mid-block! Because W5's `body_direct_u8` (`K=0`) and `body_tokens` treat any `EXC && !EOB` entry as `Err("invalid literal/length code")`, the very next occurrence of a reclaimed/bailed literal crashes a valid stream!
  3. **`inv4` `probe_dstr.rs` Subtable `COLLIDE` Treated as `EOB` (Test 3c):** `inv4/probe_dstr.rs` line 1313 checks `if e & EXC != 0 { break; }` after subtable lookup (`len ∈ 12..=15` — the **most likely** Huffman length for rare colliding bytes!), silently truncating the block as if `EOB` occurred! (And line 1095 of `probe_dstr.rs` also omits stored-block collision checks entirely, and lines 1265–1278 omit `ht.patch_collide` after mid-block compaction and assume `>= nlive` free bytes exist in `128..256`!)
- **Mandatory Guard:** Use `PAL_COLL = 1 << 12`, implement bidirectional `patch_lit_table_bidir` (handling both `LIT -> EXC | PAL_COLL` and `EXC | PAL_COLL -> LIT` across all `LIT_ENOUGH = 2342` root + subtable slots), and check `PAL_COLL` in **all 4** `EXC` sites of `body_direct_u8::<true>` (fast root, fast subtable, slow tail root, slow tail subtable), ensuring exact bitstream consumption (`consume!` already ran in fast loop, NOT yet in slow tail loop!).

### Bug Class 4 — Five Concrete Failure Modes Killing `inv2` `DIOP-IBP`
`inv2`'s `ibp_enum/src/main.rs` (`simulate_diop_fresh`, lines 1439–1525) ONLY performs integer accounting and **never executes or byte-verifies `DIOP-IBP` Pass 2**. Auditing `inv2/PROPOSAL.md` §2.1 exposes **five fatal bugs** (Tests 4a–4e):
1. **Within-Partition Left-Before-Right Clobber (Test 4a):** When a partition contains Chunk $k$ (`G=[100..200), L=120, U=90`, Left shift $U_k \le G_k$) followed by Chunk $k+1$ (`G=[200..300), L=80, U=210`, Right shift $U_{k+1} > G_{k+1}$), executing Left shifts before Right shifts (the order stated in `inv2` line 173) writes `ovf_k` into `[190..210)`, **destroying Chunk $k+1$'s unread Pass-1 bytes `[200..210)`** (`want 'B', got 'a'`)! *(Proof note: All Right shifts right-to-left MUST strictly precede all Left shifts left-to-right.)*
2. **Small-Displacement Reverse-Stripe Self-Clobber & Borrow-Checker Impossibility (Test 4b):** Whenever $0 < |U_k - G_k| < 65{,}536$ (the typical regime when proportional guess $G_k$ is accurate within ~1%!), `src_stripe` and `dst_stripe` overlap by $65{,}536 - |U_k - G_k|$ bytes. Running forward SIMD inside a `64 KiB` reverse stripe (`inv2` line 175) **corrupts `61,536 / 65,536` bytes** at `disp = 4,000` — AND `#![forbid(unsafe_code)]` Rust forbids creating overlapping `(&[u8], &mut [u8])` slices for `probe_diop_shift_*` without copying through an unpriced `64 KiB` bounce buffer!
3. **Overflow-Boundary Compaction/Remap Corruption (Test 4c):** When Chunk $k$ spills at `cap_k` into `ovf_k` (which starts with a copy of `out_slices[k][cap_k - 32K .. cap_k]`) and hits a live collision or compaction at `pos = cap_k + 5000` (`split_at = cap_k - 27768`), remapping `ovf_k[5000..5000+32K]` does **not** update `out_slices[k][cap_k - 27768 .. cap_k]`. Pass 2 then applies $M_{\text{new}}$ to un-remapped $M_{\text{cur}}$ bytes in `out_slices[k]` → **silent data corruption** (`got 0x80 instead of 'X'`)!
4. **Post-Fallback `PhaseASpan #2` Right-Shift Deadlock:** If Chunk $k$ shifts right ($U_k > G_k$) after falling back from `Phase B` to `PhaseASpan #2` within `< 32 KiB` of `P_1`, right-to-left compaction must replay `PhaseASpan #2` BEFORE `PhaseASpan #1` / `Phase B` have been resolved to produce its incoming 32 KiB window.
5. **Inflated / Multi-Member `ISIZE` DoS, Lost Tail Data, `ExtendPlan` Failure & 9:1 Tar Blowup (Tests 4d–4e):**
   - On a valid 2-member gzip `[1 MiB member] ++ [200 MiB member]` (or forged `ISIZE = 200 MiB`), `bomb_safe_prealloc_cap` reads trailer `ISIZE = 200 MiB` (`U_est = 200 MiB`, `G_1 = 100 MiB`, `U_1 = 0.5 MiB`, `total_member_len = 1 MiB`). Step 4a naively copies `[min(G_1, U_1)..max(G_1, U_1))` = **`99.5 MiB` of virgin `calloc` zero pages** into `bridge_1` (100× DoS amplification!), AND Step 4b slicing `&mut out[..total_member_len]` **slices off and loses Chunk 1's placed bytes at `[100 MiB .. 100.5 MiB)`**, AND `out.truncate(total_member_len)` on Member 2 wipes Member 1!
   - If a fake `1f 8b 08` header truncates the initial chunk plan (`bounded_by_candidate == true`), `DIOP` allocates 100% of `out[..U_est]` to the first sub-range, leaving **zero** `out_slices` when `ExtendPlan` discovers the rest of the member!
   - On a 9:1 bimodal mixed stored+dynamic tar archive (Test 4e), single-threaded Step 4a cut-bridges copy **`0.80 B/B` at `t = 4`** and **`1.60 B/B` at `t = 8`**, pushing cold writes to **`2.20–3.00 B/B`** (far worse than W3 `M3a`'s `1.22–1.60 B/B`).
- **Verdict:** **`KILL` `DIOP-IBP` unconditionally.**

### Bug Class 5 — `inv4` `SF-TOK` `probe_dstr.rs` `total` Truncation Bug (Test 5)
- **Location:** `inv4_token_ir/probe_dstr.rs` lines 839–845 (pre-stored `lit_run` flush), 869–875 (`ls >= 16_300` slab flush), and 918–924 (match `lit_run > MAX_LIT_RUN` flush).
- **Bug:** All three `LIT_ONLY` flush sites decrement `lit_run -= c` **without incrementing `total += c as usize`**!
- **Reproduced Output (Test 5):** On a `512`-literal run followed by a `10 B` match, `run_dstr_p1` returns `total = 10` instead of `522`, causing Pass 2 to under-allocate and panic/truncate by `512` bytes! (Did not trigger on the 3 calibration Chunk-1 tests only because none had `> 510` consecutive literals!)
- **Mandatory Guard:** Track `total` consistently on every `LIT_ONLY` flush (or simply compute `total` on literals / from `lits.len() + match_bytes_sum`!), replace all prototype `.unwrap()` calls with W5's exact `in_end`/slow-tail/strict `raw_end` checks, and gate "last chunk = `RingFreeTok`" on `!st.bounded_by_candidate`.

### Bug Class 6 — `inv3` `Adaptive TailPhi` Stress Verification & `u32` Overflow / Bomb Hazards (Test 6)
- **Positive Verification (Tests 6a–6b):** The Stage-2 `TailRing` + Stage-3 single-visit backward-scanned max-heap with deduplication (`merge_order`) **PASSED** 100% bit-exact against reference forward symbolic evaluation on:
  - Short chunks `{0, 1, 100, 32767, 32768, 32769}` bytes,
  - 3,500-command adversarial RLE stream (`373,622` bytes) combining `dist ∈ {1, 2, 3, 7}` with `len = 258`, `dist <= lr` (match referencing its own command's literal run!), multi-level trajectory merge chains, and empty/tiny `LIT_ONLY` stored blocks.
- **Confirmed Bugs / Hazards Requiring Guards (Test 6c):**
  1. **`u32` Wraparound Corruption at `>= 4 GiB - 32 KiB`:** `Anchor` (`out_pos: u32`) and Stage 3 (`top_vpos = (top >> 16) as u32`) silently wrap at `2^32 - 32768` (achievable inside a single `4.1 MiB` compressed zero chunk!). Test 6c confirms `out_pos = 4,294,957,296` wraps `vpos = out_pos + 32768` to `22,768 < 32,768`, **falsely resolving interior bytes as incoming `W_in` markers**! Fix: use 48-bit `vpos: u64` (already fits in `(vpos << 16) | id`!) and `u64` `Anchor` (or bail out to `RingLinear` when `total_out >= 2 GiB`).
  2. **Unbounded `buckets` Memory Allocation:** `vec![0u32; (b_pos >> 12) + 2]` allocates `1–64 MiB` per worker on `1–64 GiB` zero-bomb chunks. Fix: disable buckets (use binary search) whenever `(b_pos >> 12) > 262_144`.
  3. **`ContinueFront` Sentinel Anchor Hygiene:** Must not append the closing sentinel anchor until `drain_commits` certifies chunk end (or must pop it before `run_continue`).
  4. **Unreported Bailout Ring Size:** `inv3/microprobe/src/main.rs` line 1391 passes a `401 KiB` (`200,704 u16`) `ring384` to `run_tail_phi_adaptive`, contradicting `PROPOSAL.md`'s `128 KiB` memory claim on bailout.

---

## 3. Short-History / Malformed-Distance & Adversarial Corpus Audit (Tests 7a–7d)

### Mathematical Verification of the `p_1 >= 32,768` Short-History Theorem
We audited the short-history claim shared by `inv1`, `inv2`, `inv4`, and `inv5` directly against `Upigz.Composition.short_history_exactness_from_markers` (`Composition.lean` lines 1084–1126):
- Let Chunk $k$ start with short history $W$ of length $h < n = 32{,}768$ (`shortHistFn n W` returns `none` for $w < n - h$).
- Let prefix `syms_pre` produce `out_pre = resolve (liftSyms n syms_pre) (initWindow n)` of length $n + p_1$, with emitted prefix `emitted_pre = out_pre.drop n` (length $p_1$) and transition window `W_{p_1} = out_pre.drop p_1` (length $n$).
- **Whenever $p_1 \ge n$:** `W_{p_1}` is a suffix of `emitted_pre`! By `short_history_exactness_from_markers` and `nonEmptyRefs` (DEFLATE matches satisfy `len >= 3 >= 1`):
  1. If any match in `syms_pre` violates `dist > h + pos`, then `replayTokens` on `[0..p_1)` returns `Err("distance too far back")`.
  2. Conversely, if `replayTokens` on `[0..p_1)` succeeds, then `emitted_pre.mapM (WindowSym.apply (shortHistFn n W))` is `some`, so **no** `.ref w` with $w < n - h$ appears anywhere in `emitted_pre` — and hence none appears in `W_{p_1}` or any subsequent Palette slab!
  3. Inside Palette mode (`pos >= p_1 >= n`), every DEFLATE distance satisfies $1 \le \text{dist} \le n \le p_1 \le h + \text{pos}$, so no out-of-range distance can occur after transition.
- **CRITICAL IMPLEMENTATION TRAP PROVEN BY TEST 7d (`short_hist_100_malformed_d101`):**
  During Pass 1, Chunk $k$ does NOT know $h = 100$. A malformed match `dist = 101` at `pos = 0` copies `.bot` slot $w = 32{,}667 < 32{,}668 = n - h$, which **can survive to $p_1 = 65{,}536$ and enter `palette_sym`** (`bot_in_pal = true` in Test 7d!).
  - **`inv1` (`pdac_sim/src/main.rs` line 1552), `inv2` (`ibp_enum/src/main.rs` line 1374), and `inv4` (`cal_enum.rs` line 1067) all write `assert!(w >= WINDOW - cur_hist)` — WHICH WOULD PANIC (CRASH) ON A MALFORMED INPUT IF REACHED!**
  - **Mandatory Guard:** (i) Pass 2 MUST replay `Segment::Tokens` BEFORE touching any Palette segment (returning `Err("distance too far back")` on `?`), AND (ii) BOTH `drain_commits` (`Phi_k` LUT build) and Pass 2 Palette LUT build MUST treat `w < WINDOW - hist_len` as `return Err("distance too far back")` (NEVER `assert!` or silent `0`!). Note: this check in `drain_commits` is sound **iff** $p_1 \ge 32{,}768$ (so every slot in `palette_sym` was genuinely referenced in `[0..p_1)`).

### Adversarial Synthetic Corpus Stress Results (Tests 7a–7c)

| Adversarial Stream | Oracle | Huffman-Trapped PDAC (`pal / k0 / tok`) | PDAC Collisions / Remaps / Bails | `inv3` `GhostU8` Forced Block Fallbacks | Takeaway |
|---|---|---|---|---|---|
| `dense_multilingual_utf8` (all `0x20..0x7E`, `0x80..0xBF`, `0xC2..0xF4` active; ~50 free bytes) | `OK` | `50.4% / 0.0% / 49.6%` | `0 / 0 / 0` | `0` | Explicit arbitrary-code `codes[]` palette works seamlessly on dense UTF-8 (`0` collisions)! |
| `ascii_with_20_fixed_blocks` (`BTYPE=01` fixed blocks emitting ASCII) | `OK` | **`76.9% / 0.0% / 23.1%`** | **`0 / 0 / 0`** | **`20 / 20` blocks!** | **Kills `inv3` `GhostU8`:** Huffman-trapped `PAL_COLL` handles fixed blocks with 0 traps; header-only `GhostU8` collapses on every fixed block! |
| `ascii_to_256B_thrash_storm` (ASCII → 256B binary thrash) | `OK` | `6.8% / 0.0% / 93.2%` | `1 / 0 / 1` | `1` | Thrash guard + monotonic bailout cleanly caps overhead at 1 collision. |
| `short_hist_100_malformed_d101` (`o_1 = 100`, `dist = 101` at `pos = 0`) | `ERR` | `19.7% / 0.0% / 80.3%` | `0 / 0 / 0` | `bot_in_pal = true`! | Proves `.bot` reaches Palette in Pass 1 on malformed streams → `Err`, NEVER `assert!`! |

---

## 4. Multi-Member, `ISIZE` Bomb, `ContinueFront` & `FallbackTokenU16` Edge-Case Matrix

| Edge Case | Unified Palette (`stream`) | `SF-TOK` (`fresh`/`stream`) | `FD-PR` (`fresh`) | `Adaptive TailPhi` | `DIOP-IBP` (`inv2`) |
|---|---|---|---|---|---|
| `0 B` / `1 B` / `17 B` multi-member | **PASS** (stays in `DirectC0`/`Tokens`) | **PASS** | **PASS** (must track `member_base`, never truncate Member 1) | **PASS** (Test 6a verified `0 B` / `1 B`) | **FAIL** (`out.truncate` wipes Member 1; trailer `ISIZE` belongs to last member!) |
| Forged `ISIZE = 4 GiB` bomb on `100 B` gzip | **PASS** (slabs allocated lazily on demand) | **PASS** if using W5 `(gz*32).max(64K)` cap (NOT `inv1`'s `16 MiB` floor!) | **PASS** with W5 cap + spill-on-overflow | **PASS** | **FAIL** (Test 4d: `99.5 MiB` zero-page bridge DoS + lost tail data!) |
| `> 4 GiB` stream (`ISIZE` wraps mod $2^{32}$) | **PASS** | **PASS** (spill chunks past `out.len()` after `thread::scope`) | **PASS** (same spill guard) | **FAIL** unless `Anchor`/`vpos` upgraded to `u64` & `buckets` capped (Test 6c) | **FAIL** (`U_est = 0` → 100% spill + `4 GiB` `memset`!) |
| False-positive `ContinueFront` | **FIX REQUIRED** (`inv5` `cal_enum.rs` cleared `cur_slab_buf` on stop! Keep slab open until certified in `drain_commits`.) | **PASS** (zero ring state to save; don't call `finalize_cmds` before certification!) | **PASS** (same) | **FIX REQUIRED** (pop/defer sentinel anchor before `run_continue`!) | **FAIL** (`ExtendPlan` leaves 0 `out_slices`!) |
| `BTYPE=00` stored `< 32K` / `>= 32K` | **FIX REQUIRED** (`inv4` `probe_dstr.rs` omitted `< 32K` check; `inv5` must chunk `65,535 B` across `480K` slabs) | **PASS** (after fixing `total` flush bug!) | **PASS** | **PASS** (Test 6b verified `0 B` & `17 B` stored) | **PASS** (except `ovf` boundary) |
| `BTYPE=01` fixed block | **PASS** (Huffman-trapped; `0` traps on ASCII!) | **PASS** | **PASS** | **PASS** | **PASS** (once bit-14 fixed to bit-12) |
| `FallbackTokenU16` after Palette bailout | **FIX REQUIRED** (`inv5` must resolve prior slabs first to build 32 KiB `W_fb` and store fallback output separately from `WarmPrefixBuf`!) | N/A | N/A | N/A | **FAIL** on Right Shift (`U_k > G_k`, §2 Bug 4.4) |
| Invalid Huffman / truncated / trailing garbage / `FHCRC` | **PASS** via W5 `repairs::{repaired_tables, repaired_gzip}` + 4-site `EXC` handling | **PASS** once `.unwrap()`s replaced with W5 `Bits` + `repaired_tables` | **PASS** | **PASS** | **FAIL** (bit-14 `SUB` corruption) |

---

## 5. Missing Micro-Probe Executed: Isolated Cachegrind & `objdump` Audit of `PAL_COLL = 1 << 12` in `body_direct_u8`

Every palette inventor (`inv1`, `inv2`, `inv4`, `inv5`) flagged adding `PAL_COLL` inside W5's hot `body_direct_u8` as an **unmeasured provisional register-spill risk** (citing W4's `L1` / `6B` spill regressions of `+0.7M–2.9M Ir`). We closed this gap directly using `probe_body_pal_coll.rs` compiled with `-C target-cpu=x86-64-v3 -C opt-level=3 -C lto=fat -C codegen-units=1` (`#![forbid(unsafe_code)]`) on real calibration `cg_wd-16.json.gz` Chunk 1 (`6,834,118` raw bytes):

| Metric (Chunk 1 isolated, `6,834,118 B`) | W5 `body_direct_u8::<false>` | `body_direct_u8::<true>` (All 4 `PAL_COLL = 1<<12` sites) | Delta |
|---|---:|---:|---:|
| **`Ir` (`Ir/B`)** | `43,041,022` (`6.298`) | **`41,186,417` (`6.027`)** | **`-4.31%` (`-1.85M Ir`)** |
| **`Dr` (data reads)** | `6,629,484` | **`5,918,199`** | **`-10.7%` (`-711K`)** |
| **`Dw` (data writes)** | `2,245,480` | **`2,135,236`** | **`-4.9%` (`-110K`)** |
| **`D1mr` / `D1mw`** | `43,612` / `107,089` | `42,814` / `107,177` | `-1.8%` / `+0.08%` |
| **`DLmr` / `DLmw`** | `16,210` / `105,154` | **`16,210` / `105,154`** | **`0` / `0` (EXACT!)** |
| **`Bc` / `Bcm`** | `5,773,030` / `379,102` | `5,704,514` / `380,228` | `-1.19%` / `+0.30%` |
| **`build_opt_inline` table-build overhead** | `5,639,418 Ir` | `5,681,786 Ir` | **`+42,368 Ir` (`+0.0062 Ir/B`)** |
| **Stack frame (`sub $X, %rsp`)** | `0x68` bytes | **`0x68` bytes** | **`0` bytes** |
| **Total `%rsp` accesses / insns (`objdump`)** | `109` / `1,126` | **`81`** / `1,142` | **`-28` spills** / `+16` cold insns |

**Conclusion:** Monomorphizing `body_direct_u8::<const PAL_TRAP: bool>` with `PAL_COLL = 1 << 12` at all 4 cold `EXC` sites returning `BodyExit::Eob | BodyExit::Collision(u8)` introduces **ZERO register spills, ZERO LLC miss overhead, and `+0.006 Ir/B` table-build cost**. This **CLEARS** the primary integration risk of Huffman-trapped In-Band Palette (`inv1`/`inv4`/`inv5`) and **simultaneously eliminates** any reason to accept `inv3` `GhostU8`'s weaker header-only collision avoidance!

---

## 6. Lean 4 Formalization Obligations for Wave 6 Promotion

Every promoted Wave 6 mechanism maps cleanly onto existing zero-`sorry` Lean 4 modules in `lean/Upigz/` (`Composition.lean`, `Speculative.lean`, `TokenReplay.lean`, `RingLinear.lean`, `Wave5Composition.lean`, `StreamIntegrity.lean`, `BackwardPhi.lean`):

1. **In-Band Byte-Palette (`Upigz/Wave6Palette.lean`):**
   - `palette_homomorphism_exact`: 12-line corollary of `Upigz.Speculative.resolve_map` + `literalsDisjoint`.
   - `immutable_slab_seal_remap_equiv`: Sealing slab $S_1$ and remapping only `W_2` preserves both bytes (`S_1 ++ S_2`) and `extractWindow`.
   - `single_pass_simd_eq_lut_unconditional`: Proves arbitrary-code `resolve_cmp{4,8,16}` (padded with `(codes[0], vals[0])`) equals `PaletteMap.resolveByte` **for ALL incoming `H : Fin n → UInt8`** (including when `H w_r ∈ P`!).
   - `palette_short_history_iff`: Proves that `p_1 >= n` + `nonEmptyRefs` makes `replayTokens_prefix` + `PaletteMap.resolveByte` exact **iff** sequential `resolveLZ77` succeeds on short history $W$ (`W.length = h <= n`), using `Composition.short_history_exactness_from_markers`.
   - `palette_slab_crc_combine`: Immediate corollary of `StreamIntegrity.crc32_combine_fold`.
2. **Selective-`Φ` `SF-TOK` + `Frontier-Direct` (`Upigz/Wave6SfTok.lean`):**
   - `slab_encode_eq_encodeTokens`: Slab-buffered `(lits, cmds)` construction with `S >= 512` equals `TokenReplay.encodeSymbols` (explicitly catching the `total` truncation bug if `outLen` is modeled!).
   - `sftok_mixed_class_equiv`: Folding mixed `{DirectC0, RingFreeTok, BridgePhi}` chunks matches `Deflate.Spec.resolveLZ77` + `crc32_combine_fold` + `short_history_exactness` for **any** `cls : Nat → ChunkClass`.
3. **Optional `Adaptive TailPhi` (`Upigz/Wave6TailPhi.lean`):**
   - `tailPhi_stage2_stage3_exact` & `tailPhi_bailout_exact`: Direct corollaries of `Composition.resolve_compose_extractWindow`, `RingLinear.runRing_extractWindow_eq`, and `BackwardPhi.traceBack_phi_eq_extractWindow`.

---

## 7. Recommended Wave 6 Joint Architecture (Post-Audit)

1. **`stream` mode:** Unified **Huffman-Trapped In-Band Palette over Immutable `512 KiB` Recycled Slabs** (`PAL_COLL = 1 << 12`, bidirectional `patch_lit_table_bidir`, 4-site `EXC` in `body_direct_u8::<true>`, Frontier-Direct `L4` ring on Chunk 0 + frontier chunks, strictly single-pass arbitrary-code `cmp{1,4,8,16}` + un-unrolled `2.22 Ir/B` `lut256` fused with `16 KiB` L1-hot `crc32fast`, zero `memset` buffer reuse) — optionally paired with **`SF-TOK` `RingFreeTok`** on the last chunk (`!bounded_by_candidate`) and/or high-thread >LLC memory-bound JSON regimes.
2. **`fresh` mode:** **`SF-TOK` (`RingFreeTok` L1-slab token IR) + `FD-PR` (`Frontier-Direct` into bomb-safe `ISIZE` preallocated `out` with W5 `(gz*32).max(64K)` cap & clean overflow spill + zero-doubling `TokenSlabVec`)** — completely solving `F9` with zero `DIOP-IBP` hazard and zero `2.0 B/B` double-write! Optionally evaluate `Adaptive TailPhi` (with `u64` anchors + capped buckets) ONLY on `>= 512 KiB` dense-binary non-frontier `BridgePhi` chunks.
