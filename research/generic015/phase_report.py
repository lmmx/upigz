import csv
import statistics as st
import sys
from collections import defaultdict

columns = ["token_ns", "window_ns", "replay_ns"]
stats = defaultdict(list)
with open(sys.argv[1]) as f:
    for row in csv.DictReader(f):
        if int(row["iteration"]):
            stats[row["file"], row["arm"]].append([int(row[k]) for k in columns])
print("file arm samples median_token_ms median_window_ms median_replay_ms")
for key, times in sorted(stats.items()):
    print(*key, len(times), *(f"{st.median(col) / 1e6:.2f}" for col in zip(*times)))
