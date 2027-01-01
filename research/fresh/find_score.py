"""Price the optional member scan from within-pair differences."""

from collections import defaultdict
from pathlib import Path
from statistics import mean, median

from score import interval

print("layout name workers chunks scan_ms omit_ms paired_saving_ms ratio lo hi")
for path in sorted((Path(__file__).parent / "data").glob("find-?-*.txt")):
    _, layout, name = path.stem.split("-", 2)
    data = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    for line in path.read_text().splitlines():
        t, i, scan, n, time = map(int, line.split())
        data[t][i][scan].append(time / 1e6)
    for t, groups in data.items():
        assert len(groups) == 12 and all(len(g[a]) == 2 for g in groups.values() for a in (0, 1))
        a, b = ([mean(g[x]) for g in groups.values()] for x in (1, 0))
        diff = median(x - y for x, y in zip(a, b))
        effect = interval([y / x for x, y in zip(a, b)])
        print(layout, name, t, n, *(round(z, 4) for z in [median(a), median(b), diff, *effect]))
