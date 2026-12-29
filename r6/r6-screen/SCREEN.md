# Independent static review of the fresh dynamic-header screen

Compared the proposed q3 sources against 9512db03fc2601b0cb02e5a8f816dfc0c5684592. The verdict applies to the sources identified below. No builds, timing runs or decoder runs were performed for this review.

**Proceed to release differential tests.** I found no difference in candidate bits, order, or the strict header checks for any search interval produced by the current fresh decoder. This relies on the private helper's aligned range and padded input contract. The decision applies equally to bytes from valid files, damaged files, false starts, member trailers and lookahead padding.

## Why the results match

1. `lib.rs` checks for at least 16 bytes of padding. Every stretch ends at or before `len - 8`. `Searches::find` rounds the base down to a byte even if a stretch resumes on a bit boundary inside that byte. It constructs both endpoints as whole byte counts times eight. The first known start is copied verbatim. The stop sentinel never reaches this search. At the split, an optional byte count times eight either leaves a byte-aligned midpoint or is capped at the end, including a saturated addition. Thus the nibble finder's first and last partial-byte masks are both inactive. Both loops visit exactly the same bytes, including zero visits on an empty interval.
2. In the little-endian 32-bit word, position k survives the first mask iff bits k, k+1, k+2 are 0, 0, 1 in transmission order. For a five-bit field only 30 and 31 have all four high bits set. The two forbidden runs start at k+4 and k+9. For k from 0 through 7 these tests consume only bits 0 through 19, exactly the union of the two 16-bit nibble lookups. Truncation to u8 discards later candidates. Both loops take the least set bit and clear it, preserving increasing order even on overlapping candidates.
3. The four HCLEN bits end at k+16, at most 23, so the same word suffices. `q` and the residual shift are the quotient and remainder of the original absolute bit position plus 17. The maximum residual of seven and 19 lengths of three bits fit in 64 bits. The largest load ends at exclusive byte p+11. Even at p = len-9 this is len+2, within the padding. The original four-byte and both eight-byte guards cannot reject here. The proof does not require the padding to be zero.
4. Write c[d] for the number of nonzero lengths of depth d. Expanding the original seven steps gives final free space `128 - sum(c[d] * 2^(7-d))`. Once negative it stays negative since counts are nonnegative. Testing equality to zero at the end therefore rejects every oversubscribed or incomplete tree. The seven table lookups partition the masked 3-bit fields, with masked-out fields contributing zero. The largest possible total is 19 × 64 = 1216, safely within u16. This argument covers every bit pattern, including malformed precodes.
5. Consequently both finders call the same mutable `fast_bce::Decoder::header_ok` at exactly the same positions until the first success or exhaustion. No malformed header gains a shortcut through full validation. Reading the header can extend beyond the search interval in both implementations. The interval bounds only the position at which it can begin.
6. With no split or a split capped at the end, the full dynamic scan precedes the stored scan. Otherwise the order is dynamic before mid, stored from the beginning through the near range, dynamic from mid to the end, then stored over what remains. In particular `Some(0)` runs an empty first dynamic search. No stored-chain code changed. Fresh serial uses `find_chunks::<true>`, and fresh overlap passes `None` to `find`. Streaming through `members` uses `find_chunks::<false>` with the original global LUT. This is a semantic check of the selected path, with no claim of identical machine code or cost. The false-end predicate, chaining, replay and trailer checks have no changes in this diff.

## Scope and tests

- Keep `dynamic` private and document its required padding and whole-byte endpoints at the function. Unlike the general LUT interface, an unpadded direct call can panic and an unaligned direct call truncates in release. Neither current fresh path can supply either. The existing midpoint multiplication `n as u64 * 8` can overflow on a contrived public `stored_after` above `u64::MAX / 8` on 64-bit targets, panicking with integer overflow checks or wrapping without them before either finder runs. Both versions share that behavior. Do not fold a change to the shared policy into the screen.
- The exhaustive 20-bit test covers every mask input. All 512 group weights plus randomized lengths across every HCLEN are good local checks. The miniz fixture verifies all eight offsets on one header shape and compares first hits on several ranges. Existing overlap testing compares the dense prefix against the original serial finder. Successful decoding alone could hide changed speculative starts because chaining recovers from them.
- Add a direct equality test for whole vectors of starts for both selectors. Place at least two valid dynamic headers and a validated stored chain in the same interval, a malformed header before a valid one, and vary `stored_after` across None, zero, just before, at and just after the first hit, the default, and beyond the interval. Include a stored hit just inside and just outside the near range and a non-byte original stretch start. Assert a few expected positions so both selectors cannot agree vacuously on empty intervals.
- Force HCLEN=19 with the last field nonzero at bit offsets 6 and 7, which stress the maximum shift and q rollover. One construction uses precode lengths 1 for symbol 0 and 2 for symbols 1 and 15. Give literal symbols 0 and 256 and distance symbols 0 and 1 one-bit codes. Compare with the original finder after prepending a bad complete precode that begins with a repeat of the previous length when none exists. Force a mask hit in the last searched byte with exactly the minimum padding and a second case with nonzero padding. The existing random final byte may skip the wide load.
- Update the module comment in q3 `finder.rs` lines 3–4. The fresh dynamic screen is now local. In `screen.rs` line 8, use `(w >> k) & 7 == 0b100` or “wire bits 0, 0, 1” to avoid ambiguity.

## Separate campaign

I checked the pay-once registration at 6e1f79a0c23e72ea34e0b40fd2d18a73cfb61a96. Its `fresh_output_pay_once/src/pay_once.rs` calls W5's repaired finder, which still uses the nibble LUT and scalar precode counts. Its K2 mechanism decodes four symbols during table construction. The proposed mask and grouped Kraft check apply during candidate search. They do not introduce pay-once's direct front, shared replay pool, adaptive chunk policy, member indexing or allocation routes. I found no duplication of the pay-once implementation or qualification in this diff.

## Reviewed q3 source SHA-256

```
d6125197af892aa92a5b034b1f64ab04250c0fa729b08e166762bc93b537dd60  finder.rs
0f682c5470d322f94f170497a9f676cfdbe389482b11eceee68c474a3f35c1bb  fresh.rs
e542f990a7b3add8131e0c485d186ba96ce741a3b2ef371fb845d84d74d5eb8e  lib.rs
51ec280385261de376884c763c9c8fbf3648b43cfeb9a7a2abfce42b4017d97f  screen.rs
```

The separate scratch `screen.rs` matched the q3 copy byte for byte.
