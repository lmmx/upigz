# Pay-once qualification review

**HOLD for hardware. The full synthetic rehearsal passed. Both short VM runs stopped before timing.**

I reviewed `research/pay-once-qualification-ready` at
`87acb042b1d733200aaa8ac80b6d76a8c465cc19` in an isolated checkout against the
[frozen protocol](../../../research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md)
and [handoff](../../../research/fresh_output_pay_once/HANDOFF_QUALIFICATION.md).
The original revision had gaps that could admit invalid records. The corrected adapter
is `b3c28c84383808dff8ff27ab3dfa4cb1188d6767`. The [readiness receipt](readiness.json)
identifies the exact trees, files, corpora, decoder arguments, build hashes, telemetry and reports.
The [132 preflight records](exactness.jsonl) include incidental process timings from a shared VM.
Only the synthetic generator supplied the samples for the full scorer test.

## Blocking observation on the source cell

The original `just bench-i9-pay-once 1` invocation stopped at `cand-D` on
`source`, four threads, 64 KiB. The corrected adapter's direct `run --dry`
stopped at `same-J` on the same cell. Both reported one retained chunk,
`INVALID (MACHINERY)`, zero timed samples and no completion marker.
Neither run reached the scorer. The full-grid exactness checks and synthetic
scorer runs are separate exercises. The archived full rehearsal passed all
132 checks, and a fresh replay produced byte-identical JSON and Markdown.

In a separate [80-process diagnostic](source-probe.jsonl), each build pair
ran 20 checks per layout, alternating candidate and same. All 80 matched
length, SHA-256 and output hash with zero spills. **15 of 80 failed routing.**
The original pair had seven D and three J failures. The review pair had one D
and four J failures. These counts describe this VM only.

