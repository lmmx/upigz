# Independent review of the i9 registration

**30 December 2026. PROCEED**, at `463e5860ea993bd600ad90a80a190676f400c7e6`, after one round of
corrections. The reviewer was a separate agent that wrote none of the work. It read, computed and ran
mocks, and changed nothing. This covers the method. It isn't the ready signal, and Louis starts the run.

## First verdict: HOLD, at `2d06116`

- **Blocking.** The registration expected the queued race to leave wd-race on the i9. That race was
  refused on 22 November before it built the file, and its commit can't run again. The dump the file is
  cut from may be deleted within days. *Now:* parts on `bench-data`, Wikimedia and a mirror are tried in
  turn, `just i9-compete-inputs` fetches early, and the text says the file is at risk.
- **Wording.** One upigz worker uses 1.13 to 1.21 CPUs in the fresh contract. riptide and gzfast's
  parallel path are left out of wd-race, which wasn't explained and was decided after the VM data. Two
  README claims were wrong (rapidgzip at one worker; 18 comparisons for 15). The build choice helps
  upigz, whose wheels aren't built so. The cost rests on two unstated factors. *Now:* all corrected.
- **Code.** The evidence post didn't name the commit, a program that writes to stderr was refused only
  once timed, and heat was judged only at the end. *Now:* all fixed.

## What the reviewer verified

- **The whole untimed-to-archived path,** through `await-submit.sh` and `just submit`, against a scratch
  origin with mocked machine readings and a short plan. Also a heat breach mid-run (it stops at once,
  INVALID), a hold, a stray stderr line, a damaged part, and both download addresses failing.
- **420 intervals** recomputed from the raw rows with SciPy and none of our code. Largest relative
  difference 1.0 × 10⁻¹⁴. Every verdict and order matched, and 279 throughputs in the README.
- **The roster and build choices** follow the rule posted before the data, which is unedited.
- **The controls** pass in 98.9% (CLI), 100% (fresh) and 98.6% (streaming) of 200,000 simulations at the
  release receipt's SDs.
- **No AVX-512:** all verified arms were exact at 1 and 4 workers under an emulated Skylake client CPU.

**Read, not tested:** the drivers' clock boundaries, the rivals' flags and `run-queue.sh`.

## After the verdict

Two of its advisory notes were taken up at the freeze, and the reviewer hasn't seen the result: a
download that goes silent times out after 60 seconds, and `i9-compete-inputs` takes the machine lock. Neither
touches an arm, a clock, the schedule or a rule.
