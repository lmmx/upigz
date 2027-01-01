"""Update the bounded schedule with 0.1.5 service samples and physical anchors."""

import json
from pathlib import Path
import statistics as st
import sys
import importlib.util

tools = Path(sys.argv[1])
spec = importlib.util.spec_from_file_location("schedule", tools / "price.py")
schedule = importlib.util.module_from_spec(spec)
spec.loader.exec_module(schedule)
data = tools / "evidence"
cells = json.loads((data / "recheck.json").read_text())["cells"]
busy = {
    x["t"]: x["busy"][1] for x in cells if x["corpus"] == "wd-256" and x["contract"] == "stream"
}
# No qualification at 16. Interpolate active CPUs per worker, bracket with both endpoints.
shares = [busy[20] / 20, busy[10] / 10]
work = schedule.services(data / "wd-256-ship-m1.csv")
sums = list(map(sum, zip(*work)))
variants = dict(
    p1_10=(0.90, 1, 1),
    p1_18=(0.82, 1, 1),
    p1_25=(0.75, 1, 1),
    handoff_half=(1, 0.5, 1),
    broadcast=(0.90, 1, 0.85),
    pairs_only=(0.91, 1, 1),
    packet_readback=(202.676 / 205.267, 1, 54.084 / 64.326),
    packet=(0.96, 1, 0.78),
    overlap=(0.96, 1, 0.91),
    group=(1, 1, 0.85),
    replay_20=(1, 1, 0.8),
    crc_proxy=(1, 1, 0.92),
    root=(0.88, 1, 1),
    root_half=(0.94, 1, 1),
)
if len(sys.argv) > 2:
    variants["measured"] = (float(sys.argv[2]), 1, float(sys.argv[3]) if len(sys.argv) > 3 else 1)
if len(sys.argv) == 4:
    p1, _, replay = variants["measured"]
    variants.update(
        measured_p1_only=(p1, 1, 1),
        measured_replay_only=(1, 1, replay),
        half_transfer=((1 + p1) / 2, 1, (1 + replay) / 2),
        **{f"p1_{i}_with_replay": (1 - i / 100, 1, replay) for i in [10, 12, 13, 14, 15, 16, 18]},
    )
output = dict(service_ms=sums)
for threads, rate in [(10, 9.541), (16, 10.655), (20, 10.645)]:
    wall = 268.385295 / rate
    occupancy = (
        [busy[threads]]
        if threads in busy
        else [16 * x for x in (*shares, 0.6 * shares[0] + 0.4 * shares[1])]
    )
    rows = []
    for active in occupancy:
        for fraction in (0.83, 0.91, 0.96):
            for pressure in (0.9, 1, 1.2):
                for assist in (False, True):
                    cpu = wall * active
                    scale = cpu * fraction / (sums[0] + sums[1] + pressure * sums[2] + sums[4])
                    adjusted = [
                        [x * scale * (pressure if i in (2, 3) else 1) for i, x in enumerate(r)]
                        for r in work
                    ]
                    base, heads = schedule.run(adjusted, threads, [1, 1, 1], assist)
                    if base > wall:
                        continue
                    rows.append(
                        dict(
                            residual_ms=wall - base,
                            heads=heads,
                            useful_cpu_ms=cpu * fraction,
                            **{
                                k: base - schedule.run(adjusted, threads, v, assist)[0]
                                for k, v in variants.items()
                            },
                        )
                    )
    output[threads] = dict(
        wall_ms=wall,
        target_delta_ms=wall - 268.385295 / 12,
        active=occupancy,
        cases=len(rows),
        ranges={
            k: [round(f(x[k] for x in rows), 4) for f in (min, st.median, max)] for k in rows[0]
        },
    )
print(json.dumps(output, indent=2))
