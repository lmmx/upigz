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
| Is the stored-block fallback worth having? | 3 to 11 times faster on the VM. On the i9 W6's finder, on the same files, was 3.6 to 18 times faster |
| Is M3a itself good enough? | #30: PASS on all five decisions |

So no cell has a stored-block or many-member file, and W5 and W6 are not controls.

## The questions

1. **`chunk`:** should streaming use 256 KiB chunks in place of 1 MiB? W6's run had M3a 30 to 41% faster in them on
   Wikidata at 10 and 20 threads, read across cells after the fact. It has never been a registered comparison, and
   no other file was in it. On a 4-CPU VM `heldout-docs` is 20 to 37% *slower* in them.
2. **`guard`, fresh and streaming:** in the chunks M3a was qualified with, do the repairs cost anything on ordinary
   files?

| decision | candidate / control | cells |
|---|---|---|
| `chunk`, streaming | 256 KiB / 1 MiB | wd-256, wd-64, wd-16, heldout-docs at 4, 10, 20 threads |
| `guard`, fresh | the same chunk | wd-256, wd-64 at 4, 10, 20; binary, heldout-docs, source at 10, 20 |
| `guard`, streaming | the same chunk | wd-64, binary, heldout-docs at 10, 20 |

- **Chunks in `guard`** are those of #30: 1 MiB, 256 KiB for `binary`, 64 KiB for `source`; 1 MiB for `heldout-docs`.
- **`wd-16`** is new: the first 16 MiB of wd-64, 2.4 MB compressed (`bench/m3a_corpus.py`). In 1 MiB chunks it is
  only three chunks, so a gain there is about having enough of them, and one on wd-256 about cache and memory.
- **Fresh output keeps its chunks.** The overnight run had fresh Wikidata slower in 256 KiB but for wd-64 at 20 threads,
  and the VM agrees. The fresh cells are the control: the same process, corpora and hour as the streaming ones.
- **`binary` and `source` are not in `chunk`:** 256 KiB is already `binary`'s, and 64 KiB `source`'s.

**How each condition could matter (PERFORMANCE-POLICY §4a).** `chunk`: more chunks mean more searches and table
builds, and less decoded data in flight (peak memory falls by a quarter to a half). Which wins depends on the cores
sharing the last-level cache, so on 4, 10 and 20 threads, and on how well the file compresses, so on Wikidata and on
`heldout-docs`. `guard`: instructions are within 2% of M3a's, but the stream's bookkeeping was rewritten, and locks
and wakeups cost most at 10 and 20 threads. At 4 the stream was level on the VM, so only fresh Wikidata, the policy's
first class, is run there.

**Why cheaper evidence won't do.** The VM has 4 CPUs. It shows no gain at all on Wikidata from 256 KiB, where the i9
showed 30 to 41%. Two builds of nearly the same source differ there by 2%.

## The rule

1. **Validity and the A/A gate** are #30's, unchanged: in each code layout, the 95% interval of `cand` over `same` lies
   inside [0.95, 1.05]. A miss makes its own decision INVALID. A miss of the class BIAS voids the run. Before any
   timing the candidate must have kept two chunks or more, in one stretch.
2. **`chunk`** reads by PERFORMANCE-POLICY §2:
   - **STOP** without a gain: a Wikidata cell faster in both layouts, and beyond noise when pooled;
   - **LOSS** if a Wikidata cell is slower beyond noise, pooled or in the ordinary layout;
   - **WIKIDATA ONLY** if only `heldout-docs` loses: over 5% slower, or over 10% where every Wikidata cell at that
     thread count gains at least twice as much;
   - else **PASS**.
