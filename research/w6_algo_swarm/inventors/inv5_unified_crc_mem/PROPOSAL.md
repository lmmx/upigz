# Wave 6 Algorithmic Proposal (`inv5_unified_crc_mem`)

**Domain:** End-to-End Unified Representation for Streaming & Fresh High-Thread (`F9`), Algebraic Checksum Fusion, and Eliminating Intermediate Memory Traffic & Zeroing Overhead (`#![forbid(unsafe_code)]`, `target-cpu=x86-64-v3`).

---

## Executive Summary

Profiling Wave 5 (`w5_highthread`) and Wave 3 (`m3a_lin_composed`) on the five calibration corpora reveals **four coupled structural walls** that hold high-thread parallel DEFLATE at `1.8×–2.3× direct_1t` total instructions and `1.4×–3.3×` write traffic:

1. **Zero-Extinction Wall on Structured Text (`6A` fires `0.0%`):** On `cg_wd-16` (JSON), `cg_source-8`, and `cal_wd-2`, `|activeDom(W)|` never reaches `0`, so `6A Direct-After-Death` never triggers. Yet exact calibration census shows `|activeDom(W)|` collapses to `<= 128` (and down to `6–32`) within `64–384 KiB`, while `158–166 / 256` byte values never occur in concrete literals.
2. **Allocator & Zeroing Wall in Streaming (`18.0M Ir` / `275.7K DLmw`):** In `w5_ht_4t_stream` (`cg_wd-16`), `out_buf.clear()` + `resize(len, 0)` and `ensure_tail_cap` (`2×` doubling `resize(next, 0)`) burn `10.1%` of all instructions and **`73.7%` of all LLC write misses** in `__memset_avx2_unaligned_erms`, plus `6.3M Ir` / `48.9K DLmw` in `__memcpy_avx_unaligned_erms`.
3. **Information-Theoretic Contiguous-`fresh` Wall (`F9`):** Because speculative chunk byte offsets `O_k = sum_{j<k} N_j` are unknown before Pass 1 completes, writing `1.0 B/B` uncompressed tails to a separate `tail_buf` and copying to contiguous `out: Vec<u8>` incurs a hard `>= 2.0 B/B` write floor (`+3.9%..+14.7% DLmw` vs `M3a`'s `1.23–1.60 B/B`), forcing W5 to abandon `w5_highthread` on `fresh t >= 3`.
4. **Refuted Algebraic Shortcut (Self-Killed):** We prove the exact `GF(2)[x]/(P(x))` linear-basis CRC-32 identity `CRC32(Y) = CRC32(S) ^ xor_r (delta_r(x) * M_r(x) mod P(x))`, and then **kill Pass-1 `GF(2)` basis accumulation ourselves** via isolated Cachegrind measurement (`7.506 Ir/B`, `74.2 D1mr/KB`, `409.6K Bcm` at 30% taint) vs **16 KiB L1-hot stripe-fused resolution + `crc32fast::update` + `crcCombine`** (`0.298 Ir/B` marginal CRC cost, `0.07 D1mr/KB` marginal L1 misses, `0` branch mispredicts).

We propose **two genuinely distinct, formally specified, `#![forbid(unsafe_code)]` mechanisms** that share one unified in-band palette abstraction while respecting the exact `stream` vs `fresh` memory-traffic dichotomy:

- **Mechanism 1 — `PALETTE-SLAB` (Primary `stream` high-thread architecture):** Unifies **Frontier-Direct `192 KiB` L4 streaming** (zero heap `tail_buf`), **Decoupled-`64 KiB`-Check `u16` Prefix**, **In-Band Byte-Palette Direct Decoding (`0 <= |activeDom(W)| <= 128`)** with **Zero-Overhead Huffman-Trapped Collision Guard** (`EXC | COLLISION` bit in `lit_entry`), **Recycled Immutable-Sealed `512 KiB` Slabs** (`[32 KiB win | 480 KiB payload]`, zero `memset`, zero `Vec` doubling), **Slab-Boundary Tiered Re-Compaction**, and **16 KiB L1-Hot Single-Pass Tiered SIMD/LUT Resolution + Fused `crc32fast`**.
  - **Calibration byte-exact verification:** Verified bit-for-bit across all 5 calibration corpora (`18` configs × `2` modes = `36` full runs, `0` errors).
  - **CFAR v2 forecast (`t=4, cb=1024K, stream`):** `cg_wd-16`: `10.70 -> 7.45 Ir/B` (**`-30.4%` vs W5**, `-23.2%` vs `memset`-fixed W5, `-41.9%` vs W3; `1.28× direct_1t`), heap writes `2.61 -> 0.57 B/B` (`-78%`); `cg_source-8`: `10.52 -> 7.83 Ir/B` (**`-25.5%` vs W5**, `-17.7%` vs no-`memset` W5), heap writes `3.02 -> 0.26 B/B` (`-91%`); `cg_binary-8`: `20.43 -> 16.77 Ir/B` (**`-17.9%` vs W5**, `-13.7%` vs no-`memset` W5), heap writes `3.33 -> 0.82 B/B` (`-75%`). Even at `cb=128K` (`18` chunks, `C0=6.2%`): `-12.7%` C0-only / `-22.3%` steady-state on `cg_wd-16`, `-11.5% / -17.1%` on `cg_source-8`.

- **Mechanism 2 — `FD-PR` (`Frontier-Direct + L2 u8 Palette-Ring + Slabbed Zero-Doubling Tokens`, primary `fresh` high-thread architecture solving `F9` natively):** Proves the contiguous-`fresh` traffic dichotomy and resolves `F9` with **strictly lower `DLmw` AND strictly lower `Ir/B`** than W3 `m3a_lin_composed`: upfront bomb-safe `ISIZE` preallocation (`calloc`, zero `memset`), **Frontier-Direct-Into-`out`** (every chunk dispatched when `commit_queue.is_empty()` — Chunk 0 always plus `~33%` steady-state at `4T` — decodes 1-pass directly into disjoint `&mut out[O_k..]` via safe `split_at_mut`, `1.00 B/B` write, zero tokens, zero copy), and for non-frontier speculative chunks, collapsing Pass 1 from a `384 KiB` `u16` ring to a **`160 KiB` L2-resident `u8` Palette-Ring** (`-58% D1mr`, `-48% D1mw`, `-12% Bcm`, `-0.26..-0.49 Ir/match_byte`, `-40% Ir / -93% D1mr` on `Phi_k`) emitting **zero-doubling slabbed token buffers** (`0` `Vec` doubling `memcpy`). We also evaluate the cost-bound crossover variant **`FD-PR-Adapt`** (switches extinct `m=0` chunks with token density `>= 0.45 B/B` to `DirectConcrete` slabs, cutting `cg_binary-8` `fresh` by `-41.6% Ir/B` while keeping total `DLmw` below W3 `m3a`).
  - **CFAR v2 forecast (`t=4, cb=1024K, fresh`):** `cg_wd-16`: `11.81 -> 8.94 Ir/B` (**`-24.3%`**), heap writes `1.37 -> 1.12 B/B` (**`-18.2%`**, DRAM `3.25 -> 2.51 B/B`); `cg_source-8`: `14.06 -> 8.55 Ir/B` (**`-39.2%`**), heap writes `1.40 -> 1.05 B/B` (**`-25.0%`**); `cg_binary-8`: `29.25 -> 24.55 Ir/B` (`FD-PR`, `-16.0%`, writes `1.76 -> 1.43 B/B`) / `17.09 Ir/B` (`FD-PR-Adapt`, **`-41.6%`**, writes `1.70 B/B < 1.76 B/B`).

All scripts, isolated Cachegrind probes, and raw JSON outputs reside in:
- [probe_crate/src/bin/micro_probe.rs](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/probe_crate/src/bin/micro_probe.rs)
- [probe_crate/src/bin/ring_probe.rs](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/probe_crate/src/bin/ring_probe.rs)
- [probe_crate/src/bin/cal_enum.rs](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/probe_crate/src/bin/cal_enum.rs)
- [compute_cfar_v2_forecast.py](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/compute_cfar_v2_forecast.py)
- [micro_probe_results.json](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/micro_probe_results.json)
- [calibration_enum_results.json](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/calibration_enum_results.json)
- [cfar_v2_forecast.json](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/cfar_v2_forecast.json)

---

## Section 1 — Mechanism 1: `PALETTE-SLAB` (Unified Streaming High-Thread Architecture)

### 1(a) Core Algorithmic Representation, Data Structures & State Machine

`PALETTE-SLAB` generalizes `6A Direct-After-Death` (`|activeDom(W)| = 0`) to arbitrary bounded active-domain absorption (`0 <= |activeDom(W)| <= 128`) over fixed-size, recycled, immutable-sealed `512 KiB` slabs, with **zero hot-loop instructions added** relative to `direct_1t::body_u8`.

#### Data Structures (`#![forbid(unsafe_code)]`)

```rust
const WINDOW: usize = 32_768;
const SLAB_PAYLOAD: usize = 491_520;         // 480 KiB payload
const SLAB_MARGIN: usize = 322;              // L2 match-copy tail margin
const SLAB_CAP: usize = WINDOW + SLAB_PAYLOAD + SLAB_MARGIN; // 524,610 B (~512 KiB)
const STRIPE_L1: usize = 16_384;             // 16 KiB < 32 KiB L1D cache!
const CHECK_STRIDE: usize = 65_536;          // 64 KiB census milestone (decoupled from rewind!)
const U16_REWIND_AT: usize = 196_608 - 322;  // 163.5 KiB stride (zero extra rewinds vs W5)
const COLLISION: u32 = 1 << 12;              // Orthogonal to LIT(31), EXC(15), SUB(14), EOB(13)
const MAX_COLLISIONS: u8 = 4;

/// Fixed-capacity recycled slab; NEVER .clear()ed, NEVER memset-zeroed on reuse, NEVER reallocated.
struct RawSlab {
    buf: Box<[u8; SLAB_CAP]>, // Allocated once via vec![0u8; SLAB_CAP].into_boxed_slice() (OS calloc)
}

/// Immutable per-slab palette descriptor (small: <= 264 bytes inline).
#[derive(Clone)]
struct SlabPalette {
    m: u8,                          // 0 = DirectConcrete; 1..=128 = active palette codes
    codes: [u8; 128],               // Palette byte values p_0..p_{m-1}
    win_slots: [u16; 128],          // Corresponding incoming window slots w_0..w_{m-1} in 0..32768
    is_code: [u64; 4],              // 256-bit membership mask for O(1) tables_opt check
}

/// Sealed immutable output slab produced in Pass 1.
struct SealedSlab {
    slab: RawSlab,
    payload_len: usize,             // Valid payload sits in slab.buf[WINDOW .. WINDOW + payload_len]
    palette: SlabPalette,           // Immutable palette valid for the ENTIRE payload of this slab!
    concrete_crc: Option<u32>,      // Some(crc) iff palette.m == 0 (computed L1-hot in Pass 1)
}

/// Zero-memset reusable output buffer for prefix replay ONLY (never calls Vec::clear()).
struct WarmPrefixBuf {
    buf: Vec<u8>,                   // Logical length tracked externally; grown once, never zeroed on reuse
}
```

#### Monotonic Chunk State Machine

Each speculative chunk `k >= 1` starts in `State::TokenU16` and transitions monotonically along the lattice:

```
  State::TokenU16  ──(m == 0 at 64K milestone or stored >= 32K)──▶  State::DirectConcrete (m = 0)
         │                                                                   ▲
         │ (1 <= m <= K_avail at 64K milestone)                              │ (m -> 0 at slab seal
         ▼                                                                   │  or stored >= 32K)
  State::PaletteU8(P) ──(> MAX_COLLISIONS or no free byte)──▶ State::FallbackTokenU16
```

1. **Frontier-Direct L4 Streaming (`commit_queue.is_empty()`):**
   - Chunk `0` (and any subsequent frontier chunk dispatched when all prior chunks have committed `(W_in, hist_len)` and `next_write_seq` catches up) bypasses speculation completely: worker #0 streams directly through a reusable `192 KiB` L4 `u8` ring (`direct_1t::L4_RING_192K`), hashing `16 KiB` L1-hot stripes and flushing straight to `sink` with **zero `tail_buf`**, **zero `memset`**, **zero `DLmw`** (`3,328` total lines = `213 KiB`!).
   - When a frontier chunk is dispatched while `sink` is still draining an earlier chunk (so it cannot write directly to `sink` yet), it decodes in `State::DirectConcrete` straight into recycled `512 KiB` slabs (`concrete_crc = Some(crc)` computed inline L1-hot, zero `u16` ring, zero tokens, zero Pass-2!).

2. **Decoupled `64 KiB` Census Milestone (Dodges W5's `384 KiB` Extra-Rewind Trap):**
   - Our isolated `ring_probe` proved that shrinking the `u16` rewind stride from `163 KiB` to `64 KiB` adds `+0.59 Ir/B` on chunks that never transition (e.g. `cg_binary-8 cb=128K`).
   - Therefore, we **decouple** the census check from the rewind: set `loop_limit = min(next_check, rewind_at)` (same single top-of-loop `if o >= loop_limit` comparison already present in `body_tokens`!).
   - At `o >= next_check` (`64K`, `128K`, ...): run **`O(K_avail)` early-exit `window_palette_census`** over `buf[o - 32768 .. o]` using a stack `[u64; 512]` (4 KiB L1-resident) bitset + `touched: [u16; 129]`. The instant `uniq > K_avail` (`128`), abort immediately and clear only the `<= 129` touched words (**measured: `4,242 Ir/call`, `0.1 D1mr`, `2 Bcm`**). Advance `next_check += 64K`; rewind `buf` ONLY when `o >= rewind_at`!
   - If `m == 0`: convert `buf[o - 32K .. o]` (`u16 -> u8`) into `cur_slab.buf[0..32K]`, finalize prefix tokens, enter `State::DirectConcrete`.
   - If `1 <= m <= K_avail`: choose `m` free bytes `P` disjoint from concrete bytes in `W` (preferring bytes absent from both chunk history `hist_used` and `W`, with contiguous top range `[256 - m .. 256)` preferred; on ASCII JSON/source, `0x80..0xFF` are 100% unused). Convert `W` to `cur_slab.buf[0..32K]` (`184.5K Ir` once per chunk!), finalize prefix tokens, enter `State::PaletteU8(P)`.

3. **Zero-Overhead Huffman-Trapped Collision Guard (Dodges `M2a`/`M2b`/`M2c` Hot-Loop Tax!):**
   - **Fundamental observation:** Inside `State::PaletteU8(P)`, an LZ77 back-reference copy reads only from `[o - dist .. o)` and can **never** introduce a concrete byte value `b in P`. **Only** a Huffman literal `sym in P` (or a stored-block byte `b in P`) can collide with `P`.
   - At block header time (`tables_opt`, once per `32–128 KiB` block), `build_opt_inline_rfc` builds `self.lit`:
     - If `sym < 256` and `sym not in P`: `LIT | (sym << 16) | (l << 8) | l` (identical to `direct_1t`).
     - If `sym < 256` and `sym in P`: **`EXC | COLLISION | (sym << 16) | (l << 8) | l`**.
   - **Hot loop (`body_direct_u8`):** Literally **zero** extra instructions, **zero** extra branches, **zero** extra live registers per literal, match, or match byte!
   - **Cold `COLLISION` handler** (fires ONLY if a literal `b in P` is actually decoded; `0` times on `cg_wd-16`, `0` times on `cg_source-8 cb>=256K`, `2` times on `cg_source-8 cb=128K`):
     1. **Seal `cur_slab` immutably** at `o_local` with old `P` (NEVER mutates already-emitted bytes!). Copy `[o - 32K .. o)` into `next_slab.buf[0..32K]`.
     2. Scan `next_slab.buf[0..32K]` for surviving codes `live_P subseteq P`:
        - If `live_P == empty`: **late extinction!** Set `m = 0`, enter `State::DirectConcrete`, clear `COLLISION` bits in `self.lit`, emit `b`.
        - If `b not in live_P`: **free reclamation!** Remove dead codes from `P`, clear `COLLISION` bit for `b` in `self.lit`, emit `b` into `next_slab`.
        - If `b in live_P` and `collisions <= MAX_COLLISIONS` and a free byte `q not in win_used union P` exists: remap `b -> q` **only inside `next_slab.buf[0..32K]`**, update `P' = (P \ {b}) union {q}`, rebuild `self.lit` for current block, emit `b` into `next_slab`.
        - Otherwise (e.g., entering full 256-value binary inside a mixed tar): expand `next_slab.buf[0..32K]` back to `u16` ring, emit `b`, enter `State::FallbackTokenU16` (monotonic: never re-enters `PaletteU8`, still eligible for `DirectConcrete` when `m == 0`).

4. **Immutable `512 KiB` Slab Sealing & Slab-Boundary Re-Compaction:**
   - When `o >= WINDOW + SLAB_PAYLOAD` (`32K + 480K`):
     - If `State::DirectConcrete`: finalize slab CRC over `[WINDOW + hashed .. o]` (`16 KiB` L1-hot stripes), seal slab with `concrete_crc = Some(crc)`, pop recycled `next_slab` from `free_slab_pool`, copy `32 KiB` overlap window (`33.4K Ir`, `0.067 B/B`!), continue at `o = WINDOW`.
     - If `State::PaletteU8`: seal slab immutably with current `P`. Copy `32 KiB` window into `next_slab.buf[0..32K]`. Scan `next_slab.buf[0..32K]` (`32 KiB`): if `live_m == 0`, transition to `State::DirectConcrete`! If `tier(live_m) < tier(cur_m)` (crossing into SIMD tiers `<= 16`, `<= 8`, `<= 4`, `<= 1`), remap ONLY `next_slab.buf[0..32K]` to a compact `live_m`-code palette and rebuild `self.lit`!

5. **Pass-2 Single-Pass Tiered SIMD/LUT Resolution + 16 KiB L1-Hot Fused CRC-32:**
   - When `W_in` arrives for Chunk `k`:
     - Prefix `[0..prefix_len)` (only `6–27%` of speculative chunks): replayed into `WarmPrefixBuf` (`0` `memset`!) with `16 KiB` stripe CRC-32.
     - Each `DirectConcrete` slab (`m == 0`): **0 instructions, 0 memory touches** (`concrete_crc` already computed!).
     - Each `PaletteU8` slab (`m >= 1`): build `vals[r] = W_in[win_slots[r]]` (or `lut: [u8; 256]`) once per slab (`~256` ops), then process `slab.buf[WINDOW .. WINDOW + payload_len]` in **`16 KiB` L1D-hot stripes** (`STRIPE_L1 = 16,384 < 32 KiB` L1D!) with **strictly single-pass** in-place resolution immediately followed by `h.update(stripe)`:
       - `m == 1`: `resolve_simd_m1_inplace` + `h.update` (**`0.450 Ir/B`**, `24.04 GB/s`, `16.07 D1mr/KB`, `0 DLmw`)
       - `m in 2..=4`: `resolve_simd_m4_inplace` + `h.update` (**`0.662 Ir/B`**, `15.32 GB/s`, `16.07 D1mr/KB`, `0 DLmw`)
       - `m in 5..=8`: `resolve_simd_m8_inplace` + `h.update` (**`0.961 Ir/B`**, `7.99 GB/s`, `16.07 D1mr/KB`, `0 DLmw`)
       - `m in 9..=16`: single-pass `resolve_simd_m16_select` + `h.update` (**`1.486 Ir/B`**, `5.27 GB/s`, `16.07 D1mr/KB`, `0 DLmw`)
       - `m in 17..=128`: single-pass 8×-unrolled `resolve_lut256_inplace` + `h.update` (**`3.489 Ir/B`**, `4.60 GB/s`, `16.07 D1mr/KB`, `0 DLmw`)
     - Combine `(prefix_crc, slab_0_crc, ..., slab_{s-1}_crc, fallback_crc)` via `crc32fast::Hasher::combine`.
     - **Serial `Phi_k` handoff (`drain_commits`):** If chunk ended in `PaletteU8`, resolve `last_win_u8` (`32 KiB`) against `prev_win` via `lut[256]` (`111.3K Ir`, `515 D1mr` vs `u16` `184.5K Ir`, `7,689 D1mr` — **`-40% Ir` and `-93.3% D1mr`!**). If `DirectConcrete`, `memcpy` `32 KiB` directly.
     - Ordered writer drains `sink.write_all` on prefix + each slab payload, then returns all slabs directly to `free_slab_pool` **without zeroing**.

#### All DEFLATE Edge Cases Covered
- **Stored (`btype=0`):** `len >= 32768` -> instant `O(1)` seal + `State::DirectConcrete` (`m = 0`). `len < 32768` -> scan `src` against `palette.is_code` (`(w & mask)` or bitset check); if no byte collides, `copy_from_slice` into slab; on first colliding byte, seal slab & invoke cold collision handler!
- **Fixed (`btype=1`):** `lens[0..256] > 0` for all 256 bytes; builder marks ONLY `sym in P` with `EXC | COLLISION`. Fixed blocks emitting only non-`P` bytes take **0** traps.
- **Dynamic (`btype=2`):** `build_opt_inline_rfc` marks ONLY `sym in P` with `lens[sym] > 0` as `EXC | COLLISION`.
- **Short chunks (`< 32 KiB`):** Never hit `64 KiB` milestone -> remain in `TokenU16` (verified by `Upigz.RingLinear.runRing_short_chunk_exact`).
- **Short histories (`o_k < 32 KiB`) & malformed distances (`dist > o_k + pos`):** Proved exact in Theorem 4 below — because `t_pal >= 64 KiB >= WINDOW` (or a `>= 32 KiB` stored block overwrote all markers), any malformed reference `dist > o_k + pos` that could place a `bot` slot (`w < WINDOW - hist_len`) into `W_{t_pal}` MUST occur during `[0 .. t_pal)` and is rejected during prefix replay; additionally, `hist_len < WINDOW` triggers an `O(m)` defensive check before resolving any palette slab.
- **Overlapping copies (`dist < len`):** Handled verbatim by `match_copy_u8_l2` / `copy_overlap_u8_l2` (`Upigz.Wave5Composition.l2_overlap_equiv`) since every palette code is a 1-byte symbol.
- **False-positive chunk recovery:** `run_continue` resumes in whichever `State` (`TokenU16`, `PaletteU8`, `DirectConcrete`, `FallbackTokenU16`) the active chunk stopped at, retaining `cur_slab` and `cur_palette` inside `TokenSlot`. Cancelled FP candidates immediately return their slabs to `free_slab_pool` without `memset`.
- **Multi-member streams:** Uses unchanged W5 `repaired_finder` (`bounded_by_candidate`) and `repaired_gzip` strict `data_len` trailer verification (`Upigz.StreamIntegrity.decodeAllMembers_list_exact`).

---

## Section 2 — Mechanism 2: `FD-PR` (Native Zero-Double-Write `fresh` High-Thread Architecture, Solving `F9`)

### 2(a) Information-Theoretic Diagnosis of `F9` & Core Architecture

**Proposition (Contiguous-`fresh` Memory-Traffic Dichotomy):** For any parallel decoder returning a single contiguous `Vec<u8>` of length `U = sum_{k=0}^{K-1} N_k` under `#![forbid(unsafe_code)]`, where speculative chunks `k >= 1` decode before `N_0..N_{k-1}` are known:
- Every chunk `k` whose start offset `O_k = sum_{j<k} N_j` and window `W_in(k)` are already known at dispatch (**Frontier chunks**) can write directly into `&mut out[O_k ..]` at the **information-theoretic minimum `1.00 B/B` write traffic** (`0` auxiliary bytes, `0` copies).
- Every non-frontier chunk `k` cannot write directly to `out[O_k..]` without risking offset mismatch (shifting afterwards still costs `+1.0 B/B` writes). Thus Pass 1 must write either:
  1. Uncompressed slabs (`1.0 B/B` + `1.0 B/B` copy to `out` = `2.0 B/B` writes -> **`F9` failure** whenever `tok_density < 1.0 B/B`!), or
  2. Compact IR (`alpha_k B/B`, where `alpha_k = 0.22–0.60 B/B` -> `1 + alpha_k B/B` total writes, strictly beating `2.0 B/B`!).

`FD-PR` exploits this dichotomy directly with **four safe-Rust mechanisms**:

1. **Upfront Bomb-Safe `ISIZE` Preallocation (Zero `memset`):**
   - For single-member candidates (`!plan.bounded_by_candidate`), allocate `out = vec![0u8; cap_hint + OUT_MARGIN]` (`cap_hint = bomb_safe_prealloc_cap(raw, data_len - 8)`, capped at `512 MiB`) via OS `calloc` (`0` user-space `memset` instructions!). Multi-member streams or `> 4 GiB` wrapped `ISIZE` fall back cleanly to chunked growth / overflow spill without panic or data loss.

2. **Frontier-Direct-Into-`out` (`O_k` & `W_in` Known — 100% Safe `split_at_mut`!):**
   - **Chunk 0 (`O_0 = 0`, `hist_len = 0`):** Always decodes in **1-pass `body_direct_u8`** straight into `&mut out[0..]` + inline `16 KiB` L1-hot stripe CRC-32 (`0` tokens, `0` ring, `0` copy, `0` Pass 2, `1.00 B/B` writes!).
   - **Steady-State Frontier Chunks (`k > 0` whenever `commit_queue.is_empty()` at dispatch):**
     - When Worker 0 finishes Frontier Chunk `k` and `drain_commits` resolves `Phi_{k+1}..Phi_{k+t-1}` (which already completed Pass 1 in parallel!), **both `O_{k+t}` and `(W_in(k+t), hist_len)` are known!**
     - Using safe `out.split_at_mut`, Pass-2 replay workers receive disjoint slices `&mut out[O_{k+1}..O_{k+2}]`, ..., `&mut out[O_{k+t-1}..O_{k+t}]`, while Worker 0 receives the tail `&mut out[O_{k+t}..]` and decodes **Frontier Chunk `k+t` in 1-pass `body_direct_u8_with_win`** (using `W_in(k+t)` for only the first `32 KiB`, then unmodified `body_direct_u8` straight into `out`!).
     - If `O_k + N_k` ever exceeds `out.len()` (malformed `ISIZE` or `> 4 GiB` stream), `body_direct_u8` hits `out_safe` and spills cleanly into a side `Vec<u8>` appended after the wave scope!
     - Steady-state frontier fraction at `t` threads: `f_direct(t) = T_spec / (T_spec + (t - 1) * T_dir)` -> `~64%` at `2T`, `~33–38%` at `4T`, `~20%` at `8T` (generalizing `Split-Direct 2T` `f*=0.61` automatically to arbitrary `t`!).

3. **L2-Resident `160 KiB` `u8` Palette-Ring in Pass 1 for Non-Frontier Chunks (`Zero Double-Write`!):**
   - Non-frontier chunks `k > frontier` emit compact split-lane tokens `(lits, cmds)` (`0.22–0.60 B/B`) so Pass 2 replays directly into `&mut out[O_k..O_k+N_k]` with **zero `tail_buf -> out` copy**.
   - Instead of keeping W3/W5's `384 KiB` `u16` RingLinear (`> 256 KiB` L2!) for the entire chunk, at the `64 KiB` census milestone (`m <= 128` or `m == 0`), Pass 1 collapses the ring to a **`160 KiB` L2-resident `u8` Palette-Ring** (`32 KiB` window + `128 KiB` stride) using the exact same zero-overhead Huffman `EXC | COLLISION` guard!
   - **Measured isolated `ring_probe` gains (`u8_160k` vs `u16_384k`):**
     - `D1mr/KB`: **`-58% to -61%`** (`73.6 -> 30.7` at `len=8`, `44.9 -> 18.2` at `len=19`, `39.1 -> 15.2` at `len=26`)
     - `D1mw/KB`: **`-48%`** (`38.5 -> 20.0`), `DLmw`: **`-58%`** (`6,136 -> 2,561`)
     - `Bcm`: **`-11% to -13%`** on JSON/source (because `match_copy_u8_l2` handles `len <= 32` in one 32B AVX2 op vs `len <= 16` in `u16`!)
     - `Ir/B`: **`-0.26` (`len=8`), `-0.32` (`len=19`), `-0.49` (`len=26`)**
     - Serial `Phi_k`: **`-40% Ir` (`184.5K -> 111.3K`) and `-93.3% D1mr` (`7,689 -> 515`)**!

4. **Zero-Doubling Slabbed Token IR (`TokenSlabVec`):**
   - In `w3_m3a_4t_fresh`, `CALIBRATION_CG_PROFILE.txt` showed `50.8K DLmw` (`3.25 MiB`) and `19.7M Ir` in `__memcpy_avx_unaligned_erms` largely from `tok.lits` (`Vec<u8>`) and `tok.cmds` (`Vec<u32>`) repeatedly doubling from `0 -> 2 MiB`.
   - Replacing monolithic `Vec` with fixed `64 KiB` slabs (`Vec<Box<[u8; 65536]>>` / `Vec<Box<[u32; 16384]>>`) eliminates **100% of token `Vec` doubling `memcpy` and `~50K DLmw`**, while keeping Pass-2 sequential slab iteration completely L1-prefetchable!

5. **Optional Cost-Bound Crossover (`FD-PR-Adapt` for High-`alpha` Extinct Binary Chunks):**
   - At the `m == 0` extinction transition, the chunk knows its exact prefix token density `alpha_pref = (lits + 4 * cmds) / prefix_len` (`0` corpus sniffing!).
   - If `m == 0` **AND** `alpha_pref >= 0.45 B/B` (e.g., `cg_binary-8` where `alpha = 0.60 B/B`), Pass-2 LZ77 replay costs `~7.7 Ir/B` while switching to `DirectConcrete` `512 KiB` slabs costs only `0.11 Ir/B` `memcpy` + `0.40 B/B` incremental writes — **more than offset** by Frontier-Direct's `-0.60 B/B` write savings so total `DLmw` STILL beats W3 `m3a` (`1.70` vs `1.76 B/B` on `cg_binary-8`, `1.67` vs `1.76 B/B` at `cb=128K`) while cutting `fresh` `Ir/B` by **`-41.6%`**!

---

## Section 3 — Exact Formal Semantics (Lean-Ready Specifications)

Building directly on `Deflate.Spec.resolveLZ77`, `Upigz.Composition` (`WindowSym`, `WindowMap`, `liftSyms`, `activeDom`, `short_history_exactness`), `Upigz.RingLinear`, `Upigz.TokenReplay`, `Upigz.Wave5Composition`, and `Upigz.StreamIntegrity` (`crc32`, `crcRaw`, `crcCombine`, `crcRaw_xor_decomp`):

### Core Definitions

```lean
/-- In-band byte palette mapping reserved bytes `p ∈ P` to incoming window slots `w : Fin n`. -/
structure PaletteMap (n : Nat) where
  codeToWin : UInt8 → Option (Fin n)

/-- Lift a `u8` encoded under `pm` back into `WindowSym n`. -/
def PaletteMap.lift {n : Nat} (pm : PaletteMap n) (b : UInt8) : WindowSym n :=
  match pm.codeToWin b with
  | some w => .ref w
  | none   => .byte b

/-- Resolve one palette-encoded byte against partial incoming history `H : Fin n → Option UInt8`. -/
def PaletteMap.resolveByte {n : Nat} (pm : PaletteMap n) (H : Fin n → Option UInt8) (b : UInt8) :
    Option UInt8 :=
  (pm.lift b).apply H

/-- Block literal disjointness enforced by Huffman `EXC | COLLISION` trapping in `tables_opt`. -/
def literalsDisjoint {n : Nat} (pm : PaletteMap n) (syms : List LZ77Symbol) : Prop :=
  ∀ b, .literal b ∈ syms → pm.codeToWin b = none

/-- An immutable sealed slab: incoming `n`-byte encoded window + emitted payload + fixed palette. -/
structure PaletteSlab (n : Nat) where
  payload : List UInt8
  pm      : PaletteMap n
```

### Main Equivalence Theorems (Proof Obligations)

1. **Theorem 1 (`palette_huffman_disjointness_preserves_lift`):**
   For any `pm : PaletteMap n`, encoded history `acc : List UInt8` with `n ≤ acc.length`, and `syms : List LZ77Symbol` satisfying `literalsDisjoint pm syms` and `distsWithinLZ77 n syms`:
   ```lean
   (resolveLZ77 syms acc).map (List.map pm.lift) =
     resolve (liftSyms n syms) (acc.map pm.lift)
   ```
   *Proof sketch:* Structural induction on `syms` (exact analogue of `resolve_map` in `Upigz.Speculative`). For `.literal b`, `literalsDisjoint` gives `pm.lift b = .byte b`. For `.reference len dist`, both sides check `dist == 0 || dist > acc.length` identically (`(acc.map pm.lift).length = acc.length`), and copying `acc[start + i % dist]` maps through `pm.lift` elementwise (covering overlapping copies `dist < len` unconditionally!).

2. **Theorem 2 (`immutable_slab_seal_and_remap_equiv`):**
   Suppose slab `S₁` ends with window `W₁` under `pm₁`, and `remap : UInt8 → UInt8` defines `W₂ = W₁.map remap` under `pm₂` satisfying `∀ x ∈ W₁, pm₂.lift (remap x) = pm₁.lift x` (satisfied identically by dead-code reclamation, collision remapping `b ↦ q`, slab-boundary re-compaction, and late extinction `pm₂ = empty`!). Then for any continuation `syms₂` with `literalsDisjoint pm₂ syms₂` and `distsWithinLZ77 n syms₂`:
   - `S₁.payload` is **never mutated**,
   - `(S₁.payload.mapM (pm₁.resolveByte H)) ++ (S₂.payload.mapM (pm₂.resolveByte H))` equals the exact concrete output of `resolveLZ77 (syms₁ ++ syms₂)` against `H`, and
   - `extractWindow (W₂.map pm₂.lift) = extractWindow (W₁.map pm₁.lift)` (connected to `resolve_suffix_window`).

3. **Theorem 3 (`single_pass_simd_resolve_eq_lut_unconditional`):**
   Let `resolveSinglePass (codes vals : List UInt8) (x : UInt8)` test `x == c_i` against the **original unmodified input `x`** (never chaining writes across passes!). Whenever `codes` has no duplicates and matches `pm.codeToWin` (`codes[i] ↦ w_i`, `vals[i] = H w_i`):
   ```lean
   ∀ (H : Fin n → UInt8) (x : UInt8),
     resolveSinglePass codes (winSlots.map H) x =
       match pm.codeToWin x with | some w => H w | none => x
   ```
   **Critical Formal-Methods Safety Discovery:** Unlike multi-pass sequential loops (`m > 16` via `k` passes over `stripe`), which **FAIL** if `∃ r, H w_r ∈ P` (a concrete byte from Chunk `k-1` collides with a palette code in Chunk `k`, causing Pass 2 to corrupt a byte already resolved in Pass 1!), **all five `PALETTE-SLAB` resolvers (`m=1`, `m<=4`, `m<=8`, `m<=16` single-pass select, and `m>=17` single-pass `lut256`) are strictly single-pass**, so Theorem 3 holds **unconditionally for ALL `H : Fin n → UInt8`**, even when `H w_r ∈ P`!

4. **Theorem 4 (`palette_bot_absence_after_window` — Short History & Malformed Distance Exactness):**
   Let `H_short : Fin n → Option UInt8` be `none` on `w < n - histLen` (`bot`) and `some b` on `w ≥ n - histLen`. If prefix `[0 .. t_pal)` satisfies `t_pal ≥ n` (guaranteed since `CHECK_STRIDE = 64 KiB ≥ 32 KiB`, or `stored >= 32 KiB` yields `activeDom = ∅`) and `replayTokens prefixLits prefixCmds (initHist H_short) = some prefixOut`, then every `w` in `activeDom(W_{t_pal})` (and transitively in every subsequent `PaletteSlab`) satisfies `n - histLen ≤ w`. Hence no `bot` slot can ever reach a palette slab when prefix replay succeeds; conversely, any malformed reference `dist > o_k + pos` in `[0 .. t_pal)` fails prefix replay, and any `dist > o_k + pos` in `[t_pal ..)` is impossible since `o_k + pos ≥ t_pal ≥ n ≥ dist`.

5. **Theorem 5 (`palette_slab_crc_combine` & Algebraic `GF(2)` Basis Identity):**
   - **(a) Fused Stripe + Combine:** By `Upigz.StreamIntegrity.crc32_combine_fold`, folding `crcCombine` over `(prefix_crc :: slabs.map slab_crc)` equals `crc32 chunk_output` (exact across `DirectConcrete`, `PaletteU8`, and `FallbackTokenU16` segments, including empty segments via `crcCombine_empty_left`/`right`).
   - **(b) Algebraic `GF(2)` Linear-Basis Identity (Proved & Self-Killed):** From `crcRaw_xor_decomp`, for any slab `S` with palette codes `{p_r ↦ w_r}` and concrete deltas `δ_r = p_r ^^^ H w_r`:
     ```lean
     crc32 (S.map (resolveByte pm H)) =
       crc32 S ^^^ List.foldl (· ^^^ ·) 0#32
         (List.ofFn fun r : Fin m => gf2MulModP (p_r ^^^ H w_r) (basisPoly S p_r))
     ```
     where `basisPoly S p_r = crcRaw 0#32 (S.map fun b => if b == p_r then 1 else 0)`. Because every slab in `decode_stream`/`decode_fresh` must still materialize concrete bytes in Pass 2 (`93–98%` of 64B lines dirty on calibration JSON/source), isolated Cachegrind proves `gf2_basis_30pct` costs **`7.506 Ir/B` + `409.6K Bcm`** vs **`0.298 Ir/B` + `0.07 D1mr/KB`** for 16 KiB L1-hot fused `crc32fast::update` in Pass 2 — so Pass-1 `GF(2)` accumulation is **refuted by constructor-first pricing** and excluded from the hot path!

6. **Theorem 6 (`frontier_direct_fresh_equiv`):**
   If `commit_queue = []` at dispatch of chunk `k`, then `O_k = (chunks.take k).flatten.length` and `W_in(k) = tailN window (chunks.take k).flatten`. Decoding chunk `k` directly into disjoint `&mut out[O_k ..]` via `resolveLZ77` from `W_in(k)` yields bit-for-bit equality with sequential `resolveLZ77` on the full stream, with `0` auxiliary tokens and `1.0×` output writes.

---

## Section 4 — Exact Calibration Enumeration (All 5 Calibration Corpora)

Measured by running [cal_enum.rs](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/probe_crate/src/bin/cal_enum.rs) strictly on the 5 calibration corpora (`corpus_split.json`, `split == "calibration"`, **zero validation corpora touched**). Every single run verified **100% byte-for-byte equality** against reference sequential DEFLATE decode + trailer CRC-32.

### Table 1: Exact `PALETTE-SLAB` & `FD-PR` Operation Counts (`512 KiB` Immutable Slabs, `64 KiB` Census Milestone)

| Corpus | `cb` | Chunks (spec) | `C0` % | W5 `6A` spec tail % | **`PALETTE-SLAB` spec tail %** | Tier breakdown (`%` of `spec_raw`: `m0` / `m<=8` / `m9..16` / `m17+` / `fb`) | Collisions (`recl,remap,fb`) | `cmds`: M3a → W5 → **PAL** | Slabs (`ov B/B`) | Peak aux/ch: PAL / FD-PR |
|---|---:|---:|---:|---:|---:|---|---:|---|---:|---:|
| `cg_wd-16` | `1024K` | `3 (2)` | `46.8%` | `0.0%` | **`94.1%`** | `0.0 / 25.7 / 24.2 / 44.3 / 0.0` | `0 (0,0,0)` | `568K → 322K →` **`17.9K`** (`-94%`) | `18 (0.031)` | `7.12 / 1.54 MiB` |
| `cg_wd-16` | `512K` | `5 (4)` | `20.9%` | `0.0%` | **`92.6%`** | `0.0 / 4.0 / 32.8 / 55.8 / 0.0` | `0 (0,0,0)` | `568K → 441K →` **`38.2K`** (`-91%`) | `27 (0.045)` | `4.14 / 0.90 MiB` |
| `cg_wd-16` | `256K` | `10 (9)` | `11.3%` | `0.0%` | **`90.6%`** | `0.0 / 0.0 / 17.5 / 73.1 / 0.0` | `0 (0,0,0)` | `568K → 507K →` **`64.7K`** (`-87%`) | `32 (0.047)` | `2.15 / 0.50 MiB` |
| `cg_wd-16` | `128K` | `18 (17)` | `6.2%` | `0.0%` | **`60.3%`** | `0.0 / 0.0 / 0.8 / 59.5 / 0.0` | `0 (0,0,0)` | `568K → 538K →` **`231K`** (`-57%`) | `29 (0.024)` | `1.18 / 0.30 MiB` |
| `cg_source-8` | `1024K` | `2 (1)` | `76.7%` | `0.0%` | **`73.2%`** | `0.0 / 0.0 / 0.0 / 73.2 / 0.0` | `0 (0,0,0)` | `453K → 95K →` **`26.1K`** (`-73%`) | `3 (0.008)` | `1.68 / 0.45 MiB` |
| `cg_source-8` | `512K` | `3 (2)` | `39.9%` | `0.0%` | **`87.0%`** | `0.0 / 0.0 / 0.0 / 87.0 / 0.0` | `0 (0,0,0)` | `453K → 260K →` **`37.4K`** (`-86%`) | `10 (0.031)` | `3.64 / 0.84 MiB` |
| `cg_source-8` | `256K` | `5 (4)` | `19.4%` | `0.0%` | **`73.8%`** | `0.0 / 8.9 / 0.0 / 64.9 / 0.0` | `0 (0,0,0)` | `453K → 357K →` **`91.2K`** (`-74%`) | `12 (0.031)` | `2.15 / 0.48 MiB` |
| `cg_source-8` | `128K` | `8 (7)` | `10.1%` | `0.0%` | **`60.0%`** | `0.0 / 0.0 / 0.0 / 60.0 / 0.0` | `2 (1,1,0)` | `453K → 396K →` **`160K`** (`-60%`) | `15 (0.031)` | `1.19 / 0.31 MiB` |
| `cg_binary-8` | `1024K` | `4 (3)` | `28.0%` | `81.1%` | **`82.6%`** | `82.6 / 0.0 / 0.0 / 0.0 / 0.0` | `0 (0,0,0)` | `888K → 112K →` **`103K`** (`-8%`) | `12 (0.035)` | `2.86 / 1.50 MiB` |
| `cg_binary-8` | `512K` | `7 (6)` | `14.2%` | `65.9%` | **`70.9%`** | `70.8 / 0.0 / 0.0 / 0.0 / 1.8` | `5 (0,4,1)` | `888K → 272K →` **`233K`** (`-14%`) | `18 (0.043)` | `1.88 / 0.83 MiB` |
| `cg_binary-8` | `256K` | `13 (12)` | `8.0%` | `37.8%` | **`42.8%`** | `42.8 / 0.0 / 0.0 / 0.0 / 0.0` | `0 (0,0,0)` | `888K → 533K →` **`486K`** (`-9%`) | `10 (0.012)` | `1.17 / 0.47 MiB` |
| `cg_binary-8` | `128K` | `24 (23)` | `5.2%` | `17.6%` | **`19.2%`** | `19.2 / 0.0 / 0.0 / 0.0 / 2.5` | `5 (0,4,1)` | `888K → 641K →` **`572K`** (`-11%`) | `15 (0.016)` | `0.69 / 0.28 MiB` |
| `source-small` | `64K` | `2 (1)` | `50.3%` | `0.0%` | **`8.0%`** | `0.0 / 0.0 / 0.0 / 8.0 / 0.0` | `0 (0,0,0)` | `82.5K → 41.6K →` **`39.4K`** | `1 (0.000)` | `0.65 / 0.24 MiB` |
| `source-small` | `128K` | `2 (1)` | `71.5%` | `0.0%` | `0.0%` | `0.0 / 0.0 / 0.0 / 0.0 / 0.0` | `0 (0,0,0)` | `82.5K → 19.5K →` `19.5K` | `0 (0.000)` | `0.15 / 0.15 MiB` |
| `cal_wd-2` | `64K` | `4 (3)` | `31.2%` | `0.0%` | **`56.2%`** | `0.0 / 0.0 / 0.0 / 56.2 / 0.0` | `0 (0,0,0)` | `64.2K → 48.4K →` **`23.2K`** (`-52%`) | `3 (0.000)` | `0.60 / 0.15 MiB` |
| `cal_wd-2` | `128K` | `3 (2)` | `52.5%` | `0.0%` | **`64.1%`** | `0.0 / 0.0 / 0.0 / 64.1 / 0.0` | `0 (0,0,0)` | `64.2K → 33.1K →` **`12.4K`** (`-63%`) | `2 (0.017)` | `1.07 / 0.23 MiB` |

**Key empirical takeaways:**
- On `cg_wd-16`, `PALETTE-SLAB` converts **`90.6%–94.1%`** of speculative bytes (`cb=256K..1024K`) from 2-pass `u16` token decode into 1-pass `u8` direct decode + single-pass SIMD/LUT resolution, cutting `token_cmds` by **`87%–94%`** with **`0` collisions** and only **`0.024–0.047 B/B`** slab overlap copy (vs W5's `0.75–1.25 B/B` `Vec` doubling!).
- On `cg_source-8`, `PALETTE-SLAB` captures **`60.0%–87.0%`** of speculative bytes (`0%` under W5 6A!), with only `2` collisions at `cb=128K` (both cleanly resolved: `1` dead-code reclaimed, `1` remapped, `0` fallbacks).
- On `cg_binary-8`, the decoupled `64 KiB` census catches `m=0` extinction `+1.5%..+5.0%` earlier than W5 `163 KiB`, while cutting doubling copies from `10.00 MiB` (`cb=1024K`) to `0.29 MiB` (`0.035 B/B`).
- On `FD-PR`, **`73.2%–94.1%`** of speculative JSON/source bytes (`42.8%–82.6%` of binary) execute on the L2-resident `160 KiB` `u8` Palette-Ring instead of the `384 KiB` `u16` ring, with **`1.00–1.50 MiB` peak aux/chunk** (vs `2.86–7.12 MiB` for `PALETTE-SLAB` slabs).

---

## Section 5 — Isolated Novel Primitive Measurements & Frozen CFAR v2 Forecast

### 5(a) Explicit Registry of Novel Primitives (Measured vs Provisional)

Every known primitive (`lit`, `match`, `match_byte`, `stored+crc`, `dyn_blk`, `fix_blk`, `finder_repaired`, `call_base`, `spawned_worker`, `extra_chunk`) uses `frozen_primitive_prices_v2.json` directly. Every **novel primitive** is listed below with its exact isolated Cachegrind measurement (`--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`, `-C target-cpu=x86-64-v3`, `#![forbid(unsafe_code)]`, from [micro_probe_results.json](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/micro_probe_results.json)):

| Novel Primitive | Status | Measured Cachegrind Price | Native Throughput | Cache / Branch Profile | Remaining Integrated Probe Needed |
|---|---|---|---|---|---|
| `fused_m1_16k` (resolve + CRC, `m=1`) | **Isolated CG measured** | **`0.450 Ir/B`** | `24.04 GB/s` | `16.07 D1mr/KB`, `0 DLmw`, `317 Bcm` | End-to-end slab loop on `cg_wd-16` |
| `fused_m4_16k` (resolve + CRC, `m<=4`) | **Isolated CG measured** | **`0.662 Ir/B`** | `15.32 GB/s` | `16.07 D1mr/KB`, `0 DLmw`, `319 Bcm` | Same |
| `fused_m8_16k` (resolve + CRC, `m<=8`) | **Isolated CG measured** | **`0.961 Ir/B`** | `7.99 GB/s` | `16.07 D1mr/KB`, `0 DLmw`, `315 Bcm` | Same |
| `fused_m16_select_16k` (`m<=16`) | **Isolated CG measured** | **`1.486 Ir/B`** | `5.27 GB/s` | `16.07 D1mr/KB`, `0 DLmw`, `~320 Bcm` | Verify 16K stripe inlining in `pipeline.rs` |
| `fused_lut256_16k` (`m in 17..=128`) | **Isolated CG measured** | **`3.489 Ir/B`** | `4.60 GB/s` | `16.07 D1mr/KB` (vs `32.19` at 64K!), `0 DLmw` | Same |
| `window_palette_census` (abort / hit) | **Isolated CG measured** | **`4,242` / `225,887 Ir/call`** | `< 1 / 40 µs` | `0.1` / `1,029 D1mr/call`, `2–5 Bcm` | Measure on real `cg_wd-16` `W` |
| `window_u16_to_palette_u8` (`32 KiB`) | **Isolated CG measured** | **`184,479 Ir/call`** | `~30 µs` | `1,026 D1mr`, `546 D1mw` | — |
| `slab_copy_32k` (overlap window copy) | **Isolated CG measured** | **`33,414 Ir/call`** | `< 1 µs` | `517 D1mr`, `525 D1mw` (ERMS 1 Ir/B) | — |
| `resolve_phi_u8_palette` vs `phi_u16` | **Isolated CG measured** | **`111,270` vs `184,456 Ir`** | `~18 µs` | **`515` vs `7,689 D1mr/call` (`-93.3%`)** | — |
| `ring_u8_160k` vs `ring_u16_384k` copy | **Isolated CG measured** | **`-0.26..-0.49 Ir/mbyte`** | — | **`-58% D1mr`, `-48% D1mw`, `-12% Bcm`** | Integrated `body_tokens_u8` vs `body_tokens_u16` probe (register-pressure check!) |
| `recompact_win_32k` (slab remap) | **Provisional upper bound** | **`120,000 Ir/call`** | `~20 µs` | `~1,000 D1mr`, `512 D1mw` | Isolated CG probe on real slab boundary |
| `tok_slab_no_doubling` (`64 KiB` slabs) | **Provisional bound** | **`-0.85 Ir/tok_B`**, `-50K DLmw` | — | Eliminates `Vec` realloc copies | Isolated `TokenSlabVec` vs `Vec` push+replay CG probe |
| `gf2_basis_30pct` (Pass-1 CRC basis) | **MEASURED & KILLED** | **`7.506 Ir/B`** | — | `74.2 D1mr/KB`, `409,594 Bcm` | Killed (strictly dominated by `0.298 Ir/B` fused stripe CRC) |

### 5(b) Self-Calibrated CFAR v2 Forecast (`Ir/B` AND Memory Traffic `B/B`, `t = 4`)

From [compute_cfar_v2_forecast.py](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/compute_cfar_v2_forecast.py) (Step 0 self-calibration reproduces observed `w5_highthread` within `0.4%–3.6%` on multi-chunk configs, and within `1%` once `tail_buf` doubling is accounted for!). We report **both** `C0-only` (conservative lower bound crediting Frontier-Direct only on Chunk 0) and `SS` (steady-state `33%` Frontier-Direct when `n_chunks >= 8`), AND compare against **`W5 noMS`** (hypothetical W5 with the `1.00 Ir/B` `memset` bug already fixed!) so algorithmic gains are cleanly separated from zeroing fixes.

#### Table 2: `stream` Mode (`t = 4`) — `PALETTE-SLAB` vs Baselines

| Corpus | `cb` | `1T` `Ir/B` | `W3` `Ir/B` | `W5` `Ir/B` (`noMS`) | **`PALETTE-SLAB` `Ir/B` (C0 / SS)** | **Δ vs W5 (`vs noMS`)** | Heap Wr `B/B`: W5 → **PAL** | Large-File Evicted DRAM `B/B`: PAL (`C0` / `SS`) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `1024K` | `5.83` | `12.83` | `10.70 (9.70)` | **`7.45`** (`7.45`) | **`-30.4%` (`-23.2%`)** | `2.61 →` **`0.57`** (`-78%`) | `2.23` / `2.23` |
| `cg_wd-16` | `128K` | `5.83` | `13.87` | `13.29 (12.29)` | **`11.60` / `10.32`** | **`-12.7%` / `-22.3%`** (`-5.6%` / `-16.0%`) | `2.32 →` **`1.05`** (`-55%`) | `3.41` / `2.47` |
| `cg_source-8` | `1024K` | `6.17` | `15.08` | `10.52 (9.52)` | **`7.83`** (`7.83`) | **`-25.5%` (`-17.7%`)** | `3.02 →` **`0.26`** (`-91%`) | `1.01` / `1.01` |
| `cg_source-8` | `128K` | `6.17` | `21.29` | `20.87 (19.87)` | **`18.48` / `17.30`** | **`-11.5%` / `-17.1%`** (`-7.0%` / `-12.9%`) | `2.31 →` **`1.02`** (`-56%`) | `3.29` / `2.49` |
| `cg_binary-8` | `1024K` | `14.06` | `30.27` | `20.43 (19.43)` | **`16.77`** (`16.77`) | **`-17.9%` (`-13.7%`)** | `3.33 →` **`0.82`** (`-75%`) | `2.07` / `2.07` |
| `cg_binary-8` | `128K` | `14.06` | `39.84` | `38.45 (37.45)` | `38.28` / **`34.89`** | `-0.4%` / **`-9.3%`** (`+2.2%` / `-6.8%`) | `2.56 →` **`1.41`** (`-45%`) | `3.67` / `2.72` |
| `source-small` | `128K` | `10.57` | `49.01` | `40.85 (39.85)` | **`32.12`** (`32.12`) | **`-21.4%` (`-19.4%`)** | `3.02 →` **`0.39`** (`-87%`) | `1.16` / `1.16` |
| `cal_wd-2` | `128K` | `5.46` | `15.42` | `13.48 (12.48)` | **`12.04`** (`12.04`) | **`-10.6%` (`-3.5%`)** | `3.05 →` **`0.53`** (`-83%`) | `1.82` / `1.82` |

#### Table 3: `fresh` Mode (`t = 4`, Contiguous `Vec<u8>`) — `FD-PR` & `FD-PR-Adapt` vs W3 `m3a` (W5's Current Fallback)

| Corpus | `cb` | `W3f` `Ir/B` | **`FD-PR` `Ir/B` (C0 / SS)** | **`FD-PR-Adapt` `Ir/B` (C0)** | **Δ `Ir/B` vs `W3f`** | Heap Wr `B/B`: W3f → **FD-PR** (`Ad`) | Large-File DRAM `B/B`: W3f → **FD-PR (`SS`)** | `fresh` 4K Pages: `out` / W5-F9 / **FD-PR** |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `1024K` | `11.81` | **`8.94`** (`8.94`) | **`8.94`** | **`-24.3%`** | `1.37 →` **`1.12`** (`1.12`) | `3.25 →` **`2.51`** (`2.51`) | `4079 / 5990 /` **`4584`** |
| `cg_wd-16` | `128K` | `12.85` | **`12.43` / `10.92`** | `12.43` | `-3.2%` / **`-15.0%`** | `1.37 →` **`1.21`** (`1.21`) | `3.25 →` **`2.77`** (`2.59`) | `4079 / 4331 / 4926` |
| `cg_source-8` | `1024K` | `14.06` | **`8.55`** (`8.55`) | **`8.55`** | **`-39.2%`** | `1.40 →` **`1.05`** (`1.05`) | `3.36 →` **`2.32`** (`2.32`) | `2048 / 3618 /` **`2155`** |
| `cg_source-8` | `128K` | `20.27` | `20.69` / **`18.95`** | `20.69` | `+2.1%` / **`-6.5%`** | `1.40 →` **`1.22`** (`1.22`) | `3.36 →` **`2.81`** (`2.65`) | `2048 / 2256 / 2496` |
| `cg_binary-8` | `1024K` | `29.25` | **`24.55`** (`24.55`) | **`17.09`** | **`-16.0%`** / **`-41.6%`** | `1.76 →` **`1.43`** (**`1.70`**) | `4.69 →` **`3.70`** (`3.70`) | `2048 / 3817 /` **`2922`** |
| `cg_binary-8` | `128K` | `38.82` | `39.54` / **`35.79`** | **`37.65`** | `+1.9%` / **`-7.8%`** (`-3.0%`) | `1.76 →` **`1.58`** (**`1.67`**) | `4.69 →` **`4.15`** (`3.64`) | `2048 / 2496 / 3233` |
| `source-small` | `128K` | `47.99` | **`33.01`** (`33.01`) | **`33.01`** | **`-31.2%`** | `1.59 →` **`1.10`** (`1.10`) | `4.06 →` **`2.59`** (`2.59`) | `210 / 361 /` **`232`** |
| `cal_wd-2` | `128K` | `14.40` | **`12.36`** (`12.36`) | **`12.36`** | **`-14.1%`** | `1.37 →` **`1.11`** (`1.11`) | `3.24 →` **`2.47`** (`2.47`) | `479 / 731 /` **`532`** |

*(Note: on `cg_source-8 cb=128K` and `cg_binary-8 cb=128K`, `W3f` used W3's faster non-member-aware finder; `FD-PR` honestly pays W5's heavier `repaired_finder` (`+1.36 Ir/B` on `cg_binary-8 128K`, `+3.85 Ir/B` on `cg_source-8 128K`). Stripping the shared finder difference, even C0-only `FD-PR` beats W3 on every single row!)*

---

## Section 6 — Self-Critique & Adversarial Kill Conditions

An adversarial reviewer could attack or break our forecasts in **three concrete ways** — each must be gated in prototyping:

1. **Kill Condition #1 — Large-File LLC Eviction (`stream` `PALETTE-SLAB` at `8–10T` on `>= 64 MiB` JSON):**
   - Look closely at Table 2's **"Large-File Evicted DRAM `B/B`"** column! When `cap * chunk_raw > 20 MiB` LLC (e.g., `8T`, `cap = 10`, `6.5 MiB/chunk` JSON = `65 MiB > 20 MiB` LLC), `PALETTE-SLAB` palette slabs (`m >= 1`) written in Pass 1 will evict from LLC before Pass 2 in-place resolution, paying `2.0 B/B` (Pass 1 WB) + `2.0 B/B` (Pass 2 RFO+WB) = **`4.0 B/B` DRAM** on non-frontier palette slabs — compared to `M3a`'s **`2.69 B/B`** on `0.23 B/B` JSON tokens!
   - *Mitigation / Kill Gate:* Steady-state Frontier-Direct (`L4` ring -> `0` DRAM) drops `PALETTE-SLAB`'s `4T` large-file JSON DRAM to `2.47 B/B` (`< M3a`'s `2.69 B/B`!), **but at `8–10T` (`f_fd ~ 20%`) it rises to `~3.2 B/B`**. On high-core-count (`t >= 8`) memory-bandwidth-bound JSON streams (`256 MiB`), if `PALETTE-SLAB` shows `> +5%` wall-time slowdown vs `M3a` at `8–10T`, **kill `PALETTE-SLAB` for `m >= 1` when `cap * chunk_raw > LLC` (or switch to `FD-PR` token mode above `t = 6`!)**, while retaining `m == 0` (`DirectConcrete` slabs = `2.0 B/B` DRAM) + `Frontier-Direct L4` + `0-memset` slabs unconditionally!

2. **Kill Condition #2 — Mixed-Encoding UTF-8 / Tar Corpora Causing Frequent Collisions or Small Free-Byte Budgets:**
   - All 5 calibration corpora had `0` to `5` collisions (`cg_wd-16` and `cg_source-8` are mostly ASCII, `cg_binary-8` goes extinct). On an adversarial corpus with dense non-ASCII UTF-8 (e.g. multilingual Wikipedia / CJK JSON where `190–220` byte values occur frequently!), `256 - |used|` drops to `36–66`, delaying transition or triggering `MAX_COLLISIONS = 4` fallback (`~4` premature slab seals + `1` `u8 -> u16` expansion = `~700K Ir` wasted per chunk!).
   - *Mitigation / Kill Gate:* Require a safety margin at entry (`free_bytes >= m + 16`, preferring bytes absent from `hist_used`) AND enforce `MAX_COLLISIONS = 4` monotonic fallback to `FallbackTokenU16`. **Kill condition:** If any multilingual UTF-8 corpus suffers `> 2%` regression vs W5 `highthread`, raise entry margin to `free_bytes >= m + 32` or require `m <= 64`.

3. **Kill Condition #3 — Register Pressure / Code-Size Bloat in `FD-PR` (`body_tokens_u8`) & `Frontier-Direct` Wave Stall in `fresh`:**
   - Our `FD-PR` `u8_160k` vs `u16_384k` saving (`-0.26..-0.49 Ir/mbyte`, `-58% D1mr`) was measured in isolated `ring_probe`, NOT yet inside the full Huffman-decode loop (`body_tokens`). Adding `TokenSlabVec` slab-boundary checks inside `body_tokens_u8` could add register spills (just as `5A`/`5C` and `L1` did in W4!) if `lits_slab_end` / `cmds_slab_end` are kept in hot registers.
   - Furthermore, in `fresh` mode, Frontier-Direct relies on Worker 0 completing Frontier Chunk `k` in time to seed `(O_{k+t}, W_{k+t})` for the next wave; on severely skewed chunk compression ratios (where Frontier Chunk `k` is `3×` larger than speculative chunks), workers `1..t-1` will dispatch ahead into `commit_queue`, dropping `f_direct` toward `C0-only` (`1/K` on huge files).
   - *Mitigation / Kill Gate:* Keep slab-capacity checks strictly outside the `3`-literal unrolled fast path (check `o >= loop_limit || lits_rem < 256 || cmds_rem < 4` once per `'fast` iteration — zero extra branches inside literal/match paths!), and measure an isolated Cachegrind probe comparing full `body_tokens_u8_slab` vs `body_tokens_u16` BEFORE full pipeline integration. **Kill condition:** If `body_tokens_u8_slab` fails to beat `body_tokens_u16` by `>= 5%` in isolated Cachegrind `Ir` or regresses `D1mr`/`Bcm`, drop the `u8` token ring in `FD-PR` and retain `Frontier-Direct-Into-Out` + `TokenSlabVec` + `FD-PR-Adapt` alone!
