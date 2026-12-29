# W6's retained mechanisms on the i9 (registration, 2026-12-27)

**DRAFT until `bench/i9-w6.frozen` says `status frozen`.** The recipe refuses to run for evidence before
that. The first independent review (`c89c9c18`) asked for the changes marked "review" below. The second
cleared `aa147d40`, frozen at `2d2fe0a4`. That version was never tagged or queued: W5's review then found
that it left out the strongest streaming control, M3a in 256 KiB chunks. There is still no i9 data for W6.

- **Candidate:** `w6_retained` (`research/w6_retained`), cut from `research/w6_candidate` at
  `08209bd1478342d597150a85cb1ff57b4b100088`.
- **It stands on** `research/w5_candidate` and `research/integration_candidate`, W5's and the qualified
  W3's. The recipe checks the tree of each.
- **Recipe:** `just bench-i9-w6`, run unattended by the shared workstation runner.
- **Attempts:** one, spent once the first batch starts.

## What is retained, and what is not

| W6 mechanism | here |
|---|---|
| M1: a ring of exactly 192 KiB and its long copies | streaming, 3 threads or more |
| M2: targeted wakeups, one thread scope and a cap on workers for each member | streaming, 3 threads or more |
| M4: the stored-block finder that tests 8 bytes at a time | streaming and fresh, 3 threads or more |
| M5: the first chunk decoded straight to the output | streaming, 3 threads or more |
| M2c persistent pool; M3a `AdaptiveW6`; M3b quarter chunks; M6a affinity; M6b and M7 fresh schedules | **left out**, their evidence kept at `08209bd1` |

The streaming decoder is W6's `w6_stream_ht`, whose chunk is the caller's. Fresh output is W3's M3a with
the finder in place of its own, and a strict check of Huffman codes. One and two threads, and inputs
under two chunks, go to W5 unchanged, and nothing here decides them: they are the W5 registration's.

## W6 did not pass

W6 froze 14 predictions before its held-out data. **Seven passed and seven failed**, so W6 as a whole
is a FAIL, and nothing here changes that:

| prediction | held | what missed | whose miss |
|---|---|---|---|
| F1 instructions unchanged at 1 and 2 threads | 78 of 80 | `val2-multimember-large` at 2 threads: 0.81% and 3.41% fewer, where 0.5% was allowed | W5's two-thread code |
| F3 fresh writes to memory within [-12, +5]% | 19 of 20 | `cg_heldout-docs-8` at 10 threads: +5.28% | **retained**, fresh |
| F4 fresh instructions on stored files within [-96, -85]% | 2 of 4 | `val2-stored-6`: -96.38% and -96.35%, a larger gain than predicted | **retained**, fresh |
| F7 context switches cut by 15 to 95% | 51 of 52 | `w3_binary` at 10 threads: -5.88% | `AdaptiveW6` |
| F8 streaming writes to memory cut by 5 to 45% | 36 of 40 | four cells at 10 threads, one of them +12.11% | `AdaptiveW6` |
| F9b streaming instructions | 19 of 20 | `cg_heldout-logs-l1-8` at 10 threads: +16.06% | `AdaptiveW6` |
| F11 no worker started for small members | 0 of 6 | 1 to 11 were started | **retained**, streaming |

The fixed-chunk decoder held in all 20 of its own cells of F8 and in F9a's 20, and missed all six of F11's.
The first is why it is worth an i9 run. It was picked out after the held-out data was seen, so those
cells are not a test it passed.

**F12, correctness, was a PASS that missed two faults.** Its damaged files were all caught, some of them
only by the CRC. Files made so that the CRC fits were accepted:

- streaming at 3 threads or more, and W5's at 2: a match that reaches before the start of the member.
  Both call W5's `decode_stream_direct`, which checks a distance against its buffer, not the history;
- W5's fresh output on one thread, which decodes W6's small inputs: a match in a later member that
  reaches into the member before it.

M3a refuses both. They are fixed in W5's crate (`230aa59`, #32), which this candidate stands on, and
`research/w6_retained/tests/parity.rs` has a test that failed before the fix. The crates at `08209bd1` and in W5's
closure still have them.

