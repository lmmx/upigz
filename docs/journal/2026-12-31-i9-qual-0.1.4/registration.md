# Registration: Physical i9 Qualification of upigz 0.1.4 Candidate (Streaming Live Storage) vs 0.1.3

**31 December 2026 · Prospective adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** One attempt, frozen before its data.

## 1. Question and Integration Decision

On the physical i9-10900K (`louis-3xs`), does the reviewed streaming live-storage candidate (`S3_striped_head_tight` — split-lifetime worker-local `Pass1Scratch` with `reload_from_phi`, commit-time `phi` release, calling-thread `161 KiB` L2-hot striped `replay_to_sink`, decoupled `out_cap = ceil(threads/4) + 1` with best-fit selection, fixed fallible `ready` ring, 1-pass direct `alone()`, `large -> small` retained-pool trimming, and fallible internal buffers, commit `d5e9c8049f107b3b2ccf9a67a9050b237533fb86`) materially reduce streaming peak RSS and post-call retained memory on primary Wikidata (`wd-256`) across `4T`, `10T`, and `20T` (by `>= 18%`, `>= 12%`, and `>= 22%` beyond noise on both `stream` and `cli`, relieving 20T L3 thrashing) while preserving `0.1.3`'s fresh-output direct-placement gains and ordinary Layout `D` throughput?

- **VALID: PASS** — Candidate qualifies under `PERFORMANCE-POLICY.md` §2; proceed to `0.1.4` release preparation (`Cargo.toml`/`Cargo.lock` bump, `CHANGELOG.md`, `bench/releases/0.1.4.toml`) and hand off for publication and release-history scaling benchmarks.
- **VALID: FAIL** — Candidate is not automatically adopted; record the full receipt and failing cells verbatim without altering any gate (RULES C2). Any trade-off decision (such as a Layout `D` vs Layout `J` branch-alignment shift) belongs exclusively to Louis (RULES D).
- **INVALID or REFUSED** — Decides nothing; preserve the receipt without reporting performance claims or releasing `0.1.4`.

## 2. Fixed Inputs, Arms, and Build Symmetry

- **Baseline (`base` = exact published `upigz 0.1.3`):** Downloaded from `https://static.crates.io/crates/upigz/upigz-0.1.3.crate` (cached under `$XDG_CACHE_HOME/upigz/qual-0.1.4/`), verified by SHA-256 (`171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`) and `.cargo_vcs_info.json` (`5da1c63d41af36b8a8ddac9334f08cb102606c7e`).
- **Candidate (`cand` = reviewed commit `d5e9c8049f107b3b2ccf9a67a9050b237533fb86`):** Exported cleanly via `git archive` outside the repository tree, verified against `bench/qual_0_1_4/pin.json` (`src` `99cc5e65b838c353e735c50e491710aa8a1cd7d6`, `Cargo.toml` `644fb3f04f599c08c60154bfcd40db5c0c607414` unchanged at `0.1.3`, `Cargo.lock` `26e5ecdca2ca2263a951251365c71fde29bd5175` unchanged).
- **A/A control (`dup`):** Identical `base` binary at `t = 10` in every step (`upigz-base` / `upigz-api-base` / `upigz-base-jcc`), separately positioned in every round's SHA-256 order.
- **Two symmetric build layouts (`rustc 1.99.1`, `--release --locked`, fat LTO, `codegen-units=1`):**
  1. **Ordinary Layout `D` (deployed binary, gated):** `RUSTFLAGS="-C target-cpu=x86-64-v3"`, producing `upigz-base`, `upigz-api-base`, `upigz-cand`, `upigz-api-cand`.
  2. **Diagnostic Layout `J` (JCC branch-alignment control, reported alongside Layout `D`):** `RUSTFLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"`, producing `upigz-base-jcc`, `upigz-cand-jcc`.
- **Launcher, driver, and call-window CPU correction:** Standalone C spawner (`bench/qual_0_1_4/launch.c`, `posix_spawn` + `wait4`, reporting whole-process `wall_ns`, `cpu_us`, `ru_maxrss`, `ru_minflt`) plus API driver (`bench/qual_0_1_4/driver.rs` + `proc_metrics.c`, linked symmetrically against `#![forbid(unsafe_code)]` `libupigz.rlib`). For `stream` and `fresh`, `driver.rs` records `CLOCK_PROCESS_CPUTIME_ID` (`call_cpu_ns`) and `getrusage(RUSAGE_SELF)` (`call_minflt`) strictly over the identical `[decode_start, decode_end]` call window — correcting the earlier harness defect that divided whole-process `wait4` CPU by decode-only wall time — and separately records `Input::open` load time/RSS, post-call retained `VmRSS` before `drop(decoder)`, and teardown time/RSS after `drop(decoder)`.
- **Machine and environment:** Physical `louis-3xs`, Intel Core i9-10900K (1 socket, 10 cores, 20 logical CPUs `0..19`, non-virtual, no CPU quota), running alone under the workstation lock, child environment `LC_ALL=C PATH=/usr/bin:/bin`, default system allocator, automatic chunking.

### Corpora

Both corpora are verified by compressed byte length and SHA-256 before and after timing:

| Corpus | Policy class | Compressed bytes | Compressed SHA-256 | Decoded bytes | Decoded SHA-256 |
|---|---|---:|---|---:|---|
| `wd-256` | primary | 40,095,641 | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | 268,385,295 | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `silesia` | secondary | 68,238,516 | `61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5` | 211,957,760 | `0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d` |

## 3. Contracts and Worker Counts (Causal Relevance)

