# CP1 Analytical Model — Wave 5 Low-Thread Composition (`1T` & `2T`)

Reproducible model script: [`cp1_model.py`](cp1_model.py) → [`data/cp1_forecast.json`](data/cp1_forecast.json).
All baseline component deltas are taken verbatim from verified Wave 4 Cachegrind JSONs (`I1=32K, D1=32K, LL=20M`, `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `lto = "fat"`, `codegen-units = 1`, `#![forbid(unsafe_code)]`).

---

## 1. Why `L2` Shifts `f*` and `B(2)` (Zero Assumptions)

In Wave 4 Peer 3 (`research/w4-asymmetric-split`), `Split-Direct 2T` set `f* = 0.57` from:

$$f^* = \frac{p_1}{d + p_1}, \qquad \frac{T^*}{d} = f^*\left(1 + \frac{r_2}{2}\right), \qquad r_2 = \frac{p_2}{d}$$

Composing Peer 4's `L2` unified output-frame + 2-tier match copy into `direct_u8` (`d`) cuts Core 0's prefix cost by **`-7.0%` to `-14.1%` modeled `cyc/B`** (`-9.9%` to `-18.4%` `Ir`), while leaving Core 1's symbolic Pass 1 (`p1`, writing `u16` markers) largely unchanged. Simultaneously, `L2` speeds up `p2` replay (`~0.85–0.90×`) **and** accelerates the `1T direct_1t` baseline that `2T` must beat.

### Predicted Asymptotic `f*` & Critical-Path Ratio (`SD / d_L2`)

| Slice | `f_W4` (no `L2`) | **`f_L2` (no `6A`)** | **`f_L2+6A`** | `SD/d` (W4) | `SD/d` (`L2`, no `6A`) | **`SD/d` (`L2 + 6A`)** |
|---|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 0.562 | **0.581** | 0.555 | 0.727× | 0.746× | **0.657×** |
| `cg_source-8` | 0.563 | **0.592** | 0.524 | 0.755× | 0.785× | **0.601×** |
| `cg_binary-8` | 0.558 | **0.583** | 0.508 | 0.706× | 0.731× | **0.554×** |
| `cg_heldout-docs-8` | 0.581 | **0.601** | 0.533 | 0.768× | 0.789× | **0.592×** |
| `cg_heldout-elf-l9-8` | 0.562 | **0.579** | 0.508 | 0.725× | 0.742× | **0.558×** |
| `cg_heldout-logs-l1-8` | 0.577 | **0.613** | 0.577 | 0.781× | 0.829× | **0.688×** |
| **Mean** | **0.567** | **0.591** | **0.534** | **0.744×** | **0.770×** | **0.608×** |

**Key falsifiable forecasts:**
1. **`L2` alone (`no-6A`) pushes `f*` UP from `0.57` → `0.59–0.63`:** at `8 MiB` compressed super-chunks, `f = 0.60` minimizes GM (`0.735×`, `max = 0.807×`), while `f = 0.63` minimizes worst-case (`max = 0.762×`, `GM = 0.744×`). Staying at `f = 0.57` leaves Core 1 slightly overloaded (`max = 0.865×` on `heldout-logs-l1`).
2. **`6A` extinction on Core 1's suffix pulls `f*` back DOWN to `0.53–0.57` (and cuts `SD/d` by `~0.10–0.18×`!):** on dying streams (`source`, `binary`, `docs`, `elf-l9`), `6A` triggers past `97,982` bytes inside `[s_1 .. mid]` and `[mid .. end]`, turning both Pass 1 tail and Pass 2 tail into direct `u8` (`L2`-accelerated). `f = 0.55` minimizes GM (`0.629×`, `max = 0.733×`), while `f = 0.60` minimizes worst-case (`max = 0.679×`, `GM = 0.657×`).
3. **Empirically verify both** across `f ∈ {0.48, 0.52, 0.55, 0.57, 0.60, 0.63, 0.67}` in CP3 — **do not assume `0.57`!**

---

## 2. Analytical `B(2)` Crossover Forecast (`SD_2T / direct_1t_L2`, Warm `OnceLock` LUT)

With `f = 0.59`, `resolve_phi_valid = 159k cyc`, `sync = 150k cyc` (single persistent worker thread, zero per-super-chunk `Box` allocs), and `phi_snap = 15k cyc`:

| `gz_sz` | `wd-16` | `source` | `binary` | `heldout-docs` | `heldout-elf-l9` | `heldout-logs-l1` | `max` | `GM` |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `32K` | 1.169× | 2.782× | 4.859× | 4.950× | 1.823× | 8.965× | 8.965× | 3.295× |
| `64K` | 0.927× | 1.755× | 2.768× | 2.848× | 1.251× | 4.880× | 4.880× | 2.068× |
| `128K` | 0.806× | 1.241× | 1.723× | 1.796× | 0.966× | 2.837× | 2.837× | 1.428× |
| `256K` | 0.751× | 0.985× | 1.200× | 1.271× | 0.823× | 1.816× | 1.816× | 1.091× |
| `512K` | 0.729× | 0.856× | 0.939× | 1.008× | 0.751× | 1.305× | 1.305× | 0.913× |
| `1M` | 0.717× | 0.792× | 0.808× | 0.877× | 0.721× | 1.049× | 1.049× | 0.820× |
| `2M` | 0.712× | 0.760× | 0.743× | 0.811× | 0.713× | 0.922× | 0.922× | 0.774× |

**Forecast:** Because `L2` speeds up `1T direct_1t` while `F_1pt` (especially on large-block `gzip -1` logs and `docs`) stays fixed, W4's `B(2) = 512 KiB` may be slightly too aggressive on high-block-spacing streams (`heldout-logs-l1` breaks even near `~1–2 MiB`), while `wd-16` breaks even around `64–128 KiB`. CP3 will measure the exact crossover across all 7 sizes on deterministic prefixes + `heldout-stored` **without** any corpus sniffing.

---

## 3. `Decoupled-SPSC 2T` Safe Bounded-Spin Ring Design (`#![forbid(unsafe_code)]`)

W4 Peer 2 proved that `Mutex<RingInner> + Condvar` caused ~5,000–12,000 cyc/slab futex wakeups, making `64k` slabs beat `16k` slabs on live Linux even though `16k` had `2.4×–2.7×` less `DLmw/B`.

Our CP2 **100% safe (`#![forbid(unsafe_code)]`) bounded-spin SPSC ring** eliminates futex storms on the steady-state path while keeping strict thread safety and zero `unsafe`:

```text
const SLOTS: usize = 4; // power of 2 -> mask = SLOTS - 1

struct SafeSpscRing<T> {
    // Each slot is owned exclusively by producer (state == EMPTY) or consumer (state == FULL)
    // via a per-slot Mutex<Option<T>> locked only on ownership transfer (uncontended!).
    // Wait-free fast check uses Acquire/Release AtomicUsize head/tail + park counters.
    head: CachePadded<AtomicUsize>, // consumer index (monotonically increasing)
    tail: CachePadded<AtomicUsize>, // producer index (monotonically increasing)
    closed: AtomicBool,
    // Parking fallback only after SPIN_LIMIT iterations of std::hint::spin_loop().
    prod_waiters: AtomicBool,
    cons_waiters: AtomicBool,
    park_mu: Mutex<()>,
    park_cv: Condvar,
    slots: [Mutex<Option<T>>; SLOTS],
}
```

- **Zero `unsafe`:** Ownership moves through `Option<T>` inside an uncontended per-slot `Mutex`, never raw pointers or `UnsafeCell`. Wait: `slots[idx].lock()` on an uncontended `futex`-based `std::sync::Mutex` in glibc/Rust takes ~15–20 ns (`~70–90 cyc`), which is **100× cheaper** than a `Condvar` wakeup (~5–12 µs) and happens only once per `16k` (`~120 KiB` raw) or `64k` (`~480 KiB` raw) slab (`< 0.001 cyc/B`!).
- **Wait-free readiness check:** Producer spins on `tail - head < SLOTS` (`Acquire` load on `head`), consumer spins on `tail > head` (`Acquire` load on `tail`). Up to `SPIN_LIMIT = 4096` iterations of `std::hint::spin_loop()` before setting `*_waiters` (`SeqCst` / `Release`) and parking on `park_cv`.
- **No lost wakeups:** Classic store-waiter → recheck-condition → park protocol (under `park_mu`), paired with check-waiter → notify on the opposing side.
- **Re-checked `lits` safety:** Every `TokenSlab.lits` reserves `8` trailing zero-pad bytes so the AVX2 replay fast loop never hits the `lp > lits_safe` scalar-tail cliff (`w4-price-model-ablation` Discovery A).
- **L2 replay copy:** Consumer (`ReplayWindow`) replaces `copy_match_bce`'s 4-way loop with `L2` two-tier copy (`dst >= 32` / `dst >= 8` / `#[inline(never)] copy_overlap_l2`).
- **Two slab sizes ablated:** `16k` cmds (`64 KiB` cmds + `64 KiB` lits = `128 KiB`/slot, L2-resident on i9-10900K's `256 KiB` L2) vs `64k` cmds (`256 KiB` cmds + `256 KiB` lits = `512 KiB`/slot).

### CP1 Forecast: `DEC_spin` vs `SD_L2` (No-6A)

| Slice | `d_L2` (`cyc/B`) | `SD_L2` (no-6A) | `DEC_spin` | Winner (Forecast) |
|---|---:|---:|---:|---|
| `cg_wd-16` | 3.79 | 2.82 (`0.746×`) | 2.83 (`0.748×`) | Tie |
| `cg_source-8` | 3.80 | 2.98 (`0.785×`) | 2.84 (`0.748×`) | `DEC_spin` (small `8M` finder tax) |
| `cg_binary-8` | 8.11 | 5.93 (`0.731×`) | 7.42 (`0.914×`) | `SD_L2` (producer-heavy) |
| `cg_heldout-docs-8` | 4.73 | 3.73 (`0.789×`) | 4.20 (`0.888×`) | `SD_L2` |
| `cg_heldout-elf-l9-8` | 5.72 | 4.25 (`0.742×`) | 4.89 (`0.855×`) | `SD_L2` |
| `cg_heldout-logs-l1-8` | 5.16 | 4.28 (`0.829×`) | 4.39 (`0.851×`) | `SD_L2` |

`DEC_spin` remains compelling as a **non-speculative fallback** for stored-heavy (`heldout-stored`), multi-member (`heldout-multimember`), and small-ratio-skew cases where `lut16_nib` scans waste cycles.

---

## 4. `1T` Engine Plan (`direct_1t`)

- Compose `direct_u8` (`w4-price-model-ablation` / `w4-asymmetric-split`) + `L2` two-tier match copy (`w4-safe-kernel-bce`, **zero `L1`**) + inline `build_opt` subtable fill (`w4-asymmetric-split`) + 3-step-preserving single-refill `L983` cleanup (`w4-huffman-chain-breaker` finding) + strict `data_len` trailer guard (never reading into `IN_PAD`).
- Compare **both** `L4` (`192 KiB` L2-resident ring + inline `64 KiB` stripe CRC-32) and bomb-safe exact `ISIZE` prealloc + `L2` in **both** `fresh` and `stream` modes.
- Keep `128 KiB` vs `192 KiB` ring check as well so L4 sizing is verified empirically.
