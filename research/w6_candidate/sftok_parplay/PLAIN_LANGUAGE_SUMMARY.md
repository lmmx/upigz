# Plain-Language Summary — SF-TOK Parallel Replay (`research/w6-sftok-parplay`)

## What We Investigated
When decoding a large gzip file in parallel across multiple CPU cores, each worker handles one chunk. A cheaper "ring-free" decoding mode (`RingFreeTok`) skips tracking a live 192 KiB history summary (`BridgePhi`), which cuts instructions and cache traffic on large text/data streams. The catch is that if a chunk still depends on the chunk before it, it has to wait for the previous chunk to finish replaying its output before it can pass history forward.

This branch asked three questions:
1. Can we rebuild that history summary at the end of a chunk more cheaply so parallel replay never waits?
2. If not, can we schedule normal and ring-free chunks smartly so workers stay busy and avoid wave-0 stalls?
3. Can we fix the earlier "unfair memory pre-zeroing" noise and cheaply detect chunks that stop depending on earlier history late in the stream?

## What Failed (and Why)
- **Rebuilding the history summary afterward (`M1` backtrace, `M2` budgeted backtrace, `M3` decoupled forward replay, `L1` periodic backtrace):** All were decisively **slower and more expensive** than simply keeping `BridgePhi` live (`+10%` to `+47%` more instructions and `+26%` to `+49%` wall time on the cloud VM). Even when only ~34–136 positions remained dependent on earlier history, walking backward through millions of bytes of commands wiped out the savings.
- **Strictly capping to one ring-free chunk in flight (`if1_late`):** Safe at 4 threads, but left almost all potential savings on the table at 10 and 16 threads because it kept too many chunks in the heavier normal mode.

## What Worked
- **Fair memory accounting (`--matched-pool`):** Pre-warming output and tail buffers identically across all decoders shrank the earlier `±2 MiB` zero-fill noise on stored files down to **`71–96` instructions** (effectively zero), confirming that the earlier `STOP` on `dv2-stored-8` was a measurement artifact rather than a real slowdown.
- **Alternating lanes starting with a normal chunk + priority handoff (`ehalf`):** Putting a normal `BridgePhi` chunk first (`idx=1`) and putting history-blocking ring-free chunks at the front of the replay queue eliminated the wave-0 wall-time stall (`dev_dyn_big_60m` flipped from `+7.6%` slower to `-3.6%` faster at 4 threads, and from `+11.8%` to `-0.7%` at 10 threads) while keeping **`-7%` to `-11%`** fewer instructions even at 10 and 16 threads.
- **Late-extinction detection (`L2-lit`):** Watching for contiguous literal-heavy blocks (`>= 32 KiB` total, `>= 25%` literals) and checking whether the last `32 KiB` no longer depend on prior history flipped late-extinction files from regressions into clean wins (`dev_late_extinct`: `+4.9%` instructions / `+12.1%` wall → **`-0.3%` / `-7.1%`**; `dv3-late-extinct-12`: `+2.7%` / `+36.3%` → **`-1.7%` / `-2.0%`**).

## What Happened on the Brand-New Unseen Test Suite (`disjoint-v3`)
- We built 12 brand-new files and checked them against all 45 previously used files. One file (`dv3-pydist-12.tar.gz`) overlapped with an older test set and was automatically thrown out; the remaining **11 files had `0.000%` overlap**.
- **Correctness was spotless:** `660/660` exact SHA-256 matches, `162/162` pipeline checks, zero unsafe code, and `fresh` mode untouched (`<= +0.042%`).
- **Official frozen verdict: `STOP`** (preserved verbatim with no moving of the goalposts).
  - **Why it triggered `STOP`:** Of the 3 files labeled "dynamic" after dropping the overlapping file, one was tiny (`1` chunk) and one died early (`4/5` chunks resolved inside `384 KiB`), leaving only 1 large dynamic file in that bucket. That drove the 3-file median to **`-0.037%`** (missing the strict `-1.0%` gate).
  - **What actually happened on every file with long-lived chunks:**
    - Large multi-wave text/logs (`dv3-big-dyn-multiwave`): **`-9.0%` instructions / `-9.4%` cache-write traffic** at 4, 10, *and* 16 threads (and **`-3.8%`** cloud-VM wall time at 4 threads).
    - Compressed JAR archive (`dv3-gradle-bin-14`): **`-7.4%` instructions / `-12.5%` cache-write traffic** at 4, 10, and 16 threads — **and exposed a real flaw in `L2-lit`:** it fired **48 false alarms** (`0` actual extinctions), costing `+0.41 pp` instructions and adding **`+10 pp` cloud-VM wall time** (`+11.2%` vs `+1.1%` without `L2-lit`).
    - Late-extinction test (`dv3-late-extinct-12`): `L2-lit` rescued `+2.7%` instructions / `+36.3%` wall into **`-1.7%` / `-2.0%`**.
    - Stored-only and multi-member files stayed flat (`+0.02%` to `+0.17%`), proving the earlier stored-file failure really was just buffer-zeroing noise.

## Status & Next Step
- Nothing is promoted or merged into production, no physical i9-10900K job was queued, and all earlier verdicts (`32339d6` `CONDITIONAL`, `bbe924e` `STOP`/`CONDITIONAL`) remain completely untouched.
- If this work continues on a new branch, the clear next step is keeping **`ehalf` + priority handoff**, adding **exponential backoff** to `L2-lit` so binary archives like JARs stop paying for repeated false alarms, and re-testing on a suite with more multi-chunk dynamic files followed by real i9-10900K hardware timing.
