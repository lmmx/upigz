# bench/: the workstation's infrastructure

## Release scaling on the i9

[Registration v2](../docs/journal/2026-12-30-i9-release-0.1.0-v2/registration.md)
defines `bench-i9-release-0-1-0-v2` in [.just/bench.just](../.just/bench.just).
See the [sample budget](../docs/journal/2026-12-30-i9-release-0.1.0-v2/budget.py)
and [independent review](../docs/journal/2026-12-30-i9-release-0.1.0-v2/review.md).
At the registered head, run `sha256sum -c bench/i9-release-0.1.0-v2.frozen`.
Readiness and submission follow [PROTOCOL §9](../docs/team/PROTOCOL.md#9-the-workstation-queue).

- **Question, 30 December 2026** · How does published upigz 0.1.0 scale on wd-256 on the i9-10900K, compared with one thread of libdeflate 1.25?
- **Rule** · One new attempt. Require exact bytes, the entire schedule, stable hardware and all three 95% control intervals inside 0.95–1.05. Retain any failure and report no figures from it.
- **Decision** · A verified receipt fills the 0.1.0 release charts. Compare fresh output and CLI separately. Report bounded streaming in GB/s alone. No adoption decision.

The [v2 result and replay](../docs/journal/2026-12-30-i9-release-0.1.0-v2/result.md)
record the **VALID** submission. All three controls passed. The release pages recompute
each point from that single receipt in [series.json](scaling/series.json).

The [v1 registration](https://github.com/lmmx/upigz/pull/2#issuecomment-8206865643)
is closed. Its [only attempt](../docs/journal/2026-12-30-i9-release-0.1.0-result.md) was
**INVALID (A/A)**. Its checksums apply at [the original head](https://github.com/lmmx/upigz/tree/37c2b57525b73422aea9e03d32c63f8026dab7ac).
The journal keeps that receipt permanently. No v1 samples enter the v2 results.

[0.1.1's registration](../docs/journal/2026-12-30-i9-release-0.1.1/registration.md) uses the same method for the next
published crate, once, as `bench-i9-release-0-1-1-v2`. At its registered head, run
`sha256sum -c bench/i9-release-0.1.1-v2.frozen`. Its [result](../docs/journal/2026-12-30-i9-release-0.1.1/result.md) is **VALID**.

[0.1.2's registration](../docs/journal/2026-12-30-i9-release-0.1.2/registration.md) does the same, once, as
`bench-i9-release-0-1-2-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.2-v2.frozen`.
Its [result](../docs/journal/2026-12-30-i9-release-0.1.2/result.md) is **VALID**.

[0.1.3's registration](../docs/journal/2026-12-31-i9-release-0.1.3/registration.md) does the same, once, as
`bench-i9-release-0-1-3-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.3-v2.frozen`.
Its [result](../docs/journal/2026-12-31-i9-release-0.1.3/result.md) is **VALID**.

[0.1.4's registration](../docs/journal/2026-12-31-i9-release-0.1.4/registration.md) does the same, once, as
`bench-i9-release-0-1-4-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.4-v2.frozen`.
Its [result](../docs/journal/2026-12-31-i9-release-0.1.4/result.md) is **VALID**.

[0.1.5's registration](../docs/journal/2026-12-31-i9-release-0.1.5/registration.md) does the same, once, as
`bench-i9-release-0-1-5-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.5-v2.frozen`.
Its [result](../docs/journal/2026-12-31-i9-release-0.1.5/result.md) is **VALID**.

[0.1.6's registration](../docs/journal/2027-01-01-i9-release-0.1.6/registration.md) does the same, once, as
`bench-i9-release-0-1-6-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.6-v2.frozen`.
Its [result](../docs/journal/2027-01-01-i9-release-0.1.6/result.md) is **VALID**.

[0.1.7's registration](../docs/journal/2027-01-01-i9-release-0.1.7/registration.md) does the same, once, as
`bench-i9-release-0-1-7-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.7-v2.frozen`.
Its [result](../docs/journal/2027-01-01-i9-release-0.1.7/result.md) is **VALID**.

[0.1.8's registration](../docs/journal/2027-01-01-i9-release-0.1.8/registration.md) does the same, once, as
`bench-i9-release-0-1-8-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.8-v2.frozen`.
Its [result](../docs/journal/2027-01-01-i9-release-0.1.8/result.md) is **VALID**.

[0.1.9's registration](../docs/journal/2027-01-01-i9-release-0.1.9/registration.md) does the same, once, as
`bench-i9-release-0-1-9-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.9-v2.frozen`.
Its [result](../docs/journal/2027-01-01-i9-release-0.1.9/result.md) is **VALID**.

[0.1.10's registration](../docs/journal/2027-01-02-i9-release-0.1.10/registration.md) does the same, once, as
`bench-i9-release-0-1-10-v2`. At its registered head, run `sha256sum -c bench/i9-release-0.1.10-v2.frozen`.
Its [result](../docs/journal/2027-01-02-i9-release-0.1.10/result.md) is **VALID**.

## Extending the release charts

The site reads [series.json](scaling/series.json). It also shows a matching published
`vX.Y.Z` tag as pending until the release has a source pin. Qualification evidence in
`bench/releases/` belongs to the research journal. It never supplies release throughput.

1. Append the published version, date, archive SHA-256 and archive's VCS commit with
   `"receipt": null`. Keep the shared protocol, input, thread grid and reference fixed.
2. Give the release a distinct recipe and freeze, dry-check and review it, then use the
   [workstation protocol](../docs/team/PROTOCOL.md#9-the-workstation-queue). Preserve every attempt.
3. Once the submission has been verified against #2, set `receipt` to the run's `head`,
   evidence `commit`, relative `bundle` path and `sha256`. Run `just docs-check` with the
   evidence branch fetched. The site replays the rounds before publishing the figures.
4. Run `just model-due` and follow [the release runbook's §6](../docs/RELEASING.md#6-after). The same receipt
   reprices the performance model, so it needs no run of its own.

## Shared runner

The shared machinery comes from lmmx/mibz2.

| file | what it is | origin |
|---|---|---|
| `run-queue.sh`, `await-submit.sh`, `submit.sh`, `bundle.sh` | the workstation runner: the queue, the ready-tag waiter, evidence submission and the one-tarball bundle. They name no repository: `submit.sh` and `await-submit.sh` read `# repo:` and `# channel:` from `workstation-queue.txt` | mibz2 at dd6450e, byte for byte (keep them so: fixes go to mibz2 and are copied back) |
| `test_submit.py`, `test_workstation_queue.py`, `test_run_queue_multi.py` | their tests, on scratch repositories (the `lmmx/mibz2` in them is a fixture name) | the same, byte for byte |
| `workstation-queue.txt` | the queue declares `# repo: lmmx/upigz` and `# channel: 2` | mibz2's header |
| `two_arm.py`, `test_two_arm.py`, `two_arm_fixtures/` | a two-arm adoption run's verdict from its records: Holm's gain test, the loss screen, the memory gate and the controls | mibz2's adjudicator; its fixture's arms renamed, its citations of mibz2's registrations kept as `lmmx/mibz2#N` |

The CI bench's report and its PR comment are mibz2's (`bench/report.py`, `bench/comment.py`
there). They are built on its bzip2 harness and corpora, so they aren't copied: upigz's are
written with its own harness, when `.github/workflows/bench.yml`'s gate lifts.
