# What can v5 rank?

**Only some separated alternatives.** On the archived i9, the model
makes just two calls among 84 direct W6 stream comparisons with W3 or
W5 high-thread. Both are the same comparison in different layouts. On
new inputs, it can pick a winner in eight of 34 streaming triples. A
different question, which chunk size to use for W6, produces a costly
error on both layouts of one new input. Retain the abstention rule.
There is no demonstrated general ability to choose between close arms.

The [direct pairs](../evidence/v5/readback/pairs.tsv) contain all the
observations behind the first four sections. The [protocol](VALIDATION.md)
and [W6 supplement](W6_SUPPLEMENT.md) fix the rules and units.
The [familiar-input supplement](TRANSFER.md) compares the same
alternatives on two machines and reports the two additional local
studies separately. Each row gets one vote, including each code layout. The same prediction
is used for both layouts. A/A copies never contribute votes.

## Definitions and denominators

R = wall(B) / wall(A), so R above one favors A. Compute R in every
common scenario before forming its band. A call requires the entire
band on one side of one. An abstention leaves no choice to score.
A central sign forced through an abstention is shown for diagnosis.
An observed tie cannot win. A measured direction is **resolved** if
the paired 95% measurement interval excludes one. This criterion is
independent of the predicted call.

“Ratio error” is the median of 100 × |predicted R / observed R − 1|.
“Δ error” is the median of 100 × |predicted R − observed R| in
percentage points. Both include abstentions. The Wilson interval
describes correct calls out of calls. Its nominal 95% level assumes
independent rows. Shared corpora, layouts, controls and inclusive times
violate this assumption. A dash means no calls, hence no evidence on
conditional accuracy.

| Comparison | n | Correct if forced | Correct / called | Abstain | Resolved calls | Wilson 95% | Ratio error | Δ error (pp) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| W3 M3a vs M0 | 160 | 156 | 146/146 | 14 | 146 | [97.4, 100]% | 14.67% | 25.87 |
| W6 all routes | 232 | 210 | 88/88 | 144 | 88 | [95.8, 100]% | 4.75% | 5.15 |
| W6 valid routes | 160 | 138 | 16/16 | 144 | 16 | [80.6, 100]% | 3.43% | 3.43 |
| New VM | 404 | 361 | 222/224 | 180 | 220 | [96.8, 99.8]% | 5.93% | 7.51 |

There are no missing comparisons **within** these panels. W3 has 160
of the 298 CP11 comparison positions. W6 supplies 92 more, as detailed
below. The W6 valid rows are a subset of the preceding row. All 146
W3 calls, all 16 valid W6 calls and 218 of 220 resolved VM calls had
the correct sign. The four unresolved VM calls all had a correct raw
sign. W3 and W6 called rows have no observed regret. On the VM the
mean penalty over calls is 0.35%, with a maximum of 40.72%.

Whole-corpus resampling gives [97.67%, 100%] for the VM conditional
hit rate. It returns [100%, 100%] when all called rows in all sampled
corpora are correct, as for W3 and W6. Such a resample cannot generate
an unseen failure. With only one contributing corpus the interval is
undefined. Concentration matters more than those degenerate intervals.

## Close to parity

Close means max(R, 1/R) ≤ 1.10. In the following table the subset is
chosen by the **observation**. Indented rows are subsets, never extra
tests. The VM triangle includes all three pair types at the same
thread count and chunk size.

| Comparison | n | Resolved | Correct if forced | Correct / called | Abstain | Resolved calls | Ratio error |
|---|---:|---:|---:|---:|---:|---:|---:|
| W3 M3a vs M0 | 4 | 4 | 4 | 2/2 | 2 | 2 | 7.51% |
| W6 valid routes | 104 | 95 | 91 | 4/4 | 100 | 4 | 2.28% |
| ↳ W6 vs W3/W5 high, stream | 48 | 43 | 39 | 2/2 | 46 | 2 | 3.21% |
| ↳ W6 vs W3, fresh guard | 56 | 52 | 52 | 2/2 | 54 | 2 | 1.92% |
| New VM | 140 | 45 | 101 | 6/6 | 134 | 3 | 3.49% |
| ↳ VM stream triangle | 53 | 17 | 38 | 2/2 | 51 | 0 | 3.96% |

