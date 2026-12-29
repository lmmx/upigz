# Investigation log · 29 December

Research only, from 5cd6584009aeb57753035555f1dac3e786e6da4e. No change to decoder, CI, dispatch, hardware tests, or adoption. Branch checkpoints include negative results.

## 0 · Evidence and decisions before new data

* Read [W1 §2](https://github.com/lmmx/upigz/blob/7a77e458fc24cb21bac213dba9e67987d84cc883/research/probes/redecode_census/REPORT.md) and its census.json (SHA256 b092d289603892f3b70513bee349bbf8dca361477f3165f10283fbd04ec71cc8). The 16 rows cover 285 + 70 + 1 + 33 = 389 speculative chunks, across four compressed targets. These are overlapping partitions and prefix corpora. There are no per-slot maps in the archive. Preserve its denominators and finder, check against it, skip redoing the marginal study. Single speculative source chunk cannot give a speculative pair.
* [Checked model](../../../src/spec.rs), [theorem](../2026-11-22-speculative-theorem.md), [base proof](../../../lean/Upigz/Speculative.lean) and [later Composition](https://github.com/lmmx/upigz/blob/5cd0cf1772a5794a69d43cb030642de354328683/lean/Upigz/Composition.lean) already give much of the semantics. Extend the latter with selected observations and cardinalities. Use the original spectest, a fresh checked span decode, true byte reference and overlap controls. Fail closed on any disagreement.
* [M4 §6](https://github.com/lmmx/upigz/blob/1359ebaaa6dd0b89c6fd893c9aa99e6cd79abf77/research/probes/sparse_direct/REPORT.md) prices nine dense compositions at ~0.37 ms against 145 ms M0 (wd-64, 1 MiB, VM, extrapolation from the compose probe). Even completely exposed and free, about 1.0026× ceiling there. No inference about worker stalls or other machines. Reject scan-only work. Keep [M3b](https://github.com/lmmx/upigz/blob/d41332c3b67e5ad2f67494ae3ae2cb23a29a23e6/research/probes/token_summary/REPORT.md) reverse scans and [M3c](https://github.com/lmmx/upigz/blob/096e08240f96e40569073d449e291bf5424b991e/research/w2_m3c_m1/REPORT.md) jump costs as adverse evidence. No extinction, alphabet recoding, fresh-output tuning or new finder.
* [Bille et al.](https://arxiv.org/pdf/1802.10347) §§1–3, Algorithm 1 move many short requests together by reverse splits, shift and merge into a phrase-boundary context, retaining query identities. Their input already has phrases, excludes self-reference and the space bound excludes input/output. Borrow batching and deduplication, fold overlap modulo distance, count the backing tape. No transfer of their asymptotic bound.
* [Ji et al.](https://arxiv.org/pdf/2202.12193) §3 Eq. 9 and §4 separate choosing auxiliary observations from constructing a combiner closed on them. Enumerate a bounded grammar and learn distinguishing constraints from concrete collisions. Following the [CEGAR](https://web.stanford.edu/class/cs357/cegar.pdf) distinction, require realizable continuations. Here a concrete collision refutes sufficiency, unlike a spurious abstract error trace. Keep witnesses and check survivors against substitution. Bounded survival alone proves nothing outside the search.

## Gates

1. All complete contiguous speculative spans to 16, with common-start decay and next-body dependence measured separately. Count independent replay opportunities, including bytes, never infer readiness from rank alone.
2. Compare universal summaries with contracts specialized to the actual successor. Reject any losing exactness. For a constructor try to eliminate the symbolic body pass by tracing only successor demand on an already required replay tape. Compare against full-tail tracing on identical boundaries. Try stopping partway and obtaining the residual sources from ordinary forward byte replay. Test fixed quarter, half and three-quarter cuts. Charge any lost parallelism.
3. Retain as an algorithmic lead only if exact, eliminates a pass or exposes independent body work, and on wd-256 at 1 MiB saves at least half the reverse position visits OR half the reverse command reads vs full-tail tracing. Report both and price against the forward ring too. No conversion of counters to seconds. Keep other cells for checking generality. A survivor earns at most further research.

## 1 · Semantics

Independent review of 79166fc confirmed archive, handoff scope and 376 eligible edges. Adopt its clarifications before pricing. Pool sums over the **37** speculative → speculative wd-256 1 MiB edges, same producers for all arms, last chunk excluded. Round interior cuts up to a command end in decoded bytes. Count every command scanned separately from hits, and distinct live positions encountered in each contributing command. Include waiting for complete byte replay as the no-trace serial control and quantify the dependency chain.

[Demand.lean](Demand.lean) extends the pinned Composition proof. Run `sh check.sh` here after fetching the programme-synthesis commit. Checked with Lean 4.35.0-rc2, only standard axioms. Also ran base `cargo run --release --locked -- spectest 1000` with default checked accesses on Rust 1.99.1. Both decoders passed 2,705 starts, including 1,260 with short history. This is a counterexample hunt, independent of the algebra. It does not certify finder candidates.

## 2 · Adjacent replay

Independent review re-elaborated 1451df1. The `used_join` bodies exclude the virtual seed. Equality on Option slots permits equal absences. Validity remains a separate condition.

Rebuilt from bench-data 9a76bfde and its wd-64 whole-line prefix. Replay matched 16/16 W1 rows on speculative counts, bytes, scanned bits and false positives. All 5,034 full symbolic windows matched fresh runs. 376 speculative edges. At wd-256 / 1 MiB, 23 starts support all lengths. Median rank 14 → 7 → 3 → 2 → 2 at 1/2/4/8/16. Holding the *following body* fixed instead (22 bodies), only three are completely independent of the pre-span history even at 16. At eight, zero. Reject rank thresholds as independence certificates. See evidence/summary, generated with `python3 report.py` after `python3 run.py`. No timing.

## 3 · Synthesis and negative witnesses

Independent review of 9ae7ef6 checked both rank bounds, coverage and fixed-successor results. The three free bodies are consecutive (17–19). No positive-rank span with an observed successor made that whole successor independent in these data. Rank zero itself is sufficient.

`python3 synth.py` → evidence/search. Search minimal field sets on 1,111 legal small words, refine with distinguishing contexts, widen the bounded minima with two adversarial full-width tests. Keep four lossless recipes. Widening only attacks the reported minima, not every superset. A low byte plus a marker flag, apparently exact at width four, fails for distances 257 and 513. Search 16 operators, keep one. Test its restricted-domain gather on 746,496 combinations. Selection works only with backwards-propagated domains. Price direct tags first since the other encodings still need their provenance and introduce more construction.

## 4 · Stop successor projection alone

Review of 2b07cd8 reproduced the search. Sixteen configurations include eight equivalent ignores. A first-byte distinguishing match need not use only D over the rest of that match. Added explicit absent-history failure with an equal-length valid twin.

Full and selected traces, 376 matched edges, exact tagged answers and byte replay from poisoned gaps. 37 primary edges. 170,252 of 1,212,416 requests remain, yet 6,243,758 of 7,454,826 live position visits (83.755%) and all 9,365,822 command reads. Even the *distinct residual sources* differ by just one in aggregate, 1,410 vs 1,411. Reject selection alone under both gates. Marker multiplicity and scan depth erase most of the savings predicted by counting requests. Keep the tape for the predeclared interior experiment.

## 5 · Interior release

Review of 3471be9 reconciled all 752 traces and identified a missing final consumer in the illustrative replay span. Fixed that denominator to include all speculative bodies. Storage columns model packed arrays, excluding harness oracles and byte output.

Five arms on 376 edges. All 1,880 summaries match tagged windows on their domains, including fresh symbolic replay from each interior cut. All consumed exactly. q1/q2 miss both gates. q3 qualifies by command reads alone (25.063%, with visits 52.568%). Boundary location can be determined on the reverse sweep with at most one additional command lookahead per edge. But the primary q3 replay chain alone spans 75.224% of all speculative replay even if every summary is ready immediately. Defer q3 as a work-saving lead, reject as a general high-parallelism schedule. Waiting for full replay of A needs no reverse trace and chains 100%.

Follow-up question after seeing these results. Can an oracle mix q1–3, selected and wait-for-end while still saving half the full reverse reads or visits at a replay span ≤ 1/4 or 1/10 of serial? Use the same 37 edges. Give free summaries, initial history and zero-cost handoff to this model. Bound this particular whole-replay release schedule only.

## 6 · Reject oracle mixing within the whole-history schedule

Review of f8b0b59 reproduced primary dependencies and the corrected span. [bound.py](bound.py) compares a fractional lower bound and exact Pareto search. Codes F/S/1/2/3/E denote full, selected, q1/2/3 and wait-to-end. A full trace can discard entries outside successor demand when its own input was sparse. Every selected source needed at cut zero is in the incoming body demand since every producer here spans W. Give discovery and substitution for free, one history barrier per edge. At span ≤ 1/4 the fractional visits bound is inconclusive but the integer optimum is 50.418% (misses by 31,147 visits), and reads cannot fall below 72.922%. At ≤ 1/10 neither gate is close. Keep this narrow rejection. At ≤ 1/2 the minima **separately** clear the gates. Different schedules, no speed claim. See evidence/bounds.

### Beyond whole-history barriers · before the next run

Review of a032877 independently recovered the 4 and 10 optima and bounds. Relax exactly one restriction. Publish the known literals of an interior projection immediately. For each subsequent selected zero-cut summary, substitute the partially known values even before the delayed roots arrive. A later demand may avoid every delayed source and start a new chain. Model one delayed batch at the cut, keep wait-to-end fully delayed. Same arm set, costs and budgets. Record whether this changes either rejection, even with free early publication. A positive answer must identify the concrete bypass and pay the additional composition work before any performance inference.

## 7 · A real bypass changes the quarter-span conclusion

Review of 79e884e confirmed the one-batch invariant when replay requires all U and a positive cut replaces the old batch. The [partial-publication search](early.py) found ten (producer, positive arm) resets among 148 possibilities, all after producers 1–3. At 1/4 it changes the best position count from 50.418% to 49.021% (3,654,395), **passes** by visits only, still 6,567,309 reads on that schedule. Neither 1/10 minimum passes. Check the constructive witness next. q2 on producer 3 leaves 163 late inputs for 4, yet all of 5 can start from early data via the selected summary of 4. This should survive actual poisoned replay before treating it as a lead.

## 8 · Consume the bypass and account for backing

Review of 6d1f4a1 matched all six optima via explicit four-edge prefixes and a suffix DP. It also independently checked chunk 5 with forward poison propagation. The constructed replay in tape.rs now builds both selected maps directly from tapes. 1,019 gathers all hit early literals. No raw history feeds this replay. Strengthened fresh-span checks for the full body demand set and following-body metrics, exercised four layout decoders, added actual reverse traversal controls with long gaps and short carries. [Ledger](evidence/ledger) prices the qualifying oracle's extra work. Its 59,404,958 bytes of backing tapes alone make a pointer-sized interface misleading. Preserve the example for testing, defer integration.

## 9 · Reproduction and readout

Review of 1049636 matched all ledger entries and witness data. Clarified Python 3.11, late index memory, gather work and the distinction between harness and packed storage. Ran the complete reproduce.sh. Lean checked, W1 matched, reverse controls passed and all ten evidence files regenerated byte for byte. [Technical journal](RESULTS.md) and [explanation for Louis](LOUIS.md) record the scope and decision.

Independent final review of 98ff749 verified the remote journal-only diff, local links, all ten digests and five standalone outputs. The reviewer reconciled the cohorts, bypass operations, dependency model and storage totals. No outstanding findings.
