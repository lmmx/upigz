# Streaming Scheduling, Lock Contention, and Thread-Scope Reuse (20T Investigation vs `0.1.4` and `d529610`)

## Decision Summary

**Stop and checkpoint for `0.1.5`.** Under the zero-headroom rule (`PR #2` comment `8260244247`: no pool cap or buffer headroom increases over `0.1.4`), neither `M1` (decoupled `Carry::try_pass` / `finalize_cmds` + split `cv_worker`/`cv_caller` condvars) nor `M2` (`M1` + unified single-scope chunk finder and pipeline) produces a supported 20T streaming wall-time improvement over `d529610426e4a6118775b05aa6e3724a9680f25a` on the 4-vCPU VM:

- `d529610-M2` vs `d529610` (`wd-256:stream`, 10 mirrored pairs): `D 20T = 0.9937 [0.9517, 1.0376]`, `J 20T = 0.9756 [0.9505, 1.0014]`, `silesia D 20T = 1.0293 [0.9966, 1.0630]`.
- `d529610-M1` vs `d529610` (`wd-256:stream`, 10 mirrored pairs): `D 20T = 1.0028 [0.9557, 1.0522]`, `J 20T = 1.0096 [0.9746, 1.0459]`.

`d529610` stands alone for `bench-i9-qual-0-1-5`. This branch (`research/0-1-5-stream-sched-20t`) keeps the clean `src/` implementation and all matched evidence (positive, inconclusive, and negative) in separate commits for post-`0.1.5` follow-up if physical i9-10900K receipts show meaningful remaining `futex` contention or thread-spawn barrier overhead.

## Baseline, Scope, and Forecast Freeze

- **Published baseline:** `upigz 0.1.4` (`60b9bd0daeb3bf150b7c112d695e2f9827177b10`, branch base `67e7437a3aae209cb8bb30b9c128d1547b1d7d5b`).
- **Frozen prospective forecasts:** commit `83114ca` (`research/resource_model/evidence/sched_20t_forecasts_frozen.json`), calibrated against `0.1.4` i9-10900K scaling receipts (MAPE `4.78%` across 4..20T + 10T/20T CPU).
- **Concurrent decoder line:** `d529610426e4a6118775b05aa6e3724a9680f25a` (`research/0-1-5-decode-20t`, touching only `src/decode/{tokens,replay,tests}.rs`).
- **Scheduling diff:** strictly disjoint, touching only `src/decode/{finder,mod,stream}.rs`. Zero `unsafe`, zero new dependencies, no version bump, no `Cargo.toml`/`Cargo.lock` edits, no `tok_cap`/`out_cap` changes, and `0.1.4`'s exact `+25%` (`len >> 2`) demand-zero output headroom preserved.

## Mechanisms

1. **`M1` (`src/decode/stream.rs`):** Moves `finalize_cmds()` and `Carry::try_pass()` out of `shared.lock()` behind a dedicated `carry_mtx` guarded by `State::draining` (with `Work::Drain` chaining directly across ready commits), moves CRC accumulation and `out_bytes` to caller-local state combined once after the scope, and splits the single condvar into targeted `cv_worker`/`cv_caller` wakeups with a dual-condvar panic `Alarm`.
2. **`M2` (`src/decode/{finder,mod,stream}.rs`):** Adds a unified single-scope Phase A chunk finder inside `pipeline_inner`'s `std::thread::scope` via `members_with_searches` and `pub(super)` helpers on `Searches` (plus cfg-gated `finder::AtomicU64` for 32-bit portability), eliminating the 19-thread finder scope teardown and join/respawn barrier before pipeline decode. `one_member` checks still reject `SEVERAL_MEMBERS` before writing any bytes to the sink, and single-chunk stretches fall back cleanly to `alone()`.

## Matched VM Ablations (4-vCPU KVM Xeon @ 2.00 GHz)

All runs use the exact `bench/qual_0_1_4_v2` driver, launcher, Layout `D` (`-C target-cpu=x86-64-v3`) and Layout `J` (32-byte JCC alignment) flags, mirrored `B,C,C,B` pairs, and full SHA-256 verification on both corpora before timing:

- `wd-256`: `268,385,295` B (`5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868`)
- `silesia`: `211,957,760` B (`0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d`)

Note: On a 4-vCPU VM, 20 threads oversubscribe vCPUs 5:1, which compresses join/respawn barrier stalls and inflates scheduling noise relative to a 10-core/20-SMT i9-10900K. These VM ratios select candidates and screen regressions only.

### 1. `M2` vs `0.1.4` (6 mirrored pairs, 12/12 exact SHA-256)

