# Twenty-worker signal handoffs

These independent VM experiments compare observation boundaries, wake-up
policy and precision. They neither calibrate a price nor release any
measurement from [the invalid attempt](../DIAGNOSIS.md).

## What the spent receipt can tell us

A separate [readback](read39.py) pins the complete raw file by SHA-256.
All 24 signal rows at 4,096 multiplies and 20 workers have exactly 800
work-condition returns for 800 committed tickets. The raw wall
MAD, chronological and alternating-pair gaps are **8.948%, 4.412% and
21.982%** of the median. The monotonic gaps are 8.947%, 4.413% and
21.982%. The corresponding process CPU statistics are 1.731%, 0.067%
and 2.192%. The longest wall is 2.390× the shortest. Both elapsed clocks
see the problem. Identical return counts and the more stable aggregate
CPU do not imply identical elapsed delay.

Splitting by the predeclared alternating whole pairs gives median
pre-spin MHz of 4,900 on each side, package temperatures of 69.5 and
70.5 °C, voluntary switches 1,640.5 and 1,637, and involuntary switches
44.5 and 44. Across 924 labelled assignments of six whole order pairs
to each side, 12 exceed 20% wall separation and ten reach the observed
gap. This describes sensitivity to grouping. Changing the partition
would destroy the frozen test. The 10-worker signal with the same payload
shows 10.57% MAD, 11.83% chronological and 3.31% alternating gaps.
With 65,536 multiplies and 20 workers those values are 3.51%, 3.08%
and 1.39%. Changing useful work changes the question.

In the 20-worker broadcast rows at 4,096 multiplies there are
10,013–10,547 observed returns, well short of the 16,000 one might
expect from 800 fully acknowledged rounds. The [original condition
loop](../../independent_i9/probe.c) counts a worker waiting until it has
reacquired the mutex. When the issuer sees the team waiting, some
notified workers may still be contending. One ticket completes, but the
issuer need not have observed a return by every worker. Neither switch
counts nor return counts locate time spent waking, waiting for a core
or reacquiring the mutex.

## Executable contract

Build [probe.c](probe.c) on x86-64 Linux with
`gcc -std=gnu11 -O2 -pthread -Wall -Wextra -Werror probe.c -o /tmp/handoff`.
The argv form is

```
/tmp/handoff POLICY K N JOBS WARM OBS CPU [CPU ...]
```

* POLICY is `signal` or `broadcast` on the shared condition. The
  diagnostic `direct` uses one private condition per worker, targeting
  ticket j at worker j mod N including warmup. This changes arbitration.
* K is 1–2²⁰ dependent multiplies by three per ticket. N is 1–20.
  Workers use the given 1–N distinct allowed CPUs cyclically. The issuer
  shares the first CPU. Spawning, pinning, joining and result checks
  are outside the measured interval.
* JOBS is 1–65,536. WARM is 0–65,536 additional complete handoffs on
  the same pool before timing. Warmup remains part of the initial state,
  including possible pending returns at the boundary. Every ticket is
  checked against independent modular exponentiation after joins.
* OBS 0 uses only the outer clocks. OBS 1 adds raw wall reads every
  200 tickets and at the end. OBS 2 reads after every ticket. Both
  observers include their work inside the service measurement, with
  the issuer holding the mutex at each sample.

One decimal integer line contains raw elapsed ns, monotonic elapsed ns,
process CPU ns, process getrusage ns, minor and major faults, voluntary
and involuntary switches, jobs, bursts, work-condition returns,
checksum, internal stamp count, longest internal interval in ns, then
N measured claim counts. Seeds restart at one after warmup.
The checksum is JOBS × (JOBS + 1) / 2 × 3ᴷ modulo 2⁶⁴. Stamp count
and longest interval are zero without internal observations. The
[parser](check.py) validates counters and work. Stability and
accounting require a complete series. The interface also checks the
same-work and observer ratios.

## Initial screen

See the [design](DESIGN.md) and [raw rows](vm.jsonl). The design was
written locally before running this screen. It was not independently
registered. A small CLI smoke test with 6,400 tickets and all three
observers on each policy is outside the study. The study took **80.3 s**
for 528 fresh children in 24 blocks on the AMD EPYC analysis VM. Four
vCPUs were used for the 20 workers, with a four-CPU quota. This cannot
validate 20 physical lanes, SMT placement or the i9 telemetry gates.

