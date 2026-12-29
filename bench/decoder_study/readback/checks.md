# Supplementary verification

The source checks below use the unmodified Rust crates from the Git archive fetched by build.sh. They are independent of scoring and followed the VM collection. From the study directory after building, run

```sh
cd target/src
cargo test --release --locked --manifest-path research/m3a_repaired/Cargo.toml
cargo run --release --locked --manifest-path research/integration_candidate/Cargo.toml --bin upigz_integration_candidate -- verify
cargo test --release --locked --manifest-path research/w5_candidate/Cargo.toml --lib
```

[Console output](checks.txt) records parity, W3 adversarial and generated-stream checks and W5 library tests. The standalone W3 spectest repeats the 2,000 generated streams covered by verify. Count those streams only once. No claims about untested malformed inputs follow from a passing suite.

The repository's bench tests also passed locally. With pytest 9, the run excluding the generated target directory had 23 tests and 11 subtests. With the build tree present, discovery included four additional upstream W5 corpus tests. The anyio pytest plugin printed a deprecation warning. Running bench/test_two_arm.py separately passed 52 of 52 checks.

## Archive audit

For each archive below, the source is the evidence tree at `9d39529146403dd95ab99f9babcebeff8c23f098`. Confirm its SHA-256 in [history.md](../history.md). Extract its run directory and use the named journal folder under docs/journal with `python3 -I FOLDER/recheck.py RUN_DIR OUTPUT.csv`. Compare OUTPUT.csv to the tracked file in the last column. All three comparisons were byte-identical.

| Archive | Journal folder | CSV |
|---|---|---|
| i9-physical/20261227T055836Z.tar.gz | 2026-12-27-i9-physical-result | spreads.csv |
| i9-w6/20261227T123656Z.tar.gz | 2026-12-27-i9-w6-result | cells.csv |
| i9-m3a/20261228T083714Z.tar.gz | 2026-12-28-i9-m3a-repaired-result | cells.csv |

Only checked-in recheck scripts ran. No archived workstation executable was invoked.
