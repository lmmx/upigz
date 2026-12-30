# Registration: Physical i9 Qualification of upigz 0.1.3 Candidate (Direct Fresh Placement) vs Released 0.1.2

**30 December 2026 · Prospective adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** One attempt, frozen before its data.

## 1. Question and Integration Decision

On the physical i9-10900K (`louis-3xs`), does the reviewed direct fresh-output candidate (`F1_direct_carve` with truly fallible `bytemuck 1.25.2` `try_zeroed_vec`, typed `Fatal` errors, and lazy direct OOM fallback, commit `03f4342eef42c7a1f9e6ca84912424c724f35c84`) break `v0.1.2`'s ~2.98 GB/s fresh-output ceiling on primary Wikidata (`wd-256`) at `10T` and `20T` (`>= 1.50x` faster on both `call` and `drop_inc`, with reduced peak RSS and minor page faults) while preserving streaming and ordinary CLI (Layout `D`) non-regression and quantifying both the `t = 2` thread-budget trade-off and the diagnostic CLI Layout `J` alignment control?

- **VALID: PASS** — Candidate qualifies under `PERFORMANCE-POLICY.md` §2; proceed to `0.1.3` release preparation (`Cargo.toml`/`Cargo.lock` bump, `CHANGELOG.md`, `bench/releases/0.1.3.toml`) and hand off to the release coordinator for publication and release-history scaling benchmarks.
- **VALID: FAIL** — Candidate is not automatically adopted; record the full receipt and failing cells verbatim without altering any gate (RULES C2). Any trade-off decision (such as a `t = 2` strict-2-thread wall-time difference vs `v0.1.2`'s 3-thread writer or a Layout `D` vs Layout `J` branch-alignment shift) belongs exclusively to Louis (RULES D).
- **INVALID or REFUSED** — Decides nothing; preserve the receipt without reporting performance claims or releasing `0.1.3`.

## 2. Fixed Inputs, Arms, and Build Symmetry

- **Baseline (`base` = exact released `upigz 0.1.2`):** Downloaded from `https://static.crates.io/crates/upigz/upigz-0.1.2.crate`, verified against SHA-256 `bbb89093f2d754b8bfb4c93c6edb026eb547b109fd279595808b1b0db0e8c724` and `.cargo_vcs_info.json` commit `6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a`.
- **Candidate (`cand` = reviewed commit `03f4342eef42c7a1f9e6ca84912424c724f35c84`):** Exported cleanly via `git archive` outside the repository tree, with `src` (`05d6d5ac57773c480ca362d5cbfff0ee41a57718`), `Cargo.toml` (`e2c79749e4e6816f496bd86201fcee9411607c29`, still `0.1.2` with narrowly scoped `bytemuck 1.25.2`, `extern_crate_alloc` only), and `Cargo.lock` (`89be36498d4129f0033a4bbc281de3e3f2dd95fa`) verified against `bench/qual_0_1_3/pin.json`.
- **A/A control (`dup`):** Identical `base` binary at `t = 10` in every step (`upigz-base` / `upigz-api-base` / `upigz-base-jcc`), separately positioned in every round's SHA-256 order.
- **Two symmetric build layouts (`rustc 1.99.1`, `--release --locked`, fat LTO, `codegen-units=1`):**
  1. **Ordinary Layout `D` (deployed binary, gated):** `RUSTFLAGS="-C target-cpu=x86-64-v3"`, producing `upigz-base`, `upigz-api-base`, `upigz-cand`, `upigz-api-cand`.
  2. **Diagnostic Layout `J` (JCC branch-alignment control, reported alongside Layout `D`):** `RUSTFLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"`, producing `upigz-base-jcc`, `upigz-cand-jcc`.
- **Launcher & driver:** `#![forbid(unsafe_code)]` API driver (`bench/qual_0_1_3/driver.rs`, reporting both `call_ns` and `drop_ns`) and standalone C spawner (`bench/qual_0_1_3/launch.c`, reporting `wall_ns`, `cpu_us`, `ru_maxrss`, and `ru_minflt`).
- **Machine and environment:** Physical `louis-3xs`, Intel Core i9-10900K (1 socket, 10 cores, 20 logical CPUs `0..19`, non-virtual, no CPU quota), running alone under the workstation lock, child environment `LC_ALL=C PATH=/usr/bin:/bin`, default system allocator, automatic chunking.

### Corpora

Both corpora are verified by compressed byte length and SHA-256 before and after timing:

| Corpus | Policy class | Compressed bytes | Compressed SHA-256 | Decoded bytes | Decoded SHA-256 |
|---|---|---:|---|---:|---|
| `wd-256` | primary | 40,095,641 | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | 268,385,295 | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `silesia` | secondary | 68,238,516 | `61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5` | 211,957,760 | `0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d` |

## 3. Contracts and Worker Counts (Causal Relevance)

Four contracts are measured separately and never mixed (CRC-32 and ISIZE verification always enabled):

1. **`fresh` (Layout `D` fresh whole-output API):** `Decoder::decode(&input)` returning `Vec<u8>` at **`1, 2, 4, 10, 20`** threads, recording both `call_ns` (`decode`) and `drop_ns` (`decode + drop(Vec<u8>)`), plus CPU time, peak RSS, and `ru_minflt`. Explicitly includes `t = 2` to measure the strict-2-thread vs `v0.1.2` 3-thread writer trade-off directly.
2. **`stream` (Layout `D` bounded streaming API):** `Decoder::decode_to(&input, &mut stdout)` to `/dev/null` at **`1, 4, 10, 20`** threads, guarding the untouched streaming path.
3. **`cli` (ordinary Layout `D` CLI end-to-end):** `upigz -p T FILE` to `/dev/null` at **`1, 4, 10, 20`** threads (retained and gated as deployed CLI behavior).
4. **`cli-jcc` (diagnostic Layout `J` CLI end-to-end):** `upigz-*-jcc -p T FILE` to `/dev/null` at **`1, 4, 10, 20`** threads, reported side by side with ordinary Layout `D` to separate genuine code cost from 32-byte JCC link-layout shifts.

## 4. Exactness, Schedule, and Statistical Controls

- **Exactness gate before warmup:** All **68** `(file, contract, arm, threads)` cells decode to a temporary file and must exit 0 with empty stderr, exact `decoded_bytes`, and exact `decoded_sha256`.
- **Schedule:** Eight consecutive `(file, contract)` steps. Each step runs round 0 (unscored warmup) followed by mirrored pairs (forward SHA-256 order, then exact reverse order):
  - `fresh`: **24 mirrored pairs**, batch 2 (`12` batch means);
  - `stream`: **32 mirrored pairs**, batch 2 (`16` batch means);
  - `cli` (Layout `D`): **32 mirrored pairs**, batch 2 (`16` batch means);
  - `cli-jcc` (Layout `J` diagnostic): **24 mirrored pairs**, batch 2 (`12` batch means).
- **Intervals:** Same-round ratios `cand / base` (`< 1.0` faster, `> 1.0` slower) on `call_ns`, `drop_ns`, and `cpu_ns`, natural logs averaged per mirrored pair, conservative two-sided 95% Student-t CI using `max(pair_hw, batch_hw)`.
- **Validity gate:** Machine identity, `ready/bench-i9-qual-0-1-3` tag at exact `HEAD` (no `hold/`), clean tree, `sha256sum -c bench/i9-qual-0.1.3.frozen`, candidate source pin, all 68 exactness checks, per-sample thermal/throttle/governor/quota checks (`temp < 90 °C`, zero new throttles), and all 8 A/A intervals wholly inside `[0.95, 1.05]`.

## 5. Pre-Registered Acceptance Gates (`PERFORMANCE-POLICY.md` §2)

All four gates must pass on a `VALID` attempt for `VALID: PASS` (no policy relaxation; `t = 2` and Layout `D` CLI remain inside strict gates):

1. **`primary_fresh_gain`:** On primary `wd-256` `fresh` at `t = 10` and `t = 20`, candidate is at least `1.50x` faster beyond noise on both `call` and `drop_inc` (`ratio_hi < 0.67` and `drop_ratio_hi < 0.67`).
2. **`primary_no_loss`:** On primary `wd-256`, across all 13 ordinary deployed Layout `D` cells (`fresh` `1/2/4/10/20`, `stream` `1/4/10/20`, `cli` `1/4/10/20`), no cell is slower beyond noise (`ratio_lo <= 1.0`) and no point estimate exceeds `1.03`.
3. **`secondary_bounded`:** On secondary `silesia`, across all 13 ordinary deployed Layout `D` cells (`fresh` `1/2/4/10/20`, `stream` `1/4/10/20`, `cli` `1/4/10/20`), no point estimate exceeds `1.05`.
4. **`memory_bound`:** Across all 34 cells, `rss_ratio <= 1.10`, and on `wd-256:fresh` at `t = 10` and `t = 20`, median peak RSS strictly decreases (`cand_rss_med < base_rss_med`).

## 6. Cost and Queue Coordination (§4a)

- **Estimated workstation time:** ~12–15 minutes total (~2.5 min build Layout D + Layout J + 68 exactness checks; ~8.5 min timed rounds across all 8 steps; ~1.5–4 min overhead), well below both the 30-minute §4a threshold and the 35-minute hard timeout (`timeout 2100`).
- **Why cheaper evidence is insufficient:** VM measurements have only 4 virtual AVX-512 CPUs and cannot measure the 10-core / 20-thread i9-10900K `2.98 -> ~6.62 GB/s` fresh-output scaling curve, real i9 `t = 2` trade-off, or i9 Layout `D` vs Layout `J` CLI alignment.
- **Queue order:** Enters `bench/workstation-queue.txt` behind existing entries (`bench-i9-race`, `bench-i9-compete-0-1-0`). Leaves all existing frozen manifests byte-for-byte untouched.
- **Untimed dry run:** `just bench-i9-qual-0-1-3 1`.
