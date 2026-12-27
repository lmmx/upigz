# The repaired M3a on the i9 (registration, 2026-12-27)

**DRAFT until `bench/i9-m3a.frozen` says `status frozen`.** The recipe refuses to run for evidence before that.
It is not frozen, tagged or queued, and won't be until Louis approves the run.

- **Candidate:** `m3a_repaired` (`research/m3a_repaired`, all repairs on).
- **Control:** M3a as #30 qualified it (`research/integration_candidate`), unchanged.
- **Recipe:** `just bench-i9-m3a`, run unattended by the shared workstation runner. **Attempts:** one, spent
  once the first batch starts.

## What is already settled, and is not asked here

| question | settled by |
|---|---|
| Does it give the right bytes, and refuse what gzip refuses? | tests, fuzzing and an independent review: the crate's README. The run checks every output's SHA-256 again |
| Are many small members fast again? | 71 s to 0.11 s on a 4-CPU VM. No i9 figure could change that decision |
| Is the stored-block fallback worth having? | 2.4 to 11 times faster on the VM. On the i9 W6's finder, on the same files, was 3.6 to 18 times faster |
| Is M3a itself good enough? | #30: PASS on all five decisions |

So no cell has a stored-block or many-member file, and W5 and W6 are not controls.

## The questions

1. **`chunk4`, `chunk10`, `chunk20`:** at that many threads, should streaming use 256 KiB chunks in place of 1 MiB?
2. **`guard`, fresh and streaming:** in the chunks M3a was qualified with, do the repairs cost more than a small margin
   on ordinary files?

| decision | candidate / control | cells |
|---|---|---|
| `chunk4`, `chunk10`, `chunk20`, streaming | 256 KiB / 1 MiB | wd-256, wd-64, wd-16, binary, heldout-docs |
| `guard`, fresh | the same chunk | wd-256, wd-64 at 4, 10, 20; binary, heldout-docs, source at 10, 20 |
| `guard`, streaming | the same chunk | wd-256, wd-64 at 4, 10, 20; binary, heldout-docs at 10, 20 |

- **Chunks in `guard`** are those of #30: 1 MiB, 256 KiB for `binary`, 64 KiB for `source`; 1 MiB for `heldout-docs`.
- **`wd-16`** is new: the first 16 MiB of wd-64, 2.4 MB compressed (`bench/m3a_corpus.py`). It can lose a `chunk`
  decision and not win it, as a corpus added now must not make the candidate pass.
- **`source` is not in `chunk`.** It is 0.4 MB, less than one chunk of 1 MiB, and on the VM 40 to 60% slower streaming
  in 256 KiB. So nothing here may change files under 2 MiB compressed.
- **Fresh output keeps its chunks,** and nothing here decides them. The overnight run had fresh Wikidata slower in 256
  KiB but for wd-64 at 20 threads. On the VM it was slower from 256 MiB up, and faster at 16 MiB and below.
- **The control's fresh call** is `decode_fresh_padded_composed_stats`, as in W5's and W6's runs. #30 timed the same inner
  function through a call that takes the output buffer.

## What is known before the data

- **W6's i9 run,** read across its cells, had M3a in 256 KiB take this share of its time in 1 MiB (ordinary / aligned
  layout). It was not a registered comparison:

  | | 4 threads | 10 | 20 |
  |---|---|---|---|
  | wd-256 | 1.004 / 1.001 | 0.767 / 0.763 | 0.771 / 0.770 |
  | wd-64 | 0.925 / 0.920 | 0.725 / 0.722 | 0.707 / 0.711 |

  So `chunk4` may well read LOSS, for a third of a percent on wd-256. That is why each thread count is judged apart: at
  4 threads there is little to win, and it should not decide for 10 and 20.
- **On a 4-CPU VM** 256 KiB was 20 to 37% *slower* on `heldout-docs`, 4 to 13% slower on Wikidata of 256 MiB and more,
  level on 64 MiB, and 27% faster on 16 MiB. `binary` was within 10% either way. So `chunk10` and `chunk20` are expected to
  read PASS or WIKIDATA ONLY, and `heldout-docs` to settle which.

