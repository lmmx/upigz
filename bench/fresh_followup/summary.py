"""One ratio per mirrored pair of rounds, then the median and quartiles across pairs."""

import csv
import sys
from collections import defaultdict
from statistics import geometric_mean, median, quantiles

rows = defaultdict(dict)
for path in sys.argv[1:]:
    with open(path) as f:
        for row in csv.DictReader(f):
            cell = row["file"], int(row["threads"])
            key = path, row["pair"], row["reverse"]
            values = {k: float(row[k]) for k in ("api_ms", "cpu_ms", "drop_ms", "rss_kib")}
            values["inclusive"] = values["api_ms"] + values["drop_ms"]
            assert key not in rows[cell, row["arm"]]
            rows[cell, row["arm"]][key] = values

print("file threads arm pairs ms reference API Q1 Q3 inclusive CPU peak_RSS")
for (cell, arm), data in sorted(rows.items()):
    pairs = sorted({(path, pair) for path, pair, _ in data})
    refs = {
        "hint": ("base", "m3a_"),
        "base": ("m3a_",),
        "none": ("base", "m3a_"),
        "span": ("none",),
        "code": ("none",),
        "find": ("none",),
    }
    for ref in refs.get(arm, ()):
        control = rows.get((cell, ref))
        if not control:
            continue
        assert data.keys() == control.keys()

        def ratio(metric):
            rel = {k: r[metric] / control[k][metric] for k, r in data.items()}
            return [geometric_mean(rel[path, p, d] for d in "01") for path, p in pairs]

        api = ratio("api_ms")
        q1, _, q3 = quantiles(api, method="inclusive")
        print(
            *cell,
            arm,
            len(pairs),
            round(median(x["api_ms"] for x in data.values()), 3),
            ref,
            *(
                f"{x:.4f}"
                for x in [
                    median(api),
                    q1,
                    q3,
                    median(ratio("inclusive")),
                    median(ratio("cpu_ms")),
                    median(ratio("rss_kib")),
                ]
            ),
        )
