# How much history must pass between DEFLATE chunks?

**Origin** — ChatGPT Astra chat at 11:55am on Tuesday 29 December 2026 (London, GMT).

**Follow-up** · [What we learned, for Louis](LOUIS.md) · [Technical results and reproduction](RESULTS.md) · [Decisions and reviews](PLAN.md)

A later chunk replayed exactly while its predecessor was missing 163 inputs. The useful breaks clustered near the beginning of Wikidata. We retained the executable example and deferred decoder changes. The original proposal follows.

**Original status** — Proposed investigations. See the [verbatim response archived in mibz2](https://github.com/lmmx/mibz2/blob/2011367f0f8f474a648c4d52bf5608c6fbbf8617/docs/journal/2026-12-29-performance-interfaces/chat.md) and [mibz2 implications](https://github.com/lmmx/mibz2/blob/118c52c7b3b2ff86f50634c891f4c302608194dc/docs/journal/2026-12-29-performance-interfaces/README.md). No new benchmark or proof run accompanies this entry.

**First question.** Can we compute the history needed to start the next chunk much more cheaply than by propagating a symbol for every decoded byte? Start with a census using the checked decoder. Keep the [frontier's F2 ring timing and F1 re-decode comparison](../../team/research-charter/FRONTIER.md) as the controls.

## 1. Separate three observations

In the [22 November samples](../2026-11-22-kernel-and-parallel.md), markers persisted to the end of every 16 MiB Wikidata span. They occupied 7–48% of output, yet the samples referenced only about 1,000–6,000 distinct incoming positions. Those figures describe the whole sampled output. The last 32 KiB can have a different distribution.

For a chunk C at a true block boundary, let W be the 32,768 incoming positions, oldest first. Decode with a distinct marker for each position. Let Y be the resulting symbolic output, and S the last 32,768 entries of the initial symbolic window followed by Y.

| Observation | Definition | Why it matters |
|---|---|---|
| Marker density | Fraction of Y occupied by markers | Work for a resolver that visits marker occurrences |
| Input demand U(C) | Set of distinct marker indices in Y | Incoming bytes needed to produce the entire chunk |
| Outgoing rank r(S) | Number of distinct marker indices in S | Independent input positions that can still affect later chunks |

For a short chunk, S retains part of the incoming window, so its rank can exceed the size of U(C). At the beginning of a member, track which incoming positions exist. An unavailable position carried through a short window is different from an actual reference to missing history.

**Two controls for the census.** With full history, emit 128 matches of length 256. At distance 1 every output byte depends on the same incoming byte. At distance 32,768 the output reproduces the entire incoming window in order. Both have 100% markers and identical output length. Their ranks must be 1 and 32,768. Add a third case with a history match followed by 32,768 literals. Input demand remains positive while outgoing rank falls to zero. Overlapping copies follow [RFC 1951 §3.2.3](https://www.rfc-editor.org/rfc/rfc1951.html#section-3.2.3).

## 2. Establish the algebra once

Use the tagged alphabet from [spec.rs](../../../src/spec.rs). Values 0 through 255 are literals, and 256 + j denotes incoming position j. For adjacent chunks A then B, compose their summaries by replacing each marker j in B's window with A's entry at j. Leave literals unchanged. Write the result as A ⋆ B.

For any set D of outgoing positions, define need(S, D) as the distinct indices of markers at those positions. Then

$$
\operatorname{need}(A \star B,D)
= \operatorname{need}(A,\operatorname{need}(B,D)).
$$

Taking D to be all positions gives

$$
r(A \star B) \leq \min(r(A), r(B)).
$$

Every surviving origin occurs in A, and each distinct marker of B selects at most one origin in A. This also explains why rank can stay constant for many chunks. The inequality gives no rate of decay.

Extend the [speculative decode argument](../2026-11-22-speculative-theorem.md) with identity, associativity and agreement between substitution and sequential resolution. A case split on literal versus marker proves the substitution laws. Connecting the summary to DEFLATE additionally needs the copy invariant, including overlaps, and validity at the boundaries. Use the existing [spectest harness](../../../src/main.rs) to look for counterexamples before committing to a Lean development. Keep the finder chaining check independent.

## 3. Measure demand without building another decoder

Extend the existing `markers` diagnostic with **adjacent** chunks cut at verified block starts. The existing sampled starts can describe marginal distributions. Composing summaries from unrelated starts would have no stream interpretation.

1. Record compressed bit boundaries and decoded lengths, chunk policy, corpus and input pin. Include Wikidata, source and binary. Keep the 16 MiB output-span experiment separate from production chunks selected by compressed size.
2. Compute U(C) twice. First collect marker indices from Y. Independently, for a match starting at output offset p with length ℓ and distance d, add the integer positions in the half-open interval below, expressed relative to the chunk start.

   $$
   [p-d,\;p-d+\ell)\;\cap\;[-32768,\;0).
   $$

   Translate by 32,768 to index W. Every direct history read appears in the output. Copies of local bytes can only repeat an origin already counted. Thus the union is exactly U(C), even for overlapping matches. Once p reaches 32,768, no later match can introduce another incoming position. This gives an early estimate of what the previous chunk must supply, without scanning all its successor's output.
3. Extract S from the seeded symbolic buffer. Compose contiguous runs of 1, 2, 4, 8 and 16 chunks from the same start. Check the full resulting window against a fresh symbolic decode across the same boundaries. Resolve with real history and check reference bytes as a second test. Equal byte values can conceal an incorrect marker index.
4. Report distributions of rank, input demand, contiguous runs of demanded indices, fan-out and the fraction of zero-rank spans. Report the cost-weighted tail as well as medians. Keep incomplete end spans separate and compare decay on common starts.

**First deliverable.** One reproducible table keyed by stream and boundary pair, plus the smallest failing stream for any disagreement. Count the work of collecting the statistics separately from the throughput of the normal decoder.

## 4. Choose an implementation only when the census warrants it

| Finding | Next investigation | Cheap reason to stop |
|---|---|---|
| U(B) is small and clustered | Resolve only the entries of A's outgoing window that B needs. Price an interval list against a bitmap and dense handoff. | The saved handoff time is smaller than discovery, packing, scatter or waiting for B's prefix. |
| Rank collapses across a few chunks | Compose summaries in bounded groups and release independent work where dependencies vanish. | The ordered handoff is already hidden, or composition adds more work than the exposed wait. |
| Few output positions contribute to the required suffix | Compare backward extraction from a token trace with the F2 ring. | Recording tokens or chasing their sources consumes the available first-pass budget. |
| Rank stays high or origins are scattered | Keep the dense ring as a reference and investigate the F3 symbol-copy kernel. | Retire the specific sparsity assumption for this corpus and chunk policy. |

For a sparse handoff, distinguish what the next chunk emits from what it passes on. If D is required downstream of B, the incoming positions needed by B are

$$
U(B) \cup \operatorname{need}(S_B,D).
$$

For chunks producing at least one full window, the second term is already contained in U(B). For shorter chunks, carry it explicitly. A zero-rank suffix can remove a history dependency for later chunks while earlier output in that same chunk still needs resolving. Ordered writes, validation and CRC obligations remain.

For backward extraction, use a disposable token trace first. A demanded position at offset k inside a match starting at p with distance d maps directly to source position **p − d + (k mod d)**. This folds an overlapping copy back to its seed. Deduplicate positions, follow earlier tokens, and count the positions, intervals and tokens visited. A small number of final origins can still require an expensive traversal. Charge the index, retained literals, reverse pass and peak live memory. [Bille et al.](https://arxiv.org/abs/1802.10347) and [rapidgzip's sparse windows](https://github.com/mxmlnkn/rapidgzip/blob/main/CHANGELOG.md) are useful comparisons.

## 5. Price the whole change

Use the [streaming pipeline](../../../src/par.rs) to separate caller time spent handing off windows from worker time actually blocked on history. First estimate the gain with required windows supplied in advance. Record how supplying them changes memory traffic and scheduling. Treat this as a diagnostic of available headroom.

For a surviving candidate, compare the current marker path, ring plus byte re-decode, and the new path on the same boundaries, build, worker budget, buffer cap and output contract. Include parsing, demand discovery, construction, handoff, resolution or re-decode, CRC, ISIZE and ordered delivery. Record wall time, peak memory and faults. Freeze a worthwhile gain and resource budget before the target-machine comparison.

The most valuable negative result would be a measured separation between **little information surviving** and **little work required to recover it**. That would tell the next investigation whether to improve the summary, its constructor, or the consumer.