Absolute A/A error below is 100 × |B/A − 1| within block. Each pair of
numbers gives median and nearest-rank p90 of 24 values. Replay also
reports the maximum and the same errors after geometric averaging of
the two ratios within each mirrored order pair. There is no trimming.

|Policy and observation|Wall error %|CPU error %|Checks|
|---|---:|---:|---|
|Shared short|11.24 / 37.74|5.02 / 18.62|clear|
|Shared cold|9.62 / 38.67|3.51 / 15.81|clear|
|Shared reset, four pools|10.26 / 39.87|7.05 / 17.31|two component refusals|
|Shared steady, one pool|4.77 / 31.59|4.31 / 14.95|clear|
|Private targeted|5.21 / 25.23|3.40 / 10.23|clear|
|Shared broadcast|2.89 / 9.12|2.25 / 7.58|clear|

Checks refer to the initial design, before the composed interface's
additional A/A precision requirement. All CPU accounting checks clear,
including all reset components. Summing four restarted pools hid two
failures. The first A window and third B window have alternating
elapsed gaps of **22.53% and 23.65%**. Reject reset. The single warm
pool has the best median absolute wall repeatability of these shared
signal variants. Its tail remains substantial. Private targeting
cannot stand in for the shared queue even though the two policies
both gave exactly 320 claims per worker for every 6,400-ticket
sample. Broadcast workers claimed 75–496 tickets each across all
observations. The measured return counts span 49,218–56,401.

Median signed within-block changes relative to plain A follow. Positive
means the observer arm measured longer. None of these shifts resolves
a small overhead against the same-work noise. Do not subtract them.

|Observer|Signal wall %|Signal CPU %|Broadcast wall %|Broadcast CPU %|
|---|---:|---:|---:|---:|
|Every 200|+2.304|+0.079|−0.823|−0.832|
|Every ticket|+0.683|+0.681|+0.210|+0.312|

## Longer uninterrupted service

The [length screen](LENGTH.md) had 216 additional children, a separate
order and a fresh 6,400-ticket reference. All arms cleared its checks.
The [record](length.jsonl) contains 69.4 s of locked blocks (85.3 s
including waits), with zero cgroup throttle events inside blocks.
The last column gives the median and maximum over runs of the longest
200-ticket interval divided by mean interval, using outer elapsed
divided by stamp count.

|Tickets|A/A wall %|A/A CPU %|Sparse wall / CPU signed %|Gap ratio|
|---:|---:|---:|---:|---:|
|6,400|5.49 / 43.42|3.58 / 18.87|−0.25 / +1.22|1.61 / 5.35|
|12,800|4.81 / 31.36|4.10 / 22.00|+0.93 / +0.75|2.16 / 6.51|
|25,600|5.96 / 33.65|2.70 / 12.77|−0.18 / +0.11|2.49 / 16.10|

The screen ranks **12,800** first on worst-clock p90 A/A error.
That score still exceeds 30%. With 24 ratios, p90 is the third largest
error. Variation between the two 6,400-ticket studies is comparable to
the spread across lengths. Increasing duration alone did not establish
fine precision. Only 6,400 after 800 warm has matched broadcast and
signal evidence in this screen series. Carry the shared warm mechanism
and explicit A/A checks into validation. No wall improvement is licensed
on the basis of a small shift in observer medians.

## Replay

From this directory, Python 3.10+ suffices for both readbacks. Reports
list failed checks without converting observations to prices. The tests
also verify the raw hashes, compile the probe and exercise tiny
synthetic requests.

```sh
python3 check.py
python3 length.py
python3 -m unittest -v test_signal
```

The independent receipt diagnostic reads only the unmodified raw file.
From this directory with the evidence object present, use

```sh
git show 9d395291:i9-independent/20261229T003531Z.tar.gz |
  tar xOzf - 20261229T003531Z/raw.jsonl | python3 -I read39.py /dev/stdin
```

For separate VM development only, `python3 vm.py NEW_FILE` and
`python3 length.py --collect OTHER_NEW_FILE` require matching VM
conditions and exclusive file creation. Neither action is needed to
verify these findings. No hardware launcher or decoder is involved.