**How each condition could matter (PERFORMANCE-POLICY §4a).** `chunk`: more chunks mean more searches and table
builds, and less decoded data in flight (peak memory falls by a quarter to a half on Wikidata). Which wins depends on
the cores sharing the last-level cache, hence 4, 10 and 20 threads, and on how well the file compresses, hence
`binary` and `heldout-docs` beside Wikidata. `guard`: instructions are within 4% of M3a's, and mostly within 1%, but
the stream's bookkeeping was rewritten, and locks and wakeups cost most on many threads.

**Why cheaper evidence won't do.** The VM has 4 CPUs, and shows none of the gain that the i9 did on wd-64 and wd-256.
Two builds of nearly the same source differ there by 2%.

## The rule

1. **Validity and the A/A gate** are #30's, unchanged: in each code layout, the 95% interval of `cand` over `same` lies
   inside [0.95, 1.05]. A miss makes its own decision INVALID. A miss of the class BIAS voids the run. Before any
   timing the candidate must have kept two chunks or more, in one stretch.
2. **Each `chunk` decision** reads by PERFORMANCE-POLICY §2, at its own thread count:
   - **LOSS** if a Wikidata cell is slower beyond noise, pooled or in the ordinary layout;
   - else **STOP** unless wd-256 or wd-64 is faster in both layouts, and beyond noise when pooled;
   - else **WIKIDATA ONLY** if `binary` or `heldout-docs` loses: over 5% slower, or over 10% if every Wikidata cell
     gains at least twice as much. (Over 10% is a loss whatever Wikidata gains.)
   - else **PASS**.
3. **`guard`**, fresh in both metrics (the call, and the call with its output's release) and streaming in one:
   - **LOSS** if a Wikidata cell's pooled interval lies wholly above 1.03, or another file is over 5% slower;
   - **PASS** if every Wikidata cell's pooled interval ends at or below 1.03, else **STOP**.
4. **Reported, not judged:** peak memory (named beside a PASS or WIKIDATA ONLY over 1.10), variability, clock and
   temperature. Every process's times are kept, for the call, the release and each streaming call.

**The 3% margin departs from the policy,** whose §2.2 allows a primary corpus no loss beyond noise. That rule is for
changes made for speed. These repairs are needed for correctness, and without a margin a cost of 0.3% would read LOSS
in half to two thirds of runs, and no cost at all in about a quarter. Approving this run approves the margin.

**Nothing is re-run,** a flagged Wikidata loss included, though §2 would allow one. That is deliberate: each such
outcome below has an action.

## What each outcome changes

| decision | outcome | what is done |
|---|---|---|
| `guard`, both | PASS | the repaired M3a replaces M3a as the decoder proposed for adoption |
| | LOSS or STOP | the repairs are still needed, as M3a can't be adopted without them. The cost, cell by cell, goes to Louis, who weighs it |
| `chunk10`, `chunk20` | PASS | at that thread count, streaming uses 256 KiB for files of 2 MiB compressed or more |
| | WIKIDATA ONLY | the default stays 1 MiB there. 256 KiB is documented as the setting for large JSON, and choosing by the file's own compression becomes the next question |
| | LOSS or STOP | streaming stays at 1 MiB there, where `guard` has covered it |
| `chunk4` | the same | the same. If only `chunk10` and `chunk20` pass, 256 KiB starts at 10 threads |
| any | INVALID | never re-run unchanged |

Between 4 and 10 threads nothing is measured, and the setting of the lower count holds. **Adoption itself** is a separate
change to `src/`, which this run does not make.

## Budget

From #30's i9 samples (evidence `269128ff8ae104b124a3a3f95a8ef0bd325a778e`, SHA-256
`e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`), by `bench/physical_m3a/m3a_budget.py`: M3a's
spread in the nearest cell, stretched by 1.25 in fresh output (5% at least) and 2 in streaming (4% at least). The
chance that any A/A interval misses is planned at 2%. The recipe stops at 4 hours.

