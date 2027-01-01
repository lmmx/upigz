# Final review of the 0.1.6 release

**PROCEED WITH CHANGES,** at `f581972aa1fb8c1d33f657c8923ade52dc36a888`. 1 January 2027, by a reviewer that wrote none of it. The changes were to wording
and this file, and all are made. None touched the source, the evidence or the decision.

- **Source:** `src` is the candidate's tree. `Cargo.toml` and `Cargo.lock` differ from 0.1.5's only by version. The record's three ids match.
- **Bundle:** the digest, sidecar, 22 manifest entries and pins match. 172 of 172 outputs are exact and 12,481 health records pass. The frozen scorer gives `report.json`
  from the 12,480 rows.
- **Order:** the registration, scorer and 19 frozen files were committed by 11:15 UTC and are unchanged. The run started at 12:27.
- **Rule:** the combined source is read first and passes all four gates, so it is released. The decoder's own failure decides nothing.
- **Figures:** all 98 table rows in the result match, and the changelog's and journals' figures follow.
- **Package:** 25 expected files. The crate's tests pass: 38 unit, 7 command, 22 parity, 1 room, 2 documentation.

**Changes asked for, and made:** "within 1%" now says that it is about the estimates; the loss not ruled out on 10 workers (2.4%) is given; the writer's
possible difference on damaged input is in the changelog; Silesia's 0.3% on 4 workers is listed; and libdeflate's lead is 0.8 to 1.5%, not 1 to 1.5%.

**Not checked:** CI's final state, `release.py package`, Miri, fuzzing, other platforms, wheels, the rendered site, the cloud machine's timings, and the address-space
claims beyond the repository's own test.
