# W6's retained mechanisms on the physical benchmark

The method is [bench/physical](../physical/README.md)'s and the runner is
[W5's](../physical_w5/README.md), both used unchanged: a fresh process for every sample, two code
layouts, balanced cycles, an A/A comparison in every cell, and a control for each cell. The questions
and the rule are in [the registration](../../docs/journal/2026-12-27-i9-w6-registration.md).

| file | what it does |
|---|---|
| `w6.py` | what differs from W5's: the decisions, the path check and the rule |
| `child/` | the timed process, over `research/w6_retained` |
| `plan.json` | the registered grid |
| `w6_budget.py` | the grid's definition, and the batches each cell needs, from #30's i9 samples |
| `test_w6.py` | the grid, the path check, the rule and the corpora's pins |

    just bench-i9-w6        # the i9 only, once frozen
    just bench-i9-w6 1      # the whole recipe on four short cells: any machine, never evidence
    python3 bench/physical_w6/test_w6.py
    python3 -I bench/physical_w6/w6.py score RUN_DIR     # the score again, from a bundle's run/

## The terms

- **Decision:** `stream`, `single`, `stored` or `guard`. Each has its own verdict and its own A/A gate.
- **REPAIR:** `stored` beat W3's decoder in every cell, and not every other control.
- **HELD:** `stored` would have read PASS or REPAIR, but `guard` did not pass.
- **Path check:** before any timing, W6 must take its own path in every cell, in two chunks or more.
