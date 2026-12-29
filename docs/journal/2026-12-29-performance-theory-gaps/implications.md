# What it implies for upigz

*Origin: Claude chat, 29 December 2026, written after the 11:55am response ([README](README.md)). Read against master at
`5f336fa`, and the performance interface on `research/cfar-v5-cp72` at `8b80db90`. Advisory: nothing here is registered or
queued.*

**The most useful step is to let the performance interface state a probability where it now abstains.** v5 abstained on 144
of 160 valid W6 comparisons on the i9, yet the sign it withheld was right on 122 of those 144. It is a poor clock and a
useful judge, and it is being scored mainly as a clock.

| order | investigation | cost | what it decides |
|---|---|---|---|
| 1 | [Probabilities in place of abstentions](#1-probabilities-in-place-of-abstentions) | existing records, then W5's queued run | what to run next |
| 2 | [Model the i9 gap, don't refit prices](#2-model-the-i9-gap-dont-refit-prices) | existing records | whether wall forecasts can be rescued |
| 3 | [Void one price, not the whole calibration](#3-void-one-price-not-the-whole-calibration) | a protocol change | whether the next calibration attempt yields anything |
| 4 | [Tie the Lean costs to the decoder](#4-tie-the-lean-costs-to-the-decoder) | a small proof | whether the cost theorems say anything about execution |
| 5 | [Price the per-chunk choice of form](#5-price-the-per-chunk-choice-of-form) | paper, from the census | whether the design space is finished |

## 1. Probabilities in place of abstentions

**What is known.** [rescore.py](rescore.py) fits one slope (0.73) and one noise term (0.066) to v5's 180 abstentions on the
VM. It then scores the i9 abstentions, which the fit never saw.

| | right signs | always picking the commoner winner | Brier score (a coin scores 0.25) |
|---|--:|--:|--:|
| VM, in sample | 139 of 180 | 111 | 0.174 |
| i9 W6, valid routes | 122 of 144 (85%) | 74 | 0.160 |

**A check on a run neither used.** The repaired M3a run of 28 December compared 256 KiB with 1 MiB chunks. v5 had frozen
forecasts for the Wikidata cells, as 1 MiB time over 256 KiB time:

| cell | v5 | shrunk by 0.73 | measured |
|---|--:|--:|--:|
| wd-64, 10 threads | 1.454 | 1.313 | 1.372 |
| wd-64, 20 | 1.258 | 1.182 | 1.424 |
| wd-256, 10 | 1.228 | 1.161 | 1.300 |
| wd-256, 20 | 1.278 | 1.196 | 1.306 |

All four signs are right. **The shrink factor is not:** it makes three of the four sizes worse. So the direction transfers
better than the factor does, and 0.73 should be read as a property of close calls.

**Other limits.**

- The W6 comparisons cover seven corpora, with layouts and output boundaries repeated. Resampling whole corpora gives 78 to
  92% for the hit rate.
- The stated confidence is uneven. Where it said 83%, it was right on 9 of 14.
- The VM can be wrong about the i9 in sign. In the same M3a run the VM had 256 KiB slower on the three files that aren't
  Wikidata, and the i9 had it faster on all three.

**The investigation.** `bench-i9-w5` is queued, and its evidence had not been filed when this was written.
[w5-forecasts.tsv](w5-forecasts.tsv) holds a probability for each of the 15 cells in its `direct` and `split` routes on which
v5 abstained. Score them when that run is read back. It costs no extra i9 time.

This is a weak test of direction, because all 15 favour W5. The sizes are the real test: compare the raw and shrunk ratios.

**Stop if** the shrunk sizes are no closer than v5's own, or if several of the 15 signs are wrong. Then keep the sign as a
ranking aid only, and drop the probability.

**What it may be used for:** choosing what to build or run next. The i9 still decides, and the abstention rule stays the rule
for any published claim.

## 2. Model the i9 gap, don't refit prices

**What is known.** v5's median wall error on the primary W3 study is 27%, and every miss outside its band was slower than
forecast. At one and four threads, both the VM forecast and the predicted i9-to-VM ratio were too low on all 160 rows. An
error with one sign, everywhere, is a missing term and not noise.

**Why refitting is the wrong response.** When a model leaves something out, fitted parameters absorb it. They then look
precise, and mislead on the next machine or route. That is the finding on model discrepancy cited in the response.

**The investigation.** Leave the prices alone. Add one explicit multiplier for the gap, by output boundary and thread count,
fitted on one i9 study and tested on another. The primary W3 study and the W6 archive are both already read.

**Stop if** a multiplier fitted on W3 doesn't bring W6's median error (22%) under the 15% target. Then absolute forecasts for
the i9 aren't worth more effort now, and the interface should report ratios only.

**Its use is limited either way.** A multiplier shared by both arms cancels in a ratio, so it can't improve section 1.

## 3. Void one price, not the whole calibration

**What is known.** The decoder-free calibration ran cleanly and collected all 2,040 samples. Nine stability and observer
checks failed, so [no price was released](../2026-12-29-i9-independent-result.md). The failures were in the 128 KiB chase, one
signal cell and one clock control.

**That verdict stands,** and nothing should be salvaged from that run. The rule was frozen first.

**The investigation, for the next protocol only.** Declare in advance which checks guard which price. A failed check then
withholds the prices that depend on it, and the rest are released. Some checks must still void everything: the machine's
quietness, the clock, sample completeness, and any control that shows CPU accounting can't be trusted.

**Price the instability too.** The 128 KiB chase took 2.7 to 5.5 ms for identical work at one lane. If physical page
placement causes that, which is not tested, then the honest price is a distribution across processes. A single number with a
tight interval would be wrong even if every check passed.

**A first step without the i9:** apply the proposed dependency map to the spent run's list of failures, without opening its
withheld contrasts, and count how many prices would have survived. If the answer is few, the change isn't worth making.

## 4. Tie the Lean costs to the decoder

**What is known.** `CostSemantics.lean`, on the research branch, defines `resolveLZ77WithCost` as a pair: the result of
`resolveLZ77`, and `lz77Cost` computed separately from the symbols. Its noninterference theorem is proved by `rfl`, because
the first half is `resolveLZ77` by definition.

The conservation theorems are real: they relate counted bytes to the output length. But no theorem says that the decoder
performs the operations counted. The 34-row check against Rust supports that by test.

**The investigation.**

1. Define one ticking interpreter that resolves a symbol and records its cost in the same step.
2. Prove that dropping the ticks gives `resolveLZ77`, and that the ticks it records equal `lz77Cost`.
3. Do the same for token replay, since M3a is the shipped direction.

The existing theorems then carry over. It should be a small proof, as both functions recurse on the same list.

**Then try the Rust side.** `src/fast.rs` already has a `Sym` trait that makes one kernel serve bytes and 16-bit symbols. A
second trait for counted operations is the same technique, and could replace the hand-written distillate for that kernel. Check
the machine code first, and stop if the plain version compiles differently in a way that costs time.

**Aeneas is worth one bounded trial here.** mibz2 set it aside because its hot paths are unsafe. The W6 candidate forbids
`unsafe`. Token replay is a sensible first target. Threads are out of reach, and whether Aeneas accepts that code as written
is untested.

**What this won't do** is improve a forecast. It makes the counts trustworthy, and the errors above are in time, not counts.

## 5. Price the per-chunk choice of form

**What is known.** The response describes each design as a way to store a chunk's function until its window is known. Most of
that table has been measured, on the VM unless stated:

| design | what is stored | status |
|---|---|---|
| M0, markers | the output with holes | control; M3a beats it on Wikidata on the i9 |
| M1, re-decode | the compressed bits | behind M3a (0.84 of its time on wd-256, streaming, one thread) |
| M2a, M2c, sparse patches | the output and a list of holes | stopped |
| M3a, tokens | partly evaluated syntax | qualified on the i9 |
| M3c, jump-Φ | the composed index map | stopped |
| M2b, switch when markers die | markers, then bytes | stopped; never fired on `wd-64` or `source` |
| 6A, direct after death | tokens, then bytes | go, on instruction counts |

**The census already closes one direction.** On `wd-256` in 1 MiB chunks, the window a chunk hands on depends on a mean of
only 44 positions of the window it receives. That looks like an opening for a cleverer hand-off. It isn't one: the serial
hand-off costs 0.37 ms, about 0.25% of the time. The cost is in the body of the chunk, where 41% of symbols are markers.

**The investigation.** For each chunk in the census, take the cheapest of the forms above at its measured marker density,
including build, storage and replay. Compare that oracle with M3a plus 6A everywhere. The oracle chooses for free, so it is
an upper bound on any real switching rule.

**Stop if** the oracle gains under 3% on Wikidata. The design space would then be finished for this representation, and effort
belongs in scheduling and first touch, where v5's residuals are.

## Stopping rules

Section 3 of [mibz2's implications](https://github.com/lmmx/mibz2/blob/master/docs/journal/2026-12-29-performance-theory-gaps/02-implications-mibz2.md)
proposes replaying a stopping rule over past investigations. mibz2 has the longer record, so it should be tried there first.
What upigz lacks is the bound: there is no ideal-parts matrix here, and the [ledger](../../ledger.md) of memory traffic is
still a template. Filling in the ledger comes before any rule based on it.

## A divergence noticed on the way

`docs/team/research-charter/FRONTIER.md` still lists F1 (the re-decode bet) and F2 (pass 1's cost alone) as open, and calls F1
the candidate key idea. Both were measured on the research branches from 26 December, and M3a overtook them. An agent that
starts from the frontier would redo that work. This entry doesn't change that file.

## The companion entry

A separate ChatGPT chat answered the same question at the same time. Its upigz entry,
[2026-12-29-performance-interfaces](../2026-12-29-performance-interfaces/README.md), asks how much history must pass between
chunks, and starts with a census. Two results on the research branches bear on it:

- **Much of that census exists.** `research/w1-census-redecode` at `7a77e458` counted 389 speculative chunks, including the
  incoming positions that can still affect the outgoing window (44 on average for `wd-256` in 1 MiB chunks, 165 in 256 KiB)
  and the window positions that each body refers to (about 4,600 to 4,900). What it leaves open is how these fall over runs
  of several chunks.
- **A cheaper hand-off has little to win by itself.** The serial hand-off measured 0.37 ms, about 0.25% of the time, on the
  VM. The gain would have to come from releasing the body's work earlier.

Its controls, F1 and F2, are the frontier rows noted above as already measured.
