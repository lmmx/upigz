# Hourly reassessment after C8

16:47 UTC on 1 January 2027. About an hour since the [C8 repeat](C8.md#six-arm-repeat), the last confirmed **speed** advance. An advance here means measured support on calls with the contract and controls intact. Neither a revision, a new journal item, a refusal by the i9 runner nor a task queued for later moves that time. The [first reassessment](C8.md#hour-reassessment-and-a-new-counterexample) preceded the public C3 refusal and C8's confirmation.

## What has changed since then

* [C9](C9.md) trades fewer idle waits for a growing replay queue. It failed on multiple independent parents. No further dispatch tuning. The 65,524 / 51,748 or so fresh output pages are still being written. A1 and the exact capacity witnesses rule out claiming gains by moving their cost before the call.
* [C10](C10.md) priced the former compound implementation with strict original turns. WD 16T stream wall and CPU were worse in D and J. The lost first-pass work shows up in the independent S10 / S1 comparison too. Stop trying to put a width or split test on each turn.
* At 16:16 the new limit counts identified a much smaller population, and the measured WD 16T miss was clear at 16:26. [C11](C11.md) is the one open, priced trial, already frozen and implemented. At 16:43–44 it kept 371,831 / 37,061 three-leading-literal interior matches, needed only 200 / 244 resets, reproduced strict slide records on both files and avoided the ten C3-only errors in the public refusal fixture. Its common path is 15 instructions shorter than C10's. Those observations address a real correctness and mechanism failure. The full paired timing comparison still decides if the trial earns a repeat.
* Keep C8 and R1 as controls. Complete the missing standalone, member and ordinary-consumer checks even if no new candidate qualifies. They may invalidate a putative gain. Keep the declined C3 and C7 controls in their predeclared supplementary comparisons. No physical admission. No new model results at e710914.

## New measurement of an independent replay opportunity

[Worker prefixes](data/c8-prologue.json) at 256 KiB compressed cuts, [price arithmetic](data/c10-remaining.txt). A worker could in principle seed its own output with a 32 KiB window, use the R1 loop immediately, then move the resulting prefix into place. The initial and partial-history cases still need checking, so only count chunks with a complete window and room in the destination. No such speculation was added to the decoder. A separate hypothesis of changing the scope of the output allocation is excluded. The test uses the final live tapes and verified complete output. Prefix counts include 0 / 299 literal-only commands and agree with the earlier independent match census after removing those commands.

| Worker prefix on C8 | WD | Silesia |
|---|---:|---:|
| All commands starting in the first window | 192,738 | 822,342 |
| Actually reaching into prior history | 31,597 | 178,712 |
| Eligible at first entry, until the first long run | 85,833 | 599,155 |
| Eligible with 621 / 1,175 runs including restarts | 189,728 | 816,333 |
| Complete windows in one unbroken run | 14 of 152 | 159 of 259 |
| Added copy MB, seed plus return | 9.97 | 16.99 |

Price the prefix at the release's own earlier 3.53 / 13.28 ms service. Using command fraction as a proxy and halving service on every eligible command is favorable to this mechanism. After the extra transfers at 55 GB/s it gives only **0.61 / 4.53 ms** on one run or **1.56 / 6.28 ms** with restarts. This does not charge any cost for handling the exceptions and it would help only worker replay. The entire WD prefix is far smaller than 5% of WD fresh CPU. Do not prototype it at this price.

## Shorter bit handling

C8's common distance root has 8 Huffman and at most 13 extra bits. It needs 32 bits with lookahead, versus 39 for the secondary case. At the sensitivity in C9 the savings are 1.58 / 4.38 ms summed service. Even four fewer instructions from an ideal mask lowering at 0.35 ns per match would bring that to only **4.96 / 10.67 ms** in one new design. This is at most 1.65% / 2.52% of C8's 4T streaming CPU under these assumptions. To explain a 5% WD improvement at 16T stream or 20T fresh takes 1.54 / 2.01 ns per match in addition to the threshold. No evidence of that saving yet. On C11 the interior already omits this threshold and uses just one ordinary mask. The [prior length and field expansion readback](https://github.com/lmmx/upigz/blob/7f82fe84/research/front/WORK.md) weighs against expecting free extra work from the table. No returning to that cursor or its expansion.

```sh
python3 "$P/prologue.py" "$S" c8 | diff -u "$P/data/c8-prologue.json" -
python3 "$P/remaining.py" c10 | diff -u "$P/data/c10-remaining.txt" -
```

No adding branch percentages. Continue C11 on its specific evidence, including a predeclared repeat if warranted. Check any actually new price or resource result. Absent a substantial priced successor, stop the search and complete verification and handoff. The 90-minute rule excludes a series of substitutions with a small best case. Keep real failed trials distinct from routine integrity checks.

## After the independent C8 repeat

At 17:20 UTC the [second independent comparison](C8.md#independent-target-repeat) showed a real stream improvement from replay on the staged parent, and from the joint source over the identical release controls. Treat that as the last confirmed gain. Keep its ordinary-build, one-worker, capacity and shared-caller caveats. The subsequent C12 and C13 attempts both failed. The later timing-model results constrain which mechanisms are still credible. They do not constitute a speed improvement on this branch.

### Latest physical and branch evidence

At the 18:13 ref check, [#112 at 76fd0dd](https://github.com/lmmx/upigz/commit/76fd0dd) contains the same published #100 price files used in C13. [#113](https://github.com/lmmx/upigz/commit/05ee043) registers the separate 0.1.7 scaling work. Queue and review rules unchanged. There is no candidate timing here from the i9. The [predictor study at a08b515](https://github.com/lmmx/upigz/blob/a08b5154412dd481c0d5b1809cbf0fb66bd5c624/docs/journal/2027-01-01-timing-model/README.md) is on a scratch copy of 0.1.7. Its tokens.rs blob is byte-identical to #100's at c03273d8. Its other changes and timings do not enter our measured effects.

* The history predictor assigns 80% / 87% of first-pass misses to the three literal tests on WD / Silesia. The published estimates if those misses vanished for free are 18.9 / 14.3% less wait at 4 workers, 16.9 / 11.1% at 10. For match-copy length alone the 4T estimates are just 2.3 / .4%, for distance .4 / .7%, and for the mid-refill .2 / 1.0%. The team measured the loop without a literal test slowing down on both files. No repetition of that experiment or refitting of their model.
* **Pack the two leading literal advances in C12 more tightly.** Try to save both copy-and-shift pairs at D offsets 0x15d–0x15f and 0x173–0x176 and the masks at 0x1e7 / 0x1ed by giving literal-only widths the bottom bits and counts the top bits. First give it all six instructions free, including no cost of relocating ordinary length widths and handling exceptions. Against the owner's approximate 12-instruction budget for a 5% benefit, the [C12 path counts](data/c12-paths.txt) imply also removing 86.6% / 103.3% of the net extra stack references on the covered turns, one instruction each. Even assigning *all* of those extra stack instructions zero cost without repacking leaves 15.84 / 18.53 added instructions per turn. That optimistic accounting still omits 13.76 / 26.06 million additional dependent lookups in the full trace as a latency cost. Do not prototype this representation. The branch model and guest listings are different evidence, so these are approximate thresholds.
* **Specialize marker-free spans during handover.** Even a 50% reduction of the full stage including recycling would save only .20 / .20% of predicted 4T stream elapsed, .46 / .76% at 20 and .68 / 1.30% on 20T fresh. Those are the published #100 scheduler sensitivities, with a known tendency to overestimate 20T savings. The C8 medians from the C13 comparison are 1.93 / 3.02 ms of summed handover on 256 KiB cuts. A faster copy of only the concrete spans cannot be priced at the full stage. Keep partial-history semantics unchanged.

### Decision at approximately 18:20 UTC

About an hour since the 17:20 stream confirmation. No new confirmed advance. The [C13 outcome](C13.md#six-source-result) and [block separation](PREFIX.md#block-readback) narrow the remaining opportunities. None has a credible price for another material full-call increment. Close implementation here, without spending a further half-hour on small substitutions. Finish the predeclared controls and verification. An additional recording or administrative change does not move the stopping clock.

[Reproducible prices](data/c13-followon.txt) use C8 in the most recent six-arm comparison. In ms of CPU, 5% of WD stream 4T, stream 16T and fresh 20T costs 14.91, 17.30 and 22.29. Silesia costs 22.29, 30.08 and 33.90. These thresholds size the opportunity. They cannot predict an elapsed ratio. The current median diagnostic C8 pass costs 214.23 / 264.27 ms at 256 KiB, with large variation. The hurdle at 16T stream is about 8.1% / 11.4% of that phase, or 30.7% / 42.8% of the more expensive complete replay path if attacking replay alone. At 20T fresh it is 10.4% / 12.8% of the first pass or 39.6% / 48.2% of worker replay.

* **Keep C8's skipped path and build C13 entries in place.** Even eliminating the entire cost outside the hit-bearing blocks leaves a 19.28 ms median Silesia credit before construction, and essentially zero WD credit. Eliminating the copies alone costs much less than eliminating all construction. There is no basis for a new threshold or a heavier checked-tail path.
* **Try to remove byte replay stores when the literal count is zero.** Even granting every ordinary match a completely free 32-byte literal transfer would remove at most 309.5 / 575.1 MB of stores. At 50 GB/s the scale is 6.2 / 11.5 ms. Most commands still need some literals. A fresh binary decision on each command has to pay for itself. Shortening the first replay window and repairing speculative match stores were already rejected on their measured prices. Leave R1 intact.
* **Send different sources to different APIs.** The repeated R1-only fresh comparisons are useful, especially on WD. Against R1, C8 is mixed on 20T fresh. There is no measured 5% staging penalty in both layouts to recover by introducing a separate worker path. The existing paired factorials give an isolated source for review without a new dispatch rule.
* **Fresh page work.** The physical price is material but preserving an exact newly allocated output keeps the first writes inside the call. No time credit for a reused buffer or an earlier prefault. The previous large-page effort also failed a repeatable constrained-memory test. Neither moving the clock nor duplicating the other workstreams is a candidate here.

The [cost arithmetic](followon.py) uses the published #100 scheduler account and compares matched input sizes. The stage times are scale estimates and the hit census is on block starts. Four worker full calls use 1 MiB pieces. The 10/16/20-worker calls take 256 KiB pieces on both large single-member inputs.

```sh
python3 "$P/followon.py" | diff -u "$P/data/c13-followon.txt" -
```

### Reviewed costs, read at 18:31 UTC

The [independent review of the branch study at 6815a8e](https://github.com/lmmx/upigz/blob/6815a8ef40fffd556748c125a06833e05e79f36e/docs/journal/2027-01-01-timing-model/README.md#which-branch-pass-1-guesses-wrong-and-why-a-loop-without-it-didnt-pay) corrects the earlier a08b515 estimates above. The fixed predictor omitted table construction. Literal decisions account for 80% / 87% of the **simulated** misses, about 70% / 84% of the full i9 count. The corrected upper bounds for streaming are 16.7% / 13.7% at 4 workers and 14.1% / 11.1% at 10. At four workers, removing misses on copy length, distance and the middle refill is worth at most 2.0% / .4%, .3% / .7%, and .3% / .9% respectively. This is a bound for the measured sites. A different algorithm could have a different cost.

The owner now estimates approximately **eight** additional instructions per turn for a 5% reduction across all four cases. [Apply that budget](data/c13-budget-review.txt) to the same static path counts, keeping the 12-instruction calculation above as the original readback. Even after the six free removals it requires 111.4% / 128.4% of the extra stack operations to disappear. Removing all of those would still leave 9.84 / 12.53 extra instructions, ignoring latency. No new candidate follows from this tighter bound. The measured calls and the earlier forecasts remain unchanged.

```sh
python3 "$P/followon.py" --review | diff -u "$P/data/c13-budget-review.txt" -
```

The [separate 0.1.8 qualification readback](https://github.com/lmmx/upigz/blob/a0a0f05233a8eafa0ff10eb77b96a404bb576730/docs/journal/2027-01-01-i9-qual-0.1.8/result.md) measures that combination on published 0.1.7. In particular 0.1.7 changed the group copy primitive that R1 calls. C8 uses the original #100 primitive throughout. None of the newer release results can be applied to this source. Timing note for the stopping rule — WD stream was observed during the 17:19–17:26 UTC target recording. The last full target comparison ended at 17:26:02. The conservative clock above uses the earlier observation and remains unchanged.

The 18:51 UTC readback of [master at ee213a2](https://github.com/lmmx/upigz/tree/ee213a2d53ad48574c244a8fdf73a7f264b7b622/research/timing_model/published) confirms that all five #100 i9 price, account, score, exposure and cause files still have the Git blob IDs of 49c3fae. The revised [branch study](https://github.com/lmmx/upigz/blob/ee213a2d53ad48574c244a8fdf73a7f264b7b622/docs/journal/2027-01-01-timing-model/README.md) is now on master. The [performance ledger](https://github.com/lmmx/upigz/blob/ee213a2d53ad48574c244a8fdf73a7f264b7b622/docs/journal/2027-01-01-performance-research/README.md) now also records gains on a different ordinary consumer from the 0.1.7 release. The G control in this study still measures a dependency on the original 0.1.6 plus only the changes named here. No transfer of the newer release effects or new price calibration.
