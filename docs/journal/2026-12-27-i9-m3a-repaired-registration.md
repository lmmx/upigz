# The repaired M3a on the i9 (registration, 2026-12-27)

**Frozen for review before any qualification data. Dispatch is on hold.** This pins what one attempt
would decide. Release requires Louis's explicit approval of both the attempt and the proposed 3% exception
below, independent review of this exact head under RULES C6, a clean dry run and green checks.
Follow PROTOCOL §9 only after release. A freeze grants no workstation permission.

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

1. **`chunk10`, `chunk20`:** at that many threads, should streaming use 256 KiB chunks in place of 1 MiB, for a single
   member of 6 MiB compressed or more?
2. **`guard`, fresh and streaming:** in the chunks M3a was qualified with, do the repairs cost more than a small margin
   on ordinary files?

| decision | candidate / control | cells |
|---|---|---|
| `chunk10`, `chunk20`, streaming | 256 KiB / 1 MiB | wd-256, wd-64, source-32, binary-32, heldout-docs |
| `guard`, fresh | the same chunk | wd-256, wd-64 at 4, 10, 20; binary, heldout-docs, source at 10, 20 |
| `guard`, streaming | the same chunk | wd-256, wd-64 at 4, 10, 20; binary, heldout-docs at 10, 20 |

- **Chunks in `guard`** are those of #30: 1 MiB, 256 KiB for `binary`, 64 KiB for `source`; 1 MiB for `heldout-docs`.
- **`source-32` and `binary-32`** (6.6 and 14.7 MB compressed) stand for source and binary archives in `chunk`. #30's own
  are 0.4 and 4.9 MB. The smaller of the two sets the 6 MiB floor, so each of the policy's single-member kinds
  that a new chunk would change has a cell. All are `gzip -6`: other levels are not measured. They are W5's pinned corpora. Both can only stop a PASS.
- **Files of several members keep 1 MiB, unmeasured.** On the VM `binary` as 1 MiB members took 20 to 33% more time in 256
  KiB, and wd-64 so cut 2 to 4% more.
- **Smaller files are left at 1 MiB, unmeasured.** On the VM 256 KiB took 27% less time on 16 MiB of Wikidata, and 40 to 60%
  more on `source`.
- **There is no `chunk` decision at 4 threads.** Streaming keeps 1 MiB there. W6's figures below predict a LOSS, by a
  third of a percent on wd-256, in over four runs of five. That gives up about 8% on wd-64.
- **Fresh output keeps its chunks,** and nothing here decides them. The overnight run had fresh Wikidata slower in 256
  KiB but for wd-64 at 20 threads. On the VM it was slower from 256 MiB up, mixed at 64 MiB and faster at 16.
- **The control's fresh call** is `decode_fresh_padded_composed_stats`, as in W5's and W6's runs. #30 timed the same inner
  function through a call that takes the output buffer.

## What is known before the data

- **W6's i9 run,** read across its cells, had M3a in 256 KiB take this share of its time in 1 MiB (ordinary / aligned
  layout). It was not a registered comparison:

  | | 4 threads | 10 | 20 |
  |---|---|---|---|
  | wd-256 | 1.004 / 1.001 | 0.767 / 0.763 | 0.771 / 0.770 |
  | wd-64 | 0.925 / 0.920 | 0.725 / 0.722 | 0.707 / 0.711 |

- **On a 4-CPU VM,** asked for 10 and 20 threads, 256 KiB took 24 to 29% *more* time on `heldout-docs`, 19 to 34% more on
  `binary-32` and 9 to 18% more on `source-32`. If the i9 is like that, both decisions read WIKIDATA ONLY. If its gain
  on Wikidata carries over, they read PASS.
- **Each `chunk` ratio includes the repairs' cost,** which `guard` measures alone.

**How each condition could matter (PERFORMANCE-POLICY §4a).** `chunk`: more chunks mean more searches and table
builds, and less decoded data in flight (peak memory falls by a quarter to a half on Wikidata). Which wins depends on
the cores sharing the last-level cache, hence 10 and 20 threads, and on how well the file compresses, hence the three
archives beside Wikidata. `guard`: instructions are within 4% of M3a's, and mostly within 1%, but the stream's
bookkeeping was rewritten, and locks and wakeups cost most on many threads.

**Why cheaper evidence won't do.** The VM has 4 CPUs, and at 10 and 20 threads shows none of the gain that the i9 did on
wd-64 and wd-256. Two builds of nearly the same source differ there by 2%.

## The rule

1. **Validity and the A/A gate** are #30's, unchanged: in each code layout, the 95% interval of `cand` over `same` lies
   inside [0.95, 1.05]. A miss makes its own decision INVALID. A miss of the class BIAS voids the run. Before any
   timing the candidate must have kept two chunks or more, in one stretch.
2. **Each `chunk` decision** reads by PERFORMANCE-POLICY §2, at its own thread count:
   - **LOSS** if a Wikidata cell is slower beyond noise, pooled or in the ordinary layout;
   - else **STOP** unless a Wikidata cell is faster in both layouts, and beyond noise when pooled;
   - else **WIKIDATA ONLY** if another file loses: over 10% slower, or over 5% unless every Wikidata cell gains at least
     twice as much;
   - else **PASS**.
