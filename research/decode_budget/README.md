# 0.1.4 parallel decoder investigation

31 December 2026. [Published 0.1.5](PUBLISHED.md) · [physical receipts](RECEIPTS.md) · [prospective budget](PLAN.md) · [rejected variants](COPIES.md) · [stage costs, ablations and confirmation](ABLATION.md) · [source d529610](https://github.com/lmmx/upigz/commit/d529610426e4a6118775b05aa6e3724a9680f25a) · [frozen rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8259588819)

**Recommendation at the 16:45 UTC reassessment.** Advance the fixed-span decoder to independent review and one short, registered i9 qualification. Do not spend the workstation slot on a search. The VM results are consistent with saving the required 1.853 ms, including a second compiler layout and the whole-process boundary. They leave enough uncertainty that 10.00 GB/s must be decided on the physical host. Keep every prior verdict. Any combined implementation needs its own matched screen, review and frozen source identity.

## Published result

On 31 December 2026 at 20:49 UTC the [published 0.1.5 crate](PUBLISHED.md#official-release-measurement) reached **10.64482 GB/s** (95% interval 10.61761–10.67210) on the requested 20T i9 History cell. The published 0.1.4 point was 9.35422. Wall time fell from 28.69136 to 25.21276 ms. These release curves and the paired adoption measurements answer different questions.

## Qualification outcome

The [registered recheck](RECEIPTS.md#31-december-2026-1834-utc) passed. Wikidata streaming at 20T on the physical i9-10900K reached **10.585 GB/s** (95% interval 10.506–10.665) against the published 0.1.4 crate at 9.382. The first attempt reached 10.630 but failed a separate 1T CLI guard. Both verdicts stand. [All 34 cells for each attempt, controls and replay instructions](RECEIPTS.md).

## 17:49 UTC checkpoint

Stop decoder exploration with d529610. The [first physical result](RECEIPTS.md) saved 3.533 ms against the matched baseline and reached 10.630 GB/s, above the requested lower limit even at the bottom of the interval. Every parallel guard improved. Its **VALID: FAIL (primary_no_loss)** still stands on the ordinary 1T command. No further variant or grid is justified. The [independent scheduling screen](https://github.com/lmmx/upigz/pull/2#issuecomment-8260850579) found no supported improvement over this source. Leave both lines separate.

The only qualification work left at this checkpoint is the registered full [recheck](https://github.com/lmmx/upigz/blob/93b7bd72664d5cea92e48c000855d65183cd3566/docs/journal/2026-12-31-i9-qual-0.1.5/rerun.md) and independent review. The [owner's disposition](https://github.com/lmmx/upigz/blob/c2defbc3075a3e4b96ea3018d39e0f4a9d0d99ac/docs/journal/2026-12-31-i9-qual-0.1.5/disposition.md) was documented after the first result and before the second run. It affects release authority only. The gates, verdicts, forecast score and measured binaries remain fixed. Only a separate scaling receipt for a published crate can populate History.

## Guards on d529610

10 mirrored triplets and their reversals per cell with a duplicate of the baseline. Ratio of geometric means for identical API calls. The 95% intervals use the 10 paired log-ratio means. All complete outputs compared byte for byte before timing. See [D](evidence/guards.jsonl) and [J](evidence/guardJ.jsonl) for process costs, raw times, hashes and peak RSS, and [the other four cells](evidence/confirmation.jsonl) for the primary and 10T.

| Corpus | API | Threads | Ordinary D | JCC control J |
|---|---|---:|---:|---:|
| Wikidata | stream | 4 | 0.913 (0.841–0.992) | |
| Wikidata | fresh | 10 | 0.849 (0.773–0.932) | |
| Wikidata | fresh | 20 | 0.851 (0.790–0.917) | 0.898 (0.827–0.975) |
| Silesia | stream | 4 | 0.961 (0.886–1.043) | |
| Silesia | stream | 10 | 0.924 (0.864–0.987) | |
| Silesia | stream | 20 | 0.950 (0.910–0.990) | 0.935 (0.886–0.986) |
| Silesia | fresh | 10 | 0.996 (0.947–1.047) | |
| Silesia | fresh | 20 | 0.931 (0.879–0.985) | 0.977 (0.929–1.027) |

All 15 A/A call intervals cover 1. The range of median peak ratios is 0.99762–1.00106. Silesia D fresh 10T is unresolved (process wall 1.016, CPU 1.030) and several other guard intervals include parity. Leave the full 34-cell decision to C5, including CLI and 1T. No direct decoder interventions.

## Qualification compatibility

In a separate [untimed VM check](evidence/untimed/context.json), the registration's exact build and byte-check helpers at [3842fa0](https://github.com/lmmx/upigz/commit/3842fa044c91373c4bd9204faf1e141df87b77dc) built d529610 and the unpacked crate outside the repository. [All 68 checks](evidence/untimed/checks.jsonl) matched their registered sizes and SHA-256 digests, including both CLI layouts and all worker counts. No timed rows, no dispatch and no change to the shared pin. With that registration checked out at `$S/reg`, reproduce with `python3 research/decode_budget/untimed.py "$S" d529610426e4a6118775b05aa6e3724a9680f25a exact68`.

## Code and storage

The source tree is `e41cd979e57fbaff517f6beaa05e81945743b290` on master `67e7437a3aae209cb8bb30b9c128d1547b1d7d5b`. The pinned ordinary History binary's symbol sizes from `nm -CS` decrease from 7,097 to 5,746 bytes for the first-pass body, 5,676 to 3,570 for replay and 6,844 to 5,225 for striped replay. These static sizes describe generated code, not runtime instruction counts.

* The ring cursor starts at WINDOW on reset, continuation and rewind. Its distance from WINDOW is the live portion of total output. Stored data either adds to both or resets the cursor with a complete suffix. Reconstruct total output from retired symbols and the live portion at each return.
* A length code can reach 258. Distance is at most WINDOW. In both fast loops 322 elements remain, with at most eight of these used for a preceding literal run. Longer runs recheck the entire margin. The 64-element loop stops at 288 even for lengths 257 and 258. Within one group the source ends at or before the destination. Earlier groups already initialized any source that falls inside this match. Smaller distances use groups of eight, a fill or the scalar recurrence. The old exact prefix, tail and short-history checks remain.
* Full history admits a masked lookup even for literals. The selected byte for a marker at position i comes from the exact prior slot i. The incomplete history path keeps the original suffix range. Neither CRC nor a rewind sees speculative stores beyond the cursor.
* The test suite checks all 32,768 distances × 256 lengths for both representations against the recurrence, plus full and short histories. Formatting, clippy with warnings denied, documentation with warnings denied, and all 59 tests passed. An additional checked run with 3,000 randomized inputs and seed 3817 passed on the pre-assertion iteration.
* [Exact error comparison](evidence/errors.json) used seed 8129 on both the released crate and d529610. Of 3,000 generated inputs the independent oracle handles 1,043 valid and 1,908 invalid streams. Its plain-header filter skips 49. For both public APIs and all six thread counts, every valid output matched the oracle and all 22,896 invalid calls returned the same error text across versions.
* The [untimed writer check](writers.rs) forced short writes and interruptions on both full corpora at 4, 10 and 20 threads. Both builds passed [36 failure and immediate recovery pairs](evidence/writers.csv) each. Every slice offered to the writer, including the unaccepted suffix, matched the reference. The caller thread received every write, the decoder never flushed the sink, and a zero write or broken pipe stopped delivery at the requested byte. Each decoder then delivered its complete corpus on the next call. The CSV results from the two builds were identical.
* [Wikidata](evidence/wd-256-surplus.csv) and [Silesia](evidence/silesia-surplus.csv) post-copy checks used the actual candidate. For every fast copy in both corpora the diagnostic compared the entire written range with the recurrence, then inverted every surplus symbol before continuing. The outgoing windows, both replay outputs, CRC and size still matched across all 413 chunks. The maximum surplus was 63 elements.
* The speedup spends cache traffic. Count surplus reads plus writes in the source algorithm, including one-sided extra writes for old splats and exact copies crossing the old split. The old column is reconstructed at identical call sites. On Wikidata, ring plus worker replay costs 711 MB of surplus in 0.1.4 vs 2,637 MB here. Silesia costs 1,437 vs 5,569 MB. Striped replay is an alternative, never additive. These are algorithmic volumes inside existing buffers. DRAM traffic, cache misses and compiler store elimination are unmeasured. No extra allocation, retained history, bounds change, preparation step or deferred output.

## Reproduction

Run from the repository root on the pinned toolchain. Use an absolute scratch directory S with the verified crate unpacked under `upigz-0.1.4`, the candidate checkout under `ship`, and the registered compressed and decoded files under `corpus/{wd-256,silesia}.{gz,raw}`. Fetch the evidence branch before replaying the three historical scorers. Scripts require Python 3.12+, assertions enabled, and cached Cargo dependencies.

```sh
export S
P=research/decode_budget
python3 "$P/physical.py" | cmp - "$P/evidence/physical.json"
python3 "$P/price.py" "$P/evidence" | cmp - "$P/evidence/sensitivity.json"
python3 "$P/exposure.py" | cmp - "$P/evidence/exposure.json"
python3 "$P/verify.py"
python3 "$P/variants.py" "$S/upigz-0.1.4" "$S/ship" "$S/variants"
mkdir "$S/new"
for l in D J; do
  bash "$P/build.sh" base "$l" "$S/upigz-0.1.4"
  bash "$P/build.sh" ship "$l" "$S/ship"
done
for variant in base ship; do
  tg="$S/build-$variant-D/release"
  rustc --edition=2021 -D warnings -O -C target-cpu=x86-64-v3 -L dependency="$tg/deps" --extern upigz="$tg/libupigz.rlib" "$P/writers.rs" -o "$S/bin/writers-$variant"
  "$S/bin/writers-$variant" "$S/corpus" > "$S/new/writers-$variant.csv"
  cmp "$S/new/writers-$variant.csv" "$P/evidence/writers.csv"
done
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/new/confirmation.jsonl" ship --aa --layouts D J --cells wd-256:stream:20 wd-256:stream:10 --pairs 24 --seed 761
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/new/guards.jsonl" ship --aa --layouts D --cells silesia:stream:10 silesia:stream:20 wd-256:fresh:10 wd-256:fresh:20 silesia:fresh:10 silesia:fresh:20 wd-256:stream:4 silesia:stream:4 --pairs 10 --seed 762
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/new/guardJ.jsonl" ship --aa --layouts J --cells silesia:stream:20 wd-256:fresh:20 silesia:fresh:20 --pairs 10 --seed 763
python3 "$P/surplus.py" "$S/ship" "$S/poison" "$S/corpus" "$S/new"
python3 "$P/errors.py" "$S/upigz-0.1.4" "$S/ship" "$S/errors" > "$S/new/errors.json"
```

`variants.py` regenerates all the earlier source variants, including `early` (labelled ship in the attribution screen). To repeat an ablation, use `build.sh NAME LAYOUT "$S/variants/NAME"` and use the variant and cell order from that file's check rows, with the seed and pair count from its first row. `stages.sh SOURCE NEW_DIRECTORY EXECUTABLE` builds a separate diagnostic. Run it on the gzip, decoded file and round count, redirect stdout to CSV. The mirrored probe used five rounds per invocation and the order base, early, early, base. Keep these scripts, their instrumentation and the corpus outside production.
