# The repaired M3a on the physical benchmark

The method is [bench/physical](../physical/README.md)'s and the runner is [W5's](../physical_w5/README.md),
both used unchanged. The questions and the rule are in
[the registration](../../docs/journal/2026-12-27-i9-m3a-repaired-registration.md).

| file | what it does |
|---|---|
| `m3a.py` | what differs from W5's: the decisions, the path check and the rule |
| `child/` | the timed process, over `research/m3a_repaired` and the qualified M3a |
| `plan.json` | the registered grid |
| `m3a_budget.py` | the grid's definition, and the batches each cell needs, from #30's i9 samples |
| `test_m3a.py` | the grid, the path check and the rule |

    just bench-i9-m3a        # the i9 only, once frozen
    just bench-i9-m3a 1      # the whole recipe on five short cells: any machine, never evidence
    python3 bench/physical_m3a/test_m3a.py
    python3 -I bench/physical_m3a/m3a.py score RUN_DIR     # the score again, from a bundle's run/

**WIKIDATA ONLY:** a `chunk` decision gained on Wikidata and lost nothing there, and some other file lost too much.
