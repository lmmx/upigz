# Single-member decoder study

## What the historical numbers answer

[Receipts](history.md) are regenerated from the repository root with

```sh
git fetch origin 9d39529146403dd95ab99f9babcebeff8c23f098
python3 bench/decoder_study/recover.py | diff - bench/decoder_study/history.md
```

* The shared 4-vCPU VM's [race](../../scripts/race.py) timed complete processes to /dev/null, 1,342,125,409 decoded bytes. Round zero excluded, unchecked P4 1 MiB gave 1.221 GB/s, rapidgzip -P4 --verify 0.844, igzip single 0.824. The [safe race](../../scripts/race_safe.py) omitted --verify. The [zbMATH run](../../docs/journal/2026-11-22-zbmath-corpus.md) used a different 10.77 GB single member. Its igzip single took close to the wall time of four upigz workers at much lower CPU cost. The sota tables are old in-memory kernel measurements on smaller inputs, including a different Wikidata cut. None establishes today's ordering. The rolling [CI comparison](../../docs/site/benchmarks/alternatives.md) also measures a different decoder and host.
* The November [external registration](../../docs/journal/2026-11-22-i9-race-registration.md) at 9b840c08 failed before measurement. Its console log names the missing isa-l/igzip_lib.h. There is **no physical external result** in the retrieved evidence.
* On the i9 the first screen failed A/A. [Overnight](../../docs/journal/2026-12-27-i9-qual-overnight-result.md) and [fresh-process W3](../../docs/journal/2026-12-27-i9-physical-result.md) qualified composed M3a against internal controls. The receipts show descriptive raw child means per layout and label (same is the A/A duplicate, cand and ctrl are local to each panel). They do not replace the registered scores. [W6](../../docs/journal/2026-12-27-i9-w6-result.md) did not displace it.
* [Repaired M3a](../../docs/journal/2026-12-28-i9-m3a-repaired-result.md) reached 8.61 / 8.16 decimal GB/s on wd-256 at 10 / 20 workers, **reused scratch, counting sink**, 256 KiB. The 10-worker cell was variable. The fresh guard lost on heldout-docs. Retain that file and show both W3 and repaired, including losses. Original W3 has malformed-input and liveness limitations. Neither is the shipped default. Exclude the unqualified false-end patch, [interrupted pay-once](../../docs/journal/2026-12-28-i9-pay-once-result.md) and [invalid calibration](../../docs/journal/2026-12-29-i9-independent-result.md). No partial contrasts.