3. **`guard`**, fresh in both metrics (the call, and the call with its output's release) and streaming in one:
   - **LOSS** if a Wikidata cell's pooled interval lies wholly above 1.03, or another file is over 5% slower;
   - **PASS** if every Wikidata cell's pooled interval ends at or below 1.03, else **STOP**.
4. **How much slower a file other than Wikidata is** is the worse of its pooled and ordinary-layout ratios. A gain is
   the pooled one.
5. **Reported, not judged:** peak memory (named beside a PASS or WIKIDATA ONLY over 1.10), variability, clock and
   temperature. Every process's times are kept, for the call, the release and each streaming call.

### Proposed exception for correctness repairs only

The same-chunk `guard` is a non-inferiority test of elapsed time (repaired / qualified).
A PASS bounds the cost of the repairs. It requires no gain and confers no speed claim.
For each primary cell use the pooled 95% interval. An upper endpoint of exactly 1.03 passes
that cell. A lower endpoint of exactly 1.03 with a higher upper endpoint is inconclusive.
A secondary point estimate of exactly 1.05 is allowed. LOSS takes precedence over STOP
across cells and both fresh metrics, subject to validity. Both guards must pass to recommend
replacement without escalation. Correct bytes, rejection of malformed inputs and safety remain mandatory.

This proposed exception to PERFORMANCE-POLICY §2 applies only to these guards in this registration.
Neither a chunk gain nor an earlier qualification can offset a guard failure. The separate chunk
decisions retain the primary gain and no-loss requirements. A PASS there measures the combined
change against qualified M3a and cannot establish the isolated effect of chunk size.

By the third review's simulation:

| true cost everywhere | no margin: LOSS, fresh / streaming | with it: PASS at the planned spread | with it: PASS at #30's spread |
|---|---|---|---|
| none | 23 to 42% / 27% | 99% / 99% | |
| 0.3% | 48 to 72% / 51% | | |
| 1% | | 36 to 59% / 74% | 95% / 100% |
| 2% | | about 0 / 1% | 6% / 91% |

So a STOP most likely means a real cost: about 1.5 to 3% in fresh output, and 2 to 3% in streaming.

**Nothing is re-run,** a flagged Wikidata loss included, though §2 would allow one. That is deliberate: each such
outcome below has an action.

## What each outcome changes

| decision | outcome | what is done |
|---|---|---|
| `guard`, both | PASS | the repaired M3a replaces M3a as the decoder proposed for adoption |
| | LOSS or STOP | the repairs are still needed, as M3a can't be adopted without them. The cost, cell by cell, goes to Louis, who weighs it |
| `chunk10`, `chunk20` | PASS | streaming uses 256 KiB from that many threads, for a single member of 6 MiB compressed or more |
| | WIKIDATA ONLY | the default stays 1 MiB there. 256 KiB is documented as the setting for large JSON, and choosing by the file's own compression becomes the next question |
| | LOSS or STOP | streaming stays at 1 MiB there |
| any | INVALID | never re-run unchanged |

- **If they differ:** `chunk10` alone sets 256 KiB for 10 to 19 threads, and `chunk20` alone for 20 or more. Under 10, for
  smaller files and for files of several members, streaming keeps 1 MiB.
- **What `guard` covers in streaming** is Wikidata and `heldout-docs` in 1 MiB, and `binary` in 256 KiB. The rest is not
  timed in the same chunks: `source` and `binary` in 1 MiB, and at 4 threads `heldout-docs` too, rest on the crate's
  instruction counts, and `source-32` and `binary-32` on their chunks being M3a's.
- **Adoption itself** is a separate change to `src/`, which this run does not make.

## Budget

From #30's i9 samples (evidence `269128ff8ae104b124a3a3f95a8ef0bd325a778e`, SHA-256
`e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`), by `bench/physical_m3a/m3a_budget.py`: M3a's
spread in the nearest cell, stretched by 1.25 in fresh output (5% at least) and 2 in streaming (4% at least). The
chance that any A/A interval misses is planned at 2%. The recipe stops at 4 hours.

| cell | nearest spread on the i9 | planned | rounds | minutes |
|---|---:|---:|---:|---:|
| chunk10 stream wd-256 10 | 2.6% | 5.2% | 96 | 8.9 |
| chunk10 stream wd-64 10 | 1.7% | 4.0% | 72 | 2.8 |
| chunk10 stream source-32 10 | 1.5% | 4.0% | 72 | 2.5 |
| chunk10 stream binary-32 10 | 1.5% | 4.0% | 72 | 2.8 |
| chunk10 stream heldout-docs 10 | 1.5% | 4.0% | 72 | 2.8 |
| chunk20 stream wd-256 20 | 1.7% | 4.0% | 72 | 7.0 |
| chunk20 stream wd-64 20 | 2.5% | 5.0% | 96 | 4.0 |
| chunk20 stream source-32 20 | 1.5% | 4.0% | 72 | 2.5 |
| chunk20 stream binary-32 20 | 1.5% | 4.0% | 72 | 2.8 |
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

32 cells, 88 A/A intervals, 3648 rounds, 21888 timed processes, about 2.0 hours

| spread, against the plan's | shared by a batch | lasting difference between copies | runs with every A/A cell inside |
|---:|---:|---:|---:|
| 1 times | 0% | 0% | 100% |
| 1 times | 2% | 0% | 91% |
| 1 times | 0% | 1% | 94% |
| 1.15 times | 0% | 0% | 88% |
| 1.25 times | 0% | 0% | 66% |
