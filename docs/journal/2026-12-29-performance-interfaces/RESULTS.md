# When a later chunk can replay first

29 December · [For Louis](LOUIS.md) · [Decisions and prior work](PLAN.md) · [Evidence](evidence/) · [Reproduce](#reproduce)

**Result.** We constructed the exact seed for Wikidata chunk 5 while chunk 4 was still missing 163 entries. Partial publication makes a small difference to the set of feasible replay schedules. The evidence argues against pursuing a smaller serial handoff or a standalone reverse walk for every boundary. It leaves a narrower question about recognizing profitable breaks cheaply during parsing. No production, CI, timing or physical experiment.

## What crosses a boundary

Fix one valid member, adjacent verified block starts, W = 32,768 oldest-first slots. Use the checked decoder's 0…255 literals and 256+j markers. X is emitted body only, A = tail_W(identity ++ X). For short output this retains some input. Interpret absent left padding as ⊥, distinct from every byte.

In chronological order A ⋆ B substitutes A into B, pointwise. Literals and ⊥ stay fixed. In Lean this is `B.comp A`. The identity is the marker vector. Associativity and agreement with sequential application follow by cases on the final symbol. For a reference, both parenthesizations look up the same intermediate slot and substitute again. For copies at p, k bytes into a match of distance d, the sequential source is p+k−d. Repeatedly removing d until before p gives **p−d+(k mod d)**, valid even at d=1. Copying commutes with substitution by induction on the output cursor. Seed with the preceding W symbols, drop discarded prefix, and the window rule follows. Header and symbol decisions are history independent.

Write N(A,D) for the set of marker indices in slots D, U(X) for those in the body. Then

* N(A ⋆ B,D) = N(A,N(B,D)). A surviving reference has precisely such an intermediate witness.
* Two partial histories agree on N(A,D) iff their resolved selected slots agree, including absences. To see necessity for arbitrary full histories, vary any single demanded byte. Every slot is observable by the first byte of a legal length-three match at distance W−j. Thus a universal summary must distinguish the complete ordered map, even when its image is tiny.
* Rank is |N(A,all)|. N(A,D) is contained in the active domain of A and has size ≤ |D| since each selected slot contributes at most one index. Thus r(A ⋆ B) ≤ min(r(A),r(B)). Drop from r(B) equals the number of selected non-references in A plus duplicate references beyond their first occurrences. Nothing forces decay. A full-window copy at distance W can repeat forever. Rank r allows exactly 256^r resolved windows for a fixed bot-free map over arbitrary full histories. This counts possible **values**, excluding the description of which slot gets which value.
* To emit A's body and supply D, pull D back to U(X) ∪ N(A,D). For B's emitted body Y, the joint body demand is U(X) ∪ N(A,U(Y)). This product on (window, used) is associative and the pulls compose in reverse. For length ≥ W all outgoing references already occur in the body. For a shorter chunk with one literal and no body reads, a subsequent distance-two match still needs the last incoming byte.
* An unavailable carried slot is harmless until used. Test the full body demand against actual history, even if the tail has forgotten the bad read. For nonempty copies the first illegal distance selects an absent position. When valid, each direct negative source interval [p−d,p−d+length) intersected with [−W,0) is emitted. Later local copies only repeat existing origins. Their union, translated by W, is exactly U. After p reaches W no new input sources can appear.

[Demand.lean](Demand.lean) checks the agreement iff, pullback, joint body law, associativity on summaries and cardinal bounds for arbitrary n. It imports [Composition](https://github.com/lmmx/upigz/blob/5cd0cf1772a5794a69d43cb030642de354328683/lean/Upigz/Composition.lean) with identity, associativity, partial application, suffix resolution, short history and `resolve_compose_extractWindow`, built against this base's speculative resolver. `used_join` takes seed-stripped bodies. The Lean statements concern symbol semantics. Rust parsing, the interval algorithm, the trace and scheduler are separate executable checks or arguments here. A finder hit alone never justifies substitution. Require exact bit chaining, merge on overshoot, reset on member boundaries, reject malformed history and preserve CRC, ISIZE, ordering and errors. Equal Options alone cannot certify success.

## Reading across chunks

W1 supplies aggregate controls. [run.py](run.py) checks pins and loads its actual finder and checked fast decoder. At compressed targets 256/512/1024/2048 KiB the first passing candidate per search interval is certified by sequential decode from a known start. Every adjacent end/start, raw offset, final alignment and completion flag is checked. [cells](evidence/cells) matches the archived counts for stream, target bytes, speculative chunks, speculative decoded bytes, scanned bits and false positives. The head is checked but excluded from speculative sequences. No arbitrary sample joins, padded incomplete spans or 16 MiB output targets.

[probe.rs](probe.rs) uses a scratch copy of spec.rs with one match-event hook. It checks U by both methods, resolves every chunk against gzip reference bytes (including trailer checks by Python), and substitutes contiguous windows. An uninstrumented Spec run from **each** start extends through at most 16 chunks plus one successor. Its block log certifies the prefix cuts. Checked every composed slot symbolically and against real history, the accumulated body demand set, and successor roots, dependent occurrences, first position and maximum multiplicity from the fresh body. All agree. These are deterministic replay checks on pinned valid files. They share Huffman infrastructure, so the gzip check and independent algebra matter.

[spans.csv](evidence/spans.csv) has 5,034 complete rows, including 389/376/353/315/255 at lengths 1/2/4/8/16. Key by stream, target, one-based speculative i and length k. Bit offsets include gzip header, end exclusive, final stop byte-aligned. Raw offsets are zero-based. Runs count contiguous distinct surviving input indices, fan is largest outgoing multiplicity. For the 4,893 rows with a next body, requests = |U(next)|, unbound counts requested slots still symbolic, roots counts distinct origins behind them, dependent weights those slots by occurrences in the next body, prefix counts bytes before its first such dependency (whole length if none), next_fan is largest per-origin occurrence count. Empty successor columns mean unavailable. A prefix length is a byte observation, not a safe token split.

### wd-256 at 1 MiB compressed

Left columns keep **23 starts** fixed (1–23). Right columns keep **22 successor bodies** fixed (17–38), extending history to the left. Nearest-rank quantiles. These populations answer different questions.

| k | rank median / p90 / max | rank zero | runs median | roots median / p90 | independent bodies | dependent bytes / next bytes | prefix median B |
|---:|---:|---:|---:|---:|---:|---:|---:|
|1|14 / 51 / 193|0|5|30 / 163|0|29.071%|27|
|2|7 / 30 / 42|2|2|14 / 42|0|22.986%|27|
|4|3 / 6 / 13|3|1|6 / 15|0|16.726%|28|
|8|2 / 2 / 3|3|1|2 / 9|0|12.957%|28|
|16|2 / 2 / 2|3|1|2 / 2|3|7.954%|32|

At 16, 11,890,072 of 149,494,583 successor bytes still depend on the old history. Independent bodies 17–19 account for 15.627% of successor bytes and form one cluster. Start 8 through 23 leaves just two origins. They affect 757,726 bytes of body 24, first at offset 8, one origin alone feeding 445,791. Across all rows with successors, **zero** positive-rank maps released a whole independent successor. Logically possible (e.g. a literal successor), empirically absent here. Zero rank frees later history even if the span itself has pending work.

[summary](evidence/summary) gives all complete starts, common starts and common successors separately, including byte-weighted zero shares and p90 fan-out. At 256 KiB on wd-256, only 14/136 common successor bodies are free after 16, p90 next fan-out 121,163. At the same target all 16 eligible binary successors after two are free. Source gives no speculative pair. wd-64 is a prefix, and its 14/22 free at 16 and 256 KiB warns against extrapolating the early region. These are overlapping windows, not independent trials.

## Which information is sufficient?

[synth.py](synth.py) searches summaries of the ordered observable V = A[D], with output length and D given. A universal interface takes D = all. For selected composition, ask B for D, then A for N(B,D), substitute, and retain the result on D. The order of requests runs backwards even when the decoding order is forward. A fixed projection cannot serve an arbitrary later D. Two one-literal chunks may agree on the oldest slot while a distance-one successor separates them. For body replay, keep the tape and its demand as well. Neither view certifies the discarded body.

Following [Ji et al.](https://arxiv.org/abs/2202.12193), separate the auxiliary fields from the program combining them. Take all subsets of ten features of V in increasing field count. They are rank, marker support, multiset of tags, marker mask, literal subsequence, reference subsequence, first-seen class IDs, ordered class dictionary, low bytes and high bytes. Within equal length and D, any pair with equal fields but different V rules out **every** deterministic reconstruction from those fields. Cache the fields distinguishing that pair and require at least one in later attempts. Prune supersets of solutions when enumerating minimal sets.

At width four the grammar gives 1,111 words of zero to three tokens (bytes 0/1 or matches length 3/5 at distances 1…4). Enumerate universal and all 16 masks. The [witness log](evidence/search) prints token pairs, common continuation, separating bytes and constraints. The continuation's **first byte** observes the desired slot. The rest of the match may touch other slots. A selected mask need not be the full demand of that continuation. For instance length plus histogram loses the order of literals 01 vs 10. Even adding sorted marker identities cannot restore order.

Eight universal and five selected bounded minima. Two full-width adversaries leave four recipes among these minima. Example: length-three copies at distances 257 and 513 have equal low bytes and flags, yet a common distance-three continuation gives 126 vs 125 on history H[j] = floor(j/256) mod 256. No claim about unexamined supersets or the optimal grammar. Searching 16 operation configurations (eight equivalent ignores) on 216² × 16 ordered map-pair/mask cases retains one gather, subtract 256 for references, preserve literals. Re-encoding the selected result closes each surviving representation by the following inverses.

### Logical construction and consumption

d requested positions, m reference occurrences, h distinct tags including literals. Sizes below sum over 37 selected primary edges. External array lengths and request order are shared. [tape.rs](tape.rs) checks every reconstruction against the actual tags for all five arms.

| Fields | Payload bytes per view | Sum B | Extra processing over d tags |
|---|---:|---:|---|
| Low + high | 2d | 340,504 | Split and recombine byte lanes, or store u16 directly |
| Shape + literals + refs | ceil(d/8)+d+m | 245,277 | d classifications and lane writes, bit packing, d mask tests and lane reads |
| High + literals + refs | 2d+m | 394,231 | Same split, use nonzero high as mask, redundant high information |
| Classes + keys | 2+2h+d if h≤256, else 2+2h+2d | 177,678 | h count in u16, d dictionary probes, h inserts, second d lookups to choose width and encode, d code reads and indexed gathers |

Classes here use a 33,024-entry u16 inverse dictionary (66,048 B initialized per view in the checker) plus keys. None of these encodings removes the trace that produces the tags. Selected views also need the slot order, e.g. another 340,504 B of u16 indices across the 37 boundaries. These payload comparisons alone cannot justify a new format.

## Building the view without a forward symbolic body

Keep the split replay tape from the M3 family (see [prior probes](PLAN.md)). Each u32 command packs a 9-bit literal count, 8-bit length minus three and 15-bit distance minus one. Count 511 escapes to a 23-bit pure literal run. Literal bytes live separately. The diagnostic reconstructs gaps from checked reference bytes and match events. A real parser would write them on the fly. All methods still require forward parsing. Replay consumes every command and literal and expands the matches. The candidate replaces the *additional* forward symbol-copy pass.

Discover the successor mask by inspecting prefix commands to W and setting bits for direct source intervals. Charge scan and duplicate sets. Round q1/q2/q3 up to a command end at 25/50/75% of decoded producer length. Reverse commands back to the cut or until no requests remain. The harness locates the cut using a forward oracle walk (`cut_cmd` reads). A reverse implementation knows the length and can stop before crossing the target with at most one extra command inspection. All reverse scan figures exclude that lookahead and discovery.

The reverse live set groups destinations by current source. Initialize d singleton lists. For each match drain active positions from its output interval and move each list to the folded source, splicing on collision. Drain preceding literals by broadcasting the byte down each list. At the cut broadcast marker indices relative to the cut. Every move goes strictly before the match. Sources live within W of the reverse cursor, and during one match the union spans ≤ W+258, so a 65,536-slot ring is sufficient. This adapts the reverse batching idea of [Bille et al.](https://arxiv.org/abs/1802.10347) to overlapping copies and preserves request identity. See [PLAN](PLAN.md) for differences in inputs and accounting.

[cost.csv](evidence/cost.csv) records each producer edge. Reads count all reversed commands, hits those touching live positions, words count occupancy-word probes including final drain, visits = moves + lit_hits count distinct requested output positions processed in commands. Merges count list splices. Roots count live groups at the cut. Always d = merges + lit_hits + roots. Broadcast writes d tags regardless of that compression. Refs count requested tags requiring a cut byte, including repeats. At consumption, gather those bytes and scatter d seed slots. Poison all other slots and check byte replay of the entire successor. All 1,880 cases agree. This use of just U(next) requires output ≥ W in the successor, asserted here for chaining. Shorter successors must include downstream carry.

### The long part of the search survives

Matched wd-256, 1 MiB, 37 speculative producers with a following body. Work percentages relative to tracing every final slot. Span column is percent of serial **byte replay** including the 38th body, for prebuilt maps, free substitutions, unlimited workers and uniform work per decoded byte. No waiting for parsing or the next prefix is included.

| Arm | Reverse reads | Position visits | Reads % | Visits % | Replay span % |
|---|---:|---:|---:|---:|---:|
| Full tail | 9,365,822 | 7,454,826 | 100 | 100 | 3.191 |
| Selected | 9,365,822 | 6,243,758 | 100 | 83.755 | 3.191 |
| q1 | 7,070,821 | 5,809,430 | 75.496 | 77.928 | 26.883 |
| q2 | 4,713,366 | 5,079,134 | 50.325 | 68.132 | 51.053 |
| q3 | 2,347,401 | 3,918,861 | 25.063 | 52.568 | 75.224 |
| Wait for end | 0 | 0 | 0 | 0 | 100 |

Going from full to selected removes 1,042,164 requests but just one residual root in aggregate. The number of occupancy-word probes stays exactly 18,193,655. Selection adds 43,516 prefix command inspections, 200,079 bit-set attempts and 37 bitmap scans of 512 words. The easy suffix saves work. The long shared path dominates. At wd-64 1 MiB selected still scans 100% and visits 72.598%. Binary 256 KiB visits fall to 31.869%, reads to 97.007%. No speculative source pair to price.

A forward u16 ring alongside the same tape logically writes 258,982,480 symbols (517,964,960 B) and reads 237,419,378 copied source symbols (474,838,756 B) on the 37 producers before padding, initialization or slides. These can be cheap contiguous operations on a reused private ring. The reverse method trades them for command traversal, bit tests, list updates and scattered accesses. Logical byte counts are neither DRAM traffic nor comparable instruction costs. M0 retains full symbols then resolves, M1 repeats Huffman decoding after a ring, M3a builds both tape and ring then replays once. There is no new speed comparison here. The previous M3b and M3c losses matter precisely because even very few visits may cost more than the wide copies.

The modeled pair peak in [summary](evidence/summary) includes both exact-length tapes, two 65,536-entry u16 list arrays, 8,192 B occupancy, 2d next bytes and 2d answer bytes. Selected adds 4,096 bitmap bytes and 2d packed index bytes. Primary maxima 3,616,300 B full and 3,524,995 B selected. This scenario retains both tapes through extraction. It excludes input, replay windows, pending output, headers, slack and separate diagnostic oracles. The harness actually keeps more, including usize indices, u16 poison buffers, multiple tapes and reference decodes. A streaming implementation must cap live buffers. The post hoc oracle below gives no such guarantee.

## Can we spend the work where it releases a later body?

[bound.py](bound.py) mixes the five trace arms with waiting for end, independently per edge. Each replay waits for its own U. Let t be the producer's earliest start in decoded-byte work units. Require t+n ≤ budget. With whole-history barriers the next start is t+cut whenever cut sources survive (true on every primary edge), zero if the answer is constant. End waits n. Zero-cut summaries can propagate ready history immediately. For full after sparse only entries serving the next U need be resolved. Keep the cheaper frontier of (next start, cumulative work), rejecting a state dominated by an earlier no-costlier one. Check the last body's finish too. This is exact for the stipulated barriers since all future transitions preserve dominance. [bounds](evidence/bounds) also gives an independent arithmetic check. For nonnegative λ and available cut budget B after reserving the final length, the sum of per-edge minima of work + λ·cut, less λB, lower bounds total work. At a quarter, this relaxation alone is inconclusive on visits.

[early.py](early.py) relaxes the barrier. Publish literal answers immediately. If T is the set of late inputs, a following zero-cut view A leaves late only requested j with A[j] = ref h and h ∈ T. Each positive cut replaces the delayed batch with its own references due at t+cut. End delays everything. There is only one outstanding batch **per propagated view** because replay waits for all its inputs before advancing. For a run of zero cuts the delayed subset can only lose origins. [release.csv](evidence/release.csv) follows each positive cut or end through successive zero cuts until the first completely free body or EOF. It records requests, late slots and affected output counts. A later positive cut overwrites the mask, so the only future scheduling distinction between masks is when a pure zero-cut continuation would first go free. Keep separate Pareto frontiers by this index, reset t to zero at that body. This models precomputed literal paths, so a later independent replay may begin before an earlier replay finishes or even starts.

### Minimum remaining work, percent of full trace

Each cell is separately optimized. [Whole-history paths](evidence/bounds) and [partial paths](evidence/early) are executable oracle outputs. The budget is a fraction of 260,560,585 serial replay bytes. This is a constraint on dependency span with unlimited workers. It does not simulate a thread count.

| Budget | Whole reads | Whole visits | Partial reads | Partial visits |
|---|---:|---:|---:|---:|
| 1/2 | 46.724 | 25.752 | 40.190 | 24.355 |
| 1/4 | 72.922 | 50.418 | 66.315 | **49.021** |
| 1/10 | 89.774 | 71.644 | 83.167 | 70.247 |

The [gate](PLAN.md) is half either count. Partial publication changes the quarter-span verdict by making a real replay independent. Only ten of 148 initiating choices can reset through later zero cuts, all from chunks 1–3. This is fragile. The 1/10 result rules out this menu under these release rules on this partition only. Finer cuts, releasing individual bytes at different times, different partitions or producers and consuming partial prefixes are outside the result.

### Check the actual bypass

The quarter-span visit optimum begins E E q2 S. Wait for the ends of 1 and 2. At 3, cut after 3,388,136 decoded bytes. The summary of the suffix has 4,658 immediate answers and one delayed origin fanning to 163 of 4,821 slots used by 4. It affects 93,170 output bytes. Of the 5,989 slots requested by 5, the summary of 4 supplies 4,970 literals and 1,019 references. Every reference hits one of the **early** answers. [witness](evidence/witness) is generated by building both views from tapes, leaving every other slot poisoned, and replaying chunk 5 fully with only the early data. Exact match for all 6,493,179 bytes, no history from 3's cut. This is speculative byte readiness only. Certification and ordered output can still wait.

Cost to expose that opportunity includes keeping 4,824,520 B of tapes for 3–5 if held together, discovering both masks (1,553 + 908 command inspections), reversing 132,021 + 251,173 commands, testing the 4,821 and 5,989 tags and performing the 1,019 gathers. Retain 163 pending indices for the late fill in 4. The unknowns are real even though 5 avoids them.

[ledger.py](ledger.py) gives the [whole qualifying schedule](evidence/ledger). Even with ideal arm selection it still does all of the following.

* Parse once, write and later consume 59,404,958 B of commands and literals for the 38 speculative bodies. Reverse reads alone add 6,567,309 command loads (26,269,236 B), up to two lookaheads, 12,695,112 occupancy-word probes, 3,635,736 moves, 107,249 splices and 18,659 literal hits.
* Discover using 31,604 prefix command inspections, 149,577 bit-set attempts and 13,824 bitmap words. For 27 traced boundaries store 126,451 slot/tag pairs (505,804 B). A simple early/late consumer scatters partial answers into one 65,536 B tagged seed per pending boundary, tests 34,045 reference occurrences, keeps 15,689 late list indices (31,378 B at u16), revisits their sources and rewrites those slots. Ten end waits can copy dense seeds for 327,680 B. Publication needs synchronization. The DP charges none of it.
* Replay 260,560,585 bytes, retain pending buffers until consumed, validate CRC and ISIZE and deliver in order. At a hypothetical all-prebuilt peak, tapes + pairs + 27 tagged seeds + late lists alone sum to 61,711,612 B, before trace scratch, parse state, end seeds, output buffers, scheduling metadata and slack. Holding fewer tapes can introduce new waits.

The mixed paths use future knowledge. Computing all alternatives online to choose one would itself do more than full tracing. **Do not adopt.** The real question left is whether a cheap producer can expose such splits while eliminating the forward symbolic body work, with bounded live storage and enough breaks away from this early cluster. Keep the matched fused ring plus replay as the control. The old [M4 handoff estimate](PLAN.md) of 0.37 ms / 145 ms permits about 0.26% gain from deletion alone on that example even if fully exposed. It says little about hidden stalls elsewhere. Neither the oracle nor these operation counts measure wall time.

## Reproduce

From the repo root on this branch, fetch historical objects if absent. Use Python 3.11+, GNU gzip, Rust 1.99.1 and Lean 4.35.0-rc2 on PATH. No third-party Python packages. Run without Python optimization so assertions are active.

```sh
git fetch origin bench-data research/w1-census-redecode research/upigz-programme-synthesis
cd docs/journal/2026-12-29-performance-interfaces
sh reproduce.sh
```

The runner uses exact commits in [run.py](run.py) and [check.sh](check.sh). It writes scratch copies under target, compares regenerated files with [evidence](evidence/) and checks [digests](SHA256SUMS). The separate original `cargo run --release --locked -- spectest 1000` uses the base build prerequisites including CMake and ISA-L. For a small standalone check run `python3 synth.py`. To inspect archived data without corpus access run `python3 report.py`, `python3 bound.py`, `python3 early.py` and `python3 ledger.py`. The report prints complete, common-start and common-successor cohorts, then arm totals in CSV field units.

[Investigation log](PLAN.md) records decisions in sequence. All research changes are confined to this journal directory. No corpus contents, production fork or build changes are needed.