| cell | nearest spread on the i9 | planned | rounds | minutes |
|---|---:|---:|---:|---:|
| chunk4 stream wd-256 4 | 0.7% | 4.0% | 72 | 7.5 |
| chunk4 stream wd-64 4 | 2.2% | 4.3% | 72 | 3.0 |
| chunk4 stream wd-16 4 | 2.2% | 4.3% | 72 | 1.8 |
| chunk4 stream binary 4 | 1.7% | 4.0% | 72 | 1.9 |
| chunk4 stream heldout-docs 4 | 1.7% | 4.0% | 72 | 3.1 |
| chunk10 stream wd-256 10 | 2.6% | 5.2% | 96 | 8.9 |
| chunk10 stream wd-64 10 | 1.7% | 4.0% | 72 | 2.8 |
| chunk10 stream wd-16 10 | 1.7% | 4.0% | 72 | 1.8 |
| chunk10 stream binary 10 | 1.5% | 4.0% | 72 | 1.8 |
| chunk10 stream heldout-docs 10 | 1.5% | 4.0% | 72 | 2.8 |
| chunk20 stream wd-256 20 | 1.7% | 4.0% | 72 | 7.0 |
| chunk20 stream wd-64 20 | 2.5% | 5.0% | 96 | 4.0 |
| chunk20 stream wd-16 20 | 2.5% | 5.0% | 96 | 2.4 |
| chunk20 stream binary 20 | 1.5% | 4.0% | 72 | 1.8 |
| chunk20 stream heldout-docs 20 | 1.5% | 4.0% | 72 | 2.8 |
| guard fresh wd-256 4 | 2.8% | 5.0% | 96 | 3.0 |
| guard fresh wd-256 10 | 5.6% | 7.0% | 144 | 3.8 |
| guard fresh wd-256 20 | 4.4% | 5.5% | 96 | 2.4 |
| guard fresh wd-64 4 | 2.2% | 5.0% | 96 | 2.0 |
| guard fresh wd-64 10 | 6.3% | 7.8% | 192 | 3.6 |
| guard fresh wd-64 20 | 6.7% | 8.4% | 216 | 4.0 |
| guard fresh binary 10 | 4.5% | 5.7% | 96 | 1.6 |
| guard fresh binary 20 | 9.4% | 11.7% | 384 | 6.3 |
| guard fresh heldout-docs 10 | 4.5% | 5.7% | 96 | 1.8 |
| guard fresh heldout-docs 20 | 9.4% | 11.7% | 384 | 7.1 |
| guard fresh source 10 | 6.1% | 7.6% | 168 | 2.6 |
| guard fresh source 20 | 6.1% | 7.6% | 168 | 2.6 |
| guard stream wd-256 4 | 0.7% | 4.0% | 72 | 7.5 |
| guard stream wd-256 10 | 1.4% | 4.0% | 72 | 6.7 |
| guard stream wd-256 20 | 0.5% | 4.0% | 72 | 7.0 |
| guard stream wd-64 4 | 2.2% | 4.3% | 72 | 3.0 |
| guard stream wd-64 10 | 1.6% | 4.0% | 72 | 2.8 |
| guard stream wd-64 20 | 2.5% | 5.0% | 96 | 4.0 |
| guard stream binary 10 | 1.5% | 4.0% | 72 | 1.8 |
| guard stream binary 20 | 1.5% | 4.0% | 72 | 1.8 |
| guard stream heldout-docs 10 | 1.5% | 4.0% | 72 | 2.8 |
| guard stream heldout-docs 20 | 1.5% | 4.0% | 72 | 2.8 |

37 cells, 98 A/A intervals, 4032 rounds, 24192 timed processes, about 2.2 hours

| spread, against the plan's | shared by a batch | lasting difference between copies | runs with every A/A cell inside |
|---:|---:|---:|---:|
| 1 times | 0% | 0% | 99% |
| 1 times | 2% | 0% | 92% |
| 1 times | 0% | 1% | 91% |
| 1.15 times | 0% | 0% | 87% |
| 1.25 times | 0% | 0% | 61% |
