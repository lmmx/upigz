# W5's surviving routes on the i9 (registration, 2026-12-27)

**Frozen before any i9 data on the routes it decides.** Its precision budget comes from the variability that
`bench-i9-physical` (#30) measured. It runs only once Louis releases it: no ready tag is set.

**Narrowed once, after i9 data on a fourth route.** The version cleared at
`b69c0349794a1f92cb62eada42f35318da48a361` also had `high`, W5's streaming at three threads or more. W6's
run then had that decoder as a control, and M3a beside it: W5 took longer in all 12 Wikidata pairs, by 1 to
17% in 1 MiB chunks and 5 to 30% in 256 KiB (`2026-12-27-i9-w6-result.md`). So `high` is dropped, without a
verdict, and M3a keeps streaming there. That comparison is across cells of one run and was not a registered
decision. It showed nothing on ordinary files for the three routes left. Their cells, controls and rule are
unchanged, and only their rounds were worked out again.

- **Candidate:** `w5_candidate`, W5's own dispatcher, from the closure head
  `9252e8d9aafaa0d454b8b4419cf27d3d94afbac5` with two
  distance checks fixed (`research/w5_candidate` at `2b0bdc7b2e43e4147c214d21737a9ddf136406eb`; what changed
  is below). The closure head's code is that of `cc8d264347bedfdbda8453a08cd823c16d9fecdf`: the later commit
  changes scripts, reports and data.
- **W3:** `research/integration_candidate` at `ce34024c93dd55e741837eebf7268f596785c3df`, the qualified
  one. The closure was built on `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`; what differs is below.
- **Recipe:** `just bench-i9-w5`, run unattended by the shared workstation runner.
- **Attempts:** one, spent once the first batch starts.

## The question

On the i9-10900K, with threads left to the scheduler, is each route W5 kept faster than the
strongest decoder we have for the same cells? A route in one mode is one **decision**, with its own
verdict.

| route | W5 decodes | modes | cells | control, and why it is the strongest |
|---|---|---|---|---|
| `direct` | on one thread | fresh, streaming | all five corpora, 1 thread | `w3_fast_bce_direct`: W3's direct decoder. On a cloud VM it is 1.5 times as fast as M3a at one thread |
| `split` | in two halves | fresh, streaming | wd-256, wd-64, binary, heldout-docs, 2 threads | M3a on two threads; and W5's own `direct` on one, since a second thread must pay for itself |
| `bypass` | on one thread, for an input of under two chunks | fresh, streaming | source, at 10 and 20 threads | M3a in the 64 KiB chunks it was qualified with, and in 16 KiB |

**Fresh output at three threads or more is not a W5 route.** W5's closure kept W3's M3a there, because
its own version still wrote more cache lines to memory. W5's dispatcher calls the same function as W3
does, after one more header check: on `source` the two execute 72,600,579 and 72,600,603
instructions. There is nothing to measure. #30 has since
passed M3a's fresh output against M0 on the i9, in both page backings, and that stands.
The exception is `bypass`: W5's dispatcher sends a small input to one thread in fresh output too,
which its closure's report shows in a table and its handoff leaves out. So it is tested in both modes.

## What was chosen, and why

- **Chunks.** In `split`, W5 and M3a get the same chunk, the one W3 was qualified with: 1 MiB, and 256 KiB for
  `binary`. `heldout-docs` wasn't in that qualification and gets the 1 MiB default. `bypass` compares W5's
  default (1 MiB) with W3 in 64 KiB.
- **M3a's faster chunk for `source` is a control of its own.** In the overnight run 16 KiB was 18 to 28% faster
  than 64 at 10 and 20 threads. Each is judged apart, so a gain on one can't stand in for the other.
- **`split` keeps the qualified chunks.** The overnight run has no smaller chunks at two threads. On a 4-CPU
  VM, 256 KiB took M3a from 6% less time to 6% more on the two Wikidata files. `binary` in 64 KiB was slower
  for M3a at 10 and 20 threads.
- **`source` at 4 threads is left out.** M3a is slower there than at 10 in the overnight run, and it is
  the cell whose clock fell.
- **`heldout-docs`** is the one corpus here that W5 was not tuned on. It holds nested gzip files, which
  can make a split fail.
- **One page backing.** W5 allocates its own output, so `madv_hugepage` can't be asked for.
- **The streaming control at one thread is not like for like in memory:** `w3_fast_bce_direct` reuses a
  buffer the size of the output, where W5 uses a 192 KiB ring. No W3 decoder has such a ring. The
  writes it saves are part of W5's gain, and peak memory is reported.
- **`bypass` is decided for the size measured, not for W5's threshold.** W5 decodes anything under 2 MiB
  compressed on one thread, and `source` is 388 KB. Near the threshold the review found the bypass
  slower on a cloud VM: 1.94 MB of Wikidata at 4 threads took 15.3 ms fresh against M3a's 9.9 in
  256 KiB chunks, and 10.6 against 7.3 streaming. No i9 time is spent on confirming that.
- **At one thread, W3's direct decoder is the strongest safe one on Wikidata.** Master's own is level with
  it there, and 4 to 6% faster on `binary` (cloud VM).
- **Not covered:** `high` (above); small inputs at 2 threads; the `Barrier` and
  `decoupled` ablations, which explain a mechanism and decide no adoption; igzip, libdeflate and rapidgzip,
  which are the race's question; pinned threads; W5's default chunk for `binary`.

## The rule

1. **Validity of the run:** #30's machinery and environment conditions, unchanged. Also, before any
   timing, W5's dispatcher takes the registered path in every cell, and really splits in the
   `split` cells.
2. **The A/A gate is #30's in every cell:** in each layout, the 95% interval of `cand` over `same` lies
   inside [0.95, 1.05]. **It is judged for each decision.** One miss makes that decision INVALID and
   leaves the others standing, because no route's verdict uses another's cells. A miss of the
   class BIAS makes the whole run INVALID, since then the measurement itself is wrong.
3. **Against each control, a decision reads** by #30's rule and PERFORMANCE-POLICY §2:
   - a **gain** is a Wikidata cell with the ratio below 1 in both layouts and the pooled interval below
     1. With none, **STOP**;
   - any Wikidata cell slower beyond noise, pooled or in the ordinary layout, is a **LOSS**;
   - `source`, `binary` and `heldout-docs`: up to 5% slower is accepted and listed; up to 10% if every
     Wikidata cell at that thread count gains at least twice as much; more is a **LOSS**;
   - otherwise **PASS**.
   - `bypass` has no Wikidata cell: PASS if every cell is faster, LOSS if any is slower beyond noise,
     else STOP.
4. **A decision passes only against every one of its controls,** and in fresh output only on both
   metrics: the call alone, and with the output's release.
5. **A failed A/A cell is classed** as in #30, with the condition its third review asked for: it is
   CLOCK only if W5's share of slow processes is at most twice the control's. Otherwise it is DECODER.
6. **A PASS of `split` or `bypass` is HELD unless `direct` passed in the same mode.** Both rest on W5's
   one-thread decoder. If that isn't shown faster than W3's, neither has met the strongest one.
7. **Reported, never judged here:** variability, layout effects, clock, temperature, and peak memory. A
   PASS whose memory is over 1.10 times the control's in any cell is printed with that figure.

**What a PASS can be by luck.** One gaining Wikidata cell is enough, as in the policy. With no true
difference, simulated runs still read PASS 4 to 5% of the time for streaming `direct`. A PASS on one
cell at a small gain is to be read with that in mind.

## The precision budget

#30 ran on the same i9 by the same method (`269128ff8ae104b124a3a3f95a8ef0bd325a778e`,
`i9-physical/20261227T055836Z`): VALID, with all 160 A/A intervals inside ±5%, the widest at 2.4%.
`bench/physical_w5/budget.py` plans from its samples:

- **Each cell takes M3a's spread** from one process to the next in the nearest cells of #30: 0.6 to 2.2%
  streaming, 1.1 to 2.8% fresh, and 6.1% for `source` at 10 and 20 threads. M0's is left out, because M0 is
  in no cell here and only W5's own two arms decide the gate. (M0 had one unsteady cell, `binary` at 4
  threads.)
- **Stretched by 1.8,** because W5 has never run there. On a 4-CPU VM, with 30 processes of each, W5's
  spread was up to 1.6 times W3's in the same cell, and up to 1.8 when the reviewer repeated it, at two
  threads. With so few processes that is a rough figure, and the samples weren't kept.
- **At least 5% fresh and 3% streaming,** and at least 96 rounds a cell, which is #30's own least.
- **Then enough rounds** that all 102 A/A intervals pass with a 98% chance, if the spreads are as planned.
  `heldout-docs` has no cell in #30 and is planned as `binary`.

That gives **34 cells, 4,224 rounds and 25,344 timed processes: about 3.0 hours**, in a budget of 8. The
same estimate gave #30 5.2 hours, and it took 4.6 with its builds. Most cells could spread by more than
planned: in simulation every cell passes in 94% of runs at 1.15 times the planned spread, 76% at 1.25 and
10% at 1.5. #30 had no measurable extra variance between batches when streaming, and 0.4% in fresh output.
If each batch did shift W5's two copies by 1%, 97% of runs would pass; by 2%, 36%. A miss costs only its own
decision.

**Variability is a result here, not only a nuisance.** M3a's slowest processes were far from its median in 9 of
#30's 48 cells. None is a cell of this grid. The report gives W5's tail beside its control's in each cell. It changes no verdict.

**#30 doesn't change the controls.** It measured M3a against M0 alone, in the qualified chunks. M3a in 16
KiB was last measured in the overnight run, where all the decoders shared long-lived processes.

## The decisions it settles (PERFORMANCE-POLICY §4a)

