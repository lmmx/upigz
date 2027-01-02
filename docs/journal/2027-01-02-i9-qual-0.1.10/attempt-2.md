# The first run was invalid, and how the one further attempt differs

**2 January 2027 · an amendment to [the registration](registration.md), made before the second run's data.**

## The first run decides nothing

`i9-qual-0-1-10/20270102T013447Z`, bundle SHA-256 `80dff66f982a21c761e8fcfdc8d056306d47b662cf6e80b3cb2097f1fa6c47bc`, on the `evidence` branch at `6cb418c80991c81353f568821f2353cd14b0eddb`, run at `62cfad463be06e5f777334af9bac17a71aca9c4e` (25m56s total).

Every output was exact (162/162), the schedule was complete (13,435 rows), and the machine and health checks held (57–61 °C endpoints, zero throttling added, `powersave` governor constant). **24 of 25 A/A controls passed**, and one failed by 0.0022:

- `wd-256 cli d 10T`: `1.0178 [0.9845, 1.0522]` (limit `[0.95, 1.05]`).
- Nearest other control: `silesia cli d 10T` at `0.9954 [0.9596, 1.0325]`.

**No candidate, `base018`, or `cand018` timing was inspected or quoted** to find the cause or choose the change below. Diagnosis read only `report.json["controls"]`, `health.jsonl`, and `base`/`dup` rows from `samples.jsonl`.

## The cause: too few pairs for 10-worker CLI scheduling variance on the i9

- **With 10 workers on the i9's 10 physical cores, short CLI launches fall into two modes.** In `wd-256 cli d 10T`, `base` and `dup` have nearly identical medians (`32.60 ms` vs `32.79 ms`), but `20%` of `base` samples and `25%` of `dup` samples took over `6%` longer (`38–45 ms`), consistent with two worker threads colliding on one physical core during ~32 ms launches (the same phenomenon documented in `docs/journal/2027-01-01-i9-qual-0.1.7/attempt-2.md`).
- **Both `cli d 10T` controls had high pair-level standard deviation:** `7.92%` on `wd-256` and `8.12%` on `silesia`. (In `0.1.9`'s run, `wd-256 cli d 10T` was also the widest control at `0.9794 [0.9552, 1.0041]`, alongside `silesia cli d 10T` at `0.9960 [0.9600, 1.0333]`.)
- **Centered pair-bootstrap on `base`/`dup` controls alone** (10,000 resamples, log-ratios centered at 1.000):
  - `wd-256 cli d 10T`: **17.62%** false-INVALID rate at `32` pairs -> **0.38%** at `64` pairs.
  - `silesia cli d 10T`: **19.29%** false-INVALID rate at `32` pairs -> **0.29%** at `64` pairs.
  - Combined probability of either `cli d 10T` control failing by noise alone drops from **~33.5%** at `32` pairs to **~0.67%** at `64` pairs.

## What changes

- **`cli` in `d` on `wd-256` and `silesia` gets 64 pairs in place of 32** (`MORE_PAIRS` keyed by `(file, contract, build)`, adding `("wd-256", "cli", "d"): 64` and `("silesia", "cli", "d"): 64`, with `T975[64] = 1.9983405425`).
- Total schedule rows increase from `13,435` to `15,227` (+1,792 short CLI samples, adding ~2.5 minutes to run 1's 25m56s -> **~28–29 minutes expected**, limit still 60 minutes).
- **Nothing else changes:** the exact four pinned sources (`base` `0.1.9`, `cand` `7f5e83e3`, `base018` `0.1.8`, `cand018`), builds, files, worker counts, composability arms, 25 A/A controls, `[0.95, 1.05]` limits, all five gates, forecasts, and decision rules stay identical.

**This is the one further attempt allowed for INVALID/REFUSED.** If it is INVALID or REFUSED too, nothing is released from this registration. If it is valid and only `primary_no_loss` fails, the policy's one re-run follows as registered, with these pair counts.

## Independent review

**2 January 2027 · independent review before the second run's data, without opening any `cand`, `base018`, or `cand018` rows: PROCEED.**

- **Only the two `cli d` pair counts moved (`32 -> 64`):** `git diff` touches only `bench/qual_0_1_10/rule.py` (adding `("wd-256", "cli", "d"): 64`, `("silesia", "cli", "d"): 64`, and `T975[64] = 1.9983405425`) and `bench/qual_0_1_10/test_qual_0_1_10.py`. Sources, builds, files, worker counts, composability arms, controls, `[0.95, 1.05]` limits, gates, forecasts, and decision rules are unchanged.
- **Schedule and tests verified:** `15,227` total rows (`+1,792`), `128` rounds on `wd-256`/`silesia` `cli d`, `96` rounds on `wd-256` `stream`/`fresh` `g`, all queried `T975` sizes (`16, 24, 32, 48, 64`) present; `ruff check`, `ruff format --check`, and all 7 tests in `test_qual_0_1_10.py` pass.
- **Diagnosis independently reproduced from controls, health, and `base`/`dup` rows only:** `162/162` exact checks, `13,436` health records (`45–73 °C` full run, `61 °C` start / `57 °C` end, `powersave`, zero added throttling), `24/25` A/A controls passing, `wd-256 cli d 10T` at `1.0178 [0.9845, 1.0522]` (`base` median `32.60 ms`, `dup` `32.79 ms`, `20.3%`/`25.0%` > `1.06x`, pair SD `7.92%`), `silesia cli d 10T` pair SD `8.12%`, and independent centered pair-bootstraps matching (`wd-256`: `17.67% -> 0.41%`; `silesia`: `18.73% -> 0.29%`). Zero candidate figures are quoted, and attribution checks are clean.
