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
