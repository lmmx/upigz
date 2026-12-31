# Registration: Physical i9 Qualification of upigz 0.1.4-v2 Candidate (Streaming Live Storage + 10T Scheduling Fix) vs 0.1.3

**31 December 2026 · Prospective adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** Fresh attempt `v2` following the preserved `VALID: FAIL` receipt of Attempt 1 (`docs/journal/2026-12-31-i9-qual-0.1.4/result.md`), frozen before its data with zero gate relaxation.

## 1. Question, Ablation Basis, and Integration Decision

Attempt 1 (`i9-qual-0-1-4/20261231T110949Z.tar.gz`, **`VALID: FAIL (primary_no_loss, secondary_bounded)`**, preserved untouched) delivered `-18.5%` to `-33.1%` peak streaming RSS (`-37.3%` to `-55.5%` decoder overhead) and `9.252 GB/s` (`+20.3%`, `-24.9%` CPU) on `wd-256` `20T` streaming, but regressed `10T` (`wd-256:stream` `1.0752x`, `silesia:stream` `1.0891x`, `wd-256:fresh` `1.0452x`).

Controlled ablations (`research/resource_model/evidence/ablation_10t_v2.json`) and inspection of Attempt 1's raw per-sample distributions isolated two real scheduling costs (while ruling out binary layout effects: fast-mode minima were identical between Layout `D` and Layout `J`, `47.65` vs `47.61 ms` `D` and `47.54` vs `47.88 ms` `J` on `wd-256:cli:10t`):

1. **Worker startup thundering herd (Stage 1 `A1`):** Holding `shared.lock()` across `spawn_scoped` in `src/decode/fresh.rs` and `src/decode/stream.rs` forced all spawned workers to block on the mutex and wake simultaneously via `futex_wake`, raising Linux CFS SMT-sibling collision frequency at `10T` from `8–18%` (`0.1.3`) to `39–51%` (`v1`). Removing the spawn-loop lock and folding `local_p1` checkout/return into `take()` cut `wd-256:fresh:10t` `futex` time by `-30%` vs Attempt 1 (`-11%` vs `0.1.3`) while keeping `0` `upigz`-buffer aborts across `3 × 44` `RLIMIT_AS` runs.
2. **HeadReplay lock-out and tight `out_cap`/`tok_cap` backpressure (Stages 2–3 `F3_o5_t14_H2`):** Forbidding workers from taking `seq == written` (`H0`) plus `out_cap = 4` and `tok_cap = threads + 1` (`11`) doubled worker stalls on heterogeneous `silesia:10t` (`904` vs `436` in `0.1.3`), dropping 10-core fast-mode occupancy from `9.06` to `8.46` CPUs. Switching to **`H2` work-stealing/fallback `HeadReplay`** (workers take any `seq` in `[written, written + out_cap]` when `outs_in_flight < out_cap`; caller opportunistically steals an unstarted `seq == written` into its `161 KiB` L2-hot `head_buf`), setting `out_cap = threads.div_ceil(2).clamp(1, 6)` (`2/5/6` at `4/10/20T`), and setting decoupled `tok_cap = threads + (threads * 2 / 5).clamp(1, 4)` (`5/14/24` at `4/10/20T`) eliminated `head_lock` stalls to `0`, cut `silesia:10t` worker waits by `-37.5%` (`904 -> 565`), preserved `large -> small` reuse trimming (`-54.7%` to `-95.7%` retained overhead, `stream_reuse_ab_v2.json`), and moved calibrated 10-core simulated throughput ahead of `0.1.3` (`0.9928x` `wd-256:10t`, `0.9955x` `silesia:10t`) while keeping `wd-256` RSS at `0.809x / 0.853x / 0.685x` (`4/10/20T`).

**Question:** On the physical i9-10900K (`louis-3xs`), does the `0.1.4-v2` candidate (`937a6dc23c1f0e81ddde131971c9c668a4b8b5fc`) preserve or beat `0.1.3`'s `10T` throughput across `stream`, `cli`, and `fresh` while keeping all four unchanged `PERFORMANCE-POLICY.md` §2 gates (including `wd-256` streaming RSS `< 0.82 / < 0.88 / < 0.78` at `4/10/20T`) and retaining the bulk of `20T`'s `~9.25 GB/s` throughput?

- **VALID: PASS** — Candidate qualifies under `PERFORMANCE-POLICY.md` §2; adopt and prepare `0.1.4` release handoff.
- **VALID: FAIL** — Candidate is not automatically adopted; record the full receipt and failing cells verbatim without altering any gate (RULES C2).
- **INVALID or REFUSED** — Decides nothing; preserve the receipt without reporting performance claims or releasing `0.1.4`.

