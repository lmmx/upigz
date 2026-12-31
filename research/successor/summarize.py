"""Read the root census emitted for each dynamic block."""

import sys, json

rows = [json.loads(line[6:]) for line in sys.stdin if line.startswith("stats ")]
keys = ["turns", "literals", "disjoint_LL", "LM", "adjacent_LL", "eligible_LL", "matches", "MD"] + [
    f"run{i}" for i in range(16)
]
print(
    json.dumps(
        dict(blocks=len(rows), **dict(zip(keys, map(sum, zip(*rows)), strict=True))), indent=2
    )
)