Every diagnostic reported `single_scope_pay_once`, one member and 65,536
effective chunk bytes. The 387,871-byte input exceeds twice that chunk size.
The [small-input fallback](../../../research/fresh_output_pay_once/src/pay_once.rs#L1271)
would report `direct_1t_calloc`. The observed path is consistent with
[the front worker reaching BFINAL before a handoff](../../../research/fresh_output_pay_once/src/pay_once.rs#L1819).
The single-chunk floor exception therefore does not justify accepting these records.
Keep the two-chunk minimum. Resolve the routing risk before any dispatch decision.
Changing the candidate or the rule would require a separately reviewed registration.

## Findings at the reviewed commit

| Risk | Reproduction and effect | Resolution in the adapter |
|---|---|---|
| High | The first cell accepted `w5_direct_1t:1:1024` in place of W3 or a 256 KiB candidate chunk. An altered plan could reach scoring with named decisions. The direct Python run command also lacked the recipe's draft check. | Bind validation to the exact reviewed plan or its deterministic three-cell projection. Enforce draft mode in the CLI and runner. |
| High | A single-member preflight with `members=2` passed. The shared exactness check compared hashes without checking recorded length or child status. | Check termination, output length, both hashes, candidate member count, path, chunk count and zero spills. Keep W3 and W5 control paths separate. |
| High | A 24,048-row fixture with neither clocks nor minor faults returned three passes. Removing a completion marker after success could leave a caller relying on a successful process exit. The shared grid checked effort per panel. | Check both process clocks on the full grid, process fields, batch order, pinned files, executable copies, machine settings, whole-run effort, wait and completion. Replace stale reports and propagate invalidity through the CLI and recipe. |
| High | A 7% secondary slowdown could qualify for the higher limit when ordinary W3 comparisons gained 20% but the same-thread quarter-chunk comparison gained only 4%. | Evaluate the secondary exception against every same-thread Wikidata comparison as required by §5. Retain W5's per-control decision and zero-gain STOP convention. |
| Reporting | W5's output omitted minor-fault ratios, per-byte drop cost and the 1.05 memory flags. The original adapter's starred subscript required Python 3.11. | Report the diagnostics separately and include both clock distributions. The revised sources parse with the project's Python 3.10 grammar. Execution used Python 3.12. |

## What the checks established

* The nine frozen SHA-256 entries match. Both forecast files match CP3 `7f1ede6`.
  The entire pay-once subtree matches the reviewed revision, including both candidate
  sources and the adversarial tests. W3, repaired W5, retained W6, shared harnesses,
  toolchain, Cargo settings and production source match `15649f7f`. The queue matches
  CP9 `0c109680`. Its pre-existing W3 row differs from W6's snapshot.
* Verified both lengths and SHA-256 digests for all eight corpus files. A separate
  implementation of the four-lane output hash over GNU gzip output reproduced all
  eight 64-bit pins. The ordered 22 cells carry 14 high-thread, three two-thread and
  five multi-member comparisons. Candidate and same use the candidate descriptor.
  Each control uses its own decoder, thread count and chunk size. The generic
  `chunk_kib=0` field is unused by this child. W3 receives the explicit chunk size,
  W5 split uses two workers and W5 direct uses one on the 128-member input.
* Release parity passed 16/16, including FAULT-1/2/3. Physical tests passed 58/58,
  W5 29/29, original adapter 15/15 and corrected adapter 21/21. The negative checks
  include corrupted input files, invalid child arguments, draft and override refusals,
  an expired budget before sampling, wrong lengths and hashes, spills, altered grid,
  missing telemetry, changed builds or machine, stopped and incomplete runs.
* The 132 checks covered all six arms per cell. All 88 candidate/same rows had zero
  spills. The 44 control rows split into 38 W3, four W5 split and two W5 direct.
  The two distinct W3 comparisons at 10 and 20 threads on wd-64 use 1024 and 256 KiB.
  At two threads wd-64 has separate W3 and W5 controls.
* The full synthetic schedule used 167 batches, 4,008 balanced rounds and 24,048
  process records. The scorer returned 44 metric cells and passed all 88 A/A intervals.
  The injected two-thread release cost produced API PASS and drop-inclusive LOSS.
  High-thread and multi-member both passed both time metrics. All five injected 1.06
  peak-memory ratios were flagged. No performance conclusion follows from this fixture.
* Full-grid bias and outside load invalidated every decision. Injected CLOCK,
  DECODER and PRECISION failures each invalidated only the multi-member decision.
  The initial synthetic fixture's abbreviated THP value was rejected. The fixture
  now records the complete setting. The final end-to-end run retained the strict setting check.

## Interpretation and release constraints

The locked builds used Rust 1.99.1, x86-64-v3, fat LTO, one codegen unit and line
tables. Only J received the two registered alignment flags. For the archived checks,
D had 2,041 crossings or boundary endings and J had 10, each among 15,496 branches.
J/D was 0.490%, inside the shared runner's 5% ceiling. **The protocol's literal zero
target was missed.** The handoff expressly uses the runner threshold. Keep this
difference visible at approval. Absolute binary hashes and D counts varied across
build locations. The receipt pins the pair actually used for the archived decodes.

A high-thread STOP can still include losses against the 256 KiB control when that
group has zero gains. Inspect its `against` entry for both metrics. The shared W5
classifier can relabel CLOCK as DECODER when the candidate's slow-process fraction
exceeds twice the control's. Both invalidate the affected decision.

The draft machinery digest is `1da60541bd3641cda3850630cbb3f666d191f6487fb930f99e0567294a0da8ff`.
The registration stays **draft**. No queue edit, tag, dispatch, physical attempt
or production merge occurred. W6 bundle readback and explicit owner approval remain
prerequisites. The review grants no hardware authorization.

## Reproduce the scorer check

From the repository root, choose a new output directory and run

```sh
python3 -I research/fresh_output_pay_once/qualification/freeze_manifest.py --verify
bash bench/i9-pay-once-digest.sh
python3 -I bench/physical_pay_once/test_pay_once.py
python3 -I bench/physical_pay_once/rehearse.py \
  --replay docs/reviews/pay-once-87acb042 --out target/pay-once-replay
```

The replay reuses archived exactness records. The [adapter instructions](../../../bench/physical_pay_once/README.md)
describe fresh checks with two locally built children and all eight corpora.
