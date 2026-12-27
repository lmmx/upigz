# Pay-once fresh-output qualification adapter

Runnable 22-cell physical benchmark adapter for `research/fresh_output_pay_once` (`pay_once_fresh`),
built on [bench/physical](../physical/README.md) and [bench/physical_w5](../physical_w5/README.md)
without modifying either. The pre-registered protocol and budget live in
[QUALIFICATION_PROTOCOL.md](../../research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md).

**Status:** `bench/i9-pay-once.frozen` is `status draft`. Not queued, not tagged, not dispatched.
Only `DRY=1` runs are permitted until W6 readback completes and the owner approves freezing.

| file | what it does |
|---|---|
| `pay_once.py` | route-aware cell IDs, validation, pre-flight routing/spill gate, and separate `api`/`drop_inc` scorer |
| `child/` | standalone timed process crate over `pay_once_fresh`, `w3_m3a_lin_composed`, `w5_split_direct_2t`, `w5_direct_1t` |
| `plan.json` | exact 22-cell grid (`167` batches, `4,008` rounds, `24,048` processes) preserving `plan_frozen.json` |
| `test_pay_once.py` | tests of plan parity, unique IDs, routing/spill gates, decision rules, and child hash/timing parity |

    just bench-i9-pay-once 1      # draft DRY check: three short cells (one per decision), never evidence
    python3 bench/physical_pay_once/test_pay_once.py
    python3 -I bench/physical_pay_once/pay_once.py score RUN_DIR

Multi-member corpora (`mm-lead2b-wd64.gz`, `mm-10x-wd.gz`, `mm-bgzf-64k.gz`) are built
deterministically from the pinned `wd-64.json.gz` by `bench/pay_once_corpus.py`.

## Rehearse the full plan offline

Use the two release children from the draft recipe's `build/` directory and the checked
corpus cache. Choose a new output directory. From the repository root, run

```sh
python3 -I bench/physical_pay_once/rehearse.py --bin "$BUILD" \
    --corpora target/i9-qual/corpus --out target/pay-once-synthetic
```

This rechecks compressed and decoded bytes, disassembles both children, and launches
all 132 cell/arm combinations in SHA mode. Only these exactness checks run real
decoders. Up to three checks run concurrently. The script then writes a deterministic
24,048-row fixture, calls the scorer CLI and checks the JSON, Markdown and outcome.
The fixture deliberately makes the two-thread API faster and its drop-inclusive time
slower. Five multi-member rows trigger the peak memory warning. Every batch identifies
the host as `SYNTHETIC` and the report says `NOT EVIDENCE`.

The scorer accepts only the registered plan and its exact dry projection. Keep
`builds.json`, `layout.json`, `complete.txt` and the three JSONL files with the plan.
A stopped, incomplete or invalid run exits nonzero. The short VM run permits null
clock readings. The full grid requires positive before and after readings. Memory and
fault ratios compare the median candidate and control in both layouts. Drop cost uses
median milliseconds converted to ns per decoded byte. Neither diagnostic votes on time.

To regenerate just the fixture and reports from the archived 132 preflight records
without binaries, a corpus cache or a benchmark run, use a fresh output path.

```sh
python3 -I bench/physical_pay_once/rehearse.py \
    --replay docs/reviews/pay-once-87acb042 --out target/pay-once-replay
```
