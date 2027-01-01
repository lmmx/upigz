# Decoder review notes

[Source and disjoint path check](data/scope.json) · [locked screen](SCREEN.md) · [earlier function account](FORECAST.md)

The branch carries [cursor](../../src/decode/tokens.rs). The separate [runway source](https://github.com/lmmx/upigz/blob/6c0ac33f586925d9012a4802794a25721fc17b98/src/decode/tokens.rs) changes the join implementation and how the input span is checked. The byte replay and the private tests are identical. These notes identify what a reviewer needs to check. They confer no approval.

## What the table represents

Each parallel literal entry is a u32. Low to high, the four bytes are the consumed width with literal and pair flags, a, a, b. In a singleton b is zero. For the byte tape the high half gives [a,b] in little-endian order. For the u16 history a shift by eight and a 0x00ff00ff mask yield both widened symbols, with a half rotation on a big-endian host. In either lane the first uncommitted position may receive one spare symbol. No spare is counted. Subsequent stores start at the logical cursor.

Literal has bit 7 and pair bit 6. Standard nonliteral entries consume at most 28 bits. They set neither bit. A high literal byte may overlap the standard exception and subtable bits, so every path tests literal status first. Length, distance, end, pointer and invalid encodings are unchanged. The two final sources retain both fast and checked-tail validation.

A width-d root code repeats every 2^d slots. Within such a row the eligible first columns are constant, and the row number supplies the next prefix. For d in 4, 5, 6, an 11-bit root needs at most 128 original prefix entries to decide on a second literal. Joining adds only a width of at most 11−d, the pair flag and a high byte. These fields do not carry into the first symbol. The masks use the original table. In runway, the cached increments themselves identify the columns. A nonliteral gets increment zero. All other widths and the subtable region are untouched.

The first 32 slots count the exact prefix mass of literals of width at most five. A count of at least eight selects the paired loop. This is an input-independent rule on the code tree, frozen once. Sparse trees use a straight singleton path. See the [opportunity census](data/density.txt) and [split decision](SPLIT.md).

## Compressed cursor

During a turn the byte address refers to the beginning of a little-endian 64-bit word. The low six bits of the counter are the number of bits consumed in it. Adding a full table entry works modulo 64 because the shift lives in those bits, and the word shift uses the same modulus. Every reload advances by floor(consumed / 8), keeps consumed modulo 8, reads eight bytes and shifts by that remainder. There are at least 57 usable bits afterwards.

* Two root literals can consume 22 bits. A third root literal consumes at most 11, followed by an 11-bit lookahead. A subtable literal consumes at most 15. A length can instead take 15 + 5 bits, leaving at least 15 for the initial distance index.
* Before a root distance, require 8 + 13 + 11 = 32 bits for distance, extras and lookahead. Before a secondary distance require 15 + 13 + 11 = 39. Rebase if necessary. The next literal entry can be read before the final rebase. The counter cannot wrap through 64 consumed positions without rebasing.
* A turn can advance seven bytes twice and read eight, hence 22 bytes of checked runway. The original reader already has a nonzero position from its first successful refill. Cursor tests that position conservatively on entry. Runway additionally represents each turn as a fixed-size checked slice. No change to the input padding.
* Exit is either immediately after reload, or at end-of-block after at most two root literals plus a 15-bit end code. Then consumed ≤ 7 + 22 + 15 = 44. Restoring the original reader with position + 7 and bit count 56 − consumed preserves the absolute bit position. The uncounted high byte is the same byte the next refill reads. On a failed fast entry the original reader is already valid.

[Tests](../../src/decode/tokens/tests.rs) regenerate independent canonical codes on 4,096 trees and check all 8,388,608 root positions. They exercise every second byte, all starting bit offsets, both entry paths, a rewind, the longest root and secondary distances with 13 extra bits, 15-bit lengths with five extra bits, and a run beyond the maximum literal-only command.

## Storage and lifetimes

The history remains 98,304 u16 values or 192 KiB, of which the preceding window is 32,768 symbols. Its start and reload state are unchanged. The 322-symbol end margin covers even the conservative 6 literal + 288 rounded match span. The last possible starting index is 97,981, leaving at least 29 unused symbols in that case. No modulo store can alias live history. Rewind copies only the last logical window.

Each fallible stripe reserve still covers 66,048 literal bytes and 22,528 commands. At most 65,536 logical symbols are emitted between checks, including the last turn. Even bounding a carried u32 literal count by 513 flushes, an additional 129 local flushes and 21,845 matches fit in 22,528 commands. This bound concerns the number of pushes. As in the release, the pending count itself remains a u32. The long-run test covers the 23-bit command escape, not a 4 GiB literal run.

For dense emission, the vector is initialized in steps ending no later than min(cursor + 4096, capacity). This runway fits the existing fallible reserve. No capacity increase is needed by resize. At rewinds and successful fast exit the vector is truncated to the live prefix. The checked tail appends only live symbols. A failed speculative parse can leave up to 4096 extra initialized bytes in a discarded vector. It cannot be resumed or replayed on failure. A new Start clears it. This can affect the used-length term of the pool retention test by up to 16 KiB before the max with the fixed floors. The unchanged slot limits alone do not prove byte-for-byte identical retention for arbitrary malformed input. Review this separately before considering any integration.

The table allocation is unchanged at (2,342 + 402) × 4 bytes. Joining uses a 128-word prefix and at most 64 mask words on the stack. The single-worker default still bypasses both changed modules. The published single-member choices of 1 MiB compressed cuts at 4 workers and 256 KiB at 10, 16 and 20 remain intact. For the standard stream with enough chunks, token caps are 5, 14, 20 and 24, and output caps 2, 5, 6 and 6, respectively. API scratch, startup, mutexes, page policy and stack-size configuration are unchanged. These are slot bounds. Neither the release nor this research limits hostile expansion to a fixed total byte count.

## Snapshot and replay

The prior snapshot and four-command grouping remain a priced part of both versions. The u16 copy and byte replay use the same active-prefix invariant. With length ≤ distance, the live prefix is already available even if the rounded 64-element copy overlaps its own surplus. For length > distance ≥ 64, each group sees only earlier output. For smaller self-references, the ordered fallback uses groups no wider than distance or repeats one value. A final 32-element group at offset 256 caps the extent at 288. The checked partial-history path remains responsible for refusing a source before the member.

[Replay](../../src/decode/replay.rs) groups four words only when their OR has no bits above bit 26. This excludes literal-only escapes and bounds each run by 15. There must be four commands, 64 available literal bytes, a full preceding window and 1,216 remaining initialized output bytes before the limit. Final extent is at most 3 × (15 + 258) + 15 + 288 = 1,122. Earlier commands in the packet advance before the next starts. Only committed output is checksummed, emitted or retained. Striped replay also checks the flush boundary. [Packet tests](../../src/decode/replay/tests.rs) cover every four-run tuple, live dependencies, overlap, span canaries and refusal without partial state changes.