3. **`guard`**, fresh in both metrics (the call, and the call with its output's release) and streaming in one:
   - **LOSS** if a Wikidata cell is slower beyond noise, or another file over 5% slower;
   - **PASS** if every Wikidata cell's pooled interval also ends at or below 1.05, else **STOP**.
4. **Reported, not judged:** peak memory, variability, clock and temperature.

A guard may fail by luck: with no true difference, some of its eight Wikidata cells can still read slower. It is not
re-run for that.

## What each outcome changes

| decision | outcome | what is done |
|---|---|---|
| `guard`, both | PASS | the repaired M3a replaces M3a as the decoder proposed for adoption |
| | LOSS or STOP | the repairs are still needed, as M3a can't be adopted without them. The cost, cell by cell, goes to Louis, who weighs it |
| `chunk` | PASS | streaming's default becomes 256 KiB |
| | WIKIDATA ONLY | the default stays 1 MiB. 256 KiB is documented as the setting for large JSON and text, and choosing by the file's own compression becomes the next question |
| | LOSS or STOP | streaming stays at 1 MiB, and `guard` has already covered it there |
| any | INVALID | never re-run unchanged |

**Adoption itself** is a separate change to `src/`, which this run does not make.

## Budget

From #30's i9 samples (evidence `269128ff8ae104b124a3a3f95a8ef0bd325a778e`, SHA-256
`e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`), by `bench/physical_m3a/m3a_budget.py`: M3a's
spread in the nearest cell, stretched by 1.25 in fresh output (5% at least) and 2 in streaming (4% at least). The
chance that any A/A interval misses is planned at 2%. The recipe stops at 4 hours.

| cell | nearest spread on the i9 | planned | rounds | minutes |
|---|---:|---:|---:|---:|
| chunk stream wd-256 4 | 0.7% | 4.0% | 72 | 7.5 |
| chunk stream wd-256 10 | 2.6% | 5.2% | 96 | 8.9 |
| chunk stream wd-256 20 | 1.7% | 4.0% | 72 | 7.0 |
| chunk stream wd-64 4 | 2.2% | 4.3% | 72 | 3.0 |
| chunk stream wd-64 10 | 1.7% | 4.0% | 72 | 2.8 |
| chunk stream wd-64 20 | 2.5% | 5.0% | 72 | 3.0 |
| chunk stream wd-16 4 | 2.2% | 4.3% | 72 | 1.8 |
| chunk stream wd-16 10 | 1.7% | 4.0% | 72 | 1.8 |
| chunk stream wd-16 20 | 2.5% | 5.0% | 72 | 1.8 |
| chunk stream heldout-docs 4 | 1.7% | 4.0% | 72 | 3.1 |
| chunk stream heldout-docs 10 | 1.5% | 4.0% | 72 | 2.8 |
| chunk stream heldout-docs 20 | 1.5% | 4.0% | 72 | 2.8 |
| guard fresh wd-256 4 | 2.8% | 5.0% | 96 | 3.0 |
| guard fresh wd-256 10 | 5.6% | 7.0% | 144 | 3.8 |
| guard fresh wd-256 20 | 4.4% | 5.5% | 96 | 2.4 |
| guard fresh wd-64 4 | 2.2% | 5.0% | 96 | 2.0 |
| guard fresh wd-64 10 | 6.3% | 7.8% | 192 | 3.6 |
| guard fresh wd-64 20 | 6.7% | 8.4% | 192 | 3.6 |
| guard fresh binary 10 | 4.5% | 5.7% | 96 | 1.6 |
| guard fresh binary 20 | 9.4% | 11.7% | 384 | 6.3 |
| guard fresh heldout-docs 10 | 4.5% | 5.7% | 96 | 1.8 |
| guard fresh heldout-docs 20 | 9.4% | 11.7% | 384 | 7.1 |
| guard fresh source 10 | 6.1% | 7.6% | 168 | 2.6 |
| guard fresh source 20 | 6.1% | 7.6% | 168 | 2.6 |
| guard stream wd-64 10 | 1.6% | 4.0% | 72 | 2.8 |
| guard stream wd-64 20 | 2.5% | 5.0% | 72 | 3.0 |
| guard stream binary 10 | 1.5% | 4.0% | 72 | 1.8 |
| guard stream binary 20 | 1.5% | 4.0% | 72 | 1.8 |
| guard stream heldout-docs 10 | 1.5% | 4.0% | 72 | 2.8 |
| guard stream heldout-docs 20 | 1.5% | 4.0% | 72 | 2.8 |

30 cells, 84 A/A intervals, 3432 rounds, 20592 timed processes, about 1.7 hours

| spread, against the plan's | shared by a batch | lasting difference between copies | runs with every A/A cell inside |
|---:|---:|---:|---:|
| 1 times | 0% | 0% | 98% |
| 1 times | 2% | 0% | 85% |
| 1 times | 0% | 1% | 92% |
| 1.15 times | 0% | 0% | 80% |
| 1.25 times | 0% | 0% | 51% |