The 95% Wilson intervals on measured-close calls are [34.2%, 100%]
for W3, [51.0%, 100%] for W6 and [61.0%, 100%] on the VM. The four W6
calls span just two corpora. The six VM calls span four. On the VM,
only 45 of 140 close measurements resolved. The two close stream
triangle calls are W5 high-thread against W3 on `test5-object` and
neither measurement resolves. Among **all** resolved close rows,
the forced signs score 85/95 on W6 and 37/45 on the VM. These include
rows on which the actual rule declined to choose.

Selecting by **forecast** instead gives a different set.

| Comparison | n | Resolved | Correct if forced | Correct / called | Abstain | Resolved calls | Ratio error |
|---|---:|---:|---:|---:|---:|---:|---:|
| W3 M3a vs M0 | 8 | 8 | 4 | — | 8 | 0 | 12.53% |
| W6 valid routes | 118 | 109 | 98 | — | 118 | 0 | 2.96% |
| ↳ W6 vs W3/W5 high, stream | 58 | 53 | 43 | — | 58 | 0 | 4.61% |
| ↳ W6 vs W3, fresh guard | 60 | 56 | 55 | — | 60 | 0 | 2.28% |
| New VM | 148 | 54 | 109 | — | 148 | 0 | 3.82% |
| ↳ VM stream triangle | 48 | 15 | 33 | — | 48 | 0 | 4.16% |

A high success rate on called rows says little about close decisions
when every forecast-close comparison is skipped. The largest source
of uncertainty on the 144 W6 abstentions was calibration prediction
error on 76 rows and the common alignment allowance on 68. The
corresponding VM counts were 100 and 80. This classification uses
the largest individual log contribution. It does not say that the
other contributions were negligible.

## Direct physical comparisons

| Comparison | n | Correct if forced | Correct / called | Abstain | Resolved calls | Wilson 95% | Ratio error | Δ error (pp) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| W6 vs W3, stream | 36 | 26 | — | 36 | 0 | — | 3.65% | 3.76 |
| W6 vs W5 high, stream | 48 | 41 | 2/2 | 46 | 2 | [34.2, 100]% | 7.91% | 8.33 |
| W6 vs W5 direct, stream | 8 | 8 | 6/6 | 2 | 6 | [61, 100]% | 17.17% | 20.49 |
| W6 vs W3, fresh guard | 68 | 63 | 8/8 | 60 | 8 | [67.6, 100]% | 2.28% | 2.32 |
| W6 stored, invalid | 72 | 72 | 72/72 | 0 | 72 | [94.9, 100]% | 9.01% | 13.90 |

The original producer reported LOSS on stream, single and guard.
Stored was INVALID because the A/A precision requirement on panel 47
(`stored-6`, ten threads, 1 MiB against W3) exceeded the available
rounds on both fresh boundaries. The 72 stored rows remain visible
above. They cannot support a reliable ranking claim. This is separate
from scoring whether the model anticipated the direction of a measured
loss. The archived verdicts remain in force.

* Against W3 at equal streaming chunks, the model abstains on all
  36 rows. Against W5 high-thread it calls only `heldout-docs`,
  ten threads, 1 MiB. It forecasts 1.499 [1.222, 1.839]. Measured
  ratios are 1.066 [1.056, 1.077] and 1.073 [1.066, 1.085]. Both
  signs are right. Both measured magnitudes lie outside the forecast.
* The other two close W6 calls are the inclusive fresh guard on
  `binary`, ten threads, 256 KiB. Forecast 0.897 [0.820, 0.982],
  observed 0.910 [0.902, 0.920] and 0.915 [0.901, 0.925]. Both
  favor W3. All eight guard calls come from a single corpus.