| Cell | L | T | wall_r [95% CI] | cpu_r [95% CI] | rss_r | flt_r |
|---|---|---:|---:|---:|---:|---:|
| `wd-256:stream` | D | 4 | 1.0331 [0.9671, 1.1037] | 0.9917 [0.9223, 1.0663] | 1.000 | 1.001 |
| `wd-256:stream` | D | 10 | 0.9332 [0.9005, 0.9671] | 0.9226 [0.8989, 0.9468] | 0.997 | 0.995 |
| `wd-256:stream` | D | 20 | 1.0220 [0.8286, 1.2607] | 0.9678 [0.8523, 1.0988] | 1.000 | 0.975 |
| `wd-256:stream` | J | 4 | 1.0330 [0.9771, 1.0920] | 1.0035 [0.9497, 1.0602] | 0.996 | 0.992 |
| `wd-256:stream` | J | 10 | 0.9815 [0.9516, 1.0124] | 0.9856 [0.9719, 0.9995] | 1.002 | 1.033 |
| `wd-256:stream` | J | 20 | 1.0507 [0.9759, 1.1314] | 1.0388 [0.9500, 1.1359] | 1.004 | 1.035 |
| `silesia:stream` | D | 4 | 0.9517 [0.9025, 1.0036] | 0.9406 [0.8925, 0.9913] | 1.001 | 1.002 |
| `silesia:stream` | D | 10 | 0.9353 [0.8903, 0.9825] | 0.9530 [0.9180, 0.9893] | 0.999 | 0.967 |
| `silesia:stream` | D | 20 | 0.9497 [0.9098, 0.9913] | 0.9564 [0.9211, 0.9929] | 1.000 | 0.989 |
| `silesia:stream` | J | 4 | 0.9862 [0.9263, 1.0499] | 0.9615 [0.8905, 1.0381] | 1.001 | 0.995 |
| `silesia:stream` | J | 10 | 0.9505 [0.9237, 0.9782] | 0.9640 [0.9298, 0.9994] | 1.003 | 1.039 |
| `silesia:stream` | J | 20 | 0.9608 [0.9054, 1.0195] | 0.9822 [0.9332, 1.0338] | 1.001 | 0.991 |

### 2. `M1clean` vs `0.1.4` (6 mirrored pairs, 8/8 exact SHA-256)

Isolated with `const UNIFIED_FINDER: bool = false;` so `M1clean` differs from `M2` solely by disabling single-scope finder unification.

| Cell | L | T | wall_r [95% CI] | cpu_r [95% CI] | rss_r | flt_r |
|---|---|---:|---:|---:|---:|---:|
| `wd-256:stream` | D | 10 | 0.9578 [0.9134, 1.0043] | 0.9847 [0.9332, 1.0392] | 1.002 | 1.079 |
| `wd-256:stream` | D | 20 | 0.9978 [0.9403, 1.0587] | 0.9879 [0.9318, 1.0473] | 1.003 | 1.007 |
| `wd-256:stream` | J | 10 | 0.9842 [0.9142, 1.0597] | 0.9770 [0.9023, 1.0579] | 1.001 | 1.077 |
| `wd-256:stream` | J | 20 | 1.0262 [0.9483, 1.1106] | 1.0287 [0.9513, 1.1124] | 1.001 | 1.003 |
| `silesia:stream` | D | 10 | 0.9795 [0.9267, 1.0354] | 0.9896 [0.9504, 1.0303] | 1.004 | 0.995 |
| `silesia:stream` | D | 20 | 1.0024 [0.9545, 1.0528] | 1.0085 [0.9600, 1.0595] | 0.995 | 0.977 |
| `silesia:stream` | J | 10 | 0.9841 [0.9114, 1.0626] | 0.9969 [0.9442, 1.0525] | 0.999 | 0.980 |
| `silesia:stream` | J | 20 | 0.9985 [0.9432, 1.0571] | 1.0145 [0.9676, 1.0637] | 0.998 | 0.985 |

### 3. `d529610 + M2` vs `d529610` (10 mirrored pairs, 12/12 exact SHA-256)

| Cell | L | T | wall_r [95% CI] | cpu_r [95% CI] | rss_r | flt_r |
|---|---|---:|---:|---:|---:|---:|
| `wd-256:stream` | D | 4 | 1.0149 [0.9773, 1.0539] | 1.0009 [0.9642, 1.0390] | 1.000 | 0.998 |
| `wd-256:stream` | D | 10 | 1.0031 [0.9569, 1.0516] | 0.9947 [0.9613, 1.0293] | 0.999 | 0.987 |
| `wd-256:stream` | D | 20 | 0.9937 [0.9517, 1.0376] | 0.9720 [0.9372, 1.0080] | 0.999 | 1.000 |
| `wd-256:stream` | J | 4 | 1.0210 [0.9691, 1.0757] | 1.0094 [0.9840, 1.0354] | 1.000 | 0.999 |
| `wd-256:stream` | J | 10 | 0.9699 [0.9180, 1.0247] | 0.9765 [0.9188, 1.0378] | 1.002 | 1.077 |
| `wd-256:stream` | J | 20 | 0.9756 [0.9505, 1.0014] | 0.9723 [0.9403, 1.0054] | 1.000 | 1.005 |
| `silesia:stream` | D | 4 | 1.0145 [0.9349, 1.1008] | 1.0165 [0.9545, 1.0825] | 1.000 | 0.964 |
| `silesia:stream` | D | 10 | 0.9897 [0.9523, 1.0287] | 0.9932 [0.9645, 1.0227] | 1.002 | 0.984 |
| `silesia:stream` | D | 20 | 1.0293 [0.9966, 1.0630] | 1.0219 [0.9990, 1.0454] | 0.997 | 0.967 |
| `silesia:stream` | J | 4 | 1.0114 [0.9795, 1.0443] | 0.9986 [0.9636, 1.0347] | 1.001 | 0.997 |
| `silesia:stream` | J | 10 | 0.9942 [0.9546, 1.0354] | 0.9875 [0.9520, 1.0243] | 1.000 | 0.989 |
| `silesia:stream` | J | 20 | 1.0000 [0.9590, 1.0428] | 0.9972 [0.9581, 1.0379] | 0.998 | 0.966 |

