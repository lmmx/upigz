"""Verify and score the registered order crossover. No calibration output."""

import argparse
from collections import defaultdict
import gzip
import json
from pathlib import Path
from statistics import median

if __package__:
    from . import cross, score, trial
else:
    import cross
    import score
    import trial

HERE = trial.HERE
DATA = HERE / "cross.jsonl.gz"
require = trial.require
FIELDS = ("cpu", "issuer", "wall", "mono", "usage", "loops", "threads")


def total(windows):
    """Sum all eight windows for one child and treatment."""
    require(len(windows) == 8, "window count")
    out = {k: sum(r[k] for r in windows) for k in FIELDS}
    out["leave"] = [t for r in windows for t in r["leave"]]
    return out


def parse(record, b, cell, cpus):
    """Check one launch, including enclosure and every raw exit."""
    block, case, arms, elapsed, child, before, after, rows = record
    require(
        trial.canon([block, case, arms]) == trial.canon([b, cell, cross.pattern(b, cell)]),
        "sequence",
    )
    require(type(elapsed) is int and type(child) is int and elapsed > 0 and child > 0, "child")
    require(len(before) == len(after) == 2, "quota counters")
    require(
        all(
            type(x) is int and type(y) is int and 0 <= x <= y
            for x, y in zip(before, after, strict=True)
        ),
        "throttle",
    )
    require(len(rows) == 33, "records")
    _, it, waves = cell
    by_arm = defaultdict(list)
    for r, arm in zip(rows[:-1], arms, strict=True):
        mode = {"E": "exit", "X": "both"}.get(arm, "plain")
        trial.validate(r, "yield", mode, it, waves, 4, cpus[:4])
        if arm in "EX":
            require(r["cpu"] >= r["issuer"] + sum(r["leave"]), "window exit residual")
        by_arm[arm].append(r)
    outer = rows[-1]
    require(
        set(outer) == {"wall", "mono", "cpu", "usage", "major"}
        and all(type(v) is int and 0 <= v < 1 << 64 for v in outer.values()),
        "outer",
    )
    require(outer["major"] == 0 and min(outer["cpu"], outer["usage"]) > 0, "outer usage")
    require(abs(outer["wall"] - outer["mono"]) <= 3000 + 0.01 * outer["wall"], "outer clocks")
    for field in ("wall", "mono", "cpu"):
        require(outer[field] >= sum(r[field] for r in rows[:-1]), "containment")
    require(elapsed >= outer["mono"], "launcher containment")
    return by_arm, dict(outer, elapsed=elapsed, child=child, throttled=before != after)


def read(path):
    """Verify source pins and the full mirrored sequence."""
    data = defaultdict(list)
    with gzip.open(path, "rt", encoding="ascii", newline="") as stream:

        def take():
            line = stream.readline()
            item = json.loads(line)
            require(trial.canon(item) + "\n" == line, "encoding")
            return item

        header = take()
        require(header["sources"] == cross.identity(), "source pin")
        require("AMD EPYC" in header["model"] and header["quota"] == "400000 100000", "VM")
        cpus = header["cpus"]
        require(len(cpus) >= 4 and cpus == sorted(set(cpus)), "CPU map")
        for b in range(24):
            for c in cross.order(b):
                data[c].append(parse(take(), b, c, cpus))
        require(stream.read() == "", "extra records")
    return data


def misses(rows):
    """Count the joint capacity and usage discrepancies for four lanes."""
    return sum(
        r["cpu"] > r["wall"] * 4 * 1.1 + 50000
        or abs(r["cpu"] - r["usage"]) > r["cpu"] * 0.1 + 20000
        for r in rows
    )


