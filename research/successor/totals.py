"""Read exact isolated runs and price a hypothetical free join."""

import json
import statistics as st
from collections import defaultdict
from pathlib import Path

data = Path(__file__).parent / "data"
rows = defaultdict(list)
for line in (data / "stages.txt").read_text().splitlines():
    if line.startswith("round "):
        t = json.loads(line.split("stages ")[1])[0] / 1e6
        rows[c, arm].append(t)
        if arm == "setup/probe":
            rows[c, "join"].append(join)
            rows[c, "free"].append(t - join)
    elif line.startswith("setup "):
        join = int(line.split()[1]) / 1e6
    elif not line.startswith("exact "):
        arm, c = line.split()
for k, v in rows.items():
    print(*k, len(v), round(st.median(v), 3))