Four contracts are measured separately and never mixed (CRC-32 and ISIZE verification always enabled):

1. **`stream` (Layout `D` bounded streaming API):** `Decoder::decode_to(&input, &mut stdout)` to `/dev/null` at **`1, 4, 10, 20`** threads — primary target for streaming live-storage RSS and 10/20T L3 scaling.
2. **`cli` (ordinary Layout `D` CLI end-to-end):** `upigz -p T FILE` to `/dev/null` at **`1, 4, 10, 20`** threads — gated deployed CLI behavior.
3. **`cli-jcc` (diagnostic Layout `J` CLI end-to-end):** `upigz-*-jcc -p T FILE` to `/dev/null` at **`1, 4, 10, 20`** threads, reported side by side with ordinary Layout `D` to separate genuine code cost from 32-byte JCC branch-alignment shifts.
4. **`fresh` (Layout `D` fresh whole-output API):** `Decoder::decode(&input)` returning `Vec<u8>` at **`1, 2, 4, 10, 20`** threads, guarding `0.1.3`'s direct-placement fresh-output gains across both `call_ns` and `drop_ns`.

## 4. Exactness, Schedule, and Statistical Controls

- **Exactness gate before warmup:** All **68** `(file, contract, arm, threads)` cells decode to a temporary file and must exit 0 with empty stderr, exact `decoded_bytes`, and exact `decoded_sha256`.
- **Schedule:** Eight consecutive `(file, contract)` steps. Each step runs round 0 (unscored warmup) followed by mirrored pairs (forward SHA-256 order, then exact reverse order):
  - `stream`: **32 mirrored pairs**, batch 2 (`16` batch means);
  - `cli` (Layout `D`): **32 mirrored pairs**, batch 2 (`16` batch means);
  - `cli-jcc` (Layout `J` diagnostic): **24 mirrored pairs**, batch 2 (`12` batch means);
  - `fresh`: **24 mirrored pairs**, batch 2 (`12` batch means).
- **Intervals:** Same-round ratios `cand / base` (`< 1.0` faster or lower RSS, `> 1.0` slower or higher RSS) on `call_ns`, `drop_ns`, `cpu_ns`, and `rss_kib`, natural logs averaged per mirrored pair, conservative two-sided 95% Student-t CI using `max(pair_hw, batch_hw)`.
- **Validity gate:** Machine identity, `ready/bench-i9-qual-0-1-4` tag at exact `HEAD` (no `hold/`), clean tree, `sha256sum -c bench/i9-qual-0.1.4.frozen`, baseline and candidate source pins, all 68 exactness checks, per-sample thermal/throttle/governor/quota checks (`temp < 90 °C`, zero new throttles), and all 8 A/A intervals wholly inside `[0.95, 1.05]`.

## 5. Pre-Registered Acceptance Gates (`PERFORMANCE-POLICY.md` §2)

All four gates must pass on a `VALID` attempt for `VALID: PASS` (no policy relaxation; ordinary Layout `D` CLI and all `fresh` thread counts remain inside strict gates):

1. **`primary_stream_memory_gain`:** On primary `wd-256`, across both `stream` and `cli`, candidate reduces peak RSS beyond noise (upper 95% CI bound `rss_ratio_ci[2]`):
   - `t = 4`: `rss_ratio_ci[2] < 0.82` (`>= 18%` reduction; frozen `S3` projection `0.779x`);
   - `t = 10`: `rss_ratio_ci[2] < 0.88` (`>= 12%` reduction; frozen `S3` projection `0.814x`);
   - `t = 20`: `rss_ratio_ci[2] < 0.78` (`>= 22%` reduction; frozen `S3` projection `0.700x`).
2. **`primary_no_loss`:** On primary `wd-256`, across all 13 ordinary deployed Layout `D` cells (`stream` `1/4/10/20`, `cli` `1/4/10/20`, `fresh` `1/2/4/10/20`), no cell is slower beyond noise (`ratio_lo <= 1.0`) and no point estimate exceeds `1.03`.
3. **`secondary_bounded`:** On secondary `silesia`, across all 13 ordinary deployed Layout `D` cells (`stream` `1/4/10/20`, `cli` `1/4/10/20`, `fresh` `1/2/4/10/20`), no point estimate exceeds `1.05`.
4. **`memory_bound`:** Across all 34 cells, `rss_ratio <= 1.05`, and on secondary `silesia` `stream` and `cli` at `t = 10` and `t = 20`, median peak RSS strictly decreases (`cand_rss_med < base_rss_med`).

## 6. Cost and Queue Coordination (§4a)

- **Estimated workstation time:** ~12–15 minutes total (~2.5 min build Layout `D` + Layout `J` + 68 exactness checks; ~8.5 min timed rounds across all 8 steps; ~1.5–4 min overhead), well below both the 30-minute §4a threshold and the 35-minute hard timeout (`timeout 2100`).
- **Why cheaper evidence is insufficient:** VM measurements have only 4 virtual CPUs and a `38.5 MiB` L3 cache; they cannot measure the 10-core / 20-thread i9-10900K `20 MiB` L3 thrashing transition (`8.40 -> 7.77 GB/s` in `0.1.3` vs `S3`'s `~9.3–10.4 GB/s` projection) or real i9 Layout `D` vs Layout `J` alignment.
- **Queue order:** Not yet added to `bench/workstation-queue.txt` and no `ready/` tag set; awaits review and queue dispatch. Leaves all existing `.frozen` manifests byte-for-byte untouched.
- **Untimed dry run:** `just bench-i9-qual-0-1-4 1`.
