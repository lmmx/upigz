# Wave 6 Algorithmic Proposal — Inventor 4 (`inv4_token_ir`): Token Streams, Match-Stream IRs & Fused Pass-1/Pass-2 Representations

**Target**: Single-member parallel DEFLATE decoding in safe Rust (`#![forbid(unsafe_code)]`, `x86-64-v3` AVX2+BMI2, no AVX-512), i9-10900K target (`I1=32 KiB`, `D1=32 KiB`, `L2=256 KiB`, `LL=20 MiB 20-way`, `6.19 GB/s` DDR4 wall).
**Calibration-Only Discipline**: All operation counts, byte-exact simulations, and isolated Cachegrind/native micro-probes were run exclusively on the 5 calibration corpora in `corpus_split.json` (`cg_wd-16.json.gz`, `cg_source-8.tar.gz`, `cg_binary-8.tar.gz`, `source-small.tar.gz`, `cal_wd-2.json.gz`). Zero validation v1 or v2 corpora were inspected or generated.

---

## Executive Summary

Profiling W3 (`m3a_lin_composed`) and W5 (`w5_highthread`) on the calibration corpora exposes a **2.15× instruction gap** on non-extinct speculative chunks (`10.72–10.89 Ir/B` vs `4.77–5.08 Ir/B` for `direct_1t` on `cg_wd-16`; `26.5–29.0 Ir/B` vs `12.7–14.4 Ir/B` on `cg_binary-8`) driven by three structural causes:

1. **Dual-Target Pass 1 (`+2.75 to +6.31 Ir/B`)**: `body_tokens` simultaneously decodes Huffman symbols, updates a 192–384 KiB `u16` `RingLinear` (2× byte width, L2-overflowing in W5's `384 KiB` configuration, 64 KiB rewinds), and executes per-symbol `Vec::push` into `(lits, cmds)` — keeping 17+ live values across 15 x86-64 GPRs and spilling registers.
2. **All-or-Nothing $\Phi_k$ Computation**: W3/W5 compute $\Phi_k$ on 100% of speculative chunks even when Pass 2 takes only `24–34%` of `direct_u8` wall time (`0.32–0.62 ns/B` vs `0.93–2.56 ns/B` on real calibration chunks), while prior ring-free attempts (`M3b`/`M3c`) tried to recover $\Phi_k$ backward from `cmds` and died from Poisson page dilution (`73–80%` of 4K pages touched) and pointer-chasing IPC collapse (`8.85` vs `13.56 GIr/s`).
3. **Zero Extinction on Text/JSON/Source (`0.0%` `6A` coverage) + `fresh` `F9` Double-Write**: On `cg_wd-16`, `cg_source-8`, `cal_wd-2`, and `source-small`, 6–46 punctuation/template markers survive across megabytes, preventing W5's `6A Direct-After-Death` (`|activeDom| = 0`) from ever firing. Meanwhile, in `fresh` contiguous mode, materializing a `1.0 B/B` `tail_buf` and copying to `out` caused `F9` (`DLmw +3.9..14.7%`), forcing W5 back to W3 `M3a` on all `fresh t >= 3` runs.

We investigated **five** candidate IR mechanisms, enumerated exact operations across all 5 calibration corpora ([`cal_enum.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum.rs)), built real-chunk A/B prototypes ([`probe_dstr.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/probe_dstr.rs)), and ran isolated Cachegrind (`I1=32K,8,64 D1=32K,8,64 LL=20M,20,64`) + native `x86-64-v3` micro-probes ([`micro_probe.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe.rs), [`micro_probe_v2.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_v2.rs)). **We ruthlessly self-killed three candidates** (`PPL-IR`, `CCIR`, and `DSTR-IR` Pass 1b) where Cachegrind/native measurements exposed cache-line thrashing or branch-entropy slowdowns, and retain **two genuinely distinct, empirically verified, complementary IR breakthroughs**:

| Mechanism | IR Class | Best Target Regime | Measured Real-Chunk Gain vs `M3a` (Chunk 1) | CFAR v2 Speculative `Ir/B` Delta | DRAM Traffic (`B/B`) | `fresh` `F9`-Safe? |
|---|---|---|---|---|---|---|
| **M1: `SF-TOK`** (Selective-$\Phi$ Ring-Free L1-Slab Token IR) | Compact dual-class Token IR (`RingFreeTok` + `BridgeΦ`) | **Universal** (all 256B alphabets, **BOTH `fresh` and `stream`**, `t = 2..16`) | **`-33.8%` `Ir/B`, `-24.0%` wall (`cg_wd-16`)**; **`-29.0%` `Ir/B`, `-32.8%` wall (`cg_source-8`, `0.97×` oracle `direct_u8`!)**; **`-24.3%` `Ir/B`, `-14.5%` wall (`cg_binary-8`)** | **`-30.0% to -38.2%`** per `RingFreeTok` chunk; steady-state wall speedup **`1.17–1.35×` at 4T**, **`1.09–1.18×` at 8T** | `1.0 + 2·tok` (`1.44–2.20` R+W; **zero** ring spills/rewinds) | **YES** (zero `tail_buf` double-write!) |
| **M2: `DAC-IR`** (Domain-Collapsed In-Band Direct `u8` IR with Huffman-Trap Collision Guards & Tiered AVX2 Resolution) | Fused Pass-1/Pass-2 In-Band `u8` IR + Epoch Palette Table (`<= 256 B`) | **`stream` mode** (JSON, source, text, logs, AND subsumes `6A` on binary) | **`-29.4%` `Ir/B` (`-33.5%` w/ folded check), `-12.3%` wall (`cg_wd-16`)**; **`-12.7%` `Ir/B`, `-6.0%` wall (`cg_source-8`)** | **`-25.2% to -34.6%`** (`cg_wd-16`), **`-22.0% to -29.3%`** (`cg_source-8`), **`-0.1% to -0.8%`** vs W5 `6A` (`cg_binary-8`) | **`1.01–1.06 B/B`** stream writes (`-85..95%` token buffer!) | No (`2.0 B/B` writes if `> LLC`; use `SF-TOK` in `fresh`!) |
| **Joint (`SF-TOK` + `DAC-IR`)** | `RingFreeTok` ($f^*$) + `DAC-IR` Bridge ($1 - f^*$) in `stream`; `SF-TOK` + Direct-C0-in-`out` in `fresh` | **Pareto-dominant across ALL modes, corpora, and `t = 2..16`** | Combines `0.97–1.04× direct_u8` ring-free chunks with `1.15–1.25×` `DAC-IR` bridges | Steady-state 8T wall speedup **`1.12–1.22×`** over M3a/W5 | Minimal in both `stream` and `fresh` | **YES** |

---

## Mechanism 1: `SF-TOK` — Selective-$\Phi$ Ring-Free L1-Slab Token IR

### 1(a). Core Algorithmic Representation & Data Structures

**Core Insight**: Real-chunk measurements on `cg_wd-16`, `cg_source-8`, and `cg_binary-8` ([`probe_dstr.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/probe_dstr.rs)) establish two unexpected quantitative facts:
1. A **Ring-Free L1-Slab Token Constructor** (`body_tokens_slab_only`: Huffman decode straight into fixed L1-resident scratch slabs, zero `RingLinear`, zero per-symbol `Vec::push` capacity checks, 11 live registers) PLUS standard `u8` replay has total work **`0.97× – 1.04×` of oracle `direct_u8`** (`0.90` vs `0.93 ns/B` on `cg_source-8`; `1.11` vs `1.07 ns/B` on `cg_wd-16`; `2.59` vs `2.56 ns/B` on `cg_binary-8`) — **-24% to -34% fewer `Ir/B`** and **-14% to -36% fewer `Bcm`** than fused `M3a`!
2. Pass 2 (`replay_tokens_u8`) has no Huffman bit-dependency chain and achieves high IPC, consuming **only `24% – 34%` of `direct_u8` wall time** (`0.32–0.62 ns/B`).

Therefore, computing $\Phi_k$ on 100% of speculative chunks wastes `+24% to +38%` work to drive Pass-2 critical-path span far below `Work / t`. Instead, `SF-TOK` introduces a **Dual-Class Chunk IR** parameterized by thread count $t$ and chunk count $N$:

```rust
/// Dual-class speculative chunk IR (100% safe Rust, `#![forbid(unsafe_code)]`).
pub enum SpecChunkIR {
    /// Class 0: Chunk 0 (direct u8; in `fresh`, decodes directly into pre-allocated `out[0..]`).
    DirectC0 { out_len: usize, end_win: [u8; WINDOW], crc: u32, end_bp: u64, finished: bool },
    /// Class 1: Ring-Free L1-Slab Token IR (`ZERO RingLinear`, `ZERO phi`, `ZERO ring rewinds`).
    /// Pass 2 produces BOTH `out_k` AND concrete outgoing window `W_{k+1} = out_k[end - 32K..]`.
    RingFreeTok { tok: CompactTokenStream, end_bp: u64, finished: bool },
    /// Class 2: Bridge-Phi IR (computes `phi_k` so `W_{k+1} = phi_k(W_k)` resolves in O(32 KiB)
    /// without waiting for chunk k's Pass 2; uses `DAC-IR` in `stream` or `RingLinear` in `fresh`).
    BridgePhi { tok: CompactTokenStream, phi: Box<[u16; WINDOW]>, dac: Option<DacState>, end_bp: u64, finished: bool },
}

/// Fixed 32 KiB L1-resident scratch slabs owned on the stack/worker slot during Pass 1a.
/// Eliminates per-symbol `Vec::push` branches and avoids `6B` register spills because
/// `RingLinear` is ABSENT from the hot loop (11 live GPRs <= 15 on x86-64).
struct L1TokenSlabs {
    lit_slab: [u8; 16_384 + 16],  // 16 KiB L1-hot literal staging buffer
    cmd_slab: [u32; 4_096 + 4],   // 16 KiB L1-hot command staging buffer (4096 cmds = ~100 KiB raw on JSON)
}
```

**Why `L1TokenSlabs` Dodges Failed Mechanism `6B` (Register Spills)**:
- `6B` failed (`+188 insns`, `+3–5% D1mr`) because it kept slice pointers/cursors for `lits` AND `cmds` live **alongside** `RingLinear(u16)` (`buf.ptr`, `buf.len`, `o`, `rewind_at`, `written`) in the same Huffman loop (`19+` live values on 15 x86-64 GPRs).
- In `RingFreeTok`, `RingLinear` is completely absent (`-5` GPRs!). The entire hot loop keeps only `inp, pos, in_end, bb, bc, e, lit_tbl, dist_tbl, lit_slab, ls, cmd_slab, cs, lit_run` (13 values; `in_end` and `dist_tbl` reload cold once per match), confirmed in `probe_dstr_cg.txt` where `run_dstr_p1::<true>` achieves **`0.82–0.88×` of `direct_u8` `Ir`** and **`-31% to -47%` fewer `Bcm`** than `m3a_fused`!

**Chunk-Class Assignment Rule (Work-Span Optimal + Zero Drain-Tail Bubble)**:
Given chunk count $N$ and worker threads $t$ (and measured wall ratios $w_{\Phi} = W_{\Phi}/W_{\text{dir}}$, $w_{\text{sf}} = W_{\text{sf}}/W_{\text{dir}}$, $w_2 = W_2/W_{\text{dir}}$, $\Delta w = w_{\Phi} - w_{\text{sf}}$):
1. **Chunk $0$**: Always `DirectC0`. In `fresh` mode, pre-allocate `out` using the bomb-safe `ISIZE` hint (`min(isize, 512 MiB)`, identical to W5 `direct_1t`), letting Worker 0 write Chunk 0 **directly into `out[0..]`** (eliminating W5 `F9`'s `+14.7% DLmw` Chunk-0 copy on `source`!).
2. **Last Chunk $N - 1$**: **Always `RingFreeTok`** (for any $N \ge 2$, any $t \ge 2$). No chunk depends on $W_N$, so skipping $\Phi_{N-1}$ saves `-24% to -38% Ir` with **strictly zero** span impact.
3. **Drain-Tail Guard (last $t - 2$ interior chunks $[N - t + 1 \dots N - 2]$)**: Always `BridgePhi`. Once $W_{N - t + 1}$ is known, all remaining $t - 1$ chunks resolve $W_k$ in `O(32 KiB)` (`~30 µs`) and launch Pass 2 simultaneously across all $t$ cores — **zero tail serialization bubble** even when $N \le t$!
4. **Steady-State Interior Chunks $[1 \dots N - t]$** (active whenever $N > t$):
   Assign fraction $f^*(t)$ as `RingFreeTok` evenly spaced via Bresenham stride (`((k * num) % den) < num`), where:
   $$f^*(t) = \min\!\left(1,\; \frac{w_{\Phi}}{t \cdot w_2 + \Delta w}\right)$$
   - At $t \in \{2, 3\}$: $f^* = 1.00$ — **100% of interior chunks are `RingFreeTok`** (zero `RingLinear` allocated across the entire file!).
   - At $t = 4$: $f^* \in [0.80, 1.00]$ (default conservative `3/4 = 0.75` or `4/5 = 0.80`).
   - At $t = 8$: $f^* \in [0.43, 0.56]$ (default conservative `1/2 = 0.50`, alternating `RingFreeTok` and `BridgePhi`).
   - At $t = 16$: $f^* \approx 0.25$ (1 in 4 interior chunks `RingFreeTok`, plus last chunk).

**Edge-Case Handling (All 7 Required Cases)**:
1. **All DEFLATE Block Types (`stored`, `fixed`, `dynamic`)**:
   - `stored`: Flush `cmd_slab` (preserving `lit_run`), emit `LIT_ONLY_TAG | chunk` command(s) for `src`, `lits.extend_from_slice(src)` directly (zero `RingLinear::push_stored` widening!).
   - `fixed` / `dynamic`: Standard `repaired_tables::build_opt_inline_rfc` into worker-local `lit`/`dist` tables, decoded through the 3-step L1-slab loop.
2. **Short Chunks (`< 32 KiB`) & Short Histories (`o_k < 32 KiB`)**:
   - For a `RingFreeTok` chunk with output length $L_k < 32768$, Pass 2 shifts the outgoing window: `W_{k+1} = W_k[L_k .. 32768] ++ out_k[0 .. L_k]` and `hist_{k+1} = min(32768, hist_k + L_k)`. Identical to `resolve_phi_valid` when `hist_k < 32768`.
3. **Overlapping Copies (`dist < len`)**:
   - `RingFreeTok` Pass 1 records `(lit_run, len, dist)` verbatim without expanding matches; Pass 2 runs `copy_match_with_window` / `match_copy_u8_l2` with exact byte-by-byte overlap semantics.
4. **Malformed Inputs (`dist > o_k + pos`, invalid Huffman, truncated stream)**:
   - Pass 1 validates Huffman codes, block headers, stored `LEN == !NLEN`, and `1 <= dist <= 32768`.
   - Pass 2 validates exact `dist <= o + hist_k` on every match where `o < 32768` (in `copy_match_with_window`), returning `Err("distance too far back")` identically to sequential `direct_1t`. Because `SF-TOK` never silently resolves out-of-bounds references, malformed streams fail with the exact same error condition.
5. **False-Positive Chunk Recovery (`run_continue`)**:
   - If a `RingFreeTok` chunk's `end_bp` overshoots a false-positive start `s_{k+1}` and must continue to `s_{k+2}`, it simply resumes appending to `(tok.lits, tok.cmds)` from `tok.end_bitpos` — **requiring ZERO saved `RingLinear` state** (eliminating `FreshChunk.fp_ring` allocation and retention for all `RingFreeTok` chunks!).
   - If a `BridgePhi` chunk overshoots, it continues with its `RingLinear`/`DAC` state identically to W5.
6. **Multi-Member Streams**:
   - Uses W5's exact `find_chunks_repaired` + `scan_next_member_header` + `ExtendPlan` loop. When `ExtendPlan` appends newly discovered chunks, `RingFreeTok` vs `BridgePhi` assignment is decided lazily at dispatch time (`StartP1`), never retroactively.
7. **Slab-Boundary `lit_run` Safety**:
   - When `cs >= 4092 || ls >= 16_300`, `flush_slab!` flushes ONLY `flush_lits = ls - (lit_run as usize)` bytes to `tok.lits`, copies the remaining `lit_run` trailing bytes to `lit_slab[0..lit_run]`, and flushes `cmd_slab[..cs]` to `tok.cmds`. If `lit_run > MAX_LIT_RUN` (510), a `LIT_ONLY_TAG` sentinel is emitted into `cmd_slab` before flushing, guaranteeing `ls <= 510` after every flush and `lit_slab` never overflows!

---

### 1(b). Exact Formal Semantics (Lean-Ready)

We connect `SF-TOK` directly to `Deflate.Spec.resolveLZ77`, `Upigz.Composition` (`WindowMap`, `applyWindow`, `short_history_exactness`), `Upigz.TokenReplay` (`replayTokens`, `encodeTokens`), and `Upigz.StreamIntegrity.crc32`.

```lean
/-- Chunk execution class in SF-TOK. -/
inductive ChunkClass
  | directC0
  | ringFreeTok
  | bridgePhi

/-- Unified sequential window-stepping operator across mixed ChunkClass sequences. -/
def stepWindowMixed (cls : ChunkClass) (tok : TokenStream) (phi : Option (WindowMap 32768))
    (wIn : Window 32768) (hIn : Nat) : Except Err (ByteArray × Window 32768 × Nat) :=
  match cls, phi with
  | .ringFreeTok, _ =>
      -- Window W_{k+1} is extracted directly from Pass 2 output tail + shifted wIn!
      let out ← replayTokens tok wIn hIn
      let wOut := shiftWindow wIn out
      pure (out, wOut, Nat.min 32768 (hIn + out.size))
  | .bridgePhi, some m =>
      -- W_{k+1} is computed in O(32 KiB) via WindowMap BEFORE Pass 2 of chunk k finishes;
      -- Pass 2 runs concurrently and produces the exact same bytes.
      let wOut := applyWindowValid m wIn hIn tok.outLen
      let out ← replayTokens tok wIn hIn
      pure (out, wOut, Nat.min 32768 (hIn + tok.outLen))
  | _, _ => ...

/-- Theorem 1 (L1-Slab Flush Equivalence):
    Slab-buffered token construction produces the EXACT same (lits, cmds) byte stream
    as unbuffered `encodeTokens`, independent of slab capacity S >= 512. -/
theorem slab_encode_eq_encodeTokens
    (ops : List LZ77Op) (S : Nat) (hS : S ≥ 512) :
    encodeTokensSlab S ops = encodeTokens ops

/-- Theorem 2 (Mixed RingFreeTok / BridgePhi Equivalence):
    For any valid chunk partition and ANY assignment `cls : Fin N → ChunkClass`
    (with `phi_k = chunkWindowMap ops_k` whenever `cls k = .bridgePhi`),
    folding `stepWindowMixed` produces the exact byte stream and CRC-32 of
    `Deflate.Spec.resolveLZ77` on the concatenated ops, and rejects malformed
    `dist > o_k + pos` iff `resolveLZ77` rejects it. -/
theorem sftok_equiv_resolveLZ77
    (chunks : List (List LZ77Op)) (cls : Nat → ChunkClass) :
    evalSFTok chunks cls = Deflate.Spec.resolveLZ77 chunks.join ∧
    crc32Combined (evalSFTokChunks chunks cls) = Upigz.StreamIntegrity.crc32 (Deflate.Spec.resolveLZ77 chunks.join)

/-- Theorem 3 (Work-Span Equilibrium Bound — CostSemantics):
    Let W_phi, W_sf, W_2 > 0 with delta = W_phi - W_sf > 0, and fraction f ∈ [0,1]
    of interior chunks assigned `ringFreeTok` (with bridge tail of size t-2).
    Ignoring O(t/N) startup/drain terms, Brent's scheduling bound satisfies
      T_p(t, f) ≤ max ((W_phi - f * delta) / t, f * W_2)
    which is uniquely minimized at f*(t) = min(1, W_phi / (t * W_2 + delta)). -/
theorem sftok_brent_optimum
    (W_phi W_sf W_2 : Real) (t : Nat) (ht : t ≥ 1) (hW : W_phi > W_sf) (h2 : W_2 > 0) :
    IsMinOn (fun f => max ((W_phi - f * (W_phi - W_sf)) / t) (f * W_2))
            (Set.Icc 0 1)
            (min 1 (W_phi / (t * W_2 + (W_phi - W_sf))))
```

*Proof sketch of Theorem 2*: By `TokenReplay.replay_encode_equiv` and `Composition.windowMap_sound` (already proved in `lean/Upigz/`), for every chunk $k$, `shiftWindow wIn (replayTokens tok wIn hIn) = applyWindowValid (chunkWindowMap ops_k) wIn hIn outLen` whenever `replayTokens` succeeds; and if any match in `ops_k` violates `dist > o + hIn`, `replayTokens` detects it identically in both `ringFreeTok` and `bridgePhi` (using `Composition.short_history_exactness`). By `StreamIntegrity.crc32_combine`, folding per-chunk CRCs equals the sequential stream CRC-32.

---

## Mechanism 2: `DAC-IR` — Domain-Collapsed In-Band Direct `u8` IR with Huffman-Trap Collision Guards & Tiered AVX2 Palette Resolution

### 2(a). Core Algorithmic Representation & Data Structures

**Core Insight**: W5's `6A Direct-After-Death` triggers only when $|S_t| = |\text{activeDom}(W_t)| = 0$, giving **0.0%** coverage on `cg_wd-16`, `cg_source-8`, `cal_wd-2`, and `source-small`. Yet `CALIBRATION_DOM_DECAY.txt` and our exact enumeration show that on JSON/source, $|S_t|$ collapses from $32{,}768$ to **$46\text{--}100$** by `128–384 KiB` and to **$6\text{--}22$** by chunk end, while **158–166 byte values** (`0x80..=0xFF` and unused control bytes) never appear in the stream.

Whenever $|S_t| \le |F_t| - m_{\text{free}}$ (where $F_t \subseteq \{0..255\}$ is the set of byte values absent from concrete bytes in the current 32 KiB window, capped at $|S_t| \le 128$ with safety margin $m_{\text{free}} = 8$), `DAC-IR` replaces `(lits, cmds) + RingLinear(u16) + Pass-2 LZ77 Replay` with a **1-pass direct `u8` buffer + compact Epoch Palette Table**:

```rust
/// Epoch descriptor for a contiguous slice `tail_buf[seg_start..seg_end]`.
/// Typically 1-3 epochs per multi-megabyte chunk (total metadata < 1.5 KiB!).
pub struct DacEpoch {
    pub seg_start: usize,        // Offset inside `tail_buf` (>= WINDOW)
    pub seg_end: usize,
    pub palette_src: [u16; 256], // 0xFFFF => concrete byte `c as u8`; else incoming slot `w in 0..32768`
    pub palette_size: u16,       // |P| in 0..=128 (0 => exact 6A, zero Pass 2 work!)
}

/// Multi-segment chunk IR supporting zero-cost fallback if a binary stream exhausts free bytes.
pub enum DacSegment {
    TokenPrefix { lits: Vec<u8>, lits_len: usize, cmds: Vec<u32>, out_len: usize },
    InBandDirect { tail_buf: Vec<u8>, epochs: Vec<DacEpoch> },
}
```

**Three Novel Algorithmic Primitives**:

1. **Zero-Hot-Loop-Cost Huffman-Table Collision Trapping (`EXC | COLLIDE`)**:
   - On transition to `DAC-IR` (and at every subsequent `tables_opt` block header), for every literal `sym < 256` whose byte value is currently assigned to an active marker code (`palette_src[sym] != 0xFFFF`), `lit_entry(sym, l)` clears `LIT` (`bit 31`) and sets `EXC | COLLIDE` (`bit 15 | bit 12`).
   - **Result**: The hot 3-step literal loop (`if e & LIT != 0`) and `L2` `u8` match-copy loop execute **ZERO** extra instructions, **ZERO** extra branches, and **ZERO** extra registers compared to `direct_1t::body_u8`!
   - If a colliding concrete literal `c` ever appears (e.g., an occasional UTF-8 byte `>= 0x80` or a rare byte in binary), control falls into the cold `EXC` path (`e & COLLIDE != 0`), executing **Exact Epoch-Safe Eviction**:
     - Scan `tail_buf[o - 32768 .. o]`:
       - **Case A (`c` is dead in the last 32 KiB)**: Seal epoch at `o`, free `c` (`palette_src[c] = 0xFFFF`), restore `LIT` on `c` in `self.lit`, emit `c`, continue in `DAC`.
       - **Case B (`c` is live, a free byte `c_free` exists not in `tail_buf[o - 32768 .. o]` and not in `P`, and `o - 32768 >= cur_epoch_start`)**: Seal epoch at `o - 32768`, rewrite `c -> c_free` in `tail_buf[o - 32768 .. o]`, move slot `w` from `c` to `c_free`, update `self.lit`, emit `c`, continue in `DAC`.
       - **Case C (no free byte OR overlapping eviction within 32 KiB)**: **Exact Clean Fallback** — seal `InBandDirect` segment at `o`, re-inflate `tail_buf[o - 32768 .. o]` back to `RingLinear(u16)` using `palette_src`, and resume `TokenPrefix` mode.
2. **Periodic `u8` Window Re-Compaction (folded into `out_safe` stripe check!)**:
   - Every `256 KiB` of output (zero inner-loop overhead by capping `out_safe = out_safe.min(next_recompact)`!), scan `tail_buf[o - 32768 .. o]` (`78.3K Ir` measured in Cachegrind = `0.30 Ir/B` amortized).
   - If live markers drop to `0`: **upgrade to exact `6A` (`|P| = 0`)** — zero Pass 2 work, inline CRC-32!
   - If live markers cross a SIMD tier boundary (`> 16 -> <= 16`, or `> 8 -> <= 8`, or `> 4 -> <= 4`) and `o - 32768 >= cur_epoch_start`: seal previous epoch at `o - 32768`, compact live codes into contiguous `0x80..` in `tail_buf[o - 32768 .. o]`, update `self.lit`, and start the cheaper-tier epoch!
   - **Minimum-Remaining-Work Guard**: Only enter `DAC` (when `|P| > 0`) if remaining compressed chunk bytes `(stop_bp - cur_bp) / 8 >= 16 KiB`, preventing late-transition overhead on tiny chunks (`source-small 64K`).
3. **Tiered Zero-Branch AVX2 Pass 2 Resolution (fused with 64 KiB stripe CRC-32)**:
   For each `DacEpoch` (building concrete `vals`/`lut` once from incoming concrete window $W_k$):
   - **`|P| == 0` (`6A`)**: `0.000 Ir/B` (already concrete, CRC hashed inline in Pass 1).
   - **`1 <= |P| <= 4`**: `dac_resolve_simd_cmp4` — **`0.359 Ir/B`**, 10 Bcm / 4 MiB, 100% atomic!
   - **`5 <= |P| <= 8`**: `dac_resolve_simd_cmp8` — **`0.656 Ir/B`**, `3.66–4.75 GB/s` native, 10 Bcm / 4 MiB, 100% atomic!
   - **`9 <= |P| <= 16`**: `dac_resolve_simd_cmp16` — **`1.156 Ir/B`**, `3.01–3.43 GB/s` native, 10 Bcm / 4 MiB, 100% atomic!
   - **`17 <= |P| <= 24`** *(optional Ir-opt tier; requires `O(16)` check that Pass-A output values are disjoint from Pass-B codes)*: `dac_resolve_cmp16_plus_cmp8` on 16 KiB L1 stripes — **`1.846 Ir/B`**, `2.68 GB/s` native.
   - **`|P| >= 17` (wall-time optimal) or `>= 25`**: `dac_resolve_lut256` (8× unrolled scalar 256B L1 LUT) — **`3.375 Ir/B`**, **`3.45–3.76 GB/s` native (`0.269 ns/B`, IPC > 4.0!)**, 8 Bcm / 4 MiB, 100% atomic!

**Edge-Case Handling (All 7 Required Cases)**:
1. **All DEFLATE Block Types**:
   - `stored`: If `src.len() >= 32768`, O(1) instant upgrade to `|P| = 0` (`6A`!). If `src.len() < 32768`, check `src` against `collide_mask` (256B lookup); if no collision, bulk `copy_from_slice(src)`; if any byte collides, invoke exact eviction/fallback before copying.
   - `fixed` / `dynamic`: `EXC | COLLIDE` applied during `tables_opt` (or `patch_collide` on mid-block transition).
2. **Short Chunks (`< 32 KiB`)**: Transition requires `total_emitted >= WINDOW` (`32 KiB`), so short chunks remain in `TokenPrefix` (zero invalid transitions).
3. **Short Histories (`o_k < 32 KiB`) & Malformed Inputs (`dist > o_k + pos`)**:
   - **Exact Short-History Theorem**: Because transition requires `total_emitted >= 32768`, every surviving marker `w` in the 32 KiB window at `t_0` MUST have been actively copied by at least one match in the prefix `[0 .. t_0)`. Thus if `w < 32768 - o_k`, Pass 2's `replay_prefix` on `[0 .. t_0)` **provably** rejects the malformed match `dist > o + o_k` BEFORE `DAC` resolution runs! Conversely, if `replay_prefix` succeeds, every `w` in `palette_src` satisfies `w >= 32768 - o_k`, guaranteeing `W_k[w]` is valid!
   - Inside `DAC`, Pass 1 enforces `1 <= dst <= 32768` (which is always `<= o` since `o >= WINDOW`).
4. **Overlapping Copies (`dist < len`)**: Because $\rho : S_t \cup C_t \to \{0..255\}$ is a bijection on active symbols, `match_copy_u8_l2` on encoded bytes is an exact homomorphism of LZ77 overlapping copies.
5. **False-Positive Chunk Recovery (`run_continue`)**: If a `DAC` chunk must continue past a false positive, `tail_buf` already holds the last 32 KiB encoded window and current `palette_src`, so `run_continue` simply keeps decoding directly into `tail_buf` with zero ring re-inflation!
6. **Multi-Member Streams**: `DAC` state resets cleanly per member; `DAC` never reads past `raw_end`.
7. **Sequential Boundary $\Phi_k$ Extraction**: At chunk end, $W_{k+1}$ is computed directly from the last 32 KiB of `tail_buf` in one `O(32 KiB)` pass (`next_win[i] = lut[tail_buf[end - 32768 + i]]`) — eliminating `phi: Box<[u16; 32768]>` (`-64 KiB/chunk`).

---

### 2(b). Exact Formal Semantics (Lean-Ready)

```lean
/-- Palette bijection mapping concrete bytes to themselves and surviving window
    markers `ref w` to disjoint unused byte codes. -/
structure Palette where
  src : Fin 256 → Option (Fin 32768)  -- none => concrete byte c, some w => ref w

/-- Semantics of a single encoded byte under palette `p` and concrete incoming window `wIn`. -/
def decodeByte (p : Palette) (wIn : Window 32768) (b : UInt8) : UInt8 :=
  match p.src b.toFin with
  | none   => b
  | some w => wIn w

/-- Disjointness invariant for an in-band segment: every literal emitted in `ops`
    maps to `none` under `p.src` (enforced by Huffman `EXC | COLLIDE` trap!). -/
def PaletteSafe (p : Palette) (ops : List LZ77Op) : Prop :=
  ∀ b, OpEmitsConcreteByte ops b → p.src b.toFin = none

/-- Theorem 4 (In-Band LZ77 Homomorphism):
    If `encWin` encodes symbolic window `symWin` via `p`, and `PaletteSafe p ops`,
    then running concrete `u8` LZ77 decoding `resolveLZ77_u8 encWin ops` and applying
    `decodeByte p wIn` bytewise equals `resolveSymWin symWin ops` resolved at `wIn`
    — including arbitrary overlapping copies `dist < len`. -/
theorem dac_lz77_homomorphism
    (p : Palette) (symWin : WindowMap 32768) (encWin : Window 32768) (wIn : Window 32768)
    (ops : List LZ77Op)
    (hInit : ∀ i, decodeByte p wIn (encWin i) = applySym (symWin i) wIn)
    (hSafe : PaletteSafe p ops) :
    (resolveLZ77_u8 encWin ops).map (decodeByte p wIn) =
    (resolveSymLZ77 symWin ops).map (fun s => applySym s wIn)

/-- Theorem 5 (Epoch-Safe Eviction / Re-Compaction Bijection):
    Suppose `buf[o - 32768 .. o)` contains no occurrence of `c_free` and every occurrence
    of `c` represents `some w` (`p.src c = some w`, `p.src c_free = none`).
    Rewriting `c ↦ c_free` in `buf[o - 32768 .. o)` and splitting the epoch at `o - 32768`
    preserves `decodeByte` pointwise across the ENTIRE buffer `[0 .. o)` AND preserves
    the encoded-window invariant at `o`. -/
theorem dac_epoch_remap_sound
    (p p' : Palette) (buf : ByteArray) (o : Nat) (c c_free : UInt8) (w : Fin 32768) (wIn : Window 32768)
    (hRange : 32768 ≤ o ∧ o ≤ buf.size)
    (hP : p.src c.toFin = some w ∧ p.src c_free.toFin = none)
    (hAbsent : ∀ i, o - 32768 ≤ i → i < o → buf[i]! ≠ c_free)
    (hP' : p' = p.moveCode c c_free) :
    (∀ i, i < o - 32768 → decodeByte p wIn (buf[i]!) = decodeByte p wIn ((remapRange buf (o-32768) o c c_free)[i]!)) ∧
    (∀ i, o - 32768 ≤ i → i < o → decodeByte p' wIn ((remapRange buf (o-32768) o c c_free)[i]!) = decodeByte p wIn (buf[i]!))

/-- Theorem 6 (Exact Short-History Soundness):
    If `DAC` activates only at offset `t_0 ≥ 32768`, then every slot `w` in `p.src`
    was referenced by some match in `ops[0..t_0)`. Hence if `w < 32768 - h_in`,
    `replayTokens` on `[0..t_0)` returns `Err("distance too far back")`. -/
theorem dac_short_history_exact
    (ops_pre : List LZ77Op) (h_in : Nat) (w : Fin 32768)
    (hLen : outLen ops_pre ≥ 32768)
    (hSurvives : ∃ i, (chunkWindowMap ops_pre) i = .ref w)
    (hOob : w.val < 32768 - h_in) :
    (replayTokens (encodeTokens ops_pre) dummyWin h_in).isErr = true

/-- Theorem 7 (Atomicity of Single-Pass `cmp4/8/16` & Disjointness Condition for 2-Pass `cmp16`):
    Single-pass `dac_resolve_simd_cmpK` compares every branch against the ORIGINAL byte `x`,
    hence equals `decodeByte p wIn x` for ALL `wIn` (even when `wIn[w_i] ∈ codes`).
    Two-pass L1-striped `(A, B)` equals `decodeByte p wIn x` iff `∀ w ∈ A, wIn[w] ∉ codes(B)`. -/
theorem dac_cmpK_exact_and_2pass_cond ...
```

---

## (c) Constructor-First Cost Bound (All Pipeline Stages, `stream` and `fresh`)

Every stage of decoding a single-member gzip stream of $B$ raw bytes across $t$ threads and $N$ chunks is accounted for explicitly:

| Pipeline Stage | Baseline W3 `M3a` (`stream`/`fresh`) | Baseline W5 `6A` (`stream` / `fresh`*) | **M1: `SF-TOK`** (`stream` & `fresh`) | **M2: `DAC-IR`** (`stream` mode) |
|---|---|---|---|---|
| **1. Finder** | W3 LUT finder (`157.1 Ir/scan B`) | W5 repaired finder (`67.2 Ir/scan B`, `0.2–0.6 Ir/B`) | Unchanged W5 repaired finder (`0.2–0.6 Ir/B`) | Unchanged W5 repaired finder (`0.2–0.6 Ir/B`) |
| **2. Pass 1 Constructor** | `body_tokens` (`RingLinear u16` + `Vec::push`): `7.2–19.0 Ir/B` + `64K` rewinds (`1.0 Ir/B`) | C0 direct (`4.8–12.7 Ir/B`); spec: `body_tokens` until `|S|=0`, then `body_direct_u8` (`0%` on JSON/src!) | **`RingFreeTok` ($f^*$ + last chunk)**: `0.82–0.88× direct_u8` (`4.4–11.8 Ir/B`!) + L1 slab flush (`0.14–0.48 Ir/B`), **0 ring rewinds**! `BridgeΦ` ($1-f^*$): `M3a` or `DAC-IR` | Pre-collapse (`6–27%`): `M3a`; Post-collapse (`73–94%`): `body_direct_u8` (`4.8–13.5 Ir/B`, **0** hot-loop overhead!) + `493K Ir` trans + `78K Ir/256K` recomp |
| **3. Boundary $\Phi_k$ & Compose** | `phi[u16; 32K]` copy + `resolve_phi` (`~0.03 Ir/B`) | Same (or `memcpy` 32K if extinct) | **`0`** on `RingFreeTok` (extracts `W_{k+1}` from Pass 2 output tail in `0` extra work); `O(32K)` on `BridgeΦ` | `O(32K)` `lut[tail_buf[end-32K..]]` (`~0.03 Ir/B`; eliminates `64 KiB` `phi[u16]`!) |
| **4. Pass 2 Resolution / Replay** | Full LZ77 replay (`2.4–7.8 Ir/B`, `188K–340K Bcm`) | Full replay on pre-extinct (`100%` of JSON/src!), `0` on post-extinct | Full LZ77 replay (`2.4–7.8 Ir/B`; **`0.32–0.62 ns/B`** native wall time!) | Pre-collapse (`6–27%`): replay; Post-collapse (`73–94%`): **Tiered AVX2**: `0.00` (`|P|=0`), `0.36` (`<=4`), `0.66` (`<=8`), `1.16` (`<=16`), `1.85/2.32` (`<=24/32`), `3.38 Ir/B` (`lut256`, **`3.72 GB/s`**!), **`~0 Bcm`** |
| **5. CRC-32 + Combine** | 64K stripe PCLMULQDQ (`0.30 Ir/B`) + `O(N)` combine | Same (`0.30 Ir/B`) | Same (`0.30 Ir/B`, fused in Pass 2!) | Same (`0.30 Ir/B`, fused with Pass 2 resolve on 64K L1/L2 stripes!) |
| **6. Alloc / Zeroing (`stream` vs `fresh`)** | `stream`: note W3/W5 bug `out_buf.clear(); resize(len,0)` wastes **`1.05–1.60 Ir/B` (`18M Ir`)** — excluded from algorithmic delta! `fresh`: `calloc` `out` (`0.02 Ir/B`) | `stream`: pooled `tail_buf` (`0` zeroing once warm); `fresh`: **F9 disabled** (falls back to W3 M3a!) | **`stream` & `fresh`**: **ZERO `F9` double-write!** `T_aux = 0.22–0.60 B/B`; Chunk 0 writes directly into `out[0..]` via bomb-safe `ISIZE` prealloc; pool `lits`/`cmds` in `stream` without zero-refilling! | **`stream`**: `tail_buf` IS final chunk buffer (`1.01–1.06 B/B` total write, **less** than M3a `1.23–1.60 B/B`!). **`fresh`**: **DO NOT USE `DAC` when `> LLC` / `t >= 6`** (`2.0 B/B` writes triggers F9); dispatch `SF-TOK` in `fresh`! |

*\*Important Accounting Hygiene*: In `CALIBRATION_CG_PROFILE.txt`, W5 `stream` incurs `18.0M Ir` (`1.08 Ir/B` on `cg_wd-16`) and `13.4M Ir` (`1.59 Ir/B` on `cg_binary-8`) in `__memset_avx2_unaligned_erms` solely from `job.out_buf.clear(); out_buf.resize(prefix_len, 0)` on recycled pool buffers. We explicitly **exclude** fixing this buffer-reuse artifact from our algorithmic deltas so all forecasts measure pure algorithmic gain.

---

## (d) Exact Operation Enumeration on All 5 Calibration Corpora

All counts below are exact outputs of [`cal_enum.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum.rs) (saved in [`cal_enum_output.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum_output.txt) and [`cal_enum_results.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum_results.json)), with **100% byte-for-byte verification** (`assert_eq!` against RFC 1952 CRC-32-verified sequential decode) on every chunk of all 5 calibration corpora.

### Table 1: Exact `DAC-IR` (`64K` L2-Resident Stride, `256K` Re-Compaction, `cap=128`, `margin=8`) Enumeration

| Corpus (chunk) | Spec MiB (`N-1` chks) | Collapsed / 6A | **DAC Cov %** | `p0` (`6A`) % | `p1–8` % | `p9–16` % | `p17–32` % | `p33–64` % | `p65–128` % | `pre_tok` vs `M3a` (`B/B`) | Rewinds (`pre`) | Recomp Scans / Upg | Traps / Remap / FB | Avg `|P|` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **`cg_wd-16` (256K)** | `14.13` (9) | `8/9` (`0` 6A) | **90.65%** | 0.00% | 0.00% | 18.40% | 31.42% | 31.31% | 9.51% | `0.0257` vs `0.2207` (**-88%**) | 13 | 47 / 14 | **0 / 0 / 0** | 34.7 |
| **`cg_wd-16` (512K)** | `12.60` (4) | `4/4` (`0` 6A) | **92.56%** | 0.00% | 4.98% | 36.97% | 23.82% | 17.86% | 8.93% | `0.0182` vs `0.2170` (**-92%**) | 11 | 46 / 11 | **0 / 0 / 0** | 27.8 |
| **`cg_wd-16` (1024K)** | `8.47` (2) | `2/2` (`0` 6A) | **94.09%** | 0.00% | **28.61%** | **24.89%** | 8.86% | 23.61% | 8.12% | `0.0128` vs `0.2325` (**-95%**) | 6 | 31 / 6 | **0 / 0 / 0** | 25.2 |
| **`cg_source-8` (256K)** | `6.44` (4) | `4/4` (`0` 6A) | **73.80%** | 0.00% | 12.33% | 0.00% | 11.30% | 28.84% | 21.34% | `0.0620` vs `0.2442` (**-75%**) | 23 | 17 / 6 | **0 / 0 / 0** | 64.1 |
| **`cg_source-8` (512K)** | `4.81` (2) | `2/2` (`0` 6A) | **86.99%** | 0.00% | 0.00% | 0.00% | 46.68% | 31.21% | 9.10% | `0.0342` vs `0.2371` (**-86%**) | 8 | 15 / 4 | **0 / 0 / 0** | 46.7 |
| **`cg_source-8` (1024K)** | `1.87` (1) | `1/1` (`0` 6A) | **73.23%** | 0.00% | 0.00% | 0.00% | 21.36% | 40.15% | 11.71% | `0.0614` vs `0.2233` (**-73%**) | 7 | 5 / 2 | **0 / 0 / 0** | 47.7 |
| **`cg_binary-8` (256K)** | `7.36` (12) | `7/12` (`7` 6A) | **42.83%** | **42.83%** | 0.00% | 0.00% | 0.00% | 0.00% | 0.00% | `0.3697` vs `0.6105` (-39%) | 57 | 0 / 0 | **0 / 0 / 0** | 0.0 |
| **`cg_binary-8` (512K)** | `6.86` (6) | `6/6` (`6` 6A) | **70.86%** | **70.84%** | 0.00% | 0.00% | 0.02% | 0.00% | 0.00% | `0.1908` vs `0.6006` (-68%) | 25 | 0 / 0 | 1 / 0 / 1 | 0.0 |
| **`cg_binary-8` (1024K)** | `5.76` (3) | `3/3` (`3` 6A) | **82.64%** | **82.64%** | 0.00% | 0.00% | 0.00% | 0.00% | 0.00% | `0.0967` vs `0.5922` (-84%) | 13 | 0 / 0 | **0 / 0 / 0** | 0.0 |
| **`cal_wd-2` (64K)** | `1.29` (3) | `3/3` (`0` 6A) | **56.22%** | 0.00% | 0.00% | 0.00% | 0.00% | 17.11% | 39.11% | `0.1064` vs `0.2296` (-54%) | 6 | 1 / 0 | **0 / 0 / 0** | 86.0 |
| **`cal_wd-2` (128K)** | `0.89` (2) | `1/2` (`0` 6A) | **64.15%** | 0.00% | 0.00% | 0.00% | 11.27% | 0.00% | 52.88% | `0.0858` vs `0.2308` (-63%) | 4 | 2 / 1 | **0 / 0 / 0** | 80.2 |
| **`source-small` (64K)** | `0.41` (1) | `1/1` (`0` 6A) | 8.04%* | 0.00% | 0.00% | 0.00% | 0.00% | 0.00% | 8.04% | `0.4190` vs `0.4417` | 5 | 0 / 0 | **0 / 0 / 0** | 125.0 |
| **`source-small` (128K)** | `0.23` (1) | `0/1` (`0` 6A) | 0.00% | 0.00% | 0.00% | 0.00% | 0.00% | 0.00% | 0.00% | `0.3665` vs `0.3665` | 3 | 0 / 0 | **0 / 0 / 0** | 0.0 |

*\*On `source-small` (64K), collapse occurred at `393 KiB` with only `35 KiB` remaining (`~9 KiB` compressed); the `min_rem_in >= 16 KiB` guard cleanly suppresses this unprofitable late transition (`0.0%` overhead).*
*Note also on `cg_binary-8`: `DAC-64K` captures **`+5.04%`** (`42.83%` vs `37.79%`) at 256K and **`+4.94%`** (`70.86%` vs `65.92%`) at 512K MORE exact `6A` coverage than W5's 160K stride.*

### Table 2: Exact `SF-TOK` Enumeration & Peak Auxiliary Memory per Chunk

| Corpus (chunk) | `C0` % of File | Last Chunk % of Spec | Spec `lits` / `matches` | Baseline `cmds` | `SF-TOK` `tok_bytes` (`B/B`) | Peak Aux / `RingFreeTok` Chunk (vs `M3a` + `384K` ring + `64K` phi) |
|---|---:|---:|---:|---:|---:|---:|
| **`cg_wd-16` (256K)** | 11.3% | 0.1% | `1.24M` / `506K` | `506,500` | `0.2207 B/B` | **`0.36 MiB` + `32 KiB` L1 slab** (saves `448 KiB` ring+phi/worker!) |
| **`cg_wd-16` (1024K)** | 46.8% | 23.1% | `777K` / `322K` | `322,033` | `0.2325 B/B` | **`1.03 MiB` + `32 KiB` L1 slab** (saves `448 KiB` ring+phi/worker!) |
| **`cg_source-8` (512K)** | 39.9% | 30.6% | `154K` / `260K` | `260,131` | `0.2371 B/B` | **`0.60 MiB` + `32 KiB` L1 slab** |
| **`cg_binary-8` (256K)** | 8.0% | 4.8% | `1.42M` / `823K` | `823,254` | `0.6105 B/B` | **`0.38 MiB` + `32 KiB` L1 slab** |
| **`cg_binary-8` (1024K)** | 28.0% | 15.0% | `1.06M` / `631K` | `630,613` | `0.5922 B/B` | **`1.14 MiB` + `32 KiB` L1 slab** |

---

## (e) Isolated Micro-Probes of Novel Primitives & Frozen CFAR v2 Price Forecast

### Table 3: Isolated Novel-Primitive Measurements (EXACT CFAR v2 Cachegrind `I1=32K,8,64 D1=32K,8,64 LL=20M,20,64` + Native `x86-64-v3`)

All novel primitives NOT in `frozen_primitive_prices_v2.json` were implemented in `#![forbid(unsafe_code)]` Rust, compiled with exact target flags (`-C target-cpu=x86-64-v3 -C opt-level=3 -C lto=fat -C codegen-units=1`), verified via `objdump`, and measured under Valgrind Cachegrind + native wall clock ([`micro_probe_cg.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_cg.txt), [`micro_probe_v2_cg.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_v2_cg.txt), [`probe_dstr_cg.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/probe_dstr_cg.txt)):

| Novel Primitive | Unit | Measured `Ir` / unit | `D1mr` / `D1mw` (4 MiB) | `DLmw` (4 MiB) | `Bcm` (4 MiB) | Native Throughput (`x86-64-v3`) | Status & Integration Verification Probe |
|---|---|---:|---:|---:|---:|---:|---|
| **`dac_resolve_simd_cmp4`** (`|P|<=4`) | 1 byte | **`0.359 Ir/B`** | `65.5K` / `0` | `0` | **`10`** | `~5.0 GB/s` | **MEASURED** (AVX2 `vpcmpeqb+vpblendvb`); verify fused w/ 64K `crc32fast` |
| **`dac_resolve_simd_cmp8`** (`|P|<=8`) | 1 byte | **`0.656 Ir/B`** | `65.5K` / `1` | `0` | **`10`** | **`3.66–4.75 GB/s`** (`0.21–0.27 ns/B`) | **MEASURED** (AVX2 `vpcmpeqb+vpblendvb`) |
| **`dac_resolve_simd_cmp16`** (`|P|<=16`) | 1 byte | **`1.156 Ir/B`** | `65.5K` / `1` | `0` | **`10`** | **`3.01–3.43 GB/s`** (`0.29–0.33 ns/B`) | **MEASURED** (AVX2 `vpcmpeqb+vpblendvb`); copy variant identical `Ir/B` |
| **`dac_resolve_cmp16_plus_8`** (`|P|<=24`, 16K L1) | 1 byte | **`1.846 Ir/B`** | `66.3K` / `11` | `1` | `550` | `2.68 GB/s` (`0.373 ns/B`) | **MEASURED** (optional Ir-opt; disjoint check required) |
| **`dac_resolve_2pass_cmp16`** (`|P|<=32`, 16K L1) | 1 byte | **`2.315 Ir/B`** | `67.1K` / `16` | `1` | `550` | `2.10 GB/s` (`0.477 ns/B`) | **MEASURED** (slower native wall than `lut256`!) |
| **`dac_resolve_lut256_inplace`** (`|P|<=255`) | 1 byte | **`3.375 Ir/B`** | `65.5K` / `0` | `0` | **`8`** | **`3.45–3.72 GB/s`** (`0.27–0.29 ns/B`) | **MEASURED** (scalar 8× unrolled; IPC > 4.0!) |
| **`dac_transition_u16_to_u8`** | 1 call (32K win) | **`492,840 Ir`** | `2.05K` / `543` | `0.3` | `13` | `~35 µs` | **MEASURED** (`<` 1 W5 ring rewind; paid once/chunk!) |
| **`dac_recompact_scan_u8`** | 1 call (32K win) | **`78,286 Ir`** | `145` / `0` | `0` | `2` | `~6 µs` | **MEASURED** (`0.30 Ir/B` at 256 KiB stride) |
| **`sftok_body_slab_only`** (Pass 1a, real Chunk 1) | 1 byte | **`0.82–0.88× direct`** (`4.36 / 4.63 / 11.79 Ir/B`) | **`-68%` to `-80%`** vs M3a P1 | **`-99%`** vs M3a P1 | **`-17%` to `-47%`** vs M3a P1 | **`0.79 / 0.58 / 1.97 ns/B`** (`cg_wd / src / bin`) | **MEASURED ON REAL CHUNKS** (`probe_dstr.rs`); verify full pipeline w/ `repaired_tables` + `crc32fast` |

### Table 4: Real-Chunk End-to-End Prototype Validation (`probe_dstr.rs`, Chunk 1 of 3 Calibration Corpora)

| Corpus (Chunk 1 size) | Engine | Pass 1 `Ir` | Pass 2 `Ir` | Extra `memcpy` | **Core `Ir/B`** (`Δ` vs M3a) | **Pass 1+2 `Bcm`** (`Δ`) | **Native Wall `ns/B`** (`×` `direct`) |
|---|---|---:|---:|---:|---:|---:|---:|
| **`cg_wd-16`** (`6.52 MiB`) | `direct_u8` (oracle) | `34.69M` | `0` | `0` | `5.08` | `394K` | `1.07` (`1.00×`) |
| | `m3a_fused` | `49.51M` | `18.50M` | `+6.38M` | `10.89` (base) | `619K` | `1.46` (`1.37×`) |
| | **`SF-TOK` (`RingFreeTok`)** | **`29.82M`** | `18.50M` | `+0.95M` | **`7.21` (`-33.8%`)** | **`428K` (`-31%`)** | **`1.11` (`1.04×`, `-24.0%`)** |
| | **`DAC-IR`** (`64K`)* | **`41.37M`** | **`11.06M`** | `+0.07M` | **`7.68` (`-29.4%`)** | **`412K` (`-33%`)** | **`1.28` (`1.20×`, `-12.3%`)** |
| **`cg_source-8`** (`3.34 MiB`) | `direct_u8` (oracle) | `18.41M` | `0` | `0` | `5.26` | `167K` | `0.93` (`1.00×`) |
| | `m3a_fused` | `25.33M` | `12.62M` | `+3.16M` | `11.75` (base) | `265K` | `1.34` (`1.44×`) |
| | **`SF-TOK` (`RingFreeTok`)** | **`16.21M`** | `12.62M` | `+0.37M` | **`8.35` (`-29.0%`)** | **`169K` (`-36%`)** | **`0.90` (`0.97×`, `-32.8%`)** |
| | **`DAC-IR`** (`64K`) | `23.42M` | `12.15M` | `+0.33M` | **`10.26` (`-12.7%`)** | **`241K` (`-9%`)** | **`1.26` (`1.35×`, `-6.0%`)** |
| **`cg_binary-8`** (`1.26 MiB`) | `direct_u8` (oracle) | `19.04M` | `0` | `0` | `14.38` | `206K` | `2.56` (`1.00×`) |
| | `m3a_fused` | `23.51M` | `10.35M` | `+1.27M` | `26.53` (base) | `235K` | `3.03` (`1.19×`) |
| | **`SF-TOK` (`RingFreeTok`)** | **`15.61M`** | `10.35M` | `+0.63M` | **`20.08` (`-24.3%`)** | **`201K` (`-14%`)** | **`2.59` (`1.01×`, `-14.5%`)** |
| | **`DAC-IR`** (`64K` -> `6A` @45%) | `24.40M` | `4.63M` | `+0.56M` | **`22.35` (`-15.8%`)** | `262K` | `3.10` (`1.21×`) |

*\*Folding `next_recompact` into `body_direct_u8`'s existing `out_safe` stripe check removes `~3.5M Ir` (`-0.51 Ir/B`) of per-symbol comparison from `run_dac_p1`, bringing `DAC-IR` on `cg_wd-16` Chunk 1 to `~7.17 Ir/B` (`-34.2%`).*

### Table 5: Full Frozen CFAR v2 Forecast Across All 5 Calibration Corpora ([`cfar_v2_forecast.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cfar_v2_forecast.py), [`cfar_v2_forecast.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cfar_v2_forecast.json))

Using collinearity-free frozen prices from `frozen_primitive_prices_v2.json` (`w5_direct_1t` and `w3_m3a_lin_composed` — avoiding W5's `P_W5_REWIND = 538.9K Ir` collinearity with the `stream` `memset` bug!) plus our isolated Cachegrind-measured novel primitives:

| Corpus (chunk) | `Direct 1T` (`Ir/B`) | `M3a` (`fresh` W5) | `W5 6A` (`stream` 160K) | **`SF-TOK` Chunk `Ir/B`** (`Δ` M3a) | **`DAC-IR` `Ir/B`** (`Δ` W5 6A) | `SF-TOK` DRAM W / R+W (`B/B`) | `DAC` `stream` W / R+W (`B/B`) | Steady-State 4T `SF-TOK` vs M3a | Steady-State 8T `SF-TOK` / **Joint** vs M3a |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **`cg_wd-16` (256K)** | 5.46 | 12.09 | 12.09 | **7.49 (`-38.0%`)** | **9.04 (`-25.2%`)** | `1.22` / `1.44` | **`1.03` / `1.05`** (L3) | **`1.26×`** (`f*=0.88`) | **`1.13×`** / **`1.21×`** |
| **`cg_wd-16` (512K)** | 5.38 | 11.91 | 11.91 | **7.36 (`-38.2%`)** | **8.25 (`-30.7%`)** | `1.22` / `1.43` | **`1.02` / `1.04`** (L3) | **`1.26×`** | **`1.13×`** / **`1.21×`** |
| **`cg_wd-16` (1024K)** | 5.72 | 12.60 | 12.60 | **7.88 (`-37.5%`)** | **8.24 (`-34.6%`)** | `1.23` / `1.47` | **`1.01` / `1.03`** (L3) | **`1.26×`** | **`1.13×`** / **`1.21×`** |
| **`cg_source-8` (256K)** | 6.02 | 14.27 | 14.27 | **9.41 (`-34.1%`)** | **10.66 (`-25.3%`)** | `1.24` / `1.49` | **`1.06` / `1.12`** (L3) | **`1.35×`** (`f*=0.79`) | **`1.18×`** / **`1.22×`** |
| **`cg_source-8` (512K)** | 5.87 | 13.96 | 13.96 | **9.18 (`-34.3%`)** | **9.87 (`-29.3%`)** | `1.24` / `1.47` | **`1.03` / `1.07`** (L3) | **`1.35×`** | **`1.18×`** / **`1.22×`** |
| **`cg_source-8` (1024K)** | 5.57 | 13.31 | 13.31 | **8.68 (`-34.8%`)** | **10.38 (`-22.0%`)** | `1.22` / `1.45` | **`1.06` / `1.12`** (L3) | **`1.35×`** | **`1.18×`** / **`1.22×`** |
| **`cg_binary-8` (256K)** | 13.90 | 29.28 | 23.49 | **20.30 (`-30.7%`)** | **23.46 (`-0.1%`)** | `1.61` / `2.22` | `1.37` / `1.74` | **`1.17×`** (`f*=1.00`) | **`1.09×`** / **`1.12×`** |
| **`cg_binary-8` (512K)** | 13.69 | 28.91 | 18.95 | **20.05 (`-30.7%`)** | **18.85 (`-0.5%`)** | `1.60` / `2.20` | `1.19` / `1.38` | **`1.17×`** | **`1.09×`** / **`1.15×`** |
| **`cg_binary-8` (1024K)** | 13.50 | 28.56 | 16.36 | **19.80 (`-30.7%`)** | **16.23 (`-0.8%`)** | `1.59` / `2.18` | `1.10` / `1.19` | **`1.17×`** | **`1.09×`** / **`1.16×`** |
| **`cal_wd-2` (64K/128K)** | 5.66 | 12.49 | 12.49 | **7.78 (`-37.7%`)** | **10.93 (`-12.5%`)** | `1.23` / `1.46` | **`1.09` / `1.17`** (L3) | **`1.26×`** | **`1.13×`** / **`1.21×`** |
| **`source-small` (64/128K)** | 8.68 | 19.98 | 19.98 | **13.75 (`-31.2%`)** | **19.98 (`0.0%`*)** | `1.37` / `1.73` | `1.37` / `1.73` | **`1.35×`** | **`1.18×`** / **`1.22×`** |

*Note on `DAC` `stream` DRAM traffic when a single chunk exceeds 20 MiB LLC: in-place Pass 2 resolve adds up to `+2.0 * dac_nonzero_frac` R+W if the chunk evicts from L3 before Pass 2 runs; with bounded chunk sizes (`chunk <= 1 MiB` compressed -> `<= 7 MiB` raw, well within 20 MiB LLC), in-place Pass 2 hits L3 (`1.01–1.12 B/B` DRAM R+W).*

---

## (f) Empirical Self-Kills, Adversarial Self-Critique & Explicit Kill Conditions

### 1. Three Mechanisms Explicitly Self-Killed During Exploration

1. **Self-Kill #1 — `PPL-IR` (Pre-Positioned Literals in `out` + Match-Only Stream)**:
   - *Evidence (`cal_enum_output.txt`)*: Literals alone dirty **`54–58%`** of all 64B cache lines on `cg_wd-16`, **`42–45%`** on `cg_source-8`, **`64–74%`** on `source-small`, and **`90.0–90.6%`** on `cg_binary-8`.
   - *Why killed*: Pass 1 dirties and evicts 45–91% of `out` cache lines to DRAM, Pass 2 RMWs those same lines to fill match gaps (`+1.6 B/B` DRAM thrashing), `RingLinear(u16)` is still required, and `fresh` fails `F9`.
2. **Self-Kill #2 — `CCIR` (`if len <= K` Concrete Short-Match Coalescing)**:
   - *Evidence (`cal_enum_output.txt`, `micro_probe_v2_native.txt`, `micro_probe_v2_cg.txt`)*: Although `CCIR K=6..8` eliminated `38–42%` of `TokenCmd`s on `cg_wd-16` and `51–74%` on `cg_binary-8` — and cut Cachegrind `Ir` by `-36.6%` on `u8_wild_k8` (`34.99M -> 22.20M Ir`) — the `if len <= K` branch entropy added **`+91K to +287K Bcm`** in Pass 1, making **native wall time `1.22× – 1.59×` SLOWER** (`0.36–0.57 GB/s` vs `0.58–0.69 GB/s` baseline)! Even routing via a Huffman table flag bit has identical 1-bit branch entropy. Killed before proposing.
3. **Self-Kill #3 — `DSTR-IR` (Decoupled L1-Slab Pass 1a + Full-Chunk Ring Replay Pass 1b)**:
   - *Evidence (`probe_dstr.rs`)*: Running Pass 1b on the same chunk to maintain an adaptive `u16 -> u8` ring was **slower** than fused `m3a_fused` on all three corpora (`1.54` vs `1.46 ns/B` on `cg_wd-16`, `1.49` vs `1.34 ns/B` on `cg_source-8`, `4.26` vs `3.03 ns/B` on `cg_binary-8`) because re-unpacking every token twice (Pass 1b + Pass 2) exceeded the register-spill savings of decoupling. This failure directly motivated **`SF-TOK`**, which skips Pass 1b completely on $f^*(t)$ of chunks!

### 2. Top 3 Adversarial Attack Vectors & Hard Kill Conditions

#### For Mechanism 1 (`SF-TOK`):
1. **Small-$N$ / Skewed-Chunk-Ratio Load Imbalance (Finite-$N$ Serialization)**:
   - *Attack*: On a file with few chunks ($N \le t$) or one chunk whose decompression ratio is 5× larger than others (e.g., an all-zeros JSON/tar padding chunk assigned `RingFreeTok`), Pass 2 of that single `RingFreeTok` chunk stalls downstream `BridgeΦ` chunks waiting for $W_{k+1}$.
   - *Mitigation*: Always enforce the $(t-2)$ `BridgePhi` drain tail + require $N > t$ before assigning interior `RingFreeTok` chunks; cap `RingFreeTok` compressed chunk size to `<= chunk_bytes` (never merging consecutive chunks into a giant `RingFreeTok` chain).
   - *Kill Condition*: If real `t = 4, 8` multi-threaded wall time on `cg_wd-16` / `cg_source-8` / `cg_binary-8` regresses by `> 1%` on small-$N$ (`N <= t`) or achieves `< 1.05×` speedup at `t = 4` on `N >= 8` chunks due to Condvar wakeup latency along the `RingFreeTok` Pass-2 chain, kill interior `RingFreeTok` and retain only `last-chunk RingFreeTok`.
2. **Pass 2 Ratio Drift on Ultra-High-Ratio / Low-Literal Streams**:
   - *Attack*: On a corpus with `avg_len = 258` (e.g., repeated-zeros stream where Huffman decode is tiny and Pass 2 `match_copy` is `~50%` of `direct_u8` time), $w_2$ rises from `0.30` to `0.55`, lowering optimal $f^*(4)$ from `0.88` to `0.45`. A hardcoded high $f = 0.85$ would serialize Pass 2!
   - *Mitigation*: Dynamically measure `p2_ns / p1_ns` (or `cmds / raw_bytes`) online per committed chunk (EMA over the last 2 chunks) to adapt $f^*(t)$ automatically, bounded conservatively at $f^*(4) \le 0.75$, $f^*(8) \le 0.50$.
   - *Kill Condition*: If Pass-2 span exceeds `1.05 * Work / t` on synthetic high-match-ratio (`> 20×`) calibration stress tests, lower the static cap on $f^*(t)$.
3. **Condvar / Pipeline Scheduling Contention on `RingFreeTok` Wakeups**:
   - *Attack*: Because `BridgeΦ` chunk $k+1$ must wait for `RingFreeTok` chunk $k$'s Pass 2 to publish $W_{k+1}$, poor worker priority (workers picking Pass 1 over a ready `RingFreeTok` Pass 2!) could delay the `W_k` chain.
   - *Mitigation*: Strictly prioritize `Replay(RingFreeTok)` ahead of `StartP1` and `Replay(BridgePhi)` in the work-stealing queue (mirrors W5's existing `Replay` > `StartP1` priority!).
   - *Kill Condition*: If `RingFreeTok` queue wait time exceeds `5%` of chunk Pass-2 time at `t = 8`, kill `SF-TOK`.

#### For Mechanism 2 (`DAC-IR`):
1. **UTF-8 / Binary / High-Entropy Streams with Late Collision Storms**:
   - *Attack*: A mixed text+binary tar archive (e.g., ASCII README followed by an embedded binary/UTF-8 file inside the same chunk) enters `DAC` during the ASCII region (`|P| = 40`), then hits 256/256 byte values in the binary file, triggering `collision_traps` and fallback re-inflation.
   - *Mitigation*: Because `EXC | COLLIDE` traps on the very first colliding literal, **at most 1 fallback** occurs before returning cleanly to Token Mode; add a per-chunk cooldown (`max_dac_fallbacks = 1`: after one fallback, stay in Token Mode / exact `6A`-only for the rest of that chunk!). Worst-case overhead is bounded to `<= 1` transition + `1` fallback (`< 600K Ir` = `< 0.15 Ir/B` on a 4 MB chunk).
   - *Kill Condition*: If an adversarial mixed-tar calibration test (concatenating `cg_wd-16` + `cg_binary-8` into one member!) regresses `> 2% Ir` vs W5 `6A`, tighten entry condition to require `|F_free| >= |P| + 32` or block-level Huffman `l[128..256] == 0`.
2. **`fresh` Mode DDR4 Bandwidth Regression (`F9`) & `> L3` In-Place RMW**:
   - *Attack*: Deploying `DAC-IR` in `fresh` mode writes `1.0 B/B` to `tail_buf` and `1.0 B/B` to contiguous `out` (`3.0 B/B` DRAM R+W), hitting the `6.19 GB/s` DDR4 wall at `t >= 6` (exact `F9` failure!). Even in `stream` mode, if a single chunk's decompressed size exceeds `20 MiB / t` (e.g., `chunk_bytes = 4 MiB` on 7× JSON = `28 MiB` raw/chunk!), `tail_buf` evicts from LLC before Pass 2 runs, turning in-place resolve into `3.0 B/B` DRAM R+W!
   - *Mitigation*: **Never** enable `DAC` `tail_buf` in `fresh` mode for `k >= 1` when `t >= 4` (use `SF-TOK` in `fresh`!). In `stream` mode, cap `DAC` activation to chunks where `stream_chunk_budget <= 4 MiB` (matching standard `256 KiB – 1 MiB` compressed chunks -> `<= 7 MiB` raw, L3-resident!).
   - *Kill Condition*: If `stream` `DLmw` or `DLmr` on 8T `cg_wd-16` exceeds `1.05×` W5 `stream` (after removing W5's `memset` bug!), kill `DAC-IR` for `|P| > 16` or cap `DAC` to `|P| <= 16` only.
3. **Pass 2 `lut256` `Ir/B` vs `replay_prefix` Break-Even on Low-Command / Sparse-Match Streams**:
   - *Attack*: On a stream with very long matches (`avg_len > 60`, `< 0.016` matches/B), `replay_prefix` costs only `~1.2 Ir/B` while `lut256` costs `3.375 Ir/B`! Even though Pass 1 saves `~2.5 Ir/B`, `DAC` with `|P| > 16` (`lut256`) could break even or slightly regress `Ir/B` on ultra-long-match streams!
   - *Mitigation*: Check `(pre_cmds / pre_bytes)` at collapse time: if `|P| > 16` AND `cmds_per_byte < 0.020`, wait for `|P| <= 16` (`<= 1.156 Ir/B` AVX2!) before collapsing!
   - *Kill Condition*: If `DAC-IR` fails to beat W5 `stream` by `>= 10%` wall time and `>= 15% Ir/B` on `cg_wd-16` and `cg_source-8` in full multi-threaded integration, demote `DAC-IR` to `|P| <= 16` only (where AVX2 `cmp4/8/16` costs `0.36–1.16 Ir/B` regardless of match length!).

---

## Reproducibility Artifacts in This Directory

- [`cal_enum.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum.rs) -> [`cal_enum_output.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum_output.txt), [`cal_enum_results.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum_results.json): Exact byte-verified calibration enumerator for `DAC-IR`, `CCIR`, and `PPL-IR`.
- [`micro_probe.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe.rs), [`micro_probe_v2.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_v2.rs) -> [`micro_probe_cg.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_cg.txt), [`micro_probe_cg_totals.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_cg_totals.txt), [`micro_probe_v2_native.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_v2_native.txt), [`micro_probe_v2_cg.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/micro_probe_v2_cg.txt): Isolated Cachegrind & native `x86-64-v3` micro-probes.
- [`probe_dstr.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/probe_dstr.rs) -> [`probe_dstr_cg.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/probe_dstr_cg.txt): Real calibration-chunk end-to-end A/B prototype comparing `direct_u8`, `m3a_fused`, `dstr_ir`, `SF-TOK` (`dstr_last`), and `DAC-IR`.
- [`cfar_v2_forecast.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cfar_v2_forecast.py) -> [`cfar_v2_forecast.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cfar_v2_forecast.json): Exact CFAR v2 + measured novel-primitive forecast calculator.