### 4. `d529610 + M1clean` vs `d529610` (10 mirrored pairs, 8/8 exact SHA-256)

| Cell | L | T | wall_r [95% CI] | cpu_r [95% CI] | rss_r | flt_r |
|---|---|---:|---:|---:|---:|---:|
| `wd-256:stream` | D | 10 | 0.9720 [0.9320, 1.0136] | 0.9568 [0.9143, 1.0013] | 1.002 | 0.994 |
| `wd-256:stream` | D | 20 | 1.0028 [0.9557, 1.0522] | 1.0048 [0.9522, 1.0603] | 1.000 | 0.992 |
| `wd-256:stream` | J | 10 | 0.9821 [0.9434, 1.0224] | 0.9715 [0.9294, 1.0156] | 1.001 | 1.000 |
| `wd-256:stream` | J | 20 | 1.0096 [0.9746, 1.0459] | 1.0175 [0.9862, 1.0498] | 1.002 | 1.000 |
| `silesia:stream` | D | 10 | 0.9792 [0.9532, 1.0059] | 0.9840 [0.9559, 1.0129] | 1.003 | 0.995 |
| `silesia:stream` | D | 20 | 0.9698 [0.9414, 0.9991] | 0.9707 [0.9464, 0.9955] | 0.999 | 0.999 |
| `silesia:stream` | J | 10 | 0.9863 [0.9507, 1.0231] | 0.9955 [0.9500, 1.0432] | 1.004 | 1.018 |
| `silesia:stream` | J | 20 | 0.9827 [0.9501, 1.0164] | 0.9950 [0.9567, 1.0349] | 0.999 | 0.970 |

## 6-Way Syscall Comparison (`strace -f -c`, `wd-256:stream`, 20T, Layout D)

| Variant | `futex` (EAGAIN) | `clone3` | `mmap` | `munmap` | `mremap` | Total |
|---|---:|---:|---:|---:|---:|---:|
| `base014` | 5,661 (995) | 39 | 169 | 128 | 52 | 6,049 |
| `M1clean` | 3,492 (619) | 39 | 168 | 128 | 52 | 3,879 |
| `M2` | 3,712 (691) | 20 | 151 | 111 | 52 | 4,046 |
| `d529610` | 6,668 (1,198) | 39 | 170 | 131 | 52 | 7,060 |
| `d529610-M1` | 3,270 (583) | 39 | 170 | 133 | 51 | 3,663 |
| `d529610-M2` | 3,978 (787) | 20 | 151 | 113 | 52 | 4,314 |

Key structural finding: faster Pass 1 and replay in `d529610` raise 20T `futex` calls from `5,661` to `6,668` (`+17.8%`, `1,198` EAGAIN). `M1` cuts that by `51.0%` (`3,270`), and `M2` cuts `futex` by `40.3%` (`3,978`) while halving `clone3` (`39 -> 20`) and removing the finder teardown `mmap`/`munmap` pair per helper (`-19`/`-18`).

## Diagnostic-Only Runs (Excluded From Production Candidates)

1. **`M1` with `1.5x out` virtual headroom + cold `TokenStream` pre-sizing (`diagnostics_only_ineligible.M1_with_headroom_vs_014`, 5 mirrored pairs vs `0.1.4`):** `wd-256:stream` `D 10T = 0.9052 [0.8834, 0.9276]`, `D 20T = 0.9272 [0.8806, 0.9763]`, `J 20T = 0.9357 [0.8570, 1.0217]`, `rss_r = 0.9975-0.9993`, `flt_r = 0.863-0.912`. Excluded under the zero-headroom rule (`8260244247`); recorded strictly to isolate why cold `mremap`/page-fault elimination mattered more on the VM than pure lock/condvar decoupling.
2. **`M2` with 0% `out` headroom (`diagnostics_only_ineligible.M2_zero_out_headroom_vs_014`, 6 mirrored pairs vs `0.1.4`):** accidentally dropped `0.1.4`'s existing `+25%` (`len >> 2`) demand-zero output headroom to `0%`, causing `flt_r = 1.341-1.524`, `rss_r = 1.000-1.068`, and `wd-256:stream J 20T = 1.0571 [1.0018, 1.1154]`. Confirms `0.1.4`'s existing `+25%` headroom is load-bearing and must be preserved.

Raw JSON rows for all six runs and the six `strace` summaries are consolidated in `research/resource_model/evidence/sched_20t_vm_ablations.json`.
