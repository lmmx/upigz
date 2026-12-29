# CFAR performance interface after CP56

**No calibration. Keep #39 INVALID and the new protocol on HOLD.**
The three independent investigations found distinct problems. An
apparently reasonable median can hide poor repeatability, especially
when workers return to private data. No results here change v5,
price a decoder or authorize a workstation run.

[Spent attempt](DIAGNOSIS.md) · [Combined validation](PANEL.md) ·
[First-tour challenge](return_path/RESULTS.md) · [Issuer placement](rotation/RESULTS.md) ·
[New protocol](CALIBRATION.md) ·
[Reproduce](#reproduce)

## What changed

|Question|Finding|Implication|
|---|---|---|
|Why nine failures?|Five small-cache timing failures, one short 20-worker signal wall failure, three CPU failures in one short four-worker control.|Separate wall stability, scheduling and accounting. Never patch a failed observation.|
|Can the cache probe repeat?|Longer verified full tours on huge pages cleared the first VM screen. Its worst p90 same-work error was still 29.33%.|Keep active footprint, backing, placement, cycle and warm state explicit. No general cache hit price.|
|Can handoffs repeat?|6,400 steady tickets after 800 warm gave a 4.77% median absolute elapsed A/A error in development, then 18.42% at a new ticket length.|Use actual returns, claim vectors and matched replicas. Longer queues and equal claims do not guarantee precision.|
|Can workers account at exit?|A four-worker VM yield changed short plain CPU coverage from 0.366 to 1.120. Exit/plain CPU changed from 2.859 to 1.030.|Check both observation boundaries. A yield changes execution. Never divide a decoder's CPU by a coverage ratio.|
|Can isolated work compose?|The combined test's median absolute elapsed discrepancy was 4.98% across twelve identities. One handoff-plus-walk case missed by 89.50%.|Report families, absolute A/A errors and tails, and refuse the panel.|
|Which interaction deserves another test?|At 20 workers on four VM lanes, private vs lane-shared wall was 1.029× at zero tours, 8.112× at one. Accounting for first use separately reduced the diagnostic median error from 20.92% to 8.32%.|The new test still failed 42 checks. Model reuse on the actual owning queue before considering transfer.|

The **only** input from #39 is diagnosis. Its 2,040 observations
were replayed with the original checker and independently decoded.
[All nine failures](DIAGNOSIS.md) and both empty result maps survive.
The raw signs suggest increasing serialization can increase elapsed
while reducing CPU. A model that adds waits to service or prices a
CP56 hold as pure mutex overhead would miss this distinction.

## Executable contract

* [interface.py](interface.py) owns case identities, lane selection,
  argv construction, work parsing, observer and A/A gates. Use the
  complete registry. The two new validation registries and the
  proposed physical registry have separate keys and purposes.
* [panel.py](panel.py) builds and executes VM-only arms and replays
  complete receipts. [The design](VALIDATION.md) fixes two linear
  scaling identities and one queue-plus-walk identity. The
  [mixed executable](mix.c) checks ticket order, history bytes, work
  products, cycle closure, backing and claims. [One additional
  challenge](return_path/PLAN.md) changes chain ownership at fixed
  queue semantics. None of these programs consumes a decoder trace.
* [Cache](cache/README.md), [handoff](signal/README.md) and
  [CPU](cpu/README.md) record independent candidate designs and
  contrary results. The cycle constructor ports mibz2's shuffled
  closed tour. The accounting experiment adapts its signed
  process-minus-thread residual. The CPU study distinguishes
  missing exit time from stale opening samples. No mibz2 prices
  or external measurements enter this interface.
* [protocol.py](protocol.py) implements an offline plan, receipt
  validator and conditional contrasts. [Design identity](design.json)
  covers the executable design at `f8bb3f0`. Independent
  [signal and contrast](signal/REVIEW.md) and [CPU](cpu/README.md)
  reviews exercised synthetic fixtures, including corrupted records.
  These research reviews grant no workstation clearance. The proposed
  79 groups and 4,920 children would take **about 18–32 minutes** on
  an idle i9 plus queue and upload. There is no physical collector here.

The [issuer placement and rotation test](rotation/RESULTS.md) used
a third new workload. All broadcast configurations passed, while
every signal configuration failed one or more checks. Moving the
issuer to a fifth CPU increased median paired signal elapsed by
22–35% across the two orders. No general benefit of rotating the
observer arms survived. All 20 workers supplied exit readings.

The chart shows each identical-launch comparison from the disjoint
panel. An observer median near one can coexist with large differences
between two copies of the plain job.

![Absolute same-work error of 42 paired VM phases, showing medians and 90th percentiles](precision.svg)

## Reproduce

Use a full Git checkout, Python 3.10+ and Bash with GNU coreutils.
Use Linux x86-64 with GCC, glibc, pthreads and permitted VM cores for
the optional compiled smoke tests. Fetch the pinned evidence object
if absent. No CP56 corpus or hardware is needed. Run from the repo root.

```sh
git cat-file -e '9d39529146403dd95ab99f9babcebeff8c23f098^{commit}' || git fetch origin evidence
cd research/perf_interface/stable
python3 -I verify.py
python3 -I verify.py --tests
python3 -I protocol.py
```

The first verification checks preserved trees, hashes, the original
quality refusal, all VM readbacks, the ledger, chart, protocol and
peer checks. The second also runs 59 regression tests including tiny synthetic cases.
It never invokes a collector. For an additional 66 off-grid UBSan
children and 594 corruption checks, run `python3 -I signal/review.py`
in the analysis VM. For exact diagnostics use
`python3 -I read_panel.py`. A matching replay can and does contain
failed checks. The deliberately interrupted CP69 is incomplete.

[receipts.json](receipts.json) indexes the retained evidence digests.
Hashes detect changes, without authenticating the operator. Source
pins are part of each experiment. Read frozen studies at their own
commits. Keep all raw rows and negative outcomes. No repeat, sample
trimming or rescue by widening gates.

## Checkpoint map

All work is on `research/cfar-v5-cp57`. It descends from
`67b99e1` through the actual #39 source `a736602`. Relative to
that source the new work is confined to this folder. The spent
artifact is on the evidence branch at `9d395291`.

|Checkpoint|Commit|Record|
|---|---|---|
|57|8f9d1a0|Independent receipt audit, 113 phases and 48 directional diagnostics|
|58–59|40331e5, e30c3d0|Cache and CPU registration and screens, initial handoff screen|
|60–61|c6e6b3b, 2bf828d|Longer trains, longer signals and cache stress design|
|62–63|19947f4, c13d602|Combined validation frozen before timing and separate CPU crossover|
|64–66|f8bb3f0, 7084562, bbb0da9|Held calibration proposal, refused validation and exact-design reviews|
|67–68|a1a9b96, d70fece|First-tour ownership intervention and unsuccessful qualification|
|69–70|74d770b, b3436ef, 0568651|Interrupted startup with no observations, new issuer-placement design|

## Handoff

Do not dispatch CP64. Read the numerical results alongside each
measurement boundary. The VM has a four-CPU quota and five logical
CPUs. Twenty workers on four lanes share resources differently from
twenty logical CPUs on ten physical cores. The process clock
can omit pending peer time even when utilization and getrusage appear
plausible. The closure probes cannot certify other workloads.

For future research keep three inputs separate. Use return-to-chain
work at the queue's actual reuse geometry, steady subsequent tours,
and a separate serialized ordered drain. Record which worker owned
which chain and the distribution of intervening jobs. Treat first
touch and unmap as their own phases. Verify coverage of worker and
issuer work under identical boundaries before interpreting CPU.
Measure unobserved and observed arms with same-work noise controls.
The CP62 and CP67 inputs are spent for testing a new rule. Any
future rule needs a new registration and unseen validation. A
physical design requires separate review, workstation authorization
and one-shot custody before collection. Even a valid synthetic table
would require a frozen transfer rule and independent decoder holdout.
