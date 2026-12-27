# Accounting for missed time

A low wall estimate can come from too little work, too much assumed
parallelism or both. These diagnostics use the [published positions](../evidence/v5/readback/walls.tsv) and [matched pairs](../evidence/v5/readback/pairs.tsv). They neither estimate prices nor
pick scenarios. The [data](../evidence/v5/readback/attribution.json)
retain the slices, including the entire invalid stored route and a
separate result excluding it.

**Limit on the VM results.** A [separate control](CLOCK_RESULTS.md)
varied CPU clock reads around a fixed loop. Reported process CPU
changed substantially with little change in wall time. A reporting
error in U changes both work and concurrency terms, leaving their
sum unchanged. The individual VM terms below describe the reported
counter. They cannot establish the true division of costs. The i9
counter has no equivalent independent check here. See the
[wall-only contrasts](WALL_ONLY.md) for a check independent of U.

## Wall time

Let X and Y be predicted and measured API walls, B modeled busy slot
time, U measured process CPU time, S = B/X and C = U/Y. Use the
reported medians for each clock. X = B/S and Y = U/C, so the shortfall
Y − X has the exact symmetric partition

    work        = (U − B) × (1/C + 1/S) / 2
    concurrency = (U + B) × (1/C − 1/S) / 2.

This averages the two possible orders for changing the numerator and
denominator. It gives the cross term equal weight. In the output,
`overlap` denotes the concurrency term. A **positive** shortfall means
the forecast was too fast. Process CPU time can include kernel work,
spinning and speculative work. Occupied slots are a model quantity.
A term locates a discrepancy without establishing its cause.

Let D be median measured release, and use a plus sign to indicate
the median of same-process call plus release. For an inclusive wall,
add D − (X⁺ − X) and a remainder (Y⁺ − Y) − D. The remainder retains
the nonadditivity of medians. A difference of medians cannot measure
the median release. All four terms use the same denominator Y⁺.

The table gives **means of signed contributions in percentage points**
of the measured boundary. Equal weights make the columns additive before
rounding. This is a diagnostic separate from the target on median
absolute errors. W6 counts endpoint positions, preserving each opponent.

| Panel and boundary | n | Work | Concurrency | Release | Remainder | Shortfall |
|---|---:|---:|---:|---:|---:|---:|
| W3 stream | 64 | 2.91 | 11.72 | 0 | 0 | 14.63 |
| W3 4 KiB call | 64 | 13.28 | 14.52 | 0 | 0 | 27.81 |
| W3 4 KiB inclusive | 64 | 12.50 | 13.65 | 2.98 | 0.33 | 29.46 |
| W3 THP call | 64 | 18.18 | 12.79 | 0 | 0 | 30.96 |
| W3 THP inclusive | 64 | 18.11 | 12.74 | 0.16 | 0.04 | 31.05 |
| W6 stream with controls | 184 | 7.69 | 6.03 | 0 | 0 | 13.72 |
| W6 4 KiB call with controls | 140 | 13.40 | 14.21 | 0 | 0 | 27.62 |
| W6 4 KiB inclusive with controls | 140 | 12.46 | 13.15 | 2.60 | 0.26 | 28.48 |
| W6 4 KiB call, valid routes | 68 | 7.12 | 21.54 | 0 | 0 | 28.66 |
| W6 4 KiB inclusive, valid routes | 68 | 6.30 | 19.95 | 3.91 | 0.41 | 30.57 |
| New VM stream | 178 | 7.15 | 9.34 | 0 | 0 | 16.49 |
| New VM 4 KiB call | 138 | −6.46 | 21.67 | 0 | 0 | 15.21 |
| New VM 4 KiB inclusive | 138 | −6.29 | 20.97 | −1.56 | 0.15 | 13.27 |

* **Release is a small part of the shortfall.** W3's THP inclusive
  release discrepancy is 0.16 points. Even 4 KiB release accounts for
  about a tenth of the mean shortfall. On the VM, release is overpriced.
* **API shortfalls differ by algorithm.** M0 and M3a have similar
  concurrency contributions on W3 4 KiB calls (14.60 and 14.44). Their
  work contributions differ sharply (19.08 and 7.48). M0's streaming
  work mean of −0.28 conceals a median absolute contribution of 16.10.
* **The fresh VM gap grows at four threads.**
  On the 36 single-thread fresh calls the shortfall is 4.10 points,
  of which 0.04 comes from concurrency. For 78 four-thread calls the
  −10.42 work contribution offsets part of the 33.64 concurrency
  contribution. Only their sum, 23.22 points, is independent of
  the process clock. The sets of arms differ between thread counts.

## Ratios

For a pair, subtract A's log wall error from B's. Use
`L(z) = 100 ln(z)` and let Δ denote B minus A. The signed ratio error is

    L(predicted ratio / observed ratio)
        = Δ L(B/U) + Δ L(C/S) + Δ L((X⁺ / X) / (Y⁺ / Y)).

Here B inside the formula still means busy time. The last term is zero
for API rows. A positive value now means that the model **overstates
A's speed advantage**. These are natural logarithms times 100. They
are distinct from the ratio error and speedup error used for scoring.

| Direct W6 stream vs W3 or W5 high | n | Forced correct | Mean work | Mean concurrency | Mean total | Median absolute total |
|---|---:|---:|---:|---:|---:|---:|
| t4 | 28 | 26 | 4.26 | −2.41 | 1.85 | 2.11 |
| t10 | 28 | 15 | 11.10 | 0.88 | 11.99 | 11.29 |
| t20 | 28 | 26 | −2.04 | 1.62 | −0.43 | 9.39 |
| t10, wrong central signs only | 13 | 0 | 12.80 | 2.17 | 14.97 | 13.78 |

All 13 ten-thread sign errors were abstentions. Mispriced **relative
work** dominates this slice. At twenty threads the average hides large
errors of opposite sign. The eight direct single-thread controls are
outside the table.

Of 140 measured-close VM ratios, 110 have work and concurrency terms
of opposite sign. On the two erroneous calls, both for `test5-noise`
W6 256 versus 1,024 KiB, the terms reinforce. They contribute 21.58
and 25.19 in the default layout, 21.62 and 27.84 with JCC alignment.
The sums are robust to process CPU reporting error. A different
reading could redistribute the entire split between the two terms.

## Replay

The executable uses the two checked-in tables, with no archive, machine
or timing needed. It tests the two accounting identities at every key,
verifies the joins, and fails on changed signs or parity subsets. It
also checks malformed, incomplete and duplicate inputs on small fixtures.
Run with Node 20 or newer from the interface directory.

```sh
node v5/attribution.mjs > /tmp/cfar-attribution.json
diff -u evidence/v5/readback/attribution.json /tmp/cfar-attribution.json
```
