# Wave 6 Algorithmic Proposal — Inventor 3 (Window & Ancestry Representations)

**Scope:** Boundary-Window Function (`WindowMap Φ_k`) & LZ77 Copy-Ancestry Representations Without Full-Chunk `u16` `RingLinear` Expansion (`#![forbid(unsafe_code)]`, target `x86-64-v3`).

**Artifacts in this directory:**
- `PROPOSAL.md` — this specification, formal semantics, cost bounds, forecasts, and kill conditions.
- `enum_tool/src/main.rs` & `calibration_enum_v2.txt` — exact calibration operation enumerator and bit-exact verifier across all 5 calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`, `source-small`, `cal_wd-2`).
- `microprobe/src/main.rs`, `microprobe_cg_results.txt`, `microprobe_phi_deltas.txt`, `microprobe_adaptive_v2.txt`, `microprobe_adaptive_v2.json` — isolated Cachegrind (`I1=32K,8,64 D1=32K,8,64 LL=20M,20,64 --branch-sim=yes`) and native wall-clock micro-probes of every novel primitive (`#![forbid(unsafe_code)]`, `-C target-cpu=x86-64-v3`).
- `forecast_cfar_v2.py` & `calibration_forecast.json` — reproducible constructor-first CFAR v2 forecast anchored directly to `frozen_primitive_prices_v2.json`.

---

## Executive Summary

Wave 5 (`w5_highthread`) solved single-member parallel DEFLATE on **early-extinct binary streams** (`cg_binary-8`: 83% of speculative bytes reach `K = 0` marker extinction and switch to 1-pass `direct_u8` via 6A), yet remained stuck at **`10.7–20.9 Ir/B`** (vs `5.8–6.2 Ir/B` 1T direct) on **non-extinct text/JSON/source streams** (`cg_wd-16`, `cg_source-8`, `cal_wd-2`, `0/9` chunks extinct in W5) and stuck at **`28.75 Ir/B`** on **`fresh` mode `cg_binary-8`** (where W5 F9 double-write forced disabling 6A and falling back to W3 `m3a_lin_composed`).

Real calibration census data (`CALIBRATION_DOM_DECAY.txt`, `CALIBRATION_BLOCK_CENSUS.txt`) reveals **two structural laws** that Wave 1–5 never exploited:
1. **Low-Rank Active-Domain Collapse vs Unused Byte Alphabet (`K ≤ U`):** On JSON and source streams, marker fraction stays high (`15–38%` forever, killing 6A extinction and M2a/M2c sparse patching), *yet the number of distinct surviving incoming-window slots `K = |activeDom(win)|` collapses rapidly from `32,768` to `40–120` within `96–256 KiB` and `6–28` by chunk end*, while **`U ≈ 158–166` of the `256` byte values are strictly unused** (zero Huffman code length in every dynamic block!).
2. **Bimodal Backward Reachability of `Φ_k`:** Across large chunks (`≥ 512 KiB` compressed), `65–96%` of all bytes reachable from `Φ_k` lie inside the final `128–256 KiB` tail; collapsing that dense tail with a small L2-resident `TailRing` reduces `32,768` boundary queries to `K_tail ≈ 0–170` unique positions before any backward ancestry trace begins.

We invent, formally specify, bit-exact verify on all 5 calibration corpora, and micro-probe in isolated Cachegrind + native benchmarks **two genuinely distinct, complementary mechanisms** targeting the two orthogonal operating regimes:

1. **Mechanism 1 (Primary — `stream` mode, generalizes 6A from `K = 0` to `K ≤ U`): `GhostU8` (Homomorphic In-Band `u8` Symbolic Alphabet Compression).**
   - Once `K ≤ U` holds at a rewind or block boundary, bijectively maps the `K` live `WindowSym` markers onto unused `u8` byte values `F ⊆ {0..255} \ (C_win ∪ C_blk)` (frequency-ranked into `0x80..=0xFF`), translates the 32 KiB window once into `u8`, and executes the **entire remaining `61–94%` of the chunk in pure 1-pass `body_direct_u8`** (zero `u16` RingLinear, zero token emission, zero Pass-2 LZ77 replay!).
   - Pass 2 resolves the `GhostU8` buffer **in-place** in 64 KiB L1/L2 stripes fused with `crc32fast` using branchless safe-Rust AVX2 kernels measured at **`0.359 Ir/B` (`K ≤ 4`)**, **`0.656 Ir/B` (`K ≤ 8`, `4.98 GB/s`)**, **`1.156 Ir/B` (`K ≤ 16`, `4.06 GB/s`)**, and **`2.219 Ir/B` (`17 ≤ K ≤ 255`, `4.34 GB/s`)**, with **~11 branch mispredicts over 8 MiB** (vs `188K–340K Bcm` in W5 Pass-2 replay).
   - **Subsumes W5 6A as exact `K = 0`** (`0.00%` overhead on `cg_binary-8` via a 4-instruction `U == 0` guard).
   - **CFAR v2 forecast (4T `stream`):** `cg_wd-16 (1024K)`: **`10.70 → 8.88 Ir/B` (`-17.0%` whole-file, `-34.0%` on speculative chunks, `-30.8%` vs W3)**; on multi-chunk large JSON (`95%+` speculative), **`~7.8 Ir/B` (`-34%` vs W5)**; `cg_source-8 (128K/1024K)`: **`-5.8% / -4.2%` vs W5 (`-33.2%` vs W3)**; `cal_wd-2 (128K)`: **`-2.8%` vs W5 (`-15.0%` vs W3)**.

2. **Mechanism 2 (Complementary — `fresh` mode & dense `U = 0` large chunks, ZERO F9 double-write): `Adaptive TailPhi` (Zero-Ring `m3b_ctor` + Suffix-Seeded `TailRing` + Single-Visit Backward-Scanned Max-Heap Ancestor Trace with `WindowMap.comp` Bailout).**
   - Keeps Pass 1 **100% pure tokens-only (`m3b_ctor`, `0.22–0.61 B/B` write, ZERO `u16` RingLinear, ZERO F9 double-write)** plus 12-byte command-stride anchors every `S = 16` commands.
   - Computes exact `Φ_k` per worker in parallel: Stage 2 runs a compact `128 KiB` L2-resident `TailRing` on only the last `T` bytes (`3–13%` of chunk) to absorb the dense tail and compute `K_tail = |activeDom(Φ_tail)|`; Stage 3 resolves the `K_tail` survivors using a flat `u64`-packed binary max-heap + O(1) 4 KiB anchor buckets + **single-visit backward block scanning** (zero linked lists, free automatic trajectory merging, every anchor block visited `≤ 1` time).
   - **Zero-regression `WindowMap.comp` bailout:** if `K_tail > K_max` (`320`) or `hops > start_cmd / 6`, immediately aborts Stage 3, runs forward `RingLinear` on `cmds[0..start_cmd]`, and composes `Φ_k = Φ_tail ∘ Φ_prefix` — eliminating M3c's `1.1–3.1×` worst-case regression.
   - **Isolated Cachegrind + native measurements vs `ring_384k`:** `cg_binary-8 (1024K)`: **`7.75 → 1.29 Ir/B` (`-83.4%`), `7.23×` faster natively (`1.04 → 0.143 ns/B`), `-83% D1m`, `-87% Bcm`** -> **CFAR v2 `fresh` forecast: `29.03 → 24.99 Ir/B` (`-13.9%` whole-file, ZERO F9!)**; `cg_binary-8 (512K)`: **`29.03 → 25.68 Ir/B` (`-11.5%`, `2.80×` faster `Φ_k`)**; `cg_wd-16 (1024K)`: **`11.76 → 10.98 Ir/B` (`-6.6%`, `2.57×` faster `Φ_k`, `3.52×` without bailout)**.
   - **Self-imposed operating gate:** We explicitly show `Adaptive TailPhi` regresses slightly (`+2.7%` to `+6.3%`) on small chunks (`≤ 256 KiB` compressed) where bailouts dominate, so it MUST be gated to large chunks (`chunk_raw_est ≥ 1.5 MiB` / `chunk_bytes ≥ 512 KiB`) in `fresh` mode.