**Two more faults, found by the review:**

- **Files of many small members took quadratic time.** The finder missed a next member whose only block is
  its last, so each member searched the rest of the file. A 10.8 MB file as bgzip writes them took 88 s in
  streaming on a cloud VM. It is mended in W6's finder: 0.07 s, against 0.06 for W5's one thread (fresh, 0.17
  against 0.07 to 0.09). M3a, M1 and W5's parallel decoders still have it.
- **Fresh output at 3 threads or more accepted incomplete Huffman codes** when the CRC fits. gzip and zlib
  refuse them, and so did W6 in streaming and at 1 and 2 threads. It came from W3's token decoder, so M3a has
  it in both modes. It is mended in W6 alone: `w3_tokens.rs` is a copy of that decoder, its five calls to
  the table builder changed to the strict one streaming uses. M3a, the control, is as it was qualified. So W6
  does a check that M3a doesn't, which costs it at most 0.4% more instructions on files of coded blocks.
  The tests hold W6 to gzip's and zlib's answer on 14 such files, 8 of them refused.

## The questions

Each is one **decision**, with its own verdict. Threads are left to the scheduler.

1. **`stream`:** is W6's streaming decoder faster than the strongest of our decoders that use many
   threads, at 4, 10 and 20?
2. **`single`:** streaming files with stored blocks, is it also faster than W5's one thread?
3. **`stored`:** in fresh output, does its finder make files with stored blocks faster than W3's
   decoder, which spends most of its time looking for a block there?
4. **`guard`:** and does it leave W3's fresh output on all other files no slower?

| decision | control | cells |
|---|---|---|
| `stream` | M3a | wd-256, wd-64, binary, heldout-docs at 4, 10, 20 threads |
| | W5's streaming decoder | the same four, mixed-6 and inter-96, at 4, 10, 20 |
| `stream`, all in 256 KiB chunks | M3a | wd-256 and wd-64 at 4, 10, 20 |
| | W5's streaming decoder | wd-256 and wd-64 at 4, 10, 20 |
| `single` | W5's decoder on one thread | mixed-6 at 4; inter-96 at 4, 10, 20 |
| `stored` | M3a | stored-6, mixed-6, inter-96 at 4, 10, 20 |
| | W5's decoder on one thread | inter-96 at 4, 10, 20; stored-6 and mixed-6 at 4 |
| | W5's fresh decoder in chunks | inter-96 at 4, 10, 20 |
| | W5's split on two threads | inter-96 at 4 |
| `guard` | M3a | wd-256, wd-64, binary, heldout-docs at 4, 10, 20; source at 10 and 20; also wd-64 at 20 in 256 KiB chunks, and source at 10 and 20 in 16 KiB |

(Review: W5's streaming decoder at 4 threads, `single`, and the split are its additions.)

- **Chunks** are those W3 was qualified with, but where the table says 256 KiB: 1 MiB, 256 KiB for `binary`
  and 64 KiB for `source`. The control always has the candidate's.
- **Why 256 KiB too:** it is M3a's better setting for streaming Wikidata. In the overnight run (evidence
  `832366c`, the `quarter-chunks` diagnostics; mean ms, round 0 left out, 160 decodes each):

  | streaming | M3a, 1 MiB | M3a, 256 KiB | M1, 1 MiB |
  |---|---:|---:|---:|
  | wd-256, 10 threads | 40.8 | 32.1 | 56.6 |
  | wd-256, 20 | 42.8 | 33.2 | 42.6 |
  | wd-64, 10 | 12.5 | 9.3 | 11.7 |
  | wd-64, 20 | 14.8 | 9.8 | 11.8 |

  So M1, a control of the earlier version in three cells, is no longer the strongest in any, and is left
  out. M1 itself is slower in 256 KiB. `binary` is slower in 64 KiB. Fresh Wikidata is slower in 256 KiB
  but for wd-64 at 20 threads (10.2 ms against 11.1). Fresh `source` is faster in 16 KiB than in 64: 2.42 ms
  against 2.97 at 10 threads, and 2.27 against 2.97 at 20. Hence the three `guard` cells in smaller chunks.
