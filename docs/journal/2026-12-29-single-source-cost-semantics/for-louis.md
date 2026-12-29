# Single-Source Cost Semantics, Explained Simply (for Louis)

## The Short Version

Until now, `upigz`'s performance pipeline kept **four separate copies** of token replay / LZ77 work by hand and hoped they stayed in sync. This prototype shows you can write the token-replay logic **once** against a tiny operation vocabulary and plug in four different interpreters—including the full-speed safe Rust fast path and a zero-buffer cost distillate—without sacrificing the fast path.

What that buys you is **trustworthy operation counts** (no more silent drift between the decoder and its distillate). What it **cannot** buy you is i9-10900K wall-clock nanoseconds. In fact, during our own verification we accidentally triggered a live demonstration of why: shifting an unrelated cold function's address by 16 bytes swung our baseline's wall time by ~8% on Xeon while every Lean tick and every Cachegrind instruction count stayed 100.0% identical.

---

## 1. Which Hand-Maintained Representations This Eliminates

Before this branch, answering "how much work did the decoder do?" meant keeping four separate things aligned by hand:

1. **The Lean behavioral specification** (`resolveLZ77` / `replayTokens`): says which bytes a stream produces.
2. **A second Lean function just for costs** (`CostSemantics.lz77Cost`): walks the input symbol list separately and adds up tick counts. Because it never actually ran the decoder, its "noninterference" theorem held trivially (`rfl`), and on malformed inputs it kept counting symbols *after* the decoder had already stopped on an error (we proved a 3-symbol counterexample where the decoder stops after 1 byte while the old cost function counts 7).
3. **A hand-written ~2,200-line Rust distillate** (`distillate/src/decoder.rs`): a second, byte-by-byte reimplementation of the decoder with `ops.* += ...` sprinkled through it. Because it was maintained separately from the real decoder, drift bugs crept in and had to be caught by manual audit (like `ring_stride` 65,536 vs 65,214, or always-zero 6A suffix counters).
4. **The real safe Rust fast path** (`w6_candidate`'s 3-zone BCE / 8-byte padded literal / L2 two-tier SIMD/doubling replay loop): the code that actually runs fast, with no formal connection to (2) or (3).

### How the Single-Source Design Collapses (2) and (3)

Think of the replay algorithm as a recipe that doesn't hard-code *how* each primitive step executes—instead it calls a tiny operation interface (the 12-method `ReplayOps` trait in Rust, mirroring the 4-operation `ReplayAlg` class in Lean): "copy literals", "copy a match", "update CRC", "record a match command", etc.

You write the 3-zone control flow **once**, then swap in whichever interpreter you need:

- **`FastInterp` (production fast path)**: runs W6's verbatim 8-byte padded literal copy, L2 two-tier SIMD/doubling copy, and `crc32fast`, with empty no-op cost hooks. Because Rust monomorphizes generics at compile time, LLVM compiles away the cost hooks completely—**0 vtable calls**, **14 fewer static instructions** than the hand-written W6 baseline, and **+0.45% to +1.78% dynamic instructions** (`0.96×–1.02×` wall time once 32-byte branch alignment is controlled).
- **`RefByteInterp` (reference interpreter)**: runs simple byte-by-byte loops through the exact same control flow so differential tests can check the L2 fast path against the obvious scalar version.
- **`CountingInterp<Inner>` (coupled counter)**: wraps *either* `FastInterp` or `RefByteInterp` and ticks the 8 `ReplayCost` counters in the exact same step that executes each operation. You cannot drift from the decoder because you *are* running the decoder.
- **`CostOnlyInterp` (zero-buffer distillate)**: sets the output buffer type to `()` (zero bytes allocated!) and makes all byte copies and CRC updates no-ops. LLVM compiles the **exact same 3-zone function** down to 367 instructions, 0 calls, 0 bounds checks, and 0 output memory—running **3.2×–11.6× faster** than full `fresh`-buffer replay (`2.8×–10.1×` on reused buffers; `9.3–48.1 GB/s`) while guaranteeing the exact same counts (including exact prefix counts up to the point of failure).

In Lean, we prove three things once and for all (37 theorems, core Lean alone, no Mathlib, standard axioms only):
1. **Erasure**: throwing away the ticks from the counted interpreter gives back the exact original `resolveLZ77` / `replayTokens` byte semantics.
2. **Distillate & abstract agreement**: the counted ticks agree with the static distillate on valid streams and with the byte-free abstract interpreter on *both* valid and failing streams.
3. **3-zone fast-path refinement**: the sequential 3-loop packed fast path (32-bit unpacking, load-bearing 8-byte padding, unchecked Zone-2 distances, exponential-doubling 4-tier L2 copy, sequential window wrap-around, and exact end checks) produces the exact same bytes and 8-field costs as the simple reference interpreter on every valid stream.

**What you no longer maintain by hand**: the separate Lean `lz77Cost` recursion and the hand-written parallel Rust distillate copy of token replay. (CFAR's Python price table and decision rules stay completely untouched—this feeds CFAR trustworthy operation counts instead of trying to replace CFAR.)

---

## 2. Two Honest Caveats We Caught Along the Way

1. **"Zero-cost abstraction" still needs `objdump` and Cachegrind**: Our first Rust draft had a dead post-loop `if PAD_LITS && lp > lits_len` check that looked completely free in source code—`PAD_LITS` is a compile-time `const bool`! Yet Cachegrind caught a **+7.19% instruction spike** and **+10–12% slowdown** because that extra MIR basic block nudged LLVM into spilling a loop register (`lits_safe`) to the stack. Simplifying it to `if lp > lits_len` immediately eliminated 5.41 percentage points, leaving only a tiny, honest **+1.78%** (+2 instructions per Zone-2 command) from LLVM pre-lowering `out[o..o + 8]` inside the trait method before inlining.
2. **Malformed streams inside Zone 2**: On every valid stream, all 9 Rust arms and Lean agree 100%. On *malformed* streams that run out of literal bytes inside Zone 2, `PAD_LITS = true` (both W6's baseline and `counted_fast`) reads into the 8 zero pad bytes and waits until Zone-2 exit to reject `lp > lits_len`, which can tick one extra match before failing; `PAD_LITS = false` (`counted_ref`, `CostOnlyInterp`) and Lean fail immediately at the offending command.

---

## 3. What This CANNOT Establish About i9-10900K Time

Even with 37 Lean theorems, 17 Lean↔Rust cross-check vectors, and exact Cachegrind instruction counts, this framework **cannot predict or bound wall-clock time on the i9-10900K**. That is not a missing proof—it is a boundary of what operation counts contain.

1. **Code layout and microarchitectural quirks (seen live on our VM)**:
   When we refactored `replay_cost_only_abstract`, we did not touch a single byte of `baseline_w6`, and its static instructions and Cachegrind counts stayed identical to the last decimal. Yet shifting its link address by **+16 bytes** (`0x6bca0` → `0x6bcb0`) made `baseline_w6` run **~8% faster** (`702.5 µs` → `648.4 µs`) because fewer Zone-2 branches landed on 32-byte Skylake/Cascade Lake JCC-erratum boundaries (disabling the µop cache). Adding `-x86-align-branch-boundary=32` sped up `fast_single_source` by **7%–18%** (and `baseline_w6` by **0%–10%**) and collapsed the ratio back to `0.96×–1.02×`. Neither Lean ticks nor Cachegrind `Ir` can see a 16-byte address shift.
2. **Cache hierarchy and physical page placement**:
   On the i9-10900K, the 128 KiB pointer-chase calibration varied from **2.7 ms to 5.5 ms** (a 2× swing) for identical instructions at one thread, consistent with physical page coloring / L2–L3 set conflicts. Two runs with identical `ReplayCost` vectors can hit completely different L1/L2/L3 miss rates depending on which physical pages the OS hands out.
3. **Full-lifetime OS and allocator costs**:
   Our `fresh` benchmark (`vec![0u8; n]` + first-touch/replay + `drop(buf)`) adds **+53–92 µs** per 2 MiB buffer (+8–18% on `baseline_w6`, +9–13% on `fast_single_source`) on top of warm-buffer replay—pure kernel zero-page faults, TLB activity, and `munmap`/allocator teardown that do not appear in token-replay operation counts. On multi-threaded i9 runs (10–20 threads), first-touch faults, TLB shootdowns, and cache-line coherence ping-pong dominate the residuals CFAR already sees.
4. **Out-of-order execution, IPC, and branch prediction**:
   Counting `matchCopies`, `longMatchCopies`, and `overlapMatchCopies` tells you *how many* matches happened, not whether the i9's TAGE branch predictor mispredicted the length tier, whether store-to-load forwarding stalled on a short `dist = 3` overlap, or how many µops per cycle retired alongside `crc32fast`'s PCLMULQDQ pipeline.
5. **Compiler lowering (`rustc` / LLVM)**:
   Lean proves properties of the mathematical model, not of `rustc 1.99.1`'s x86-64 code generator. Upgrading `rustc` or changing a flag can change register allocation, inlining, or vectorization without changing a single operation count.

### Bottom Line

This work finishes the job Section 4 of `implications.md` actually asked for: **it makes the operation counts trustworthy by construction without slowing down the decoder**, eliminating the hand-written distillate drift that previously had to be policed by audit. Turning those trustworthy counts into i9-10900K time predictions—and deciding which decoder variant actually wins—still belongs to **CFAR's machine-gap modeling and paired i9-10900K measurements**.
