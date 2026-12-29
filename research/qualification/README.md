# Qualification Helper Scripts (`research/qualification/`)

**Status: FROZEN DRAFT — NOT queued in `bench/workstation-queue.txt`, NOT tagged `ready/*`, NOT dispatched to i9.**

See [`research/QUALIFICATION-PLAN.md`](../QUALIFICATION-PLAN.md) for the complete pre-registered specification (arms, corpora digests, Track A vs Track B separation, `build.rs` `isal` feature fix, `PERFORMANCE-POLICY.md` §4a `<= 30 min` initial screen justification, stop rules, and exact resumable commands).

## Files

- `preflight.py`: read-only host/MM/tool/digest/`build.rs` `isal`-gate checker.
- `analyze_qual.py`: pure-stdlib paired shuffled A/B analyzer (drops round 0, log-scale GM + 95% Student's t-CI, A/A `[0.95, 1.05]` gate, `PERFORMANCE-POLICY.md` §2 rule evaluator).
- `run_screen.sh`: `<= 30 min` initial screen template for bare-metal i9-10900K (enforces `timeout 1800`, `perf stat` PMU capture, Track A/B separation, immutable `SHA256SUMS`).
- `test_qual.py`: unit tests for `preflight.py` and `analyze_qual.py`.

## Self-Test (runs anywhere, no workstation required)

```bash
python3 research/qualification/test_qual.py
```