def assess(data):
    """Compare same-work errors across orders and apply the VM veto."""
    require(set(data) == set(cross.CELLS), "registry")
    report = {}
    for cell in cross.CELLS:
        design, it, waves = cell
        records = data[cell]
        require(len(records) == 24, "block count")
        outer = [r for _, r in records]
        label = f"{design}/{it}"
        current = report[label] = {}
        current["throttle_blocks"] = [j for j, r in enumerate(outer) if r["throttled"]]
        current["launch_seconds"] = sum(r["elapsed"] for r in outer) * 1e-9
        current["outer_misses"] = misses(outer)
        current["child_over_outer_cpu"] = median(r["child"] / r["cpu"] for r in outer)
        for field in ("cpu", "wall"):
            current["outer_fraction_" + field] = median(
                1 - sum(w[field] for group in by_arm.values() for w in group) / whole[field]
                for by_arm, whole in records
            )
        failures, tails = [], []
        if current["outer_misses"] > 2:
            failures.append("outer accounting")
        totals = {a: [total(w[a]) for w, _ in records] for a in cross.ARMS}
        for arm in cross.ARMS:
            obs = {"A": "plain", "B": "replica", "E": "exit", "X": "both"}[arm]
            rows = totals[arm]
            errors, m = score.quality(("yield", obs, it, waves * 8, 4), rows)
            values = current[arm] = {
                "wall_mad_half_aa": m[0:3],
                "cpu_mad_half_aa": m[3:6],
                "misses": m[6],
                "coverage": m[7],
                "min_coverage": m[8],
            }
            if arm in "EX":
                values["min_exit_residual_ns"] = m[12]
            if arm == "X":
                values["thread_over_span"] = m[9]
                values["median_interval_residual_ns"] = m[10]
            positions = [[w[arm][j] for w, _ in records] for j in range(8)]
            values["window_misses"] = [misses(p) for p in positions]
            if max(values["window_misses"]) > 2:
                errors.append("window_accounting")
            for field in ("wall", "cpu"):
                values["unstable_windows_" + field] = [
                    j for j, p in enumerate(positions) if score.stability([r[field] for r in p])[0]
                ]
                if arm == "A":
                    continue
                ratios = [r[field] / ref[field] for r, ref in zip(rows, totals["A"], strict=True)]
                ratio, low, high, mae, p90 = score.paired(ratios)
                values[field + "_vs_A"] = dict(
                    ratio=ratio, pair3=low, pair10=high, median_absolute_error=mae, p90=p90
                )
                if not 0.85 <= ratio <= 1.15:
                    errors.append(field + "_ratio")
                if arm == "B" and mae > 0.085:
                    errors.append(field + "_precision")
                if arm == "B" and p90 > 0.15:
                    tails.append(field)
            failures.extend(arm + "/" + e for e in errors)
        current.update(failures=failures, replica_tails=tails)
    changes = {}
    for it in (trial.SHORT, trial.LONG):
        changes[str(it)] = {
            k: report[f"crossed/{it}"]["B"][k + "_vs_A"]["median_absolute_error"]
            - report[f"grouped/{it}"]["B"][k + "_vs_A"]["median_absolute_error"]
            for k in ("wall", "cpu")
        }
    throttle = any(c["throttle_blocks"] for c in report.values())
    improved = all(d["wall"] < 0 for d in changes.values())
    crossed_failed = any(c["failures"] for name, c in report.items() if name.startswith("crossed"))
    return dict(
        diagnostics=report,
        crossed_minus_grouped=changes,
        improved=improved,
        quota_throttled=throttle,
        recommend_crossed=improved and not crossed_failed and not throttle,
    )


def main():
    """Replay the published digest or inspect a separately supplied file."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, nargs="?", default=DATA)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.source.resolve() == DATA.resolve():
        require(trial.digest(DATA) == (HERE / "cross.sha256").read_text().strip(), "receipt")
    report = assess(read(args.source))
    result = json.dumps(report, sort_keys=True, indent=2, allow_nan=False) + "\n"
    if args.out:
        with args.out.open("x") as f:
            f.write(result)
    else:
        require((HERE / "cross-report.json").read_bytes() == result.encode(), "summary")
    for name, case in report["diagnostics"].items():
        print(name, case["failures"], "throttle blocks", case["throttle_blocks"])
    print("Crossover wall error improved at both lengths:", report["improved"])
    print("Recommend crossover on VM:", report["recommend_crossed"])


if __name__ == "__main__":
    main()