- **W6 in 1 MiB against M3a in 256 KiB** is reported and not judged. If 1 MiB suits W6 better, the comparison in
  256 KiB can only be unkind to it.
- **Not known:** whether 256 KiB suits W6, or heldout-docs, or any decoder at 4 threads, on the i9. No
  other size was tried there.
- **`stored-6`** and **`mixed-6`** have the decoded bytes of W6's held-out `val2-stored-6` and
  `val2-mixed-stored-dyn-6`. **`inter-96`** is new, 4 MiB of noise and 8 MiB of Wikidata by turns. It was
  made after a file like it had been timed on a cloud VM, so it is no held-out file. `bench/w6_corpus.py`
  makes all three from fixed seeds and checks their digests.
- **One thread beats W6 on small stored files,** where decoding is copying. On a cloud VM `stored-6`
  takes W5's one thread 2.9 ms, W6 5.7 on 4 threads, and M3a 69.6. So neither `stored` nor `single` is
  expected to read PASS, and W6 is not called the fastest on such files unless they do.
- **Not covered:** 3 threads; streaming a small file (no `stream` cell has `source`, which M3a streams 26 to
  28% faster in 16 KiB than in 64); files of several members, which no cell has; a stored file streamed against
  M3a; `madv_hugepage`, which can't be asked for as the decoders allocate their own output; igzip,
  libdeflate and rapidgzip, which are the race's question; W5's routes against W3's.

## The rule

1. **Validity of the run:** #30's machinery and environment conditions, unchanged. Also, before any
   timing, W6 must have taken its own path in every cell, kept two chunks or more, and, streaming,
   written its first chunk directly.
2. **The A/A gate is #30's in every cell:** in each layout, the 95% interval of `cand` over `same` lies
   inside [0.95, 1.05]. One miss makes its decision INVALID and leaves the others standing. A miss of
   the class BIAS voids the run. Failed cells are classed as in W5's registration.
3. **`stream` against M3a and against W5** reads by PERFORMANCE-POLICY §2, as in #30:
   - **STOP** without a gain: a Wikidata cell below 1 in both layouts with the pooled interval below 1;
   - **LOSS** if a Wikidata cell is slower beyond noise, pooled or in the ordinary layout, or if another
     file is over 5% slower (10% if every Wikidata cell at that thread count gains twice as much);
   - else **PASS**.
   - The cells in 256 KiB chunks are judged apart from the others, so there are four such verdicts: against
     M3a and W5, in the usual chunks and in 256 KiB. `stream` passes only with all four.
   - **`single`:** PASS if every cell is faster, in both layouts and beyond noise when pooled; LOSS if one is
     slower beyond noise; else STOP. It changes no other verdict. It bounds what `stream` may claim.
4. **`stored`** in both metrics, the call alone and with the output's release:
   - **PASS** if every cell is faster than every control, in both layouts and beyond noise when pooled;
   - **REPAIR** if that holds against M3a and not against another control: the fault in W3's finder is
     mended, and another decoder is still the better one for some of these files;
   - **LOSS** if a cell is slower than M3a beyond noise, else **STOP**.
5. **`guard`** in both metrics, the cells in smaller chunks judged apart, and all must pass:
   - **LOSS** if a Wikidata cell is slower beyond noise, or another file over 5% slower. No gain
     elsewhere buys an exception;
   - **PASS** if every Wikidata cell's pooled interval also ends at or below 1.05, else **STOP**.
6. **`stored` is HELD unless `guard` passed.** The finder runs on every fresh decode.
7. **Reported, not judged:** peak memory, variability, layout effects, clock and temperature. A PASS or
   REPAIR with memory over 1.10 times a control's is printed with that figure.

`stream` may pass by luck: one gaining Wikidata cell is enough in each of its four verdicts. `guard` may
fail by luck: with no true difference some of its six Wikidata cells can still read slower. Neither is
re-run for that.

## The decisions it settles (PERFORMANCE-POLICY §4a)

