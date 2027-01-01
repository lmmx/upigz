# One commit per literal run in a turn

[Decision fixed before this experiment](https://github.com/lmmx/upigz/pull/2#issuecomment-8268617712). Diagnostic, 1 January 2027. Cut off at 01:04:56 UTC.

The [matched confirmation](data/confirm.jsonl) of 1c7f3cb gave 0.9292 D and 0.9131 J at 16 workers. [Isolated](data/confirm-stages.txt) Wikidata first pass 208.994 vs 213.345 ms, replay 58.937 vs 68.062 ms. Inputting these service ratios gives a median 1.056 ms saving, 37.4% of the target. The [earlier price](BROADCAST.md) expected 2.29 ms. The saving from the repeated lookups almost disappeared. Simulated first-pass instructions exceed even the 0.1.5 count, and the three conditional misses hardly moved.

## The missing charge

Read the ordinary release listing with `objdump -Cd -Mintel --no-show-raw-insn "$S/bin/combo-D"`. In TokenDecoder::body, the first literal hit at 0x792d0 still loads both vector length and capacity, subtracts, branches, swaps the payload bytes, computes the minimum length, stores it back, checks both ends of a ring slice and writes each zero-extended symbol separately. The second (0x79463) and third repeat most of it. Across 14.99M literal actions, the second and third sites execute about 7.45M times combined. This work sits between dependent loads. Over 30 instructions for an ordinary first emission against 7–8 for the actual index/load/consume. Scalar history alone had a 12.6% perfect-oracle saving. The literal lane is coupled to the ring.

## Forecast before editing source

Eliminate the repeated commits. Accumulate up to six neighboring literals in one register, emit one eight-byte word and its widening once per turn containing literals. Store the joined payload in byte order in the lookup entry. Count using the two high bits. Carry one literal cursor across blocks, expose only its live prefix when returning tokens. Fallibly initialize the **additional** stripe extent only, with no second allocation. Preserve the original match, command and error paths. Keep the ordered subtable and slow tail. No branch reduction assumed. A command slab alone would replace one capacity check with one index check plus about 53 MB of initialization, so leave that lane alone.

* Delete 7.45M redundant commits at about 25 instructions each. Save about 9 more from 7.5M surviving commits through the cursor and ordered payload. Charge six instructions per concatenation, about 32.4 MB initialized at 153 chunks, and roughly 90 MB extra logical stores across both lanes (eight vs two elements at half the frequency). Price 170–210M net instructions at three per cycle relative to 1.76G in the body. Induced register spills, code placement, a new count dependency and extra first touch could erase this. Do not credit the unachieved branch saving again.
* Freeze 12% shorter P1 vs published (10% vs 1c7f3cb), replay ratio 0.866 unchanged, handoff unchanged. [Scenario result](data/emit-model.json), field `measured` is the **assumed** input pair 0.88 and 0.866 here. Savings 3.03/2.44/2.37 ms at 10/16/20. At 16 the forecast is 11.80 GB/s with a range of 1.95–3.02 ms saved. 12 needs near the favorable end.
* Require at least a further 5% isolated first-pass gain on Wikidata and supporting wall and CPU before any extended guard. Compare fresh, matched release diagnostics against both earlier sources. Keep the old guard cells. Stop this extension on a miss.