| decision | PASS | LOSS or STOP | INVALID |
|---|---|---|---|
| `direct`, each mode | W5's `direct` replaces W3's in the adoption candidate | W3's stays | nothing is concluded |
| `split`, each mode | two threads split, once any memory growth is accepted (below) | two threads use the faster of its two controls | nothing is concluded |
| `bypass`, each mode | inputs of up to 387,871 compressed bytes decode on one thread. Above that M3a stays: W5's 2 MiB threshold is not adopted | the dispatcher loses the bypass | nothing is concluded |

- **HELD:** nothing is adopted. Whether the ratios still favour the route against W3's own one-thread
  decoder is worked out from this run's figures and brought to Louis.
- **Memory.** Where `split` uses over 10% more than M3a on more than one corpus, PERFORMANCE-POLICY §2(4)
  can't accept it by rule, so a PASS only makes the route eligible. The Coordinator may accept the memory if in
  every cell the growth is at most 64 MB, and on Wikidata its percentage is at most twice the gain. Otherwise
  the trade is Louis's to make.
- **What is expected:** fresh `split` may well fail. The closure's own cloud timings have it at 1.120 [0.980,
  1.281] of M3a on wd-64 and 1.028 [0.957, 1.104] on wd-256, which its report doesn't mention.
- **Why each condition:** each control is the decoder that would otherwise run in that cell. The thread
  counts are #30's, and 2, where W5 has a route of its own.
- **Why cheaper evidence won't do:** on ordinary files these routes have only instruction counts and timings
  from cloud VMs, which have misled before: the closure counts 16% fewer instructions than M3a's for `high`,
  which the i9 then found slower.
- A valid LOSS or STOP is final. An INVALID decision is never re-run unchanged.

## The source it measures

- `research/w5_candidate` is the tree `2489e911ca014cb21ed9cf23f42ccc74ce19f220`, which the recipe checks.
  It is the closure head's (`4a3db0d41ede6dd1a1260af134e1beaee1aff94e`) but for `src/lowthread/direct_1t.rs`
  and a new test in `src/lib.rs`.
- **Why it is no longer the closure byte for byte.** The closure accepted some invalid files: those with a
  match that reaches before the start of its member, and a CRC-32 that fits the wrong output. The two-thread
  streaming decoder read zeros there, or a reused scratch's last output. The one-thread fresh decoder read
  the member before. Small inputs use that one at any thread count, and fresh output on two threads streams
  its later members, so fresh output was affected at 1, 2 and 4 threads. zlib and every W3 decoder refuse
  all of these. The W6 thread found the first; both were fixed before any i9 data. The new test takes both,
  and their valid neighbours at the limit, through every W5 route and the three W3 decoders used as
  controls, at 1, 2 and 4 threads, and in 512 KiB pieces so that history is handed on. It fails without the
  fix.
- **An independent review cleared the fix** at `84c12129414d4fae661e5b2c6069e5f3b41fb2c6`: 14,760 decodes of
  2,460 files agreed with zlib. It asked for the pieces and for M1 in the test, and only the test has
  changed since.
- The fix doesn't change the work: on binary, heldout-docs, wd-64 and source, in both modes at 1 and 2
  threads, the instructions executed are within 0.04% of the closure's. At two threads that holds for pairs
  of runs that split the input at the same place, which valgrind's scheduling can move. `source` at 2
  threads takes the one-thread route.
- W5 depends on W3's crate. Between `ca4c8a7` and `ce34024` that crate gained variants that decode into
  a caller's slice, a bounded reader and tests, and lost one unused function. The fresh decoders moved
  into shared inner functions.
- Before that fix, the closure's program was built on both versions with the same flags, and every
  function's code compared, addresses aside. 501 are identical. The rest are W3's three fresh decoders with
  their threads, an unused streaming variant, the older chunk finder, a test shim, and one of W5's own:
  `run_fresh`, which calls W3's fresh decoders and has the same number of instructions as before.
- Instructions executed on `source`, both versions of W3's crate, eight arm and mode pairs at 1 and 4
  threads: within 0.02%.

**Must be mended before adoption, whatever the timing:** at two threads or more W5 is extremely slow on files
of many small members, as M3a is (`2026-12-27-i9-physical-result.md`). 1,027 BGZF members of wd-64 took 57 to
84 s on a 4-CPU VM, against 0.2 s on one thread. Every timed file here is one member.

**Found by the integration's review** (`8e2a66b`; the source was cleared), to be dealt with before any
adoption. None affects this measurement:
- W3's direct decoder panics on some truncated input (`fast_bce.rs:993`), where the others return an error.
- A sink that panics leaves W5 waiting for ever at two threads or more, as it does M3a.
- M3a's streaming waits for ever if one scratch is used again with fewer threads (found by the fix's
  review). W5's doesn't, and every process here uses one thread count.
- The closure's `HANDOFF.md` gives a corpus command that fails (`fetch --out DIR` should be `fetch DIR`) and
  omits `fetch-w3`. Its screen proposal has old figures for the fresh cache writes: the data say +3.92%,
  +5.29% and +28.56%. Its files are kept as they were closed.
