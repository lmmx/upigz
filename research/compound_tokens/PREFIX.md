# What is still worth testing after the literal decision?

C8 is the last confirmed joint source. The new 24-pair factorial supports replay added to staging at WD 16T, with the staging increment relative to R1 still open. The first C12 results at WD stream 16T, fresh 20T and Silesia fresh 4T already miss the stated both-layout condition against C8. Complete the original evaluation. The [compiled path debit](C12.md#cost-visible-in-the-compiled-loop) suggests looking for a *removed* dependent lookup without additional provisional stores. This investigation counts opportunities on unmodified C8, separately from C12's comparison.

## Three distinct alternatives

1. **Complete three ordinary literals in one read.** [New trace](data/c8-prefix-mix.json) on the release turn boundaries. Of 5,497,107 / 5,957,123 pure turns on WD / Silesia, precisely zero whole triples fit in the existing 11 bits. At 13 bits, only 267,922 / 311 fit. Even two avoided reads at 3 ns each would save only 1.61 / .002 ms before construction. The 15-bit alternative would cover 2,951,003 / 44,717 but require 128 KiB of dense root entries, one complete build per block. At even .12 ns per slot the WD build alone would cost 30.0 ms vs 17.7 ms gross. No decoder implementation.
2. **Fill the symbolic history from the staged tape after each batch.** This avoids alternating symbolic copies and the literal loop. [The physical 256 KiB probes](C12.md#subsequent-published-prices) save 32.92 / 45.16 ms by dropping history altogether. With 9.67 / 17.97 million commands, the maximum affordable separate traversal is 3.40 / 2.51 ns per command, including literal widening, overlap, resets and all copies. The measured worker replay *without CRC* on the same cuts takes 4.16 / 3.29 ns per command and uses one-byte destinations. It also does extra work at the start of a piece. Even at 70% of that cost the net saving is 4.73 / 3.82 ms before scratch and partial runs. The [older whole-chunk decoupling trial](https://github.com/lmmx/upigz/blob/8251ace/research/w6_candidate/sftok_parplay/PLAIN_LANGUAGE_SUMMARY.md) also weighs against this. Leave the fused pass in place.
3. **Take a length and its following distance prefix together.** [The earlier estimate](C4.md#three-approaches) used the old compound table's *remaining* width after a possible literal. Here the original singleton turns on C8 put all eleven bits at the disposal of the length. The new trace counts any length whose code and extra bits plus a primary distance Huffman code fit in that prefix. Distance extra bits are still taken from the bit register. A match can be preceded by zero, one or two ordinary literals and does not move to another turn. Any fast case must preserve ordinary reserve and physical tail behavior.

| Complete at this many input bits | WD length and distance prefix | Silesia | WD including all distance extra bits | Silesia |
|---|---:|---:|---:|---:|
| 11 | 5,701,861 | 15,695,131 | 58,521 | 915,937 |
| 12 | 6,903,448 | 16,649,957 | 202,960 | 1,218,542 |
| 13 | 7,910,633 | 17,223,783 | 467,903 | 1,695,205 |

These are different populations from the 4.20 / 12.27 million standalone opportunities available to C2. At the current root width a separate fit test on every match misses the two-bit predictor proxy 4.05 / 2.44 million times. At 2 ns saved per lookup and 4 ns per miss, the gross result before building tables is **−4.80 / +21.62 ms**. A universal test still offers no good reason to regress Wikidata. No choice made on these counts alone.

```sh
python3 "$P/prefix_mix.py" "$S" | diff -u "$P/data/c8-prefix-mix.json" -
```

## Price block selection before any implementation

Test analytically whether *a small number of dense blocks* hold enough opportunities and whether the same decision could subsume the distance and length checks in the copy. Weight the 2,048 root indices uniformly. For each block find the fraction of primary length indices that would qualify. Inspect cutoffs of 0, 50, 67, 75, 80 and 88 percent, set before counting. Use the real C8 sequence to price the resulting extra dispatch, distance escape and mid-refill branches and the two copy tests (distance below 16, length above 64 on the far route). A skipped block must not acquire another decision on each match. Do not give the projection credit for secondary roots, a missing table build, or final command extra bits still to be read.

* Compare unrestricted prefix eligibility with lengths through 64 and distance base at least 17. The latter could use a tagged 32-bit word and omit two copy tests. Restrict separately to at most 23 bits total including distance extras. That would leave eleven bits available for the next root after two 11-bit literals from 56 live bits. A final subset limits length and extra bits to seven. Both latter restrictions could lower implementation cost.
* Relative to the [published 8.97 ns per command](data/i9-prices.json), debit and credit terms independently. Use 1.2 / 2.0 / 3.0 ns for avoided dependency and instruction work, another .65 ns on the short far forms, .25 / .15 / .08 ns per participating match, 5 / 4 / 2 ns per net new two-bit miss. Use .50 / .25 / .12 ns per selected root slot plus 2 / 1.25 / .75 ns per primary length slot for expansion. Charge .10 µs per block for screening when used, the expected price of classifying at most 29 length and 30 distance codes once from the header. The private census can count the exact fraction more expensively. The production route must pay for selection. Keep the prices as explicit sensitivities. Branch guesses, the actual expansion cost, extra instructions and compiler spills can change the sign.
* Look for a material service saving on at least one file with no substantial modeled regression on the other. Reject if all cases are weak or depend on a free builder. Keep the contract and original table for tails. These counts alone are neither a forecast freeze for a decoder nor any approval to use the shared machine.

### Updated limits on forecasts

The [i9 study review at 948daea](https://github.com/lmmx/upigz/blob/948daea/docs/journal/2027-01-01-timing-model/README.md#the-i9-016-the-model-passes-on-all-8-files), seen at 17:34 UTC, changes no underlying prices. Its added-work median error at 4 / 10 / 20 workers was 6 / 7 / 27%. At 20 it tended to overstate savings, and the command contract was never validated by added work. Just one of ten 20-worker first-pass cells met its branch rule. The earlier 20-worker half-stage examples in C12 are sensitivity illustrations only. Neither proxy misses nor instruction counts alone imply a speedup. Use actual full public calls.

[The 0.1.7 scaling review](https://github.com/lmmx/upigz/blob/7030166/docs/journal/2027-01-01-i9-release-0.1.7/review.md) and [the 0.1.8 registration](https://github.com/lmmx/upigz/blob/742b0b1/docs/journal/2027-01-01-i9-qual-0.1.8/registration.md) are for other sources. No physical measurement from them enters any comparison. Leave those studies and their queue alone.

### Selection result

[Frozen measurement and pricing procedure](https://github.com/lmmx/upigz/commit/77a536a) • [real turn counts](data/c8-joint-mix.json) • [all prices](data/joint-price.txt). Count the two-bit proxies in time order for each decision. A primary length table slot denotes one possible eleven-bit window and only its assigned distance Huffman prefix has to fit. No new lookup implementation in this probe. Net positive figures indicate **summed service saved**, in ms.

| Scope | WD central | Silesia central | Silesia conservative | Silesia optimistic |
|---|---:|---:|---:|---:|
| Full prefix, all blocks | −15.61 | 17.12 | −2.47 | 39.59 |
| Length ≤64, base ≥17, all blocks | −12.68 | 24.56 | 5.14 | 47.03 |
| Same, 80% threshold | −.73 | 23.14 | 7.60 | 41.06 |
| **Also ≤23 bits including extra fields, 80%** | **−.74** | **21.82** | **6.55** | **39.57** |
| Same, maximum seven length bits, 80% | −.74 | 21.39 | 6.27 | 39.04 |

Prefer the 23-bit form to keep the succeeding 11-bit root available without any additional test or refill on a hit. That certainty costs about 1.32 ms of estimated Silesia service compared to the 24-bit hypothesis, less than .11 ns per hit. Avoid a new length cutoff. The 75% threshold on the same form buys .9 ms more on Silesia at a worse conservative WD price of −1.52 ms. At 88%, more than half of the eligible Silesia matches disappear. Use 80% to limit exposure on the primary file.

The chosen form should use 51 of 7,632 WD blocks and 2,253 of 3,296 Silesia Huffman blocks. Eligible root slots in selected blocks 39,797 / 1,501,700 of 48,495 / 1,722,233 length indices, tested matches 96,545 / 14,281,295, hits **77,467 / 12,511,274**. Net additional proxy misses .020 / 1.389 million including the changed fallback paths. The 0.906 ns Silesia break-even assumes 3.64 ms total screening and construction cost. In particular the builder must not do a full table scan on each rejected WD block. This file-specific asymmetry is the new evidence missing in C4.

```sh
python3 "$P/joint_mix.py" "$S" | diff -u "$P/data/c8-joint-mix.json" -
python3 "$P/joint_price.py" | diff -u "$P/data/joint-price.txt" -
```

## Identify the cost of building the joint entries

The [C13 path walk](C13.md#compiled-paths-before-measurement) showed that even skipped blocks gain instructions. The first public Silesia 4T stream direction runs against the forecast despite the precise hit count. Before charging the whole shortfall to the lookup or to the builder, split the stage by the actual decisions. This diagnostic has no role in selecting cells for a repeat.

Use [joint_cost.py](joint_cost.py) on the pinned C8 and C13 sources in separate disposable copies. Five mirrored pairs per file, seed 51613, same 256 KiB cuts and checks as service.py. Check every Huffman block's starting bit position and the complete C13 selection sequence across runs. Apply the C13 decisions to C8 **offline**. C8 executes its own unmodified table construction. Sum headers including classification, skipped bodies and selected bodies, with separate nested timing for C13's copying and expansion. Observe the finished table before stopping that timer. Keep whole-file times and verify the full output, cuts, history and CRC. Prices from matching instrumented builds are approximate. A timer and its effect on layout are part of this diagnostic. Use uninstrumented full calls for decisions.

A credible in-place successor would need real savings inside the selected bodies before construction. Count at most the difference there. Even free table construction and free screening cannot turn a loss in those bodies into a material win. Discard elimination of the two copies alone if too small at the measured widths. Do not retune the threshold.

```sh
for a in c8 c13; do python3 "$P/joint_cost.py" "$S" --build "$a"; done
taskset -c 2 python3 "$P/joint_cost.py" "$S" > "$S/results/c13-cost.json"
python3 "$P/joint_cost.py" "$S/results/c13-cost.json"
```

### Block readback

[Frozen at bdb3e52](https://github.com/lmmx/upigz/commit/bdb3e52) • [observations](data/c13-cost.json) • [readback](data/c13-cost.txt) • [reprice](data/c13-followon.txt). All 40 complete checked decodes used the same block positions within each file. The decision hashes include every start and flag. For each arm, pair the first observation with the other arm's first and the second with the second within each mirrored round. Report medians of the ten signed differences in **summed ms**, C13 minus C8. Columns need not add exactly. Build is part of selected, and selected without build is a diagnostic subtraction.

| Input | Headers | Skipped body | Selected incl. build | Of which build | Selected without build | All measured regions |
|---|---:|---:|---:|---:|---:|---:|
| WD | +1.788 | +9.188 | +.352 | +.317 | +.024 | +13.371 |
| Silesia | +.428 | +1.074 | −10.469 | +8.609 | −19.275 | −8.983 |

The C13 match words are useful on Silesia. In the selected bodies before charging construction C13 took less time in 10 of 10 comparisons, by 5.82–96.50 ms. The variability is large and there are only five mirrored rounds. Including construction the count drops to 8 of 10, then to 7 of 10 across the whole measured region. WD's skipped blocks alone were slower in 8 of 10 measurements. Neither a precise time per instruction nor a public-call improvement follows. The compiled overhead on skipped blocks and the setup cost are both consequential.

* The measured 8.61 ms building the Silesia tables is more than twice the original 3.64 ms budget **including** the screening. Removing two full copies of each table would remove 42.21 MB of stores, worth .84 ms at the original 50 GB/s price, assuming the binary performs both. An in-place builder still has to fill 1.50 million new words and keep the checked tail exact.
* Even assuming the entire screening, skipped-block penalty and table work could be free, the selected-body median saves about 1.54 ns per Silesia hit. The 4T streaming CPU hurdle is 1.78 ns per hit on the latest measured C8, or 22.29 ms. At 16T streaming and 20T fresh the hurdles rise to 30.08 and 33.90 ms. WD only gets 77,467 hits. To save 5% of WD 4T streaming CPU they would need to save 192 ns apiece, over twenty times the whole published fitted command term. No in-place successor or cutoff change on this evidence.
* The 5% comparison is a scale for useful work. It does not assume CPU time maps one-to-one to elapsed time. The [paired public-call rule](C13.md#six-source-result) is decisive.

```sh
python3 "$P/joint_cost.py" "$P/data/c13-cost.json" | diff -u "$P/data/c13-cost.txt" -
python3 "$P/followon.py" | diff -u "$P/data/c13-followon.txt" -
```