## 2. Fixed Inputs, Arms, and Build Symmetry

- **Baseline (`base` = exact published `upigz 0.1.3`):** `upigz-0.1.3.crate`, SHA-256 `171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`, `.cargo_vcs_info.json` `5da1c63d41af36b8a8ddac9334f08cb102606c7e`.
- **Candidate (`cand` = reviewed commit `937a6dc23c1f0e81ddde131971c9c668a4b8b5fc`):** Exported via `git archive` outside the repository tree, verified against `bench/qual_0_1_4_v2/pin.json` (`src` `b30a7ee370b4290164d0c2a1cbefcb8a0d1f7dcd`, `Cargo.toml` `644fb3f04f599c08c60154bfcd40db5c0c607414` unchanged at `0.1.3`, `Cargo.lock` `26e5ecdca2ca2263a951251365c71fde29bd5175` unchanged).
- **A/A control (`dup`):** Identical `base` binary at `t = 10` in every step.
- **Two symmetric build layouts (`rustc 1.99.1`, `--release --locked`, fat LTO, `codegen-units=1`):**
  1. **Ordinary Layout `D` (deployed binary, gated):** `RUSTFLAGS="-C target-cpu=x86-64-v3"`.
  2. **Diagnostic Layout `J` (JCC branch-alignment control):** `RUSTFLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"`.
- **Launcher, driver, and call-window telemetry:** Identical to Attempt 1 (`bench/qual_0_1_4_v2/{launch.c,driver.rs,proc_metrics.c}`): exact call-window `CLOCK_PROCESS_CPUTIME_ID` (`call_cpu_ns`), `call_minflt`, and phase-separated load / post-call retained / post-drop `VmRSS`.
- **Machine and environment:** Physical `louis-3xs`, Intel Core i9-10900K (`0..19`, non-virtual, no CPU quota), running alone under the workstation lock, `LC_ALL=C PATH=/usr/bin:/bin`, default system allocator, automatic chunking.

### Corpora

| Corpus | Policy class | Compressed bytes | Compressed SHA-256 | Decoded bytes | Decoded SHA-256 |
|---|---|---:|---|---:|---|
| `wd-256` | primary | 40,095,641 | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | 268,385,295 | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `silesia` | secondary | 68,238,516 | `61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5` | 211,957,760 | `0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d` |

## 3. Contracts, Schedule, and Pre-Registered Acceptance Gates (Unchanged from Attempt 1)

Four contracts (`stream` `1/4/10/20`, `cli` `1/4/10/20`, `cli-jcc` `1/4/10/20`, `fresh` `1/2/4/10/20`), `68` pre-warmup byte-exact SHA-256 checks, mirrored pair schedules (`32` pairs `stream`/`cli`, `24` pairs `cli-jcc`/`fresh`, batch 2), and the exact four `PERFORMANCE-POLICY.md` §2 gates without relaxation:

1. **`primary_stream_memory_gain`:** On primary `wd-256`, across both `stream` and `cli`, upper 95% RSS CI bound `rss_ratio_ci[2]`:
   - `t = 4`: `< 0.82` (frozen `v2` forecast `0.809x`);
   - `t = 10`: `< 0.88` (frozen `v2` forecast `0.853x`);
   - `t = 20`: `< 0.78` (frozen `v2` forecast `0.685x`).
2. **`primary_no_loss`:** Across all 13 ordinary Layout `D` primary `wd-256` cells (`stream` `1/4/10/20`, `cli` `1/4/10/20`, `fresh` `1/2/4/10/20`), `ratio_lo <= 1.0` and point estimate `<= 1.03`.
3. **`secondary_bounded`:** Across all 13 ordinary Layout `D` secondary `silesia` cells, point estimate `<= 1.05`.
4. **`memory_bound`:** Across all 34 cells, `rss_ratio <= 1.05`, and on secondary `silesia` `stream`/`cli` at `10T` and `20T`, `cand_rss_med < base_rss_med`.

## 4. Cost and Queue Coordination (§4a)

- **Estimated workstation time:** ~10–12 minutes (Attempt 1 completed in 10m 20s; `qual-0.1.4-v2` reuses the cached corpora and `0.1.3` crate from `qual-0.1.4`), well below the 30-minute §4a limit and 35-minute `timeout 2100`.
- **Preservation of Attempt 1:** All Attempt 1 files (`bench/qual_0_1_4/`, `bench/i9-qual-0.1.4.frozen`, `.just/qual_0_1_4.just`, `docs/journal/2026-12-31-i9-qual-0.1.4/`) remain byte-for-byte untouched.
- **Untimed dry run:** `just bench-i9-qual-0-1-4-v2 1`.