| decision | PASS | otherwise |
|---|---|---|
| `stream` | eligible to replace M3a for streaming, at those of 4, 10 and 20 threads where a Wikidata cell gained against both M3a and W5 in 256 KiB chunks, on files of `binary`'s size (4.9 MB compressed) or more. On Wikidata that is in 256 KiB chunks, and only at a thread count where W6's mean time there is no longer than M3a's in the faster of its two chunk sizes, read across this run's cells. Its memory must be accepted first | M3a stays. If only W5 was not beaten, W5's own verdict against M3a decides |
| `single` | `stream`'s claim covers files with stored blocks | it leaves them out: one thread is as good or better there |
| `stored` | eligible in fresh output. REPAIR too, said to be a repair | M3a keeps its finder. HELD: the figures go to Louis |
| `guard` | `stored` counts | the finder is not adopted for fresh output as it is |

- **Before any adoption** also: a sink that panics leaves W6 waiting for ever, as it does W5 and M3a.
- **Eligible, not adopted.** The recommendation goes to Louis with the figures. `stored` has no
  Wikidata gain, so the policy alone cannot adopt it.
- **Memory** (cloud VM, W6 over M3a, streaming): 0.82 to 1.07 on Wikidata, 0.84 to 0.97 on `heldout-docs`,
  1.23 to 1.72 on `binary` (12 to 21 MB) and 1.52 to 1.72 on `inter-96` (73 to 129 MB). Fresh, 0.94 to 1.04.
  So a `stream` PASS will come with memory to weigh.
- **What is expected.** The guard is likely to fail, and `stored` then to be HELD: in fresh output the
  finder and the strict check add 2.2% to the instructions on `wd-64`, 4.0% on `heldout-docs`, 4.5% on
  `binary` and 1.0% on `source`. Streaming on `wd-64` at 4 threads was level with M3a on the VM. The
  guard's 17 cells take about an hour. They are kept because Louis asked for
  the stored-block gain to be qualified, and without them it can't be.
- **Why cheaper evidence won't do:** W6 has instruction counts and timings from cloud VMs with 4 CPUs.
  Its mechanisms are about wakeups among 10 and 20 threads and a 256 KiB cache.
- A valid LOSS or STOP is final. An INVALID decision is never re-run unchanged.

## With W5's qualification

W5's registration (#32) decides W5's routes. No cell is in both: W5's streaming decoder meets M3a there
and is a control here. The two are separate jobs, neither rule uses the other's result, and the runner
takes one job at a time. If W6 passes `stream`, W5's `high` route has been beaten in its own cells.

## The source it measures

- Cut from W6: its configuration switches, the persistent pool, the adaptive chunks, the affinity, the
  fresh schedules and the older finder. The copies and the tables are W6's files unchanged. The finder has the
  one change above, and `w3_tokens.rs` is W3's file but for the strict builder.
- Against W6's own program, both built with Rust 1.99.1 and the same flags, on stored-6, mixed-6,
  heldout-docs and wd-64 at 4 and 10 threads in both modes: the same chunks, false starts and broadcasts,
  and instructions within 2.6% (0.4% on wd-64). One count of stored-6 was 8.6% lower, and eight repeats of
  it were all 2.3% lower.
- All eight corpora decode to their pinned SHA-256 at 4, 10 and 20 threads, in both modes and both layouts.
- `tests/parity.rs` compares it with an independent decoder (miniz_oxide, with the CRC-32 and ISIZE
  checked) at 1, 2, 3, 4, 10 and 20 threads: whole files, cut files, wrong CRC and ISIZE, damaged blocks, bytes
  after the end, incomplete codes, random damage, and sinks that fail. CI runs it in both
  layouts, and with overflow checks.
- **The text of an error can differ.** Of 5,900 comparisons on damaged files, about 0.6% name another
  fault than M3a or W5 does. All are refused.

## Budget

From the i9 samples of `bench-i9-physical` (#30; evidence `269128ff8ae104b124a3a3f95a8ef0bd325a778e`, SHA-256
`e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`), by `bench/physical_w6/w6_budget.py`.

