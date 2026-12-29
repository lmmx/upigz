# M3a fresh output on the i9, 29 December 2026

**Frozen before its data, for one attempt.** This is a single new
qualification of the selected research decoder. It was reviewed as a held
proposal at `2e34f3b698b51b689b2b57a8cd5640e6f633b26a`. On 29 December 2026
Louis asked the team to "review and complete the held R6 fresh-only
qualification under its frozen gates", and gave this as "my authorization to
advance the release and the necessary reviewed qualification, not to repeat
any spent attempt". The 3% repair margin is one of those gates, so this
reads his message as granting both this attempt and that margin, for this
registration only. Nothing else in the release may use the margin.

Releasing the hold changed the status, this text, its README and one recipe
comment. The question, sources, plan, panels, margins, scorer, runner,
budget and exclusions are byte for byte those reviewed at `2e34f3b`.
Dispatch still needs the C6 review of the exact release head and green
checks on it. No i9 data on this comparison exists yet.

## Question and prior evidence

Does the selected decoder with all repairs enabled meet the original
same-chunk fresh-output guard against the qualified composed M3a? The
answer concerns the combined cost of the repairs and new work. It cannot
establish a gain by any individual mechanism or decide production adoption.

[The valid #34 readback](https://github.com/lmmx/upigz/blob/edeb065b813196abce296573a4f944edbf3b7e1b/docs/journal/2026-12-28-i9-m3a-repaired-result.md)
stands. Its fresh LOSS included +9.85% and +8.06% on docs at 10T and 20T.
Binary at 20T was +3.81%, within the secondary limit. Both streaming chunk
comparisons and the streaming guard passed. Retain 256 KiB from 10 threads
for streaming one member of at least 6 MiB compressed, otherwise 1 MiB.
Fresh chunks stay fixed. No streaming, chunk comparison, cross-run pooling
or replication of #34. No data or arms from the pay-once campaign.
The [separate calibration](https://github.com/lmmx/upigz/blob/f20085fb36548b2eea1a71e66838c68d4dc462b2/docs/journal/2026-12-29-i9-independent-result.md)
released no model. No CPU-time extrapolation is used to predict a result.

## Input pins

[Selected source](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d) and
[local selection record](2026-12-29-m3a-fresh-hillclimb.md).
The unmodified [child](../../bench/physical_m3a/child/src/main.rs) runs
the selected decoder, its identical copy and the qualified decoder in
each layout.

| Object | Git tree or blob |
|---|---|
| `research/m3a_repaired`, `Repairs::default()` | `6eb2fae867d988a789d8b24e1c513c0de40215a6` |
| `research/integration_candidate`, qualified composed R192K | `8214dcd680ab678a146ca40c05cb01e6cdfd2cc3` |
| `.cargo` | `1854a3f087a94d3d653b4b6e5c832e899b262079` |
| `rust-toolchain.toml` | `2531363066597da03db142233145f41d1ce1d143` |

Fresh output screens the same starts in groups of eight bit offsets,
with the original full header and fallback checks. Workers overlap
ordered finder claims with token decoding. A worker may continue one
straddled guess using its existing state up to the next real guess.

The logical-input finish hint can only suspend issuance. Missing needed
work resumes without that hint. Chaining decides which tokens count. Output
is allocated to exact length after chaining. History validity, ordered
checksums, header validation, all member trailers, stored fallback and
the small-member horizon remain mandatory. The reference retains known
correctness faults. It is a cost control only.

The [pin](../../bench/i9-m3a-fresh.frozen) binds the sources, the
[plan](../../bench/physical_fresh/plan.json), recipe, registration, child,
tests, corpus fetchers, bundle script and all runner and scoring inputs.
Plan SHA-256 `24a045b8fa617ed29214e54e62b193480bc19348dc56a5799e8e3f8216a3cf92`.
The plan is generated from the independently checked
[fresh-only draft](2026-12-28-m3a-fresh-registration.md) with a new
question and registration path. Its machine-readable pins include
compressed and decoded SHA-256, output length and timed output hash.

## Single decision

Keep all twelve original fresh guard panels. Entries are measured rounds.
Both arms use the same chunk size. Only Wikidata is primary.

| File | KiB | 4T | 10T | 20T |
|---|---:|---:|---:|---:|
| wd-256 | 1024 | 72 | 144 | 120 |
| wd-64 | 1024 | 72 | 216 | 264 |
| binary | 256 | | 96 | 336 |
| heldout-docs | 1024 | | 72 | 216 |
| source | 64 | | 192 | 192 |

Docs is now a tuning input. Binary tests a separate cost without false
starts. Source is sensitive to startup. The two Wikidata sizes exercise
both queues of many jobs and jobs that barely cover the requested workers.
The local VM cannot reproduce ten cores and SMT. Thread scheduling, search
and code layout can affect every panel even with identical chunk starts.
These are the reasons to keep all fresh guards and to exclude other modes.

- A clean checkout, Rust 1.99.1, fresh locked release builds, x86-64-v3,
  fat LTO and one codegen unit. Ordinary D and branch-aligned J as in #34.
  Require positive crossing count D and J at most D/20 on disassembly
  of the two decoder crates. Require the same linker setting in both
  layouts and all three crates. Allow only the default or #34's recorded
  `-C linker=clang`. Six equal-length arm names. New file copies
  of the two builds per batch. No allocator changes.
- One i9-10900K, all 20 logical CPUs available, unrestricted and stable
  machine regime. Readable clock. All 72 preflights before timing, with
  correct decoder path, SHA-256, length and hash. For candidate and its
  copy require one stretch and at least two retained chunks. Check
  termination, stderr, hash and byte count on every measured call.
- Seed 341228. Interleave panels by the existing scheduler, 24 measured
  rounds per batch in balanced six-round cycles and their reversals.
  Each warm and measured call follows 100 ms of prespin. Discard
  only the prescribed first warm round of six calls per batch. One fresh padded API call per
  process, `calloc_4k`, including exact allocation and verification.
  Hash outside the API, then time output release.
- Count both API and API plus release. Pair candidate and control by round
  in log time, averaging D and J equally in log space for pooled ratios.
  Use the unchanged two-sided 95% Student intervals over six-round cycle
  means, exponentiated. The identical copy is used only for A/A. No
  trimming, cell substitution, outlier removal or post-data extensions.
- The [original rule](../../bench/physical_m3a/m3a.py) judges one guard.
  The [new receipt checks](../../bench/physical_fresh/receipt.py) require
  a complete ordered run and verified identity before scoring.

**INVALID takes precedence.** Any failed machinery, timing, regime, load,
preflight, termination, exactness or completeness check prevents a valid
decision. Mean outside load must be at most one CPU. At most 10% of
batches may exceed two CPUs. All 48 candidate/copy intervals, individually
by metric, file, thread count and layout, must fit wholly in [0.95, 1.05].
A single miss, including BIAS, invalidates the decision.

**LOSS** if either metric has a pooled primary lower endpoint above 1.03
or a secondary point estimate above 1.05 in D or pooled. Otherwise
**PASS** only if every primary pooled upper endpoint in both metrics
is at most 1.03. Otherwise **STOP**. An interval with lower endpoint
equal to 1.03 and upper above it cannot clear that primary. No offsetting
a miss with other wins. Report variability, tail, clock, heat, throttles,
secondary slowdowns and peak memory. Growth above 10% requires explicit
weighing under the performance policy. Process CPU and clock classifications
remain diagnostic, particularly with short-lived workers.

PASS permits further research review only. LOSS or STOP leaves adoption
blocked. INVALID or interruption supplies no qualification. Safety and
correctness are separate prerequisites regardless of performance.

## Budget and receipt

One attempt spent at the start of the first batch, even if it fails.
No retry, extension, rescue comparison or partial conclusion. Keep
all failures and partial files. The local spent marker protects only
that checkout. The owner must enforce the single attempt across checkouts.

The [planning calculation](../../bench/fresh_followup/receipt.py) uses the
largest #34 within-arm log SD per panel across both metrics and layouts,
inflated by 1.25 with a 5% floor and miss allocation 0.02/48. This sizes
the copy checks. It cannot guarantee PASS. The fixed plan has 83 batches,
1,992 measured rounds, 11,952 measured calls, 498 warm calls and 72
preflights. The archived process means, prespin and 2.5 s per batch suggest
32 minutes before setup and waits. An
[independent precision calculation](https://github.com/lmmx/upigz/blob/research/m3a-fresh-local-evidence/initial/independent-method/precision.txt)
under its assumed spreads estimates a roughly 98.6% chance of fitting
all copy intervals, and only about 45% of clearing every primary upper
bound for one metric if real primary costs are 1% and independent.
Correlated metrics and actual variability could change this materially.
The plan stays fixed. No retry is permitted.

Cap preparation through completed report at **3,600 seconds total**,
including at most 900 cumulative seconds waiting for a quiet machine. Exhaustion ends measurement without qualification.
Failure recording, checksums and archival are outside the measurement clock.

Use a new timestamped directory and one bundle with console, build commands,
executables, toolchain, source and attempt IDs, machine, raw preflights,
batches, samples, timing and exit records, score and checksums. Require
independent replay at its exact head against the registered identity.
The dry recipe exercises only binary 20T and docs 10T with two short batches
each on a local machine. It is never evidence, whatever its illustrative
score. See [the procedure](../../bench/physical_fresh/README.md).
