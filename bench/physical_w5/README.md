# W5 on the physical benchmark

W5 kept four routes. Three are in the plan, each against the strongest decoder known for its own cells
(`high` was dropped: see the registration). The method and its machinery are [bench/physical](../physical/README.md)'s, used unchanged: a fresh process for
every sample, two code layouts, balanced cycles and an A/A comparison in every cell. The question
and the rule are in [the registration](../../docs/journal/2026-12-27-i9-w5-registration.md).

| file | what it does |
|---|---|
| `w5.py` | what differs from bench/physical: the cells' decoders, the routing check and the rule |
| `child/` | the timed process, over the W5 crate's own `run_fresh` and `run_stream` |
| `plan.json` | the registered grid |
| `budget.py` | the grid's definition, and the batches each cell needs, from #30's i9 samples |
| `test_w5.py` | the grid, the routing check and the rule, on synthetic runs |

    just bench-i9-w5        # the i9 only
    just bench-i9-w5 1      # the whole recipe on six short cells: any machine, never evidence
    python3 bench/physical_w5/test_w5.py
    python3 -I bench/physical_w5/w5.py score RUN_DIR     # the score again, from a bundle's run/

## The terms

As in bench/physical, and:

- **Route:** one of W5's paths through its dispatcher. `direct` is one thread; `split` is two;
  `high` is three or more, streaming; `bypass` is an input of under two chunks at three or more
  threads, which W5 decodes on one.
- **Decision:** a route in one mode. It has its own verdict, and its own A/A gate.
- **Decoder:** `NAME:THREADS:CHUNK_KIB`, a name from the W5 crate. A cell's control may use other
  threads or chunks than W5 does, where that is its better setting. M3a in chunks other than those
  it was qualified with is a control of its own.
- **Routing check:** before any timing, W5's dispatcher must take the registered path in every
  cell, and really split its input (`split`) or cut it into chunks (`high`).
- **HELD:** a PASS of `split` or `bypass` that waits, because W5's one-thread decoder, which both
  rest on, did not pass in the same mode.