- **The gate compares W6 with itself,** so each cell is planned at the spread M3a had there between
  processes, stretched. Fresh output has M3a's engine: 1.25 times, and at least 5%. Streaming has a new one:
  2 times, and at least 4%. Files with stored blocks have never run on the i9: 1.5 and 2.5 times
  `binary`'s or `wd-64`'s, and at least 8% and 6%.
- **Independent cycles** are assumed, as #30 found on this machine.
- The chance that any A/A interval of the grid misses is planned at 2%.
- **Streaming in 256 KiB chunks** was not in #30. Its spread is the overnight run's, taken as a process of 8
  calls would show it: 2.6% on wd-256 at 10 threads and 1.7% in the other three cells at 10 and 20. The
  same method in 1 MiB gives 0.6 to 3.4%, where #30 had 0.5 to 2.5%. The wider of that and #30's 1 MiB figure is
  used, then stretched as above. At 4 threads there is only #30's.
- **81 cells, 232 A/A intervals, 11880 rounds, 71280 timed processes, about 6.6 hours**, of the
  recipe's 8. #30's time, estimated the same way at 5.2 hours, was 4.6.

| cell | control | nearest spread on the i9 | planned | rounds | cycles | minutes |
|---|---|---:|---:|---:|---:|---:|
| stream wd-256 4 | w3_m3a_lin_composed | 0.7% | 4.0% | 72 | 12 | 7.5 |
| stream wd-256 10 | w3_m3a_lin_composed | 1.4% | 4.0% | 72 | 12 | 6.7 |
| stream wd-256 20 | w3_m3a_lin_composed | 0.5% | 4.0% | 72 | 12 | 7.0 |
| stream wd-64 4 | w3_m3a_lin_composed | 2.2% | 4.3% | 72 | 12 | 3.0 |
| stream wd-64 10 | w3_m3a_lin_composed | 1.6% | 4.0% | 72 | 12 | 2.8 |
| stream wd-64 20 | w3_m3a_lin_composed | 2.5% | 5.0% | 96 | 16 | 4.0 |
| stream binary 4 | w3_m3a_lin_composed | 1.7% | 4.0% | 72 | 12 | 1.9 |
| stream binary 10 | w3_m3a_lin_composed | 1.5% | 4.0% | 72 | 12 | 1.8 |
| stream binary 20 | w3_m3a_lin_composed | 1.5% | 4.0% | 72 | 12 | 1.8 |
| stream heldout-docs 4 | w3_m3a_lin_composed | 1.7% | 4.0% | 72 | 12 | 3.1 |
| stream heldout-docs 10 | w3_m3a_lin_composed | 1.5% | 4.0% | 72 | 12 | 2.8 |
| stream heldout-docs 20 | w3_m3a_lin_composed | 1.5% | 4.0% | 72 | 12 | 2.8 |
| stream wd-256 4 | w5_highthread | 0.7% | 4.0% | 72 | 12 | 7.5 |
| stream wd-256 10 | w5_highthread | 1.4% | 4.0% | 72 | 12 | 6.7 |
| stream wd-256 20 | w5_highthread | 0.5% | 4.0% | 72 | 12 | 7.0 |
| stream wd-64 4 | w5_highthread | 2.2% | 4.3% | 72 | 12 | 3.0 |
| stream wd-64 10 | w5_highthread | 1.6% | 4.0% | 72 | 12 | 2.8 |
| stream wd-64 20 | w5_highthread | 2.5% | 5.0% | 96 | 16 | 4.0 |
| stream binary 4 | w5_highthread | 1.7% | 4.0% | 72 | 12 | 1.9 |
| stream binary 10 | w5_highthread | 1.5% | 4.0% | 72 | 12 | 1.8 |
| stream binary 20 | w5_highthread | 1.5% | 4.0% | 72 | 12 | 1.8 |
| stream heldout-docs 4 | w5_highthread | 1.7% | 4.0% | 72 | 12 | 3.1 |
| stream heldout-docs 10 | w5_highthread | 1.5% | 4.0% | 72 | 12 | 2.8 |
| stream heldout-docs 20 | w5_highthread | 1.5% | 4.0% | 72 | 12 | 2.8 |
| stream mixed-6 4 | w5_highthread | 1.7% | 6.0% | 120 | 20 | 2.7 |
| stream mixed-6 10 | w5_highthread | 1.5% | 6.0% | 120 | 20 | 2.5 |
| stream mixed-6 20 | w5_highthread | 1.5% | 6.0% | 120 | 20 | 2.5 |
| stream inter-96 4 | w5_highthread | 2.2% | 6.0% | 120 | 20 | 9.4 |
| stream inter-96 10 | w5_highthread | 1.6% | 6.0% | 120 | 20 | 8.8 |
| stream inter-96 20 | w5_highthread | 2.5% | 6.2% | 120 | 20 | 9.5 |
| stream wd-256 4 | w3_m3a_lin_composed, 256 KiB | 0.7% | 4.0% | 72 | 12 | 7.5 |
| stream wd-256 10 | w3_m3a_lin_composed, 256 KiB | 2.6% | 5.2% | 96 | 16 | 8.9 |
| stream wd-256 20 | w3_m3a_lin_composed, 256 KiB | 1.7% | 4.0% | 72 | 12 | 7.0 |
| stream wd-64 4 | w3_m3a_lin_composed, 256 KiB | 2.2% | 4.3% | 72 | 12 | 3.0 |
| stream wd-64 10 | w3_m3a_lin_composed, 256 KiB | 1.7% | 4.0% | 72 | 12 | 2.8 |
| stream wd-64 20 | w3_m3a_lin_composed, 256 KiB | 2.5% | 5.0% | 96 | 16 | 4.0 |
| stream wd-256 4 | w5_highthread, 256 KiB | 0.7% | 4.0% | 72 | 12 | 7.5 |
| stream wd-256 10 | w5_highthread, 256 KiB | 2.6% | 5.2% | 96 | 16 | 8.9 |
| stream wd-256 20 | w5_highthread, 256 KiB | 1.7% | 4.0% | 72 | 12 | 7.0 |
| stream wd-64 4 | w5_highthread, 256 KiB | 2.2% | 4.3% | 72 | 12 | 3.0 |
| stream wd-64 10 | w5_highthread, 256 KiB | 1.7% | 4.0% | 72 | 12 | 2.8 |
| stream wd-64 20 | w5_highthread, 256 KiB | 2.5% | 5.0% | 96 | 16 | 4.0 |
| single mixed-6 4 | w5_direct_1t | 1.7% | 6.0% | 120 | 20 | 2.9 |
| single inter-96 4 | w5_direct_1t | 2.2% | 6.0% | 120 | 20 | 11.4 |
| single inter-96 10 | w5_direct_1t | 1.6% | 6.0% | 120 | 20 | 13.4 |
| single inter-96 20 | w5_direct_1t | 2.5% | 6.2% | 120 | 20 | 13.9 |
| stored stored-6 4 | w3_m3a_lin_composed | 2.1% | 8.0% | 192 | 32 | 3.3 |
| stored stored-6 10 | w3_m3a_lin_composed | 4.5% | 8.0% | 192 | 32 | 3.1 |
| stored stored-6 20 | w3_m3a_lin_composed | 9.4% | 14.0% | 600 | 100 | 9.7 |
| stored mixed-6 4 | w3_m3a_lin_composed | 2.1% | 8.0% | 192 | 32 | 3.2 |
| stored mixed-6 10 | w3_m3a_lin_composed | 4.5% | 8.0% | 192 | 32 | 3.0 |
| stored mixed-6 20 | w3_m3a_lin_composed | 9.4% | 14.0% | 600 | 100 | 9.5 |
| stored inter-96 4 | w3_m3a_lin_composed | 2.2% | 8.0% | 192 | 32 | 6.4 |
| stored inter-96 10 | w3_m3a_lin_composed | 6.3% | 9.4% | 264 | 44 | 6.6 |
| stored inter-96 20 | w3_m3a_lin_composed | 6.7% | 10.0% | 312 | 52 | 7.8 |
| stored stored-6 4 | w5_direct_1t | 2.1% | 8.0% | 192 | 32 | 3.0 |
| stored mixed-6 4 | w5_direct_1t | 2.1% | 8.0% | 192 | 32 | 3.0 |
| stored inter-96 4 | w5_direct_1t | 2.2% | 8.0% | 192 | 32 | 5.4 |
| stored inter-96 10 | w5_direct_1t | 6.3% | 9.4% | 264 | 44 | 6.7 |
| stored inter-96 20 | w5_direct_1t | 6.7% | 10.0% | 312 | 52 | 7.9 |
| stored inter-96 4 | w5_highthread | 2.2% | 8.0% | 192 | 32 | 5.1 |
| stored inter-96 10 | w5_highthread | 6.3% | 9.4% | 264 | 44 | 5.9 |
| stored inter-96 20 | w5_highthread | 6.7% | 10.0% | 312 | 52 | 6.9 |
| stored inter-96 4 | w5_split_direct_2t | 2.2% | 8.0% | 192 | 32 | 6.0 |
| guard wd-256 4 | w3_m3a_lin_composed | 2.8% | 5.0% | 96 | 16 | 3.0 |
| guard wd-256 10 | w3_m3a_lin_composed | 5.6% | 7.0% | 168 | 28 | 4.4 |
| guard wd-256 20 | w3_m3a_lin_composed | 4.4% | 5.5% | 96 | 16 | 2.4 |
| guard wd-64 4 | w3_m3a_lin_composed | 2.2% | 5.0% | 96 | 16 | 2.0 |
| guard wd-64 10 | w3_m3a_lin_composed | 6.3% | 7.8% | 192 | 32 | 3.6 |
| guard wd-64 20 | w3_m3a_lin_composed | 6.7% | 8.4% | 216 | 36 | 4.0 |
| guard binary 4 | w3_m3a_lin_composed | 2.1% | 5.0% | 96 | 16 | 1.6 |
| guard binary 10 | w3_m3a_lin_composed | 4.5% | 5.7% | 120 | 20 | 2.0 |
| guard binary 20 | w3_m3a_lin_composed | 9.4% | 11.7% | 408 | 68 | 6.7 |
| guard heldout-docs 4 | w3_m3a_lin_composed | 2.1% | 5.0% | 96 | 16 | 1.9 |
| guard heldout-docs 10 | w3_m3a_lin_composed | 4.5% | 5.7% | 120 | 20 | 2.2 |
| guard heldout-docs 20 | w3_m3a_lin_composed | 9.4% | 11.7% | 408 | 68 | 7.6 |
| guard source 10 | w3_m3a_lin_composed | 6.1% | 7.6% | 192 | 32 | 3.0 |
| guard source 20 | w3_m3a_lin_composed | 6.1% | 7.6% | 192 | 32 | 3.0 |
| guard wd-64 20 | w3_m3a_lin_composed, 256 KiB | 6.7% | 8.4% | 216 | 36 | 4.0 |
| guard source 10 | w3_m3a_lin_composed, 16 KiB | 6.1% | 7.6% | 192 | 32 | 3.0 |
| guard source 20 | w3_m3a_lin_composed, 16 KiB | 6.1% | 7.6% | 192 | 32 | 3.0 |

How it holds if the i9 is less kind than planned:

| spread, against the plan's | shared by a batch | lasting difference between copies | runs with every A/A cell inside |
|---:|---:|---:|---:|
| 0.8 times | 0% | 0% | 100% |
| 1 times | 0% | 0% | 99% |
| 1 times | 2% | 0% | 81% |
| 1 times | 5% | 0% | 17% |
| 1 times | 0% | 1% | 91% |
| 1 times | 0% | 2% | 6% |
| 1.15 times | 0% | 0% | 80% |
| 1.25 times | 0% | 0% | 39% |
| 1.5 times | 0% | 0% | 0% |

The last rows are the risk: a W6 that spreads 1.25 times more than planned in every cell would most
likely lose a cell. That voids its own decision only, and it is not re-run.
