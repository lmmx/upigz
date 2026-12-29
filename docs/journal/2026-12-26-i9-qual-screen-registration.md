# The i9 qualification screen: M3a against the repaired M0 (registration, 2026-12-26)

Registered before any i9 run of this candidate. This is Phase 1 of
[`research/QUALIFICATION-PLAN.md`](../../research/QUALIFICATION-PLAN.md), whose rules it applies
unchanged. The rule below does not move once data exists (RULES C2).

- **Candidate:** `ce34024c93dd55e741837eebf7268f596785c3df`, independently reviewed at
  `ab5c701e1296ea447db6efc0212c2a7a3efa6791` (PASS, no blockers).
- **Recipe:** `bench-i9-qual-screen` (`.just/i9-qual.just`), run unattended by the shared
  workstation runner from `bench/workstation-queue.txt` and a `ready/bench-i9-qual-screen` tag.
  It refuses to run if any source or harness file differs from the candidate, or if the recipe,
  `bench/i9_qual_verdict.py`, `bench/qual_corpus.py` or this page differs from the digest in
  `bench/i9-qual.frozen`. One source file differs, in layout only: `src/main.rs` is the
  candidate's after `cargo fmt` (one `enum` variant split over lines, for the formatting check).
  The harness does not compile it, and the recipe checks its digest.
- **Slot:** 30 minutes, the whole budget.
- **Attempts:** one, spent once `run_screen.sh` starts. An INVALID result is recorded as it is; it is not
  re-run to pass. A refusal before that (a missing file, a failed download or build) has timed
  nothing and does not spend it. A queued run marks its commit as run even when it refuses, so
  another try then needs a new commit.

## The decision it settles

Whether `m3a_lin_composed` earns the full adoption run (Phase 2 of the plan). The screen adopts
nothing and changes no default, whatever it shows.

| outcome | what follows |
|---|---|
| valid, and Track B passes | Phase 2 is registered on its own, with its own time justification |
| valid, and Track B does not pass | no adoption run; the counters say where the time went |
| INVALID | nothing is concluded about speed; the cause is found before anything else is proposed |

## What runs

`research/qualification/run_screen.sh`, unchanged, with the plan's settings:

- **Corpora and chunks:** `wd-256` and `wd-64` (1024 KiB), `binary` (256 KiB), `source` (64 KiB),
  at the plan's compressed and raw SHA-256 digests.
- **Threads:** 1, 4, 10 and 20. **Rounds:** 12, shuffled; round 0 is dropped, 11 are timed.
- **Arms:** `m3a_lin_composed` with its two A/A copies, `m1_lin_composed`,
  `m0_branchless_composed` (the control) and `m0_master`.
- **Track B, streaming:** bounded memory, `call_ms`.
- **Track A, fresh output:** `call_ms` and `drop_inc_ms`, each judged alone, under `calloc_4k`,
  `madv_hugepage`, and `map_hugetlb` if the machine has huge pages reserved. If it has none, that
  mode is recorded as skipped; the recipe reserves nothing.
- **Before timing:** the 545 adversarial checks, and output checked by SHA-256 on every
  corpus: the four distinct arms at 2 threads, both tracks. Each timed decode then checks its
  length.

The two tracks have separate files, summaries and verdicts. Nothing averages them.

## The rule

1. **Validity.** Every A/A pair's 95% interval, in every cell of both tracks, lies inside
   [0.95, 1.05]; every timed decode succeeds at the right
   length; no cell is missing. Otherwise the run is INVALID.
2. **Each track's verdict** is `analyze_qual.py`'s, candidate over control, by the plan's section 5
   (the two Wikidata slices are primary, `source` and `binary` secondary).
3. **Track B passes** if all of these hold (`bench/i9_qual_verdict.py`):
   - its verdict is `VALID_PASS`;
   - at least one Wikidata cell at 4, 10 or 20 threads is a gain beyond noise (the plan's stop
     rule);
   - every secondary loss between 5% and 10% is at most half the smaller of the two Wikidata
     slices' gains at that thread count. The plan has this rule, but the analyzer only labels such
     cells.
4. **Track A** is reported by page backing. `madv_hugepage` is unsuitable as a default if a cell's
   slowest timed round is over 1.5 times its fastest.
5. **Memory** is not judged. The arms share one process, whose peak only rises, so the figures
   can't be compared between them. The plan's memory rule is left to Phase 2.
6. **Budget.** 1800 s for everything together. At the limit the run stops: INVALID if the screen
   had started, a refusal if it had not.

## What was corrected for this machine

The reviewed plan's commands could not run on the i9 as written. The harness itself is untouched.

- **Paths.** The plan has placeholders, and the files were made under `/home/antigravity`. All
  inputs and results are now under the checkout's `target/i9-qual/`.
- **The corpora.** The plan never says where they come from. `bench/qual_corpus.py` fetches
  `wd-256`, `source` and `binary` from the `bench-data` branch, where the CI benchmark keeps its
  corpus, and caches them. It checks every file's size and SHA-256, compressed and decoded,
  against the plan's pins on every run. `wd-64` is `wd-256`'s first 64 MiB cut at the last
  newline, `gzip -6 -n`; if the branch lost `wd-256`, `bench/ci_corpus.py` would rebuild it. Both
  were rebuilt that way with gzip 1.12 and gave the pinned digests. `source` and `binary` can't be
  rebuilt, so the recipe refuses if the branch lacks them.
- **Compiler flags.** The i9's last attempt was compiled without the repository's
  `target-cpu=x86-64-v3` (its bundle shows `-march=x86-64`), most likely because of a cargo
  configuration in the home directory. The recipe sets the flag where nothing overrides it, and
  refuses if the compiler line lacks it.
- **The root build.** The plan builds the root `upigz` too, but the screen never runs it: its
  control arms are in the harness. That build needs `cmake`, so it is left out.
- **The large corpora.** The plan's commands also fetch the 1.34 GB and 10.77 GB corpora. The
  screen does not read them, so they are left to Phase 2.
- **Tools.** The harness's preflight asks for `rapidgzip`, `igzip` and `libdeflate-gunzip`, which
  the screen never runs. The recipe uses the harness's own `SKIP_TOOLS` switch, and checks `perf`
  itself. The plan's separate table of command-line decoders is not part of this run.
- **The budget is stricter.** The reviewed 1800 s began at the harness's first step. Here it begins
  at the recipe's, so builds and corpora count.

## A known risk

The gate needs every A/A interval to hold: 80 of them, or 112 with huge pages. `source` decodes in
a few milliseconds, where scheduling noise is large against 5%. One noisy cell there makes the
whole run INVALID. The gate stays as registered; this is written down so that such a result is
read as noise in the measurement, and not as evidence about the decoder.
