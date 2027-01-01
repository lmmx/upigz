# Choice before confirmation

[Eight pairs](data/ablation.txt) using the [original rule](SCREEN.md).
On 20 workers, ordinary and aligned layouts, plain advice gave wall ratios
0.916 and 0.800, CPU 0.874 and 0.786. Shared touch gave wall 0.939 and
0.841, CPU 0.882 and 0.806. All four primary wall intervals span parity.
Worst individual 20-worker calls over the layouts were 637 ms base,
501 ms hint, 658 ms shared. The J maxima alone favor shared (455 vs
501 ms). There is no persuasive evidence for better tails with gates.
Do not infer repeatability from this small, noisy sample.

At 10 and 16 workers both wall point estimates favor sharing against
plain advice. Retain also the 4-worker D result where shared loses much
of the advantage and the 16-worker J result where plain advice is 5.2%
slower than release. At 20 both avoid roughly 64k minor faults per call.
Even the simpler mechanism reduces median release to about 1 ms from
13–15 ms. That is outside the API wall ratio.

Select **hint alone** for confirmation on the primary metric and for the
smaller implementation. Keep the same binaries as ablation. The independent
confirmation includes an identical duplicate as planned. Seed 905, 16 mirrored
triples. Breadth seed 906, four mirrored pairs. A separate Linux per-child
THP-disabled control uses seed 907, eight mirrored pairs, fresh at 4 and
20 workers in both layouts on Wikidata. The latter tests the mechanism
and fallback, not a substitute for a missed primary. No omission of the
eight-pair screen. Run other checks separately from all timing.
