# Residual first-pass price

The large-page forecast is about 1 ms short even with good promotion. The fresh
[finish sensitivity](COST.md) needs another ~7% off the parallel first pass.
This isolated diagnostic does not replace the registered confirmation, change
the direct decoder, or assume that any held change has shipped.

Try folding the **zero vs one** literal decision before a match in the token
decoder. The [existing Cachegrind counts](https://github.com/lmmx/upigz/blob/04b9c74/research/successor/data/base.json)
on 0.1.5 show 5.38M misses on the first literal test, 2.52M on the second
and 1.61M on the third. Consume the first entry and issue a speculative ordinary
literal-table load at the following bit position regardless of its type. Emit
one provisional byte and its widened symbol. Branch on **both** entries being
literals. In the other case keep either zero or one emission and conditionally
advance to the real length or exception. No combined lookup tables or altered
Huffman construction. The tentative extra load, store and selection must be
cheaper than the unpredictable decision. No speculation past a checked input
span, no application of an unselected exception, and no extra live token.

Optimistic 4M fewer misses × 15 cycles versus 5.56M redundant loads, two stores
each and extra selection on about 9.7M turns. At 3 instructions per cycle an
extra 90M instructions would consume half the saving. Relative to ~200 ms of
isolated work at 2.6 GHz that is 5.8%, with 8% plausible only if selection is
cheap. Forecast 5% isolated improvement or ~0.73 ms at 20 workers. A serialized
load or compiler branch could make this negative. Check both corpora with the
same boundaries, both layouts, in-process chunk-mirrored trials against original
0.1.5. Require at least 7% lower isolated Wikidata time in both and no Silesia
loss above 2% before spending another full call screen. Stop this extension
otherwise. Retain as research-only source outside production.

## Reject

[Eight rounds](data/fold.txt), each with a mirrored pair per chunk in one
binary on CPU 2. For each 256 KiB compressed interval, the body first consumes
its normal entry. The second lookup is within an initialized root. When the
first is a length, its tentative literal is truncated, the ring cursor stays
put, and match expansion overwrites the provisional word. If it is an exception
the normal handler runs with the original bits consumed and nothing committed.
When it is a literal followed by a nonliteral, retain just one and consume
the second. The two-literal path retains 0.1.5's check for a third. No turn
retains more live literals than before, the existing stripe reserve also
covers the single tentative push, and no suffix is made valid by a stale store.
The isolated test checks both lanes, pending run, length, end, block count,
final bit, complete summary and full replay against the reference, including CRC.
It uses successful ordinary boundaries only and has no status as a corruption
or safety qualification. The start of the first D run coincided briefly with
an untimed output check. Keep it.

Wikidata elapsed ratios 1.008 D and 1.020 J. The ratios of summed per-chunk
medians were 1.011 and 1.036. Silesia 0.956 and 1.021 by elapsed time,
0.968 and 1.033 by medians. This misses both the 5% forecast and 7% extension
threshold. The extra root load, selection and tentative stores do not pay in
this form. No claim about hardware misprediction counts. Do not combine this
with the page experiment or spend another contract screen on it.
