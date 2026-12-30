# bench/: the workstation's infrastructure

The [release scaling registration](../docs/journal/2026-12-30-i9-release-0.1.0-registration.md)
defines `bench-i9-release-0-1-0` in [.just/bench.just](../.just/bench.just). Its
[review](../docs/journal/2026-12-30-i9-release-0.1.0-review.md) records the independent checks.
Verify the frozen files with `sha256sum -c bench/i9-release-0.1.0.frozen`. The registration
alone does not put a job on the workstation. Follow PROTOCOL §9 for readiness and submission.

## 0.1.0 registration and outcome

The [registration on #2](https://github.com/lmmx/upigz/pull/2#issuecomment-8206865643)
is closed. The [single attempt](../docs/journal/2026-12-30-i9-release-0.1.0-result.md) was
**INVALID (A/A)**. Its streaming control exceeded the limit. Leave the 0.1.0 receipt
unset and keep the bundle in the journal.

- **30 December 2026** · How does published upigz 0.1.0 scale on wd-256 on the i9-10900K, compared with one thread of libdeflate 1.25?
- **Rule** · One attempt under `bench-i9-release-0-1-0`. Require exact bytes, all rounds in order, stable hardware and all three 95% control intervals inside 0.95–1.05. Retain any failure and report no figures from it.
- **Decision** · A verified receipt fills the 0.1.0 release charts. Compare fresh output and CLI separately. Report bounded streaming in GB/s alone. No adoption decision.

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
