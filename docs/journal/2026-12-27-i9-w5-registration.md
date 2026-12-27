# W5's surviving routes on the i9 (registration, 2026-12-27)

**DRAFT. Not frozen, and nothing is queued.** The precision budget waits for the variability that
`bench-i9-physical` (#30) measures. The recipe refuses to run for evidence until
`bench/i9-w5.frozen` says `status frozen`.

- **Candidate:** `w5_candidate`, W5's own dispatcher, from the closure head
  `9252e8d9aafaa0d454b8b4419cf27d3d94afbac5` (`research/w5_candidate`, unchanged; its code is that of
  `cc8d264347bedfdbda8453a08cd823c16d9fecdf`, and the later commit changes scripts, reports and data).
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
| `high` | in chunks | streaming | the same four, at 4, 10 and 20 threads | M3a; and M1 at wd-64 on 10 and 20 threads and wd-256 on 20, where the overnight run had M1 level or ahead |
| `bypass` | on one thread, for an input of under two chunks | fresh, streaming | source, at 10 and 20 threads | M3a in the 64 KiB chunks it was qualified with |

**Fresh output at three threads or more is not a W5 route.** W5's closure kept W3's M3a there, because
its own version still wrote more cache lines to memory. W5's dispatcher calls the same function as W3
does, after one more header check: on `source` the two execute 72,600,579 and 72,600,603
instructions. There is nothing to measure, and whatever #30 decides for M3a's fresh output stands.
The exception is `bypass`: W5's dispatcher sends a small input to one thread in fresh output too,
which its closure doesn't list as a change. So it is tested in both modes.

## What was chosen, and why

- **Chunks.** W5 and its control get the same chunk, the one W3 was qualified with: 1 MiB, and 256 KiB
  for `binary`. `bypass` compares W5's default (1 MiB) with W3's best for `source` (64 KiB).
- **No 64 KiB `source` cell for `high`.** With that chunk W5's dispatcher would decode `source`
  in parallel. On the cloud VM that took 2.5 times as long as W5's own `direct`, so nobody should
  ship it.
- **`source` at 4 threads is left out.** M3a is slower there than at 10 in the overnight run, and it is
  the cell whose clock fell.
- **`heldout-docs`** is the one corpus here that W5 was not tuned on. It holds nested gzip files, which
  can make a split fail.
- **One page backing.** W5 allocates its own output, so `madv_hugepage` can't be asked for.
- **The streaming control at one thread is not like for like in memory:** `w3_fast_bce_direct` reuses a
  buffer the size of the output, where W5 uses a 192 KiB ring. No W3 decoder has such a ring. The
  writes it saves are part of W5's gain, and peak memory is reported.
- **Not covered:** the `Barrier` and `decoupled` ablations, which explain a mechanism and decide no
  adoption; igzip, libdeflate and rapidgzip, which are the race's question; pinned threads; W5's
  default chunk for `binary`.

## The rule

1. **Validity of the run:** #30's machinery and environment conditions, unchanged. Also, before any
   timing, W5's dispatcher takes the registered path in every cell, and really splits in the `split`
   cells.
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
   - Against M1, whose cells are few and picked because it is strong: any cell slower beyond noise is a
     LOSS, and anything else a PASS.
   - `bypass` has no Wikidata cell: PASS if every cell is faster, LOSS if any is slower beyond noise,
     else STOP.
4. **A decision passes only against every one of its controls,** and in fresh output only on both
   metrics: the call alone, and with the output's release.
5. **A failed A/A cell is classed** as in #30, with the condition its third review asked for: it is
   CLOCK only if W5's share of slow processes is at most twice the control's. Otherwise it is DECODER.
6. **Reported, never judged here:** variability, peak memory over 1.10 times the control's (weighed
   under §2 before any adoption), layout effects, clock, temperature.

## The decisions it settles (PERFORMANCE-POLICY §4a)

| decision | PASS | LOSS or STOP | INVALID |
|---|---|---|---|
| `direct`, each mode | W5's `direct` replaces W3's in the adoption candidate | W3's stays | nothing is concluded |
| `split`, each mode | two threads split | two threads use the faster of its two controls | nothing is concluded |
| `high` | W5's streaming replaces M3a at three threads or more | M3a stays; if only M1 won, M1's cells are looked at next | nothing is concluded |
| `bypass`, each mode | small inputs decode on one thread | the dispatcher loses the bypass | nothing is concluded |

- **Why each condition:** each control is the decoder that would otherwise run in that cell. The thread
  counts are #30's, and 2, where W5 has a route of its own.
- **Why cheaper evidence won't do:** W5 has only instruction counts and timings from cloud VMs. On this
  VM `high` was 7% slower than M3a on wd-256 at 4 threads (medians of 5 rounds), though the closure
  counts 16% fewer instructions for it on 16 MiB of the same data.
- A valid LOSS or STOP is final. An INVALID decision is never re-run unchanged.

## The source it measures

- `research/w5_candidate` is the closure head's tree, `4a3db0d41ede6dd1a1260af134e1beaee1aff94e`. The
  recipe checks it.
- W5 depends on W3's crate. Between `ca4c8a7` and `ce34024` that crate gained variants that decode into
  a caller's slice, a bounded reader and tests, and lost one unused function. The fresh decoders moved
  into shared inner functions.
- The closure's program was built on both versions with the same flags, and every function's code
  compared, addresses aside. 501 are identical. The rest are W3's three fresh decoders with their
  threads, an unused streaming variant, the older chunk finder, a test shim, and one of W5's own:
  `run_fresh`, which calls W3's fresh decoders and has the same number of instructions as before.
- Instructions executed on `source`, both versions, eight arm and mode pairs at 1 and 4 threads: within
  0.02%.
