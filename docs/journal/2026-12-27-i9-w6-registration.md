# W6's retained mechanisms on the i9 (registration, 2026-12-27)

**DRAFT. Not frozen, and nothing is queued.** Three things are open: the fix of two faults in W5's
source that W6 inherits (below), the precision budget, which waits for the variability that
`bench-i9-physical` (#30) measures, and the review. The recipe refuses to run for evidence until
`bench/i9-w6.frozen` says `status frozen`.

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
the finder in place of its own. One and two threads, and inputs under two chunks, go to W5 unchanged,
and nothing here decides them: they are the W5 registration's.

## W6 did not pass

W6 froze 14 predictions before its held-out data. **Seven passed and seven failed**, so W6 as a whole
is a FAIL, and nothing here changes that:

| prediction | held | what missed |
|---|---|---|
| F1 instructions unchanged at 1 and 2 threads | 78 of 80 | `val2-multimember-large` at 2 threads: 0.81% and 3.41% fewer than the 0.5% allowed |
| F3 fresh writes to memory within [-12, +5]% | 19 of 20 | `cg_heldout-docs-8` at 10 threads: +5.28% |
| F4 fresh instructions on stored files within [-96, -85]% | 2 of 4 | `val2-stored-6`: -96.38% and -96.35%, a larger gain than predicted |
| F7 context switches cut by 15 to 95% | 51 of 52 | `w3_binary`, `AdaptiveW6`, 10 threads: -5.88% |
| F8 streaming writes to memory cut by 5 to 45% | 36 of 40 | four cells of `AdaptiveW6` at 10 threads, one of them +12.11% |
| F9b streaming instructions, `AdaptiveW6` | 19 of 20 | `cg_heldout-logs-l1-8` at 10 threads: +16.06% |
| F11 no worker started for small members | 0 of 6 | 1 to 11 were started |

The fixed-chunk decoder held in all 20 of its own cells of F8 and F9a. That is why it is worth an i9
run. It was picked out after the held-out data was seen, so those cells are not a test it passed.

**F12, correctness, was a PASS that missed two faults.** Its damaged files were all caught, some of them
only by the CRC. Files made so that the CRC fits are accepted:

- streaming at 3 threads or more, and W5's at 2: a match that reaches before the start of the member.
  Both call W5's `decode_stream_direct`, which checks a distance against its buffer, not the history;
- W5's fresh output on one thread, which decodes W6's small inputs: a match in a later member that
  reaches into the member before it.

M3a refuses both. **This registration is not frozen until W5's crate has the fix** and
`research/w6_retained/tests/parity.rs` passes on it, `a_distance_before_the_start_is_an_error_even_if_the_crc_fits`
included.

## The questions

Each is one **decision**, with its own verdict. Threads are left to the scheduler.

1. **`stream`:** is W6's streaming decoder faster than the strongest we have, at 4, 10 and 20 threads?
2. **`stored`:** in fresh output, does its finder make files with stored blocks faster than W3's
   decoder, which spends most of its time looking for a block there?
3. **`guard`:** and does it leave W3's fresh output on all other files no slower?

| decision | control | cells |
|---|---|---|
| `stream` | M3a | wd-256, wd-64, binary, heldout-docs at 4, 10, 20 threads |
| | M1 | wd-64 at 10 and 20, wd-256 at 20, where the overnight run had it level or ahead |
| | W5's streaming decoder | the same four, mixed-6 and inter-96, at 10 and 20 |
| `stored` | M3a | stored-6, mixed-6, inter-96 at 4, 10, 20 |
| | W5's decoder on one thread | inter-96 at 4, 10, 20; stored-6 and mixed-6 at 4 |
| | W5's fresh decoder in chunks | inter-96 at 4, 10, 20 |
| `guard` | M3a | wd-256, wd-64, binary, heldout-docs at 4, 10, 20; source at 10 and 20 |

- **Chunks** are those W3 was qualified with: 1 MiB, 256 KiB for `binary` and 64 KiB for `source`. The
  control always has the candidate's.
- **`stored-6`** and **`mixed-6`** hold the bytes of W6's held-out `val2-stored-6` and
  `val2-mixed-stored-dyn-6`. **`inter-96`** is new, 4 MiB of noise and 8 MiB of Wikidata by turns. It was
  made after a file like it had been timed on a cloud VM, so it is no held-out file. `bench/w6_corpus.py`
  makes all three from fixed seeds and checks their digests.
- **One thread beats W6 on small stored files,** where decoding is copying. On a cloud VM `stored-6`
  takes W5's one thread 2.9 ms, W6 5.7 on 4 threads, and M3a 69.6. So `stored` can hardly read
  PASS, and no result of it is called the fastest unless it does. For streaming no such claim is made at all.
- **Not covered:** 3 threads; `madv_hugepage`, which can't be asked for as the decoders allocate their own
  output; igzip, libdeflate and rapidgzip, which are the race's question; W5's routes against W3's.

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
   - else **PASS**. Against M1, any cell slower beyond noise is a LOSS and anything else a PASS.
   - It passes only against all three.
4. **`stored`** in both metrics, the call alone and with the output's release:
   - **PASS** if every cell is faster than every control, in both layouts and beyond noise when pooled;
   - **REPAIR** if that holds against M3a and not against another control: the fault in W3's finder is
     mended, and another decoder is still the better one for some of these files;
   - **LOSS** if a cell is slower than M3a beyond noise, else **STOP**.
5. **`guard`** in both metrics:
   - **LOSS** if a Wikidata cell is slower beyond noise, or another file over 5% slower. No gain
     elsewhere buys an exception;
   - **PASS** if every Wikidata cell's pooled interval also ends at or below 1.05, else **STOP**.
6. **`stored` is HELD unless `guard` passed.** The finder runs on every fresh decode.
7. **Reported, not judged:** peak memory, variability, layout effects, clock and temperature. A PASS or
   REPAIR with memory over 1.10 times a control's is printed with that figure.

`stream` may pass by luck: one gaining Wikidata cell is enough, against each of M3a and W5. `guard` may
fail by luck: with no true difference some of its six Wikidata cells can still read slower. Neither is
re-run for that.

## The decisions it settles (PERFORMANCE-POLICY §4a)

| decision | PASS | otherwise |
|---|---|---|
| `stream` | eligible to replace M3a for streaming at 4 threads or more, once its memory is accepted | M3a stays. If only W5 was not beaten, W5's own verdict against M3a decides |
| `stored` | eligible in fresh output. REPAIR too, said to be a repair | M3a keeps its finder. HELD: the figures go to Louis |
| `guard` | `stored` counts | the finder is not adopted for fresh output as it is |

- **Eligible, not adopted.** The recommendation goes to Louis with the figures. `stored` has no
  Wikidata gain, so the policy alone cannot adopt it.
- **Memory** (cloud VM, W6 over M3a, streaming): 0.84 to 1.07 on Wikidata, 0.84 to 0.92 on `heldout-docs`,
  1.23 to 1.68 on `binary` (12 to 21 MB) and 1.56 to 1.71 on `inter-96` (73 to 129 MB). Fresh, 0.94 to 1.04.
  So a `stream` PASS will come with memory to weigh.
- **What is expected.** The guard is in doubt: in fresh output the finder adds 1.8% to the instructions
  on `wd-64`, 3.9% on `heldout-docs`, 4.2% on `binary` and 0.6% on `source`. Streaming on `wd-64` at 4 threads was level with M3a on
  the VM.
- **Why cheaper evidence won't do:** W6 has instruction counts and timings from cloud VMs with 4 CPUs.
  Its mechanisms are about wakeups among 10 and 20 threads and a 256 KiB cache.
- A valid LOSS or STOP is final. An INVALID decision is never re-run unchanged.

## With W5's qualification

W5's registration (#32) decides W5's routes. No cell is in both: W5's streaming decoder meets M3a there
and is a control here. The two are separate jobs, neither rule uses the other's result, and the runner
takes one job at a time. If W6 passes `stream`, W5's `high` route has been beaten in its own cells.

## The source it measures

- Cut from W6: its configuration switches, the persistent pool, the adaptive chunks, the affinity, the
  fresh schedules and the older finder. The finder, the copies and the tables are W6's files unchanged.
- Against W6's own program, both built with Rust 1.99.1 and the same flags, on stored-6, mixed-6,
  heldout-docs and wd-64 at 4 and 10 threads in both modes: the same chunks, false starts and broadcasts,
  and instructions within 1.5% (within 0.1% on wd-64).
- All eight corpora decode to their pinned SHA-256 at 4, 10 and 20 threads, in both modes and both layouts.
- `tests/parity.rs` compares it with an independent decoder (miniz_oxide, with the CRC-32 and ISIZE
  checked) at 1, 2, 3, 4, 10 and 20 threads: whole files, cut files, wrong CRC and ISIZE, damaged blocks, bytes
  after the end, random damage, and sinks that fail. CI runs it in both layouts, and with overflow checks.
- **The text of an error can differ.** Of 5,900 comparisons on damaged files, about 0.6% name another
  fault than M3a or W5 does. All are refused.

## Budget

*To be set from #30's samples by `bench/physical_w6/w6_budget.py`, before the freeze.*
