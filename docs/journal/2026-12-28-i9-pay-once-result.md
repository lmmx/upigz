# Pay-once fresh output on the i9: result (2026-12-28)

**INVALID (MACHINERY). The workstation stopped responding during the run, with 61 of 167 batches recorded. There is no
verdict on pay-once, for or against.** The one attempt is spent, and it is not repeated under this registration.

- **Registration:** `docs/journal/2026-12-28-i9-pay-once-registration.md` at
  `6e1f79a0c23e72ea34e0b40fd2d18a73cfb61a96` (#37), frozen and independently reviewed before any of its data.
- **Evidence:** `i9-pay-once/20261228T102458Z.tar.gz` on `evidence` at `b506ddfc2beadac792d9c878bc3d166d2f8fc191`, SHA-256
  `dda5e078c0feb5008ea57e4e9925b7298245b72ca5182fb59efeee9be5bcdece`, checked. The outcome line was written after the
  reboot, not by the recipe.
- **Scorer:** the frozen scorer, run on a copy, also answers INVALID (MACHINERY), because `complete.txt` is missing.
- **The partial timings are not compared here.** No ratio between the arms was worked out in this readback, so none can
  steer a later registration.

## What the bundle shows

| | |
|---|---|
| started | 10:24:58 UTC |
| preflight | 132 of 132 decodes exact; `source` kept two chunks in all four candidate and A/A decodes |
| timed | 61 batches, 8,784 processes, every one successful, in the planned order |
| pace | 23.5 s a batch, so about 1 h 5 min for all 167 |
| last batch recorded | 10:50:58 UTC |
| last write to `samples.jsonl` | 10:51:16 UTC |
| rebooted | 2026-12-29, about 00:17 UTC, as the outcome line says |

The machine stopped at about 10:51 UTC, some 26 minutes in, or a little later if the last writes never reached the disk.
Batch 62 of the schedule was `mm-10x-wd` at 10 threads, but the record can't show which process was running.

## The cause is unknown

Nothing recorded points to one:
- **Memory:** no timed process passed 372 MB, on a machine with about 116 GB available.
- **Heat:** at most 88 C, and 73 C after the last batch. 18 throttle events were counted between the first and last batches.
- **Other work:** the longest timed process took 0.23 s, and the machine was quiet before every batch.

A kernel, driver or hardware fault would leave nothing in this bundle.

Louis reported on 2026-12-29 that the logs of the boot that hung show no cause, and that six isolated decodes of
`mm-10x-wd` at 10 threads, one for each arm, passed after the reboot. Neither is in the bundle. Those decodes are a check
of the machine, not part of this attempt.

## What follows

- Pay-once stays unqualified on the i9. Nothing is adopted.
- This is an interrupted attempt, neither a LOSS nor a pass to repeat. Louis ruled out a retry on 2026-12-29. Measuring
  it again would need a new registration and his approval.
- The queue row is removed and the ready tag cleared.
