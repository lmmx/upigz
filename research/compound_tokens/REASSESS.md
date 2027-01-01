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
