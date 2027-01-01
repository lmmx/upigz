"""Compare every direct and ordinary-consumer control against each identical release label."""

from collections import defaultdict
import gzip
import json
import math
from statistics import geometric_mean, mean, stdev

from audit import DATA, RUNS
from score import replay, pretty, t_crit
from screen import COLS, GRIDS, LAYOUTS, need

METRICS = ("wall_ns", "cpu_ns", "process_ns")
REFS = ("base", "dup", "center")


def table(cells):
    """Print one Markdown table row."""
    print("| " + " | ".join(map(str, cells)) + " |")


def flags(trial):
    """Report every >3% duplicate and adverse interval without selecting a baseline after observation."""
    grid, _, n, names = RUNS[trial]
    release, independent, combined, duplicate = names.split()
    need((release, duplicate) == ("base", "dup") and grid in ("members", "one", "ordinary"), trial)
    keys = [(*k, l) for k in GRIDS[grid] for l in LAYOUTS[grid]]
    rows = {
        (r["arm"], ref, r["key"]): r["ratios"]
        for ref in REFS
        for r in replay(DATA / (trial + ".jsonl.gz"), ref)
    }
    need(len(rows) == 8 * len(keys), trial + " controls")
    print(f"## {trial}\n")
    print(
        f"[Raw {n}-pair study](data/{trial}.jsonl.gz) • [first control](data/{trial}-all-base.md) • [duplicate](data/{trial}-all-dup.md) • [center](data/{trial}-all-center.md) • [increment](data/{trial}-{combined}-{independent}.md)\n"
    )
    table(
        [
            "Source",
            "Cells",
            "Wall ↓ / ↑",
            "CPU ↓ / ↑",
            "Process ↓ / ↑",
            "Peak ratios",
            "Fault ratios",
        ]
    )
    print("|---|---:|---:|---:|---:|---:|---:|")
    for arm in (independent, combined):
        v = [rows[arm, "center", k] for k in keys]

        def spread(metric):
            pts = [obs[metric][0] for obs in v]
            return f"{min(pts):.4f}–{max(pts):.4f}"

        counts = [f"{sum(r[m][2] < 1 for r in v)} / {sum(r[m][1] > 1 for r in v)}" for m in METRICS]
        table([arm, len(keys), *counts, spread("rss_kib"), spread("faults")])
    print()
    if grid == "ordinary":
        print(
            "Equal-weight parallel elapsed / CPU ratios across 4, 10, 16 and 20 workers, for this recording only.\n"
        )
        table(
            [
                "Input",
                "API",
                f"{independent} / center",
                f"{combined} / center",
                f"{combined} / {independent}",
            ]
        )
        print("|---|---|---:|---:|---:|")
        increment = {
            r["key"]: r["ratios"]
            for r in replay(DATA / (trial + ".jsonl.gz"), independent)
            if r["arm"] == combined
        }
        for f in dict.fromkeys(k[0] for k in keys):
            for api in ("stream", "fresh"):
                parallel = [k for k in keys if k[:2] == (f, api) and k[2] != 1]
                need(len(parallel) == 4, "parallel coverage")
                pts = []
                for arm in (independent, combined, "increment"):
                    observed = [
                        (increment[k] if arm == "increment" else rows[arm, "center", k])
                        for k in parallel
                    ]
                    pts.append(
                        " / ".join(
                            f"{geometric_mean(v[m][0] for v in observed):.4f}" for m in METRICS[:2]
                        )
                    )
                table([f, api, *pts])
        print()
    warned = [
        (k, rows["dup", "base", k]["wall_ns"])
        for k in keys
        if not 0.97 <= rows["dup", "base", k]["wall_ns"][0] <= 1.03
    ]
    print(f"Duplicate warnings in {len(warned)} of {len(keys)} cells.\n")
    if warned:
        table(["Input", "Call", "T", "Layout", "Duplicate / first release, wall [95%]"])
        print("|---|---|---:|---|---:|")
        for k, value in warned:
            table([*k, pretty(value)])
        print()
    adverse = []
    for k in keys:
        for arm in (independent, combined):
            for metric in METRICS:
                if metric == "process_ns" and k[1] == "cli":
                    continue
                ratios = [rows[arm, r, k][metric] for r in REFS]
                if any(r[1] > 1 for r in ratios):
                    adverse.append([*k, arm, metric.removesuffix("_ns"), *map(pretty, ratios)])
    if adverse:
        table(
            [
                "Input",
                "Call",
                "T",
                "Layout",
                "Arm",
                "Metric",
                "vs first",
                "vs duplicate",
                "vs center",
            ]
        )
        print("|---|---|---:|---|---|---|---:|---:|---:|")
        for event in adverse:
            table(event)
        print()
    else:
        print("No adverse wall, CPU or process interval against either control or their center.\n")