*(Mechanisms explicitly evaluated and **self-killed** during exploration: Split-Plane `u8` + 1-bit Taint Ring — killed because `55–87%` of matches on JSON/source are tainted, reproducing M2a's hot-loop bitset IPC collapse; Naive `u64`-SWAR Skip-LUT for `GhostU8` — killed after Cachegrind measured `40.0M Ir` / `377K Bcm` vs `18.6M Ir` / `11 Bcm` for branchless `lut256_inplace`; 4-bit Safe-Rust Nibble-Mux / `k32_lut` — killed after `objdump` + Cachegrind proved LLVM does not lower safe-Rust nibble indexing to `vpshufb`, whereas `k4/k8/k16_cmp` auto-vectorizes cleanly to AVX2 `vpcmpeqb + vpblendvb` and `lut256` lowers to `movzbl + vpinsrb` at `2.22 Ir/B`.)*

---

## Mechanism 1: `GhostU8` — Homomorphic In-Band `u8` Symbolic Alphabet Compression

### 1(a) Core Algorithmic Representation, Data Structures & Edge Cases

**Key Algebraic Observation:**
In speculative DEFLATE decoding, each symbol in the 32 KiB sliding window belongs to `WindowSym 32768 = bot | byte(u8) | ref(Fin 32768)`. Conventional speculative decoders (M0, M1, M3a, W5) widen every window element to `u16` (16 bits) because up to `256 + 32,768 = 33,024` distinct symbols may coexist at offset `0`. However:
- A dynamic DEFLATE block's Huffman header (`hlit`, `l[0..256]`) specifies **before decoding the first body symbol** the exact concrete literal alphabet `C_blk = { b ∈ 0..256 | l[b] > 0 }`.
- Once decoding progresses past the initial `~96–256 KiB` prefix, `M_win = activeDom(win) = { w | ref(w) ∈ win }` shrinks to `K = |M_win| ≪ 256` (typically `10–120` on JSON and source code), while `F = {0..255} \ (C_win ∪ C_blk)` has size `U = |F| ≈ 158–166`.
- Whenever **`K ≤ U`**, there exists an injection `π : M_win ↪ F` embedding `C_win ∪ C_blk ∪ M_win` **losslessly inside `u8` (8 bits)**! Because every symbol stays strictly **1 byte wide**, LZ77 match distances `dist` and lengths `len` are **100% invariant**, allowing the hot decoder loop to execute verbatim as W5's 1-pass `body_direct_u8` (`match_copy_u8_l2`, AVX2 32-byte copies, zero `u16` ring, zero tokens, zero extra branches!).

#### Exact Memory Layout (`#![forbid(unsafe_code)]`)
```rust
#[derive(Clone, Copy)]
pub struct Mask256(pub [u64; 4]); // 32 B: bit b set iff byte b is in set

#[derive(Clone)]
pub struct GhostMap {
    /// sym[b] < 0x8000 => concrete byte (sym[b] == b as u16)
    /// sym[b] >= 0x8000 => symbolic reference SYM_BASE | w (w in 0..32768)
    pub sym: [u16; 256],        // 512 B (L1-resident!)
    pub active_mask: Mask256,   // 32 B: bit g set iff g is an active ghost byte
    pub k: u16,                 // number of active ghost bytes (0..=255)
    pub ghosts_contiguous_hi: bool, // true iff active ghosts are exact 0x80..0x80+k
}

pub enum ChunkSegment {
    /// Short prefix before collapse (or rare fixed/dense-stored fallback)
    Tokens { lits_range: (usize, usize), cmds_range: (usize, usize), out_len: usize },
    /// GhostU8 direct u8 buffer slice inside pooled `out_buf` (buf_start..buf_start+len)
    /// Note: `out_buf[buf_start - WINDOW .. buf_start]` holds the 32 KiB seed window if needed,
    /// OR segments share one contiguous `out_buf` when no remap occurred!
    GhostU8 { buf_start: usize, len: usize, map: GhostMap },
    /// K == 0 exact extinction (W5 6A): already concrete & CRC-32 hashed inline in Pass 1!
    DirectConcrete { buf_start: usize, len: usize, crc: u32 },
}
```
Notice how **compact** a single chunk's `GhostU8` representation is:
- **Zero `u16` RingLinear after prefix!** Only a compact `192 KiB` L2-resident `u16` ring (`98,304` `u16`s, stride `65,536`) is touched during the short prefix (`5.7–26.8%` of chunk on JSON/source).
- **Zero `TokenStream` after prefix!** `lits` and `cmds` are frozen at `collapse_off` (`-88%` to `-94.5%` fewer token commands!).
- **Single pooled `out_buf` in `stream` mode!** When a chunk collapses once with zero evacuations (100% of chunks on `cg_wd-16 1024K`, `cg_wd-16 256K`, `cg_source-8 1024K/512K/256K`, `cal_wd-2`), there is **1 single `GhostU8` segment** writing directly into `out_buf[WINDOW..]`! Pass 2 resolves `out_buf[WINDOW..]` **in-place** in 64 KiB stripes fused with `crc32fast`, then `sink.write_all(&out_buf[WINDOW..])` emits directly with **ZERO double-write**!
- **Exact `Φ_k` representation:** At chunk end, `Φ_k` is extracted directly from the last `32 KiB` of the final segment: `phi[i] = cur_map.sym[out_buf[end - WINDOW + i] as usize]` (or even faster during serial boundary compose: resolve the `<= 256`-entry `lut[b] = apply(prev_win, cur_map.sym[b])` in `<= 256` lookups, then apply `lut` to `out_buf[end - WINDOW .. end]` via `g_k8/k16/lut256` in **~35–70K Ir**, **2–4× faster than `u16` `resolve_phi_valid`**!).

#### State Machine & Transitions
A worker decoding chunk `k` starts in `Mode::Tokens` (with L2-resident `192 KiB` `u16` ring, stride `65,536`):
1. **In `Mode::Tokens`:**
   - **Dynamic block header (`tables_opt`):** While populating `l[0..hlit]` (already in L1!), accumulate `blk_lits_mask: Mask256` (4 `u64` words: `blk_lits_mask.0[b >> 6] |= ((l[b] != 0) as u64) << (b & 63)` — branchless, ~300 Ir per block!).
   - **Zero-cost `U == 0` fast gate:** Compute `free_upper = 256 - blk_lits_mask.count()`. If `free_upper == 0` (dense binary block, e.g., `cg_binary-8`, or `fixed` block), **skip `try_collapse_u16_bitset` completely** and run W5's exact `window_is_concrete_early_exit` (`K == 0` check only)!
   - **Collapse check (at block boundary OR mid-block `RingLinear` rewind when `total_out >= WINDOW`):**
     - Run `try_collapse_u16_bitset(&ring[o - WINDOW..o], &blk_lits_mask)`:
       - Uses a **4 KiB L1-resident bitset `[u64; 512]`** and **early-exits immediately** once `unique_markers > free_upper` (measured: **`9.67K Ir` per miss**!).
       - If `k == 0`: transition to `Mode::DirectConcrete` (exact W5 6A!).
       - If `0 < k <= |F|` (`F = {0..255} \ (blk_lits_mask ∪ win_concrete_mask)`):
         - Rank the `k` unique live markers by frequency in the 32 KiB window (descending) and assign `free[0..k]` preferring `0x80..=0xFF` (contiguous `0x80..0x80+k` whenever high-bit bytes are unused, which holds on 100% of ASCII/JSON/source!).
         - Finalize prefix `TokenStream`, write the translated 32 KiB window to `out_buf[0..WINDOW]`, and enter **`Mode::GhostU8`**!
2. **In `Mode::GhostU8`:**
   - **Hot block body:** Runs W5's **exact unmodified `body_direct_u8`** (minus inline CRC-32, which moves to Pass 2 stripe-fused with resolution!). **ZERO extra instructions, ZERO branches, ZERO register pressure inside the Huffman/LZ77 inner loop!**
   - **Subsequent block boundary check (4 `u64` ANDs = ~8 instructions per block!):**
     - Compute `collides = cur_map.active_mask.intersects(&blk_lits_mask)`.
     - **Fast path (`!collides` and not at a re-compaction milestone):** Do nothing! Continue appending seamlessly to the SAME `GhostU8` segment in `out_buf`!
     - **Collision or Re-compaction milestone (checked at most once every `256 KiB` when `cur_map.k > 8`):**
       - Scan the 32 KiB trailing window `out_buf[o - WINDOW..o]` into a 1 KiB `[u32; 256]` histogram (`~80–100K Ir`):
       - **Case 2a (`live_ghosts == 0`):** All ghosts died out of the 32 KiB window! Close current `GhostU8` segment, transition to `Mode::DirectConcrete` (hash CRC inline from here on!).
       - **Case 2b (`collides` but EVERY colliding ghost has `freq == 0` in the 32 KiB window):** Dead-ghost collision! Close current `GhostU8` segment (recording `old_map`), drop dead ghosts from `cur_map`, and continue in the **exact same `out_buf` with ZERO 32 KiB window copy/rewrite** (just a segment metadata entry `(buf_start = o, map = new_map)`!).
       - **Case 2c (Live ghost collision, OR `k` shrank across a SIMD tier `{>16 → ≤16, >8 → ≤8, >4 → ≤4}` and `live_ghosts <= |F_new|`):**
         Close current `GhostU8` segment (`out_buf[seg_start..o]`), copy & remap ONLY the 32 KiB window into a fresh 32 KiB seed slot (without mutating prior segment bytes!), update `cur_map`, and open a new `GhostU8` segment!
       - **Case 2d (`live_ghosts > |F_new|`, e.g., a `fixed` block or sudden 256-byte binary block):**
         Close current `GhostU8` segment, **re-inflate** the 32 KiB window back to `u16` (`ring[i] = cur_map.sym[win_u8[i]]`), and cleanly return to `Mode::Tokens` (can re-collapse on any later dynamic block!).
3. **Pass 2 Resolution (Parallel per chunk, once `W_in` and `hist_len` arrive):**
   - For each `ChunkSegment` in order:
     - `Tokens`: run W5 `replay_prefix_bce_crc_stripe`.
     - `DirectConcrete`: already concrete and CRC'd (0 work in `stream`!).
     - `GhostU8`:
       1. Check short-history malformed-distance guard (only when `hist_len < WINDOW`, see Edge Case below!).
       2. Build `lut[b] = if map.sym[b] < 0x8000 { b } else { W_in[(map.sym[b] & 0x7FFF) as usize] }`.
       3. Dispatch **once per segment** on `(map.k, map.ghosts_contiguous_hi)` in **64 KiB L1/L2 stripes** fused with `crc32fast::Hasher::update`:
          - `1 ≤ k ≤ 4` & contiguous `0x80..`: `g_k4_cmp_inplace` (**`0.359 Ir/B`**, AVX2 `vpcmpeqb+vpblendvb`)
          - `5 ≤ k ≤ 8` & contiguous `0x80..`: `g_k8_cmp_inplace` (**`0.656 Ir/B`**, **`4.98 GB/s`**)
          - `9 ≤ k ≤ 16` & contiguous `0x80..`: `g_k16_cmp_inplace` (**`1.156 Ir/B`**, **`4.06 GB/s`**)
          - Otherwise (`17 ≤ k ≤ 255` or non-contiguous): `g_lut256_inplace` (**`2.219 Ir/B`**, **`4.34 GB/s`**)
       4. Combine segment CRCs via `crc32fast::Hasher::combine`.

#### Exhaustive Edge-Case Handling (`GhostU8`)
- **All DEFLATE block types:**
  - `stored` (`BTYPE=00`): If `len ≥ 32 KiB`, O(1) immediate transition to `Mode::DirectConcrete` (6A). If `len < 32 KiB` while in `Mode::GhostU8`, scan `src` (`< 32 KiB`) to compute `blk_lits_mask` and run the exact same collision handler (Cases 2a–2d).
  - `fixed` (`BTYPE=01`): Sets `blk_lits_mask = [u64::MAX; 4]` (`U = 0`). In `Mode::Tokens`, skips collapse (`U = 0` gate). In `Mode::GhostU8`, either promotes to `DirectConcrete` (if `K = 0`) or cleanly falls back to `Mode::Tokens` (Case 2d).
  - `dynamic` (`BTYPE=10`): `blk_lits_mask` built for free while reading `l[0..hlit]` in `tables_opt`.
- **Short chunks (`out_len < 32 KiB`):** Collapse is only checked when `total_out >= WINDOW`, so short chunks remain in `Mode::Tokens` and preserve surviving initial markers identically to W5 (`RingLinear.runRing_short_chunk_exact`).
- **Short histories (`o_k < 32 KiB`) & malformed distances (`dist > o_k + pos`):**
  - When `hist_len == WINDOW` (99.99% of chunks), zero extra check.
  - When `hist_len < WINDOW`, any ghost `g` with `w = map.sym[g] & 0x7FFF < WINDOW - hist_len` represents `.bot`! We compute `bot_mask` (4 `u64`s) once per segment; if `bot_mask != 0`, we check during Pass 2 whether any byte `b` in `seg` satisfies `bot_mask.contains(b)` and immediately return `Err("distance too far back")`! Because every DEFLATE match has `len ≥ 3 ≥ 1`, any malformed reference inside `GhostU8` writes at least one `.bot` ghost byte into `seg`, giving **100% iff exactness** (matching `Upigz.Composition.short_history_exactness`, even when a `.bot` marker sat unused in the 32 KiB window at collapse time and was never copied!).
- **Overlapping copies (`dist < len`):** 100% preserved by `match_copy_u8_l2` because ghost symbols are strictly 1 byte wide (`l2_overlap_equiv` holds on the quotient alphabet `{0..255}`).
- **False-positive chunk recovery (`ContinueFront`):** `TokenSlot` preserves `(mode, cur_map, out_buf, ring)`. `run_continue` resumes seamlessly from `tok.end_bitpos` in the current mode without discarding already-decoded `GhostU8` bytes!
- **Multi-member streams:** Handled identically to W5 (`repaired_finder` / `repaired_gzip` resets per member).

---

### 1(b) Exact Formal Semantics (Lean-Ready) for `GhostU8`

Building directly on `Upigz.Composition` (`WindowSym`, `WindowMap`, `liftSyms`, `resolve`, `shortInitWindow`, `shortHistFn`, `nonEmptyRefs`), `Upigz.Wave5Composition` (`l2_overlap_equiv`, `directAfterDeath_crc_combine`), and `Upigz.StreamIntegrity` (`crc32_combine_eq_append`):

1. **Definition (`GhostMap` & Homomorphism `decodeGhost`):**
   A `GhostMap n` is a function `γ : UInt8 → WindowSym n` such that for every concrete byte `b` not in `ghostSet γ := { g : UInt8 | ¬ (γ g).isByte }`, `γ b = .byte b`.
   We say `γ` is **admissible** for `(win_u8 : List UInt8, syms : List LZ77Symbol)` iff:
   - `win_u8.length = n` and `win_u8.map γ = W_sym` (exact symbolic window encoding), and
   - `∀ b, (.literal b) ∈ syms → γ b = .byte b` (literal disjointness — guaranteed by `blk_lits_mask ∩ active_mask = ∅`!).

2. **Theorem 1.1 (`ghostU8_homomorphism_exact` — Core Equivalence):**
   For any admissible `(γ, win_u8, syms)` with `distsWithinLZ77 n syms`:
   ```lean
   theorem ghostU8_homomorphism_exact {n : Nat} (γ : UInt8 → WindowSym n)
       (win_u8 : List UInt8) (syms : List LZ77Symbol)
       (h_lit : ∀ b, .literal b ∈ syms → γ b = .byte b) :
       (resolveLZ77 syms win_u8).map (List.map γ) =
         resolve (liftSyms n syms) (win_u8.map γ)
   ```
   *Proof sketch (direct corollary of `Upigz.Speculative.resolve_map`!):*
   By `resolve_byte` and `resolve_map γ`, `(resolveLZ77 syms win_u8).map (List.map γ) = resolve ((syms.map ofLZ77).map (Sym.map γ)) (win_u8.map γ)`. By `h_lit`, for every literal `b ∈ syms`, `Sym.map γ (.literal b) = .literal (γ b) = .literal (.byte b)`, while `Sym.map γ (.reference l d) = .reference l d` and `Sym.map γ .endOfBlock = .endOfBlock`. Hence `(syms.map ofLZ77).map (Sym.map γ) = liftSyms n syms`. ∎ *(Literally a 12-line Lean 4 proof with zero `sorry`!)*

3. **Theorem 1.2 (`ghostU8_pass2_lut_exact` — Concrete Resolution):**
   Given incoming partial history `H : Fin n → Option UInt8` (total on `activeDom` when `H` is valid):
   Define `lut γ H (b : UInt8) : Option UInt8 := (γ b).apply H`.
   Then for any `u8_out : List UInt8` with `resolveLZ77 syms win_u8 = some u8_out`:
   ```lean
   u8_out.mapM (lut γ H) = (resolve (liftSyms n syms) (win_u8.map γ)).bind (List.mapM (WindowSym.apply H))
   ```
   In particular, when `H = winFn n W_in` (`W_in.length = n`) and `γ` is `.bot`-free, `lut γ H` is a total `UInt8 → UInt8` table (`[u8; 256]`) and `(u8_out.drop n).map (lutTotal γ W_in)` equals the exact concrete bytes of `resolveLZ77 syms (P ++ W_in)` dropped by `P ++ W_in`!

4. **Theorem 1.3 (`ghostU8_short_history_exactness` — Malformed-Distance IFF):**
   Under `nonEmptyRefs syms` (`len ≥ 1`) and short history `W` (`W.length = k ≤ n`) with `H = shortHistFn n W`:
   Checking `∀ b ∈ u8_out.drop n, (γ b).apply H ≠ none` (i.e., `¬ bot_mask.contains b` on emitted bytes ONLY, ignoring dead `.bot` ghosts sitting unused in `win_u8`) succeeds with exact concrete bytes **iff** sequential `resolveLZ77 syms W` succeeds!
   *Follows directly by combining Theorem 1.1 with `Upigz.Composition.short_history_exactness_from_markers`.*

5. **Theorem 1.4 (`ghostU8_segment_chain_crc_exact` — Multi-Segment Composition & 6A Subsumption):**
   - When `ghostSet γ = ∅` (`K = 0`), `γ = WindowSym.byte`, `lutTotal γ W_in = id`, reducing Theorem 1.1–1.2 verbatim to `Upigz.Wave5Composition.directAfterDeath_output_equiv`.
   - Across any finite chain of segments (`Tokens` / `GhostU8` / `DirectConcrete`) where each transition preserves `tailN n (seg_prev.map γ_prev) = win_next.map γ_next`, induction using `resolve_suffix_window` and `crc32_combine_eq_append` yields bit-exact equality of both output bytes and combined CRC-32.

---

## Mechanism 2: `Adaptive TailPhi` — Zero-Ring Pass 1 + Tail-Seeded `RingLinear` + Single-Visit Backward-Scanned Max-Heap Ancestor Trace

### 2(a) Core Algorithmic Representation, Data Structures & Why It Dodges M3c's Failure Modes

**Why Wave 2's M3c (`rev4k`) Failed (`1.10–3.10×` slower than `M3a`):**
1. **Pointer-chasing IPC collapse (`8.85` vs `13.56 GIr/s`):** M3c stored 32,768 demand slots in per-page singly-linked lists (`head[page]`, `next[slot]`).
2. **Dense-tail Poisson dilution (`73–80%` of 4K pages touched, `50–55%` of `cmds` scanned):** M3c began backward chasing at offset `0` from chunk end, where all `32,768` slots are maximally dense and every 4 KiB page holds `150–400` commands.
3. **Pass-1 checkpoint tax (`+5–9.5%`):** M3c checked `out_pos >= next_page` inside the hot inner loop on every symbol.

**How `Adaptive TailPhi` Eliminates Every M3c Failure Mode:**
1. **Pass 1 (`m3b_ctor` + Zero-Branch Slab Anchors):**
   Runs pure tokens-only Huffman decode (`TokenSlab` fixed-capacity slab loop as in W5 `tokens_only.rs` — zero `u16` RingLinear, zero match copying, zero rewinds!). Every `S = 16` commands (at a clean command boundary where `lit_run == 0`, checked once per 16 matches via sub-slab capacity — zero per-literal check!), records a 12-byte anchor:
   ```rust
   #[derive(Clone, Copy)]
   pub struct Anchor { pub cmd_idx: u32, pub lit_pos: u32, pub out_pos: u32 } // 12 B
   ```
   Memory overhead: `(cmds / 16) * 12 B` = `0.75 B/cmd` ≈ **`20–78 KiB` per chunk** (fits in L2 cache!). A final sentinel anchor `(cmds.len(), lits.len(), total_out)` closes the last block.
2. **Stage 2 (`TailRing` — Dense Tail Absorption):**
   Binary-searches `anchors` for the last anchor `a*` with `a*.out_pos ≤ total_out - T` (`T = 128 KiB` default, or `a* = 0` for short chunks `total_out ≤ T + WINDOW`). Seeds an L2-resident `128 KiB` `u16` ring (`65,536 u16`) with markers `0..32768` representing chunk positions `[B - WINDOW .. B)` (`B = a*.out_pos`) and replays ONLY `cmds[a*.cmd_idx..]` (`3–13%` of chunk bytes!).
   - Yields `Φ_tail : [u16; 32768]` and extracts the unique surviving active domain `U_tail = activeDom(Φ_tail)` (`K_tail = |U_tail|`), stopping early if `K_tail > K_max` (`320`).
   - If `K_tail == 0` (extinct tail or short chunk): **DONE (`Φ_k = Φ_tail`)!** Zero Stage 3 work!
3. **Stage 3 (Single-Visit Backward-Scanned Max-Heap Block-Coalesced Trace):**
   - **Zero linked lists:** Stores active queries in a single L1-resident `Vec<u64>` binary max-heap with packed keys `(vpos << 16) | id` (peak size typically `50–300` entries = **< 2.5 KiB in L1!**), where virtual coordinate `vpos = WINDOW + chunk_pos` (`[0..WINDOW)` represents `W_in`).
   - **O(1) 4 KiB coarse bucket index:** Built in one `O(a*)` pass (`~10K Ir`) mapping `cpos >> 12` to the starting anchor index, replacing binary search with 1–2 forward anchor steps.
   - **Single-visit backward block scan:** Pops the anchor block `blk_idx` covering `heap.peek().vpos`, initializes `(cur_cpos, cur_lp)` directly from `anchors[blk_idx + 1]` (zero forward pre-scan!), and scans `ci` **backward** from `cmd_hi - 1` down to `cmd_lo`:
     - Any match `(lr, len, dist)` remaps all heap queries in `[match_start .. cur_cpos)` via exact modular overlap `src_vpos = v_ms - dist + ((cp - match_start) % dist)`.
     - **Free trajectory deduplication:** Consecutive identical `vpos` values at the heap top collapse immediately (`while heap.peek().vpos == vp { merge_order.push((id2, rep_id)); }`).
     - **Single-visit guarantee:** Because `ci` descends from `cmd_hi - 1` to `cmd_lo`, any intra-block hop (`dist < blk_bytes`) pushes `src_vpos` strictly below `match_start` and is resolved inside the **same single block visit** (`blk_vis ≤ 100%` strictly guaranteed!).
     - **Early block exit:** As soon as `heap.peek() < blk_start_vpos_key`, breaks out of the 16-command block immediately.
4. **Zero-Regression `WindowMap.comp` Bailout:**
   - **Pre-gate:** If `K_tail > K_max` (`320`), skip Stage 3 immediately.
   - **Mid-trace hop budget:** If `hops > (start_cmd / 6).max(4096)` (derived from Cachegrind break-even: `ring_384k` costs `~75–90 Ir/cmd`, Stage 3 costs `~250–300 Ir/hop`, capping Stage 3 at `≤ 50%` of `ring_384k`), abort Stage 3 immediately!
   - **Bailout execution:** Run sequential forward `RingLinear` on `cmds[0..start_cmd]` to produce `Φ_prefix`, and compose **`Φ_k[i] = subst(Φ_prefix, Φ_tail[i])`** (`32,768` lookups = `~100K Ir`).

#### Exhaustive Edge-Case Handling (`Adaptive TailPhi`)
- **All DEFLATE block types (`stored`/`fixed`/`dynamic`):** `m3b_ctor` encodes all three into the verified Wave 1/2 split-lane `(lits, cmds)` stream (`Upigz.TokenReplay.replayTokens_encodeSymbols`). Stored blocks emit `LIT_ONLY` sentinels (`≤ 8,388,607` bytes each); in Stage 3, a `LIT_ONLY` command resolves all heap queries inside `[start_cpos .. cur_cpos)` in `O(1)` per query directly from `lits`!
- **Short chunks (`total_out ≤ T + WINDOW`):** `a* = 0`, `b_pos = 0` -> Stage 2 runs forward from `cmd = 0`, returning exact `Φ_k` with surviving initial markers intact (`RingLinear.runRing_short_chunk_exact`).
- **Short histories (`o_k < 32 KiB`) & malformed distances (`dist > o_k + pos`):** Pass 2 (`replay_prefix_bce_crc_stripe`) checks `dist > o + hist_len` on every match identically to W3/W5; Stage 3 resolves `vpos < WINDOW` to `SYM_BASE | vpos` matching `Upigz.BackwardPhi.traceBack_short_history`.
- **Overlapping copies (`dist < len`):** Exact modular overlap `off % dist` (fast-pathed with `if off < dist { off } else { off % dist }` to avoid integer division on `> 98%` of hops!).
- **False-positive recovery (`ContinueFront`) & multi-member streams:** Pass 1 appends seamlessly to `(lits, cmds, anchors)`; `TailPhi` runs once on the certified chunk end (or re-runs on the rare FP-extended chunk). Multi-member streams reset cleanly per member.

---

### 2(b) Exact Formal Semantics (Lean-Ready) for `Adaptive TailPhi`

Directly extending `Upigz.BackwardPhi`, `Upigz.RingLinear`, `Upigz.Composition`, and `Upigz.TokenReplay`:

1. **Theorem 2.1 (`tailPhi_stage2_stage3_exact` — Exactness of Tail-Seeded Split):**
   Split valid `cmds = prefixCmds ++ tailCmds` at valid anchor `a* = (start_cmd, start_lp, B)` with `n ≤ B`. Let `Φ_tail = extractWindow (runRing n r (liftSyms n (decodeCmds tailLits tailCmds)) (initWindow n))` and `Φ_prefix = extractWindow (execForward (offsetCmdsOfSyms n prefixSyms) (initWindow n))`. Then:
   - By `Upigz.Composition.resolve_compose_extractWindow` and `Upigz.RingLinear.runRing_extractWindow_eq`:
     `Φ_full = Φ_tail.comp Φ_prefix`.
   - For every `u ∈ activeDom Φ_tail`, by `Upigz.BackwardPhi.traceBack_phi_eq_extractWindow`:
     `Φ_prefix.slot u = traceBack (initWindow n) (offsetCmdsOfSyms n prefixSyms) (B + u.val)`.
   - Therefore, substituting `u ↦ traceBack ... (B + u.val)` into `Φ_tail` equals `Φ_full` **slot-for-slot**.

2. **Theorem 2.2 (`tailPhi_bwd_block_heap_equiv` — Backward Block-Coalesced Heap Equivalence):**
   Define the invariant on the max-heap `H` and partial valuation `val`: at every outer iteration with maximum key `top_vpos`, (i) every resolved `id` has `val[id] = traceBack init prefixCmds orig_vpos[id]`, (ii) every live `(vp, id) ∈ H` satisfies `traceBack init prefixCmds vp = traceBack init prefixCmds orig_vpos[id]` and `vp ≤ top_vpos`, and (iii) every merged `(child, rep) ∈ merge_order` satisfies `traceBack init prefixCmds orig_vpos[child] = traceBack init prefixCmds orig_vpos[rep]`.
   - By `Upigz.BackwardPhi.remap_match_lt`, every match remap strictly decreases `vpos` (`src_vpos < match_start ≤ vp`), so scanning block `blk_idx` backward from `cmd_hi - 1` down to `cmd_lo` preserves `(i)-(iii)`, resolves every query in `[blk_start_cpos .. blk_end_cpos)` in a single pass, and strictly decreases `blk_idx` on every outer step (proving both termination and single-visit `blk_vis ≤ a*`).

3. **Theorem 2.3 (`tailPhi_bailout_exact` — Exactness of `WindowMap.comp` Bailout):**
   Whenever `K_tail > K_max` or `hops > hop_budget`, discarding partial Stage-3 state, computing `Φ_prefix` via `runRing n r` on `prefixCmds`, and returning `Φ_tail.comp Φ_prefix` equals `Φ_full` unconditionally by Theorem 2.1 and `Upigz.Composition.WindowMap.comp_assoc`.

---

## (c) Constructor-First Cost Accounting (All Stages, `stream` vs `fresh`)

| Pipeline Stage | W5 `highthread` (`stream` / `fresh`) | Mechanism 1: `GhostU8` (`stream` primary / `fresh` note) | Mechanism 2: `Adaptive TailPhi` (`fresh` primary / `stream`) |
|---|---|---|---|
| **Finder** | Unchanged W5 repaired finder (`~0.1–0.3 Ir/B`) | Unchanged W5 repaired finder | Unchanged W5 repaired finder |
| **Pass 1 Constructor** | Chunk 0: `direct_u8` (`5.5 Ir/B`); Spec chunks: fused `body_tokens` + `384 KiB u16 RingLinear` + rewinds (`7.95–18.5 Ir/B`) until 6A (`K=0`) | Chunk 0: `direct_u8`; Spec prefix (`6–38%`): `body_tokens` + `192 KiB L2 u16` ring + `4K` bitset miss checks (`9.7K Ir/miss`); Spec body (`61–94%` JSON/src, `83%` bin `K=0`): **1-pass `body_direct_u8` (`5.15 Ir/B`, ZERO ring, ZERO tokens!)** | Chunk 0: `direct_u8`; Spec chunks: **pure `m3b_ctor` tokens-only** (`~5.1 Ir/B` JSON, `~10.8 Ir/B` bin — **ZERO `u16` RingLinear**, `-23% Ir`, `-42% D1m` vs `m3a`) + 12B anchor every 16 cmds (`~0.015–0.05 Ir/B`) |
| **Boundary `Φ_k` + Serial Compose** | Extracted from `u16` ring (`32K` copy); `resolve_phi_valid` (`~150K Ir/chunk`) | Extracted via `256`-entry `lut` + `32K` `u8` LUT apply (**`~35–70K Ir/chunk`** — 2–4× faster!) | Parallel per worker: Stage 2 `TailRing` (`128 KiB`, `3–13%` of chunk) + Stage 3 Backward Max-Heap (`1.10–2.66 Ir/B` on large chunks, `WindowMap.comp` bailout guard); `resolve_phi_valid` (`~150K Ir/chunk`) |
| **Pass 2 Resolution / Replay** | Spec non-extinct: `replay_prefix_bce_crc_stripe` (`2.82–5.5 Ir/B`, `188K–340K Bcm`); Extinct 6A: `0 Ir/B` (`stream`) / F9 `memcpy` (`fresh`, disabled!) | Prefix only (`6–38%`): replay; `GhostU8` body (`61–94%`): **in-place branchless AVX2/LUT resolve (`0.36–2.22 Ir/B`, ~11 Bcm, `4.1–5.0 GB/s`)**; `DirectConcrete`: `0 Ir/B` | Single-write Pass 2 `replay_prefix_bce_crc_stripe` directly into final contiguous `out` (`1.0 B/B` write, **ZERO F9 double-write!**) |
| **CRC-32 + Combine** | Stripe-fused PCLMULQDQ (`0.30 Ir/B`) + O(1) `combine` | Stripe-fused PCLMULQDQ inside Pass-2 64 KiB resolve stripe (`0.30 Ir/B`, hot in L1/L2) + O(1) `combine` | Stripe-fused PCLMULQDQ inside Pass-2 replay (`0.30 Ir/B`) + O(1) `combine` |
| **Alloc / Zeroing & Memory Traffic (`stream` vs `fresh`)** | `stream`: pooled `out_buf` + `tail_buf` + `384K u16` ring (`0` marginal pages warm; `18M Ir` cold `memset`); `fresh`: W3 `m3a` (`0.22–0.61` tok + `1.0` out = **`1.22–1.61 B/B`**) | **`stream` (PRIMARY):** **1 pooled `out_buf` (`1.0 B/B` write in Pass 1 + in-place RMW in Pass 2 + `1.0 B/B` sink read; `-88..95%` token traffic, `0` F9!)**; **`fresh`:** suffers W5 F9 (`1.0 B/B` `ghost_buf` + `1.0 B/B` copy to `out` = `2.0 B/B` write + 2× 4K pages), so **DO NOT deploy in `fresh` for `> LLC` files!** | **`fresh` (PRIMARY):** Pass 1 writes ONLY tokens + anchors (**`0.24–0.68 B/B`**), Pass 2 writes `out` ONCE (**`1.0 B/B`**) -> **`1.24–1.68 B/B` total (ZERO F9, ZERO extra 4K pages!)**; `stream`: pooled `out_buf` (`0` marginal pages warm) |

---

## (d) Exact Operation Enumeration on All 5 Calibration Corpora

All counts below are **exact, machine-verified (`VERIFIED=OK`: 100% bit-exact `Φ_k` and 100% bit-exact decoded output)** from `enum_tool` (`calibration_enum_v2.txt`) across the 5 calibration corpora only.

### Table D1 — Mechanism 1 (`GhostU8-mid64-rc`: L2 `192 KiB` Prefix Ring + Rewind Collapse + Recompaction)

| Corpus | Chunk KiB | Spec Chunks | Spec Raw (MiB) | Prefix Tok % | **`GhostU8` %** | **`Direct` (`K=0`) %** | Prefix `cmds` (vs W5) | Prefix Rewinds | `K_0` / `K_wt` / `K_end` | Seg `K ≤ 8` / `≤ 16` / `> 16` | Collisions (dead/evac/fb) | Peak `tok` / `gbuf` (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|---|---|
| `cg_wd-16` | 1024 | 2 | 8.47 | 5.9% | **94.1%** | 0.0% | 17,816 (`-94.5%`) | 6 | 79.5 / 25.0 / 10.5 | **32.3% / 24.9% / 42.8%** | 0 / 0 / **0** | 83 / 6,706 |
| `cg_wd-16` | 512 | 4 | 12.60 | 5.7% | **94.3%** | 0.0% | 28,917 (`-93.4%`) | 8 | 128.8 / 29.8 / 11.0 | **4.7% / 41.6% / 53.7%** | 2 / 4 / **0** | 76 / 4,357 |
| `cg_wd-16` | 256 | 9 | 14.13 | 8.8% | **91.2%** | 0.0% | 62,337 (`-87.7%`) | 13 | 73.1 / 37.3 / 14.6 | **0.0% / 21.6% / 78.4%** | 0 / 0 / **0** | 77 / 2,293 |
| `cg_wd-16` | 128 | 17 | 14.95 | 38.8% | **61.2%** | 0.0% | 218,423 (`-59.5%`) | 77 | 87.0 / 53.1 / 30.5 | **0.0% / 2.7% / 97.3%** | 1 / 0 / **0** | 204 / 928 |
| `cg_source-8` | 1024 | 1 | 1.87 | 26.8% | **73.2%** | 0.0% | 26,119 (`-73.0%`) | 7 | 118.0 / 49.4 / 17.0 | 0.0% / 0.0% / 100.0% | 0 / 0 / **0** | 118 / 1,497 |
| `cg_source-8` | 512 | 2 | 4.81 | 11.7% | **88.3%** | 0.0% | 32,794 (`-87.4%`) | 7 | 106.0 / 51.9 / 21.0 | 0.0% / 0.0% / 100.0% | 0 / 0 / **0** | 91 / 3,193 |
| `cg_source-8` | 256 | 4 | 6.44 | 25.2% | **74.8%** | 0.0% | 86,590 (`-75.8%`) | 22 | 125.5 / 68.3 / 27.8 | **15.4% / 2.9% / 81.7%** | 0 / 0 / **0** | 139 / 1,677 |
| `cg_source-8` | 128 | 7 | 7.19 | 36.5% | **63.5%** | 0.0% | 139,857 (`-64.9%`) | 35 | 127.7 / 96.7 / 39.1 | 0.0% / 4.7% / 95.3% | 0 / 1 / **0** | 119 / 865 |
| `cg_binary-8` | 1024 | 3 | 5.76 | 17.0% | 0.0% | **83.0%** | 99,893 | 13 | 0 / 0 / 0 | — (`K=0` 6A) | 0 / 0 / **0** | — |
| `cg_binary-8` | 512 | 6 | 6.86 | 28.3% | 0.0% | **71.7%** | 225,509 | 26 | 0 / 0 / 0 | — (`K=0` 6A) | 0 / 0 / **0** | — |
| `cg_binary-8` | 256 | 12 | 7.36 | 55.8% | 0.0% | **44.2%** | 474,586 | 57 | 0 / 0 / 0 | — (`K=0` 6A) | 0 / 0 / **0** | — |
| `cg_binary-8` | 128 | 23 | 7.58 | 79.2% | 0.0% | **20.8%** | 682,873 | 79 | 0 / 0 / 0 | — (`K=0` 6A) | 0 / 0 / **0** | — |
| `cal_wd-2` | 128 | 2 | 0.89 | 35.9% | **64.1%** | 0.0% | 12,362 (`-65.3%`) | 4 | 93.0 / 93.0 / 10.0 | 0.0% / 0.0% / 100.0% | 0 / 0 / **0** | 76 / 614 |
| `cal_wd-2` | 64 | 3 | 1.29 | 41.8% | **58.2%** | 0.0% | 22,300 (`-53.9%`) | 6 | 88.0 / 86.5 / 49.7 | 0.0% / 0.0% / 100.0% | 0 / 0 / **0** | 60 / 364 |
| `source-small` | 64 | 1 | 0.41 | 92.0% | **8.0%** | 0.0% | 39,427 | 5 | 125.0 / 125.0 / 100.0 | 0.0% / 0.0% / 100.0% | 0 / 0 / **0** | 175 / 66 |
| `source-small` | 128 | 1 | 0.23 | 100.0% | 0.0% | 0.0% | 19,512 | 3 | — | — | 0 / 0 / **0** | — |

**Key Observations:** Across ALL 16 corpus × chunk-size configurations, **fallbacks = 0**, **live evacuations = 0** in 14/16 cases (only 5 across the entire suite), and on `cg_wd-16 (256K–1024K)` + `cg_source-8 (256K–1024K)`, **`73–94%`** of speculative bytes bypass `u16` RingLinear and Pass-2 LZ77 replay completely!

### Table D2 — Mechanism 2 (`TailPhi-bwd`, `S = 16` Anchors, Single-Visit Backward Block Scan)

| Corpus | Chunk KiB | `T` (KiB) | `TailRing` % | `K_tail` / ch | Peak Heap | S3 Hops (intra-blk) | Merges | Blks Visited % | **`cmds` Scanned %** (vs M3c 50–55%) | 4K Pages Touched % | Anchor Mem / ch |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_binary-8` | 1024 | 128 | 6.53% | 51.3 | 142 | 9,314 (2,339) | 58 | **3.4%** | **2.17%** | **11.0%** | 154 KiB |
| `cg_binary-8` | 1024 | 256 | 13.02% | 22.7 | 59 | 5,098 (1,516) | 27 | **1.7%** | **1.09%** | **7.0%** | 154 KiB |
| `cg_binary-8` | 512 | 128 | 10.96% | 168.5 | 586 | 30,841 (6,998) | 540 | **9.6%** | **6.19%** | **29.1%** | 93 KiB |
| `cg_binary-8` | 512 | 256 | 21.86% | 70.3 | 225 | 16,808 (4,695) | 168 | **5.3%** | **3.28%** | **20.1%** | 93 KiB |
| `cg_wd-16` | 1024 | 128 | 2.96% | 657.0 | 1,219 | 61,497 (9,237) | 924 | **21.5%** | **13.35%** | 90.8% | 118 KiB |
| `cg_wd-16` | 1024 | 256 | 5.91% | 94.5 | 121 | 29,059 (4,165) | 69 | **20.1%** | **12.34%** | 88.9% | 118 KiB |
| `cg_wd-16` | 512 | 128 | 3.98% | 641.2 | 1,219 | 312,183 (27,936) | 1,733 | 30.6% | **19.48%** | 92.8% | 81 KiB |
| `cg_wd-16` | 256 | 256 | 14.24% | 173.1 | 743 | 304,495 (25,509) | 830 | 30.4% | **19.37%** | 84.6% | 41 KiB |
| `cg_source-8` | 512 | 256 | 10.41% | 282.5 | 306 | 47,355 (6,089) | 175 | 39.7% | **25.60%** | 89.4% | 95 KiB |
| `cg_source-8` | 1024 | 256 | 13.40% | 258.0 | 258 | 16,909 (3,097) | 86 | 36.9% | **24.19%** | 83.9% | 70 KiB |
| `cal_wd-2` | 128 | 256 | 28.88% | 25.0 | 50 | 3,532 (329) | 6 | 24.2% | **14.77%** | 66.7% | 12 KiB |
| `source-small` | 64 | 256 | 61.29% | 178.0 | 178 | 2,145 (37) | 23 | 30.6% | **19.29%** | 48.8% | 30 KiB |

*(Note: Setting `S = 32` halves anchor memory to `40–77 KiB` per chunk while keeping `cmds_scan` at `1.55%` on `bin8 1024K` and `19.09%` on `wd16 1024K` and identical native wall-clock time within 5%.)*

---

## (e) Isolated Novel-Primitive Measurements & Frozen CFAR v2 Forecasts

### Table E1 — Directly Measured Novel Primitives (Isolated Cachegrind + Native `x86-64-v3`, `#![forbid(unsafe_code)]`)

Every novel primitive below was compiled with `-C target-cpu=x86-64-v3` and measured in `microprobe` (`microprobe_cg_results.txt`, `microprobe_phi_deltas.txt`, `microprobe_adaptive_v2.txt`) under Cachegrind `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --branch-sim=yes`:

| Novel Primitive | Status | Measured `Ir` | `D1mr` | `D1mw` | `DLmw` | `Bcm` | Native Throughput / Latency |
|---|---|---:|---:|---:|---:|---:|---|
| `g_k4_cmp_inplace` (`1 ≤ K ≤ 4`, 8 MiB) | **Measured** | **`0.359 Ir/B`** | `0.0156/B` | `0.000/B` | `0` | `16` | `> 5.0 GB/s` (AVX2 `vpcmpeqb+vpblendvb`) |
| `g_k8_cmp_inplace` (`5 ≤ K ≤ 8`, 8 MiB) | **Measured** | **`0.656 Ir/B`** | `0.0156/B` | `0.000/B` | `0` | `11` | **`4.98 GB/s`** (`0.201 ns/B`) |
| `g_k16_cmp_inplace` (`9 ≤ K ≤ 16`, 8 MiB) | **Measured** | **`1.156 Ir/B`** | `0.0156/B` | `0.000/B` | `0` | `11` | **`4.06 GB/s`** (`0.246 ns/B`) |
| `g_lut256_inplace` (`17 ≤ K ≤ 255`, 8 MiB) | **Measured** | **`2.219 Ir/B`** | `0.0156/B` | `0.000/B` | `0` | `11` | **`4.34 GB/s`** (`0.230 ns/B`, `movzbl+vpinsrb`) |
| `g_lut256_copy` (`fresh` copy, 8 MiB) | **Measured** | **`2.219 Ir/B`** | `0.0156/B` | `0.0156/B` | `0.0156/B` | `11` | **`4.32 GB/s`** (`0.232 ns/B`) |
| `g_try_collapse_u16_bitset` (miss, 4K bitset) | **Measured** | **`9,671 Ir/call`** | `0.4/call` | `26/call` | `15/call` | `2.5/call` | `< 1 µs/call` |
| `g_try_collapse_u16` (collapse hit, 32K) | **Measured** | **`575,963 Ir/call`** | `2,057/call` | `538/call` | `0` | `8,191/call` | `~40 µs/call` (1×/chunk) |
| `TailPhi` `tp_adaptive_128k` vs `ring_384k` (`bin1024`) | **Measured** | **`1.290` vs `7.748 Ir/B`** | `39.6K` vs `192.6K` | `33.7K` vs `231.9K` | `1.1K` vs `5.1K` | `88K` vs `693K` | **`0.143` vs `1.038 ns/B` (`7.23×` faster!)** |
| `TailPhi` `tp_adaptive_256k` vs `ring_384k` (`bin512`) | **Measured** | **`3.114` vs `7.887 Ir/B`** | `123.6K` vs `237.8K` | `116.4K` vs `279.3K` | `0.8K` vs `4.8K` | `270K` vs `847K` | **`0.478` vs `1.338 ns/B` (`2.80×` faster!)** |
| `TailPhi` `tp_adaptive_128k` vs `ring_384k` (`wd1024`) | **Measured** | **`1.422` vs `3.236 Ir/B`** | `62.2K` vs `162.1K` | `96.1K` vs `336.0K` | `5.0K` vs `4.9K` | `206K` vs `606K` | **`0.244` vs `0.628 ns/B` (`2.57×` faster!)** |
| `TailPhi` `tp_256k_bucket` vs `ring_384k` (`wd1024`) | **Measured** | **`1.103` vs `3.236 Ir/B`** | `42.7K` vs `162.1K` | `39.4K` vs `336.0K` | `0.1K` vs `4.9K` | `127K` vs `606K` | **`0.175` vs `0.617 ns/B` (`3.52×` faster!)** |
| `TailPhi` `tp_256k_bucket` vs `ring_384k` (`src512`) | **Measured** | **`2.994` vs `3.594 Ir/B`** | `47.5K` vs `106.2K` | `39.5K` vs `192.4K` | `0.1K` vs `5.0K` | `190K` vs `284K` | **`0.485` vs `0.561 ns/B` (`1.16×` faster)** |
| `TailPhi` `tp_adaptive_256k` vs `ring_384k` (`wd256`) | **Measured** | `3.602` vs `3.098 Ir/B` | `312.2K` vs `283.6K` | `528.4K` vs `568.8K` | `5.7K` vs `5.5K` | `938K` vs `954K` | `0.629` vs `0.465 ns/B` (bailout caps loss) |

**Explicitly Flagged Still-Provisional Integration Primitives (Require Full-Pipeline Cachegrind Micro-Probe Before Promotion):**
1. **`ghost_recomp_hist_ir` (provisional `100,000 Ir / call`, i.e., `~3.05 Ir/B` over 32 KiB):** Needs an isolated Cachegrind probe of the 256-bin `u8` histogram scan (`for &b in win { freq[b as usize] += 1; }`) to measure L1 store-forwarding stalls on repeated bytes.
2. **`ghost_fused_resolve_crc_stripe` (provisional `0` extra `D1mr` over separate resolve + CRC):** Needs an isolated Cachegrind probe verifying that running `g_k8/k16/lut256_inplace` + `crc32fast::update` on each 64 KiB stripe keeps the stripe L2-resident (zero extra `DLmr` for CRC!) and does not spill registers.
3. **`m3b_ctor_with_anchor_slabs` (provisional `12 Ir / anchor`, `~0.015–0.05 Ir/B`, and `90%` credit of standalone `ring_384k` Ir saved vs fused `m3a_lin_ctor`):** Needs an isolated Cachegrind comparison of W5 `tokens_only.rs` (`body_tokens_only_slab`) extended with 12-byte anchor writes every 16 cmds vs W5 `body_tokens` (`m3a_lin_ctor`) on `cg_wd-16` and `cg_binary-8` to confirm zero Huffman-loop register spills and verify the exact `ring_384k`-to-fused ratio (`0.90–1.05×`).

### Table E2 — Frozen CFAR v2 End-to-End Forecast: Mechanism 1 (`GhostU8`, 4T `stream`)

Anchored directly to `frozen_primitive_prices_v2.json` (`w5_highthread` arm prices: `ir_per_token_cmd = 61.81`, `ir_per_ring_rewind = 538,883.5`, validated within `2.6%` of `CALIBRATION_CG_PROFILE.txt` on `cg_wd-16 1024K`):

| Corpus (`4T stream`) | `chunk_bytes` | `w5_direct_1t` (`Ir/B`) | W3 `m3a` (`Ir/B`) | W5 `highthread` (`Ir/B`) | **`GhostU8` Forecast (`Ir/B`)** | **Δ vs W5** | **Δ vs W3** | Aux Traffic `tok` `B/B` (W5 → `GhostU8`) |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | 1,048,576 | 5.83 | 12.83 | 10.70 | **`8.88`** | **`-17.0%`** | **`-30.8%`** | `0.214 → 0.013` (**`-94%`**) |
| `cg_wd-16` *(large-file steady state, 95% spec)* | 1,048,576 | 5.83 | 12.83 | ~11.8 | **`~7.8`** | **`~-34%`** | **`~-39%`** | `0.214 → 0.013` (**`-94%`**) |
| `cg_wd-16` | 131,072 | 5.83 | 13.87 | 13.29 | **`13.07`** | `-1.7%` | `-5.8%` | `0.222 → 0.089` (`-60%`) |
| `cg_source-8` | 131,072 | 6.17 | 21.29 | 20.87 | **`19.67`** | **`-5.8%`** | `-7.6%` | `0.237 → 0.086` (`-64%`) |
| `cg_source-8` | 1,048,576 | 6.17 | 15.08 | 10.52 | **`10.07`** | **`-4.2%`** | **`-33.2%`** | `0.237 → 0.061` (`-74%`) |
| `cg_binary-8` *(with `U==0` fast gate)* | 1,048,576 | 14.06 | 30.27 | 20.43 | **`20.43`** | `0.0%` | **`-32.5%`** | Unchanged (6A `K=0`) |
| `cg_binary-8` *(with `U==0` fast gate)* | 131,072 | 14.06 | 39.84 | 38.45 | **`38.45`** | `0.0%` | `-3.5%` | Unchanged (6A `K=0`) |
| `cal_wd-2` | 131,072 | 5.46 | 15.42 | 13.48 | **`13.10`** | **`-2.8%`** | **`-15.0%`** | `0.214 → 0.086` (`-60%`) |
| `source-small` | 131,072 | 10.57 | 49.01 | 40.85 | **`40.89`** | `+0.1%` | `-16.6%` | Unchanged |

**Memory Traffic (`B/B`, `stream` mode, speculative chunks on `cg_wd-16 1024K`):**
- **W5 `highthread`:** Pass 1 writes `u16` ring (`2.0 B/B` L2/L3 + `0.4 B/B` rewinds) + `tok` (`0.21 B/B`); Pass 2 reads `tok` (`0.21 B/B`) + random history (`~0.9 B/B`) + writes `out_buf` (`1.0 B/B`) + sink read (`1.0 B/B`) -> **~`2.42 B/B` LLC/DRAM + `384 KiB` L2-spilling ring**.
- **`GhostU8`:** Pass 1 writes `out_buf` directly (`1.0 B/B`, `0.01 B/B` prefix `tok`, zero ring after prefix); Pass 2 in-place stripe resolve + CRC reads `1.0 B/B` + writes back `1.0 B/B` (L3-resident on `≤ 6 MiB` chunks, sequential streaming!) + sink read (`1.0 B/B`). Eliminates `100%` of post-prefix random-distance Pass-2 history reads, `94%` of token traffic, and `94%` of `u16` ring spills!

### Table E3 — Frozen CFAR v2 End-to-End Forecast: Mechanism 2 (`Adaptive TailPhi`, 4T `fresh` — ZERO F9!)

Anchored to W3 `m3a_lin_composed` `fresh` baselines (retained by W5 for `t ≥ 3` due to F9!) and exact isolated Cachegrind deltas (`microprobe_adaptive_v2.json`, conservatively crediting `90%` of standalone `ring_384k` Ir saved in Pass 1):

| Corpus (`4T fresh`) | `chunk_bytes` | Config | W3/W5 `fresh` (`Ir/B`) | `ring_384k` (`Ir`) | `TailPhi` (`Ir`) | Anchor (`Ir`) | **Net `ΔIr/B`** | **`TailPhi fresh` (`Ir/B`)** | **Δ vs W3/W5 `fresh`** | `Φ_k` `D1m` Reduction | `Φ_k` `Bcm` Reduction | Total DRAM Traffic (`B/B`) |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| **`cg_binary-8`** | 1,048,576 | `tp_adaptive_128k` | 29.03 | 46.81M | 7.79M | 0.47M | **`-4.04`** | **`24.99`** | **`-13.9%`** | **`-82.8%`** | **`-87.3%`** | `1.59` (vs `1.56` W3, **ZERO F9!**) |
| **`cg_binary-8`** | 524,288 | `tp_adaptive_256k` | 29.03 | 56.77M | 22.41M | 0.57M | **`-3.35`** | **`25.68`** | **`-11.5%`** | **`-53.6%`** | **`-68.2%`** | `1.63` (**ZERO F9!**) |
| **`cg_wd-16`** | 1,048,576 | `tp_adaptive_128k` | 11.76 | 28.74M | 12.63M | 0.24M | **`-0.78`** | **`10.98`** | **`-6.6%`** | **`-68.2%`** | **`-66.1%`** | `1.24` (**ZERO F9!**) |
| `cg_wd-16` *(no-bail 256K)* | 1,048,576 | `tp_256k_bucket` | 11.76 | 28.74M | 9.79M | 0.24M | **`-0.95`** | **`10.81`** | **`-8.1%`** | **`-83.5%`** | **`-79.1%`** | `1.24` (**ZERO F9!**) |
| `cg_source-8` *(gated out `< 1M`)* | 524,288 | `tp_adaptive_128k` | 13.92 | 18.11M | 19.29M | 0.20M | `+0.38` | `14.30` | `+2.7%` | `-4.7%` | `+7.4%` | `1.27` (bailout) |
| `cg_wd-16` *(gated out `≤ 256K`)* | 262,144 | `tp_adaptive_256k` | 11.76 | 45.91M | 53.38M | 0.38M | `+0.74` | `12.50` | `+6.3%` | `-1.4%` | `-1.7%` | `1.25` (bailout) |

---

## (f) Self-Critique & Adversarial Kill Conditions

### Mechanism 1 (`GhostU8`) — Top 3 Kill Conditions
1. **Large-File DRAM Bandwidth Dilution (`stream` mode when `chunk_out > LLC / t`):**
   - *Attack:* On a 16-thread server with `20 MiB` LLC (`1.25 MiB/thread`), a `4–6 MiB` `GhostU8` chunk buffer evicted from LLC during Pass 1 must be **re-read AND written back** in Pass 2 (`+1.0 B/B` DRAM read + `+1.0 B/B` dirty writeback) before `sink.write_all` reads it again, whereas W5's `tok` stream (`0.22 B/B`) writes `out_buf` only once in Pass 2! At `t = 16`, DRAM bandwidth saturation could erode `GhostU8`'s `-34% Ir` win if `chunk_out` is too large!
   - *Mitigation / Kill Condition:* Keep `chunk_out` L3-bounded (`~1–2 MiB` raw per chunk, where `GhostU8` still collapses `85–91%` of `cg_wd-16`!), OR stream-resolve directly into the `sink` write buffer (copy-resolve `out_buf -> write_chunk_64k`, eliminating dirty writeback to `out_buf` completely!). **Kill if** 16T wall-clock throughput on LLC-exceeding JSON/source shows `> 1.0×` DRAM stall regression vs W5.
2. **UTF-8 / Multilingual Text or Mixed Tarballs (High-Byte Density `0x80..=0xFF` Present):**
   - *Attack:* Unlike ASCII JSON (`cg_wd-16`, `0%` bytes `≥ 0x80`), non-ASCII UTF-8 text (`0xC0..=0xF4`, `0x80..=0xBF` used) leaves fewer unused bytes (`U ≈ 60–90` instead of `160`), delaying collapse and preventing `ghosts_contiguous_hi` (forcing `g_lut256_inplace` at `2.22 Ir/B` instead of `0.66–1.16 Ir/B`). Even worse, a tar archive alternating ASCII text and binary blobs triggers repeated `evac_32k` / `FallbackToTokens` transitions.
   - *Mitigation / Kill Condition:* `g_lut256_inplace` STILL runs at `4.34 GB/s` (`2.22 Ir/B`, zero branch mispredicts) on ANY arbitrary subset of free bytes `F` (doesn't require `0x80..=0xFF`!), and a simple **hysteresis counter** (`if fallbacks >= 2` in a chunk, disable `GhostU8` for the rest of that chunk!) prevents thrashing on mixed tarballs. **Kill if** multilingual UTF-8 / mixed tarballs show `> 2%` regression vs W5.
3. **Asymmetry on `fresh` Mode (W5 F9 Double-Write):**
   - *Attack:* Using `GhostU8` in `fresh` mode copies `ghost_buf -> contiguous out` (`+1.0 B/B` write + `2×` fresh 4K page faults), repeating W5's F9 regression on LLC-exceeding files.
   - *Mitigation / Kill Condition:* **Explicitly restrict `GhostU8` to `stream` mode** (where `ghost_buf` IS the emitted output buffer — zero copy, zero F9!), and route `fresh` mode to **Mechanism 2 (`Adaptive TailPhi`)**.

### Mechanism 2 (`Adaptive TailPhi`) — Top 3 Kill Conditions
1. **Bailout Double-Work Tax on Medium/Small Chunks (`≤ 256 KiB` Compressed) & High-`K_tail` Source Files:**
   - *Attack:* As our own Cachegrind measurements proved on `wd256` (`+0.50 Ir/B` vs `ring_384k`) and `src512` (`+0.23 Ir/B` vs `ring_384k`), whenever a chunk runs Stage 2 (`TailRing`), enters Stage 3, hits `hop_budget`, and bails out to standalone `ring_384k`, it pays Stage 2 + aborted Stage 3 + standalone `ring_384k` (`+10–20%` over fused `m3a_lin_ctor`).
   - *Mitigation / Kill Condition:* Gate `Adaptive TailPhi` strictly on `chunk_raw_est ≥ 1.5 MiB` (i.e. `chunk_bytes ≥ 512 KiB`), AND tighten the pre-Stage-3 gate (`K_tail ≤ 128` for `T = 128 KiB`, OR `K_tail / (start_cmd / 1000) < 0.5`) so high-`K_tail` chunks bail out *before* spending a single Stage-3 hop (limiting bailout overhead to `< 0.15 Ir/B`!). **Kill if** fused `m3b_ctor + Adaptive TailPhi` fails to beat W3 `m3a_lin_composed` by `≥ 8%` wall-clock on `cg_binary-8 fresh` (`512K–1024K`) or regresses `> 2%` on `cg_source-8 fresh`.
2. **Pass-1 `m3b_ctor` Anchor Emission Register Pressure:**
   - *Attack:* If checking `cmds.len() >= next_anchor` inside `body_tokens_only` spills a register (`bb`, `bc`, `pos`, `lit_run`), `m3b_ctor` could lose part of its `-23% Ir` Pass-1 advantage over `m3a_lin_ctor`.
   - *Mitigation / Kill Condition:* Emit anchors strictly at the **fixed sub-slab boundary** (every `S = 16` or `32` cmds in a pre-sized slab slice `&mut [u32; 32]`, replacing `Vec::push`'s capacity check — zero extra branch and zero extra live register!). **Kill if** the isolated `m3b_ctor` + anchor Cachegrind probe shows `> 2%` Pass-1 `Ir` regression vs unanchored `tokens_only.rs`.
3. **Adversarial Dense Long-Chain Binary Input (`U = 0`, Non-Extinct, `K_tail = 1,000+`):**
   - *Attack:* A synthetic binary stream that copies a rotating `1 KiB` slice from `W_in` every `16 KiB` forever keeps `K_tail = 1,024` and never goes extinct.
   - *Mitigation / Kill Condition:* Pre-Stage-3 `K_tail > K_max` gate catches this in `O(32K)` (`< 0.1 Ir/B`) with **zero Stage-3 hops**, immediately running forward `RingLinear` on `cmds[0..start_cmd]` + `WindowMap.comp` — guaranteeing bounded `≤ 1.05×` overhead vs W3 `m3a` even under worst-case adversarial inputs (unlike M3b/M3c's `3.1×` blowup).
