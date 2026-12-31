# Final review of the 0.1.5 release

**PROCEED,** at `2f5870c2b68ca3bbfc3f63b9f531a5285b042f19`, once CI is green. 31 December 2026, by a reviewer that wrote none of it.

- **Source:** `src` is the candidate's tree. `Cargo.toml` and `Cargo.lock` differ from 0.1.4's only by version. The record's three blob ids match.
- **Bundles:** both digests, sidecars and manifests match. The frozen scorer gives each `report.json` from its 4,300 rows: VALID: FAIL (primary_no_loss), then
  VALID: PASS. All 68 outputs and the health checks pass in both.
- **Figures:** all 34 cells and 8 controls match in both result pages, the pooled figures reproduce, and the changelog's and journals' figures follow.
- **Order:** `rerun.md` was committed at 17:22 UTC and the re-run started at 18:34. All 16 frozen files are unchanged.
- **Package:** 22 expected files. The crate's tests pass: 28 unit, 7 command, 22 parity, 2 documentation.
- **Wording:** two suggestions for the changelog, both taken after this review. The opening no longer says "two or more threads", because streaming wasn't timed at
  2, and the one-thread line says that the first run failed its check.

**Not checked:** CI's final state, `release.py verify` (it needs the merge commit), a build of the packaged crate, Miri, fuzzing, other platforms, wheels,
the rendered site, and the instruction counts and error comparison of the earlier review.