def resources():
    """Reconstruct matched absolute differences without treating half-pairs as independent."""
    path = DATA / "c8-targets.jsonl.gz"
    ratios = {
        (row["arm"], ref, row["key"]): row["ratios"]
        for ref in ("base", "center", "r1", "s1")
        for row in replay(path, ref)
    }
    with gzip.open(path, "rt") as f:
        h = json.loads(next(f))
        need(h["pairs"] == 24 and h["arms"] == "base r1 s1 c8 dup".split(), "target comparison")
        records = defaultdict(list)
        for row in map(json.loads, f):
            if isinstance(row, list) and row[0] == "sample":
                _, cell, pair, arm, metrics = row
                records[tuple(cell), pair, arm].append(metrics)
    need(len(records) == 8 * 24 * 5 and all(len(v) == 2 for v in records.values()), "arm pairs")

    def contrast(cell, arm, ref, metric):
        col = COLS.index(metric)
        changes = []
        for pair in range(h["pairs"]):

            def average(who):
                return mean(row[col] for row in records[cell, pair, who])

            baseline = (average("base") + average("dup")) / 2 if ref == "center" else average(ref)
            changes.append(average(arm) - baseline)
        estimate = mean(changes)
        half = t_crit(len(changes) - 1) * stdev(changes) / math.sqrt(len(changes))
        return f"{estimate:+.1f} [{estimate - half:+.1f}, {estimate + half:+.1f}]"

    print("""## Memory and output release

[24-pair target comparison](data/c8-targets.jsonl.gz) • [Caller](../../bench/qual_0_1_4_v2/driver.rs) • [Pressure limits](C8.md#growth-check-stopped-on-c8)

A retrospective resource check of the same timed processes. Each difference is in the original units. Average both halves of one mirrored pair for each source. Subtract the indicated reference in that pair. Center uses the arithmetic mean of the two identical release labels for the absolute differences. Duplicate / base compares the identical binaries directly. Report the mean difference and a Student interval over 24 pairs. These are per-cell 95% intervals. Positive differences indicate more use.

Peak is the launcher's process maximum RSS in KiB. Retained is process VmRSS in KiB sampled by the caller after releasing any fresh output, with the input and decoder still live. These are different Linux measurements. Neither isolates allocator bytes. Faults are minor faults during the API call. The last column is a time ratio to the indicated reference, including output drop for fresh, still excluding input loading and decoder teardown. Center in the ratio column uses the same geometric mean as the main timing tables. On stream it is the call ratio.
""")
    table(
        [
            "Input",
            "Call",
            "T",
            "Layout",
            "Arm / ref",
            "Peak Δ KiB",
            "Retained Δ KiB",
            "Faults Δ",
            "Time through drop [95%]",
        ]
    )
    print("|---|---|---:|---|---|---:|---:|---:|---:|")
    for cell in map(tuple, h["keys"]):
        for arm, ref in [
            ("dup", "base"),
            ("r1", "center"),
            ("s1", "center"),
            ("c8", "center"),
            ("c8", "r1"),
            ("c8", "s1"),
        ]:
            table(
                [
                    *cell,
                    f"{arm} / {ref}",
                    *(contrast(cell, arm, ref, k) for k in ("rss_kib", "retained_kib", "faults")),
                    pretty(ratios[arm, ref, cell]["drop_ns"]),
                ]
            )
    print()


def same_text():
    """Measure movement in full CLI times for pairs with identical linked .text sections."""
    from boundary_audit import archive, linked_code

    _, binaries = archive()
    linked_code(binaries)
    print("""## CLI controls with identical machine code

[Linked sections](data/direct-offsets.txt) • [Interpretation](CONTROLS.md)

Each pairing changes fresh scheduling. Every listed pair has the same CLI .text bytes, size and address within its layout. The full files differ. Compare only calls made in the same rounds. The range shows the smallest and largest elapsed point estimates among the named cells. Treat these as a diagnostic of instability. Never subtract one of these shifts from a different measurement.
""")
    table(
        [
            "Recording",
            "Contrast",
            "Cells",
            "Wall range",
            "Over 3% either way",
            "Wall ↓ / ↑",
            "CPU ↓ / ↑",
        ]
    )
    print("|---|---|---:|---:|---:|---:|---:|")
    for trial, a, b in [
        ("c7-grid", "f1", "base"),
        ("c7-grid", "c7", "c3"),
        ("c7-one", "c7", "c3"),
        ("c7-members", "c7", "c3"),
        ("c9-grid", "f2", "base"),
        ("c9-grid", "c9", "c8"),
        ("c9-grid", "r9", "r1"),
    ]:
        values = [
            r["ratios"]
            for r in replay(DATA / (trial + ".jsonl.gz"), b)
            if r["arm"] == a and r["key"][1] == "cli"
        ]
        pts = [v["wall_ns"][0] for v in values]
        need(len(pts) == (20 if trial.endswith("grid") else 4), "CLI control cells")
        counts = [
            f"{sum(v[m][2] < 1 for v in values)} / {sum(v[m][1] > 1 for v in values)}"
            for m in METRICS[:2]
        ]
        table(
            [
                f"[{trial}](data/{trial}.jsonl.gz)",
                f"{a} / {b}",
                len(pts),
                f"{min(pts):.4f}–{max(pts):.4f}",
                sum(not 0.97 <= x <= 1.03 for x in pts),
                *counts,
            ]
        )


def report():
    """Read all six supplementary comparisons separately, including the two rejected arms."""
    print("""# Checks on direct and ordinary calls

[Interpretation and reproduction](CONTROLS.md) • [Exact source comparisons](REVIEW.md)

All contrasts use paired log ratios on the entire file in one recording. The first and duplicate controls are the identical #100 executable. Center weights those two equally on the log scale. The summary counts intervals wholly below / above parity against center. Peak memory and page fault ranges are the extremes of the point estimates against center. Process includes launch and input loading. For CLI this is also the wall measurement.

The warning table includes each duplicate elapsed estimate more than 3% away from parity. The last table includes each time or CPU interval wholly above one against any of the three references, with the two other estimates alongside. Intervals are 95% per cell with no adjustment across comparisons. No warmup deletion, outlier removal or repeated sampling on the basis of the signs. The ordinary G consumer is a separate build. C3 and C7 retain a known allocation problem irrespective of timing.
""")
    for arm in ("c8", "c7"):
        for suffix in ("one", "members", "ordinary"):
            flags(arm + "-" + suffix)
    resources()
    same_text()


if __name__ == "__main__":
    report()
