# M3a's latency variability: a plan (2026-12-27)

**DRAFT, and held by Louis. Nothing is frozen, queued, tagged or dispatched, and no i9 recipe exists yet.** It has had one independent
review, on 27 December. The gate was changed after it, to Louis's rule of 28 December, and that change has not been reviewed.

- **Target:** p95 of one decode in ms, with no loss in the median, memory or exactness. p95/p50 and p99 are reported.
- **Decoder:** the repaired M3a (PR 34, `d628b1d7`), with its scheduling as switches in `research/m3a_tail`.
- **In short:** on wd-64 at 20 threads in 1 MiB chunks, M3a's stream has 10 chunks and 20 workers, and wakes every
  sleeper 30 times. On the VM 176 wakeups a call find nothing to do. Not starting idle workers leaves 64, and waking
  only who has work leaves 2. The i9 run would ask what each is worth, for about 1.7 hours.

## Where the tail comes from

From the archived i9 runs (#30's and W6's, 27 December), with no new run. The method is mibz2's: hold or record
one cause at a time (lmmx/mibz2 #872 clock, #884 placement, #1200 fixed cost by lifecycle).

| cause | what separates it | what the archive says |
|---|---|---|
| **clock** | the 100 ms spin before each process's timing; MHz at the start | no sign of it: slow and fast calls belong to processes that start at the same clock. The clock *during* a call was not recorded |
| **idle workers** | 20 threads against 10 on 10 chunks | wd-64, 1 MiB stream, #30: median 13.46 ms against 12.26, p95/p50 1.147 against 1.056, p99 16.65 ms against 13.74 |
| **page faults** | minor faults of each call | part of it. In the same cell in W6's run 14% of calls have over 200 faults. Without them p95 is 1.087 of the median, not 1.130 |
| **chunk imbalance** | the same cell in smaller chunks | fresh wd-64, overnight: 26% to 6% at 10 threads, 25% to 3% at 20, so this and placement each remove most of the same tail. Streaming wd-64 at 4 threads: p95/p50 1.115 in 1 MiB, 1.025 in 256 KiB. At 10 and 20 it is less clear |
| **placement** | one worker for each core | in *fresh* output at 10 threads, p95 falls from 26% over the median to 5% (overnight run). Slow calls take 22% longer for 5% more CPU, so most of it is waiting |
| **teardown** | the output's release, timed apart | its own tail: about 3 ms on wd-64, p95/p50 1.37, and unrelated to the call's there (correlation 0.03; on wd-256 0.13 to 0.38). With huge pages it is about 0.1 ms |

CP37 (`35101cb7`) compared 20 threads with 10 in the same cell: 1.1 ms longer and 3.5 ms more CPU. Changing the CPU
mask moved streaming by 0.2% at 10 threads, so placement hardly matters there. At 20 it is untested.

**These are associations.** Going from 10 threads to 20 changes the workers started, the wakeups, the memory and
the use of shared cores together. That is why the two switches are compared apart.

## What each switch does to the wakeups

Per call on a 4-CPU VM, wakeups after which a worker found nothing and slept again:

| stream | chunks | as shipped | `cap` | `wake` | both |
|---|---:|---:|---:|---:|---:|
| wd-64, 1 MiB, 20 threads | 10 | 176 | 64 | 1.6 | 1.1 |
| wd-64, 1 MiB, 10 threads | 10 | 62 | 73 | 1.1 | 1.3 |
| wd-64, 256 KiB, 20 threads | 39 | 210 | 181 | 17 | 17 |
| wd-256, 1 MiB, 20 threads | 39 | 290 | 291 | 6 | 7 |
| wd-256, 256 KiB, 20 threads | 153 | 490 | 477 | 64 | 63 |

- **`cap`** can act only where there are fewer chunks than threads. It also saves starting and ending the idle threads,
  which M3a does in every call.
- **`wake`** acts everywhere, but still starts them. So **`both` against `wake`** prices the idle threads' lifecycle alone.

**The price.** If wakeups were the whole of CP37's 3.5 ms, each of the 115 more that 20 threads have over 10 would cost
30 µs of CPU. That is a lot for a wakeup, so part of it is probably thread start and end. The run tells which.

**On the VM no switch moved the median or the tail beyond noise,** in 160 rounds at 4 and 20 threads. Four CPUs can't settle it.

## The gate

`bench/tail/gate.py` is the rule as code. A cell compares two arms over both code layouts, with whole cycles of six rounds resampled.

**Louis's rule** (28 December): the median must not regress, a robust fall of p95 in ms can pass although p95/p50 rises, and p99 is descriptive.

- **PASS:** p95 falls beyond noise, by 2% or more, and falls in each layout; the median is not slower beyond noise, and its interval ends at
  or below 1.01; peak memory is at or below 1.02.
- **WORSE:** the median is slower beyond noise, by however little; or p95 is up by over 2%, beyond noise; or memory is above 1.02.
- **NOT SHOWN:** anything else.
- **A guard holds** if it isn't WORSE and its median's interval ends at or below 1.01.

**The 1.01 is not an allowance.** It refuses a cell too noisy to show a regression. A median 0.3% slower beyond noise is WORSE.

**Calibration on the archive.** A program against itself, in both directions, in #30's 48 cells, W6's 81 and #34's 32: no PASS and 12 WORSE in 322
readings. The 2% floor on p95 was raised from 1% on seeing three false PASSes in W6's cells, before #34's were read, so #34's 64 readings are
the independent check: no PASS, 3 WORSE. On 150 made-up pairs with a longer tail, 4 read PASS and 5 WORSE.

**The price of allowing no median regression:** a harmless change reads WORSE by luck in about 4% of cells, and #34's repairs, within 0.7%
of M3a in streaming, read WORSE in 5 of its 10 guard cells. So a decision with six cells refuses a harmless change in about one run in five.

**M3a at 10 threads over 20** is the nearest thing to a known answer for fewer idle workers. Read across W6's cells:

| stream | median | p95 | p95/p50 | p99 | reads |
|---|---:|---:|---:|---:|---|
| wd-64, 1 MiB (CP37's cell) | 0.913 | 0.846 | 0.927 | 0.832 | PASS |
| wd-256, 1 MiB | 0.948 | 0.964 | 1.017 | 0.994 | PASS |
| wd-64, 256 KiB | 0.926 | 0.928 | 1.001 | 0.945 | PASS |
| wd-256, 256 KiB | 0.927 | 0.952 | 1.027 | 0.985 | PASS |

**256 KiB against 1 MiB in streaming is answered** by #34's run (`2026-12-28-i9-m3a-repaired-result.md`), read by this gate as a description: PASS in all ten
cells. p95 is 0.836 and 0.820 of what it was on wd-256 at 10 and 20 threads, and 0.735 and 0.657 on wd-64. p95/p50 rises in seven of the ten, in five beyond noise,
and by 10% on wd-256 at 10 threads. The candidate there also has the repairs.

## The grid

Each cell has a candidate, a second copy of it and a control, in two code layouts, so a round is 6 processes. They run on
#30's harness, with `calloc_4k` pages and its A/A check. Prices are W6's seconds for each process.

| # | comparison | mode | cell | rounds | minutes |
|---|---|---|---|---:|---:|
| 1 | `cap` / shipped | stream | wd-64, 1 MiB, 20 threads | 144 | 5.5 |
| 2 | `wake` / shipped | stream | wd-64, 1 MiB, 20 threads | 144 | 5.5 |
| 3 | `both` / `wake` | stream | wd-64, 1 MiB, 20 threads | 144 | 5.5 |
| 4 | `wake` / shipped | stream | wd-64, 256 KiB, 20 threads | 144 | 4.6 |
| 5 | `wake` / shipped | stream | wd-64, 256 KiB, 10 threads | 192 | 6.0 |
| 6 | `wake` / shipped | stream | wd-256, 256 KiB, 20 threads | 96 | 7.4 |
| 7 | `wake` / shipped | stream | wd-256, 256 KiB, 10 threads | 96 | 7.4 |
| 8 | `wake` / shipped, guard | stream | wd-256, 1 MiB, 20 threads | 48 | 4.6 |
| 9 | `wake` / shipped, guard | stream | wd-256, 1 MiB, 10 threads | 48 | 4.4 |
| 10 | `wake` / shipped, guard | stream | wd-64, 1 MiB, 10 threads | 72 | 2.7 |
| 11 | `wake` / shipped, guard | stream | wd-64, 1 MiB, 4 threads | 72 | 2.7 |
| 12 | `wake` / shipped, guard | stream | binary, 256 KiB, 20 threads | 72 | 1.6 |
| 13 | 256 KiB / 1 MiB | fresh, and its drop | wd-64, 20 threads | 768 | 11.7 |
| 14 | `cap` / shipped | stream | new Wikidata, 1 MiB, 20 threads | 144 | 5.5 |
| 15 | `wake` / shipped | stream | new Wikidata, 1 MiB, 20 threads | 144 | 5.5 |
| 16 | `wake` / shipped | stream | zbMATH, 256 KiB, 20 threads | 144 | 4.6 |
| | diagnostics, not judged | | | | 10 |
| | **total,** before builds | | | | **about 95** |

With builds and cool-downs, about 1.7 hours. The recipe stops at 2.5.

**What is left out, and why:**
- **256 KiB against 1 MiB in streaming:** #34's run answered it, above.
- **Fresh 256 KiB elsewhere.** The overnight run already has its median slower: wd-64 at 10 threads 12.32 ms against 10.97, wd-256 at
  10 and 20 by 9% and 12%. A median that is worse can't pass. At wd-64 and 20 threads, cell 13, the runs disagree: the median is level in W6's
  (12.36 and 12.40 ms) and 7% lower overnight, and p95/p50 falls in both. The overnight calls were repeated in a warm process; W6's were each a process's first.
- **Both switches in fresh output,** which has the cap already and no wakeups to target.
- **`cap` where chunks outnumber threads.** It starts the same workers there, so the code that runs is the same.

**Power.** From the archive's own spread, the half-width of each 95% interval:

| cells | median | p95 |
|---|---:|---:|
| 1 to 3 | 0.3% | 1.6% |
| 4 | 0.4% | 0.9% |
| 5 | 0.1% | 2.1% |
| 6 | 0.4% | 1.3% |
| 7 | 0.1% | 1.7% |
| 8 to 11, guards | 0.2 to 0.3% | 0.4 to 1.3% |
| 12, guard | 0.7% | 0.9% |
| 13 | 0.2% | 2.0% |

If `cap` is worth what 10 threads are (15% of p95), cell 1 shows it easily. Cell 13's archived gap is about 5%, over twice its half-width.

**Diagnostics** map each cause to one measure, with `tail_probe`, and change no verdict: useless wakeups and lock waits
for each arm (lifecycle), each job's CPU and time (placement and imbalance), one worker for each core against no mask
(placement), faults for each call, MHz at the start (clock), and the release alone (teardown).

## Decisions

`gate.py` holds this table too (`DECISIONS`). "Its cells" are the deciders, the guards and the holdout together.

| question | decided by | guards | holdout | if PASS |
|---|---|---|---|---|
| **`wake` in 1 MiB** | 2 | 8, 9, 10, 11 | 15 | propose `wake` for the stream in 1 MiB chunks |
| **`wake` in 256 KiB** | 4 or 6 | 5, 7, 12 | 16 | the same in 256 KiB, from 10 threads up: 4 isn't measured. This is the setting #34's run chose for long members |
| **`cap`** | 1 | none | 14 | propose `cap` |
| **`both`** | 3, and `wake` in 1 MiB must have passed | none | none | propose both. If `wake` and `cap` each passed and this didn't, `wake`, which acts at every size |
| **fresh in 256 KiB** | 13, the call | 13, the call with its drop | none | 256 KiB for fresh files of that size becomes a registered question |

- **PASS:** a decider reads PASS, every one of its cells holds, and the holdout's p95 is below 1.
- **WORSE:** any of its cells reads WORSE. The change is dropped.
- **NOT SHOWN:** anything else. M3a's behaviour stays, and the cell isn't run again unchanged.
- **INVALID:** the A/A check failed in any of its cells. In each layout, the median's 95% interval for the candidate over its own copy must lie
  inside [0.95, 1.05]. No decision is taken.
- **If fresh in 256 KiB doesn't pass,** one worker for each core is the next thing to try there, as it cut the same tail overnight.
- **`wake` in 256 KiB has two deciders,** so two chances to pass by luck, at up to about 3% each. The holdout must agree as well.
- **`both` has no holdout of its own.** 14 and 15 test each switch alone.
- **Exactness** comes first: every output's SHA-256, and any mismatch voids the run.
- **PASS proposes.** Adoption in `src/` is a separate change with its own review.

**Predictions,** so that a surprise can be seen: `cap` gives most of what 10 threads give. `wake` gives less than `cap` in cell
2 if starting threads is the cost, and as much if waking is. In 256 KiB `wake` lowers the median and p95, and p95/p50 may rise. Fresh in 256 KiB is a coin toss.

## Holdouts

They are made only after this plan is frozen, and their SHA-256s are pinned before any timing. None of these switches has been run on either.
- **new Wikidata:** 64 MiB of whole lines from 20 GiB into the decoded JSON, from the latest dated dump at that time, `gzip -6 -n`. wd-64 and wd-256
  are the head of an older dump, and a newer dump's head probably has the same entities, so the head won't do.
- **zbMATH:** the first 64 MiB of `bench/zbmath_corpus.py`'s decoded file, `gzip -6 -n`. **It is not unseen:** the whole file was fetched and raced in
  November (`2026-11-22-zbmath-corpus.md`), with an older decoder. It is new to M3a's scheduling, and a different kind of text.

If new Wikidata has 20 chunks of 1 MiB or more, cell 14 says nothing about `cap`, and `cap` can't pass.

## What this costs and why nothing cheaper will do (policy §4a)

The counts are exact and already in hand. What a wakeup costs depends on sleeping cores and shared ones, which a 4-CPU VM lacks,
and the archive can't tell the workers' start from their wakeups. The run decides whether the stream's scheduler
changes at all, before `src/` gets it.

**Kept apart:** not zeroing a recycled buffer (`keep_len`) took 3 to 9% off the VM's median. It is a change for speed, for PR 34's
follow-up, and no cell here has it.

## Before a run

1. **Louis lifts the hold.**
2. **The 1 MiB cells are weighed again.** #34's run picked 256 KiB for single members of 6 MiB compressed or more, from 10 threads up. So cells 1 to 3, 8 to 10,
   14 and 15 (about 39 minutes) now test CP37's diagnosis in a setting that streaming of such files would no longer use. 1 MiB stays for shorter files, where chunks are fewest and `cap`
   could matter most, and no cell here has one. My suggestion is to move `cap` to a short file and drop most of the rest.
3. The plan and `gate.py` are reviewed once more and frozen, with the file's SHA-256.
4. The recipe is built on `bench/physical_m3a`, and smoke-tested on the VM. The holdouts are made and pinned.
5. Louis approves a slot.