* For 28 high-thread stream comparisons at each thread count, forced
  accuracy is 26/28 at four, 15/28 at ten and 26/28 at twenty. The
  [relative work and concurrency breakdown](ATTRIBUTION.md#ratios)
  explains the middle group. Forcing every skipped choice would
  incur up to 22.00% excess time on these comparisons.
* The four incorrect forced primary W3 signs are M3a vs M0 on
  `source`, 64 KiB stream at ten and twenty threads in both layouts.
  All four were skipped. The previously reported one-thread stream
  losses are central-sign hits. V5 calls the binary loss and abstains
  on source.

## Direct comparisons on six new VM inputs

| Comparison | n | Correct if forced | Correct / called | Abstain | Resolved calls | Wilson 95% | Ratio error | Δ error (pp) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| W6 vs W5 high, stream | 34 | 30 | 8/8 | 26 | 8 | [67.6, 100]% | 3.28% | 3.41 |
| W6 vs W3, stream | 34 | 30 | 16/16 | 18 | 16 | [80.6, 100]% | 8.04% | 9.72 |
| W5 high vs W3, stream | 34 | 27 | 20/20 | 14 | 18 | [83.9, 100]% | 7.50% | 10.96 |
| W6 vs W3, fresh | 44 | 37 | 16/16 | 28 | 16 | [80.6, 100]% | 6.92% | 10.92 |
| W6 vs W5 ablation, fresh | 44 | 40 | 16/16 | 28 | 16 | [80.6, 100]% | 3.05% | 3.23 |
| W3 quarter vs W3 | 12 | 12 | 12/12 | 0 | 10 | [75.8, 100]% | 8.65% | 7.87 |
| W3 quarter vs W6 | 10 | 10 | 6/6 | 4 | 6 | [61, 100]% | 8.36% | 4.00 |
| W6 quarter vs W6 | 10 | 8 | 6/8 | 2 | 8 | [40.9, 92.9]% | 7.87% | 7.05 |
| W5 direct vs BCE | 36 | 21 | — | 36 | 0 | — | 4.64% | 4.71 |
| W5 direct vs W3 | 36 | 36 | 36/36 | 0 | 36 | [90.4, 100]% | 5.68% | 9.35 |
| W5 split vs direct | 36 | 36 | 28/28 | 8 | 28 | [87.9, 100]% | 4.42% | 6.44 |
| W5 split vs W3 | 36 | 36 | 26/26 | 10 | 26 | [87.1, 100]% | 8.59% | 14.62 |
| W3 M3a vs M0 | 36 | 36 | 30/30 | 6 | 30 | [88.6, 100]% | 13.11% | 20.34 |
| Small-input bypass vs W3 | 2 | 2 | 2/2 | 0 | 2 | [34.2, 100]% | 10.73% | 22.40 |

The direct, split and broad controls make up many of the calls. For
the three stream triangle edges alone v5 calls 44/102 and is correct
on all 44 raw signs, 42 resolved. Requiring **two direct wins** leaves
8/34 selected triples, all correct and resolved. Those eight represent
four settings on only two inputs, `test5-interleave` and `test5-noise`.
A winner resolves in 18/34. The forced winner is right in 29/34 and
all three forced signs are right in 24/34. Maximum forced winner
regret is 7.38%. A single high-scoring edge cannot certify a winner.

### Both VM call errors

W6 256 KiB vs W6 1 MiB on `test5-noise`, four threads, forecast
1.165 [1.047, 1.298]. Measurement is 0.730 [0.686, 0.826] in default
and 0.711 [0.677, 0.749] in JCC. Choosing 256 KiB costs **36.98% and
40.72%** extra. The ratios remain below one when any matched cluster
is omitted. All 52 frozen VM scenarios favor the same wrong chunk size. The forecast errors combine rather than cancel.

The smaller chunks create 24 surviving chunks instead of six. The
model expects about 11% more busy work and enough additional
parallelism to win. Reported process CPU rises about 38% with nearly
unchanged CPU per wall. The [VM clock controls](CLOCK_RESULTS.md)
show that this reading is sensitive to short worker lifetimes. It
cannot identify the relative work penalty. The two wall-time losses
are independent of this limitation. See [attribution](ATTRIBUTION.md) and the
[omission check](STABILITY.md). The Wilson interval for the 6/8
quarter-size W6 calls is wide. The 75% point result fails the 80%
directional criterion on that family. The corpus interval is [25%, 100%].
No threshold was selected using these two misses.

Two later [local diagnostics](CHUNK_RESULTS.md) reproduced the reversal
with the reference executable. Smaller chunks save time on discovery
and the first chunk. The rest of the call costs an extra 239–245 µs
in a reporting build, versus 17 µs predicted. The loss persists across
three new seeds and with no direct suffix decoding after chunk zero.
The additional measurements are excluded from all scores.

## Cross-panel controls and three-way comparisons

[These rows](../evidence/v5/readback/exploratory.tsv) have independent
batches on the two sides. A shared W6 reference reuses the same data and cannot turn these into
matched W5/W3 comparisons.

| Comparison | n | Correct if forced | Correct / called | Abstain | Resolved calls | Wilson 95% | Ratio error | Δ error (pp) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| W5 vs W3 by control medians | 30 | 26 | 4/4 | 26 | 4 | [51, 100]% | 4.82% | 4.21 |
| W5 vs W3 via W6 | 30 | 26 | 4/4 | 26 | 4 | [51, 100]% | 3.54% | 3.43 |
| W3 quarter vs W3 | 12 | 12 | 8/8 | 4 | 8 | [67.6, 100]% | 4.14% | 5.18 |
| W3 quarter vs W6 | 12 | 10 | 4/4 | 8 | 4 | [51, 100]% | 3.87% | 4.77 |

Of the 18 frozen high-thread triple settings, 15 have both direct
W6 comparisons. `source` at four, ten and twenty threads is missing.
Three additional `heldout-docs` settings have direct comparisons outside
those frozen triples. Keep those direct observations in the W6
registration only. Across the 30 available setting-layout positions
W6 beats both opponents on six raw signs, four resolved. The forced
forecast predicts 16 such wins, including all six. The banded rule
predicts **no** double wins. A W3 or W5 winner would require an additional direct comparison.

Comparing the W5 and W3 controls directly across those different
batches gives 16 measured-close ratios and zero calls among them.
Using (W3/W6)/(W5/W6) instead changes no signs. It changes the
close count to 17 and one measurement becomes unresolved. The two
methods reuse observations. The two quarter-size comparisons in the
table cover only the two Wikidata inputs. The [earlier W3 chunk
diagnostic](QUALIFICATION.md) remains separate.

## Matched comparison with CP11

An exact endpoint and layout join gives 252/298 [direct rows](../evidence/v5/readback/cp11.tsv).
The [other 46](../evidence/v5/readback/cp11_missing.tsv) are 24 quarter
comparisons, six W6/W3 streams, four fresh guards and twelve low-thread
W5 direct comparisons. Missing and abstained are different states.

| Policy | Rows | Correct if forced | Correct / called | Abstain | Median ratio error | Measured inside ratio band |
|---|---:|---:|---:|---:|---:|---:|
| CP11 | 252 | 186 | 166/194 | 58 | 18.48% | 188 |
| v5 | 252 | 234 | 154/154 | 98 | 10.99% | 164 |
| CP11, measured close | 74 | 17 | 5/27 | 47 | 6.03% | 45 |
| v5, measured close | 74 | 68 | 4/4 | 70 | 1.99% | 74 |

The additional 40 abstentions accompany 28 fewer incorrect calls and
12 fewer correct calls. Paired interval coverage drops overall. V5's
four close calls on this subset are all on one corpus. The broad
W3 comparison accounts for 146 of the 154 v5 calls. This subset offers little evidence for making close choices on new files.

## Stability of the evidence

| Study | A/A rows | Median absolute A/A deviation | p95 | Above 8.5% | Observed sign changes across layouts |
|---|---:|---:|---:|---:|---:|
| W3 | 160 | 0.14% | 0.93% | 0 | 0/80 |
| W6 | 232 | 0.24% | 1.27% | 0 | 2/116 |
| VM | 36 | 3.81% | 7.96% | 1 | 19/202 |

No cross-layout sign change was called or resolved on both sides.
The largest VM A/A deviation was 8.97% on the JCC `test5-events`
fresh 4 KiB call. Its interval includes parity. Preserve all
[controls](../evidence/v5/readback/aa.tsv), including this one.
The producer's A/A precision test is a separate metric.

Spearman correlation of predicted and observed ratios, with
whole-corpus resampling, is 0.904 [0.605, 0.944] for W3,
0.910 [0.690, 0.971] for all W6 routes and 0.951 [0.878, 0.981]
on the VM. In the 84 high-thread W6 stream comparisons it falls to
0.572 [0.205, 0.680]. Among measured-close rows it is
0.717 [0.515, 0.826] for W6 and 0.486 [0.188, 0.800] for the VM.
All six intervals here have 4,096 defined draws. Correlation across
different families can be high even when the ordering within one
family fails. These diagnostics have no role in setting prices or
the decision threshold.
