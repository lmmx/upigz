# upigz against its competitors on the i9: result (2026-12-29)

**INVALID. The run stopped before its first decode, so there is no physical result.** No decoder was started and no time
was recorded. The attempt is spent under its registration, and it isn't repeated without Louis's word.

- **Registration:** `docs/journal/2026-12-29-i9-decoder-study-registration.md` at
  `80bcc4806d03c0bbdce15b403e0807aa05aba7f1` (#41), for the study at `f3074c1e5d76263daed1881b44e59b620bf832be`.
- **Evidence:** `i9-decoder-study/20261229T153852Z.tar.gz` on `evidence` at `19580da1d9672a5a8dbf6592fb1d45af49915f50`,
  SHA-256 `3abd597572bc21d453fb9a086fc2da15904a95f856102039172189f0946f4a5e`, checked.

## What happened

| | |
|---|---|
| started | 15:38:51 UTC |
| preparation | complete: freeze, host and sensor checks, inputs, build, build receipt and the study's four tests |
| collection | stopped at 15:42:44 UTC, on the first of 282 exact checks |
| error | `module 'os' has no attribute 'memfd_create'` |
| exact checks, damage probes, timed samples | 0, 0, 0 |

The study writes each decoder's output to an anonymous memory file, through Python's `os.memfd_create`. The `python3` first
on the workstation's PATH (3.12.2) was built without that function. The kernel supports it.

**The fault is the recipe's, not the study's.** The study's README lists memfd support among its needs. The recipe
checked only that Python was 3.11 or newer, and its dry run was on machines whose Python had the function. The study's
own tests don't start a decoder, so they passed.

## What follows

- Nothing is known about the comparison on the i9. The abort was not a stability gate: no throttling, heat, clock or A/A
  check failed.
- The queue row is removed and the ready tag cleared.
- The study needs no change. Another attempt needs a corrected recipe, which finds a Python with every function the
  study uses and starts real decodes before the attempt begins, and Louis's approval.
