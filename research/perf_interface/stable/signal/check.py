"""Check one handoff observation or replay the independent VM screen."""

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
from statistics import median


FIELDS = "wall mono cpu usage minor major voluntary involuntary jobs bursts returns checksum stamps longest".split()


def require(ok, issue):
    if not ok:
        raise ValueError(issue)


def parse(raw, policy, k, n, count, warm, observer):
    """The caller must separately assess process CPU accounting and stability."""
    require(policy in ("signal", "broadcast", "direct")
            and all(type(x) is int for x in (k, n, count, warm, observer))
            and 1 <= k <= 1 << 20 and 1 <= n <= 20 and 1 <= count <= 65536
            and 0 <= warm <= 65536 and 0 <= observer <= 2, "parameters")
    require(type(raw) is list and len(raw) == len(FIELDS) + n
            and all(type(v) is int and 0 <= v < 1 << 64 for v in raw), "raw shape/range")
    row = dict(zip(FIELDS, raw[:-n], strict=True))
    row["claims"] = raw[-n:]
    require(row["major"] == 0 and row["wall"] > 0 and row["mono"] > 0
            and 100 * abs(row["wall"] - row["mono"]) <= 300000 + row["wall"],
            "clocks or major fault")
    expected = count * (count + 1) // 2 * pow(3, k, 1 << 64) % (1 << 64)
    require(row["jobs"] == row["bursts"] == sum(row["claims"]) == count
            and row["returns"] >= count and row["checksum"] == expected,
            "claimed work")
    if policy == "direct":
        require(row["claims"] == [
            (warm + count + n - 1 - i) // n - (warm + n - 1 - i) // n
            for i in range(n)
        ], "targeted policy")
    stamps = [0, (count + 199) // 200, count][observer]
    require(row["stamps"] == stamps and row["longest"] <= row["wall"]
            and bool(stamps) == bool(row["longest"]), "observer")
    return row


def stability(values):
    require(len(values) == 24, "incomplete series")
    m = median(values)
    require(m > 0, "nonpositive clock")
    mad = median(abs(x-m) for x in values)
    first = abs(median(values[:12]) - median(values[12:]))
    alt = abs(median(values[::4] + values[1::4]) - median(values[2::4] + values[3::4]))
    return dict(
        ok=m >= 1000 and 100*mad <= 15*m and 100*max(first, alt) <= 20*m,
        gaps_pct=[round(100*x/m, 3) for x in (mad, first, alt)],
    )


def ratios(reference, replica):
    values = [y/x for x, y in zip(reference, replica, strict=True)]
    require(len(values) == 24, "incomplete pairs")
    whole = [math.sqrt(a*b) for a, b in zip(values[::2], values[1::2], strict=True)]

    def errors(v):
        e = sorted(abs(100*(r-1)) for r in v)
        return [round(x, 3) for x in (median(e), e[math.ceil(len(e)*.9)-1], max(e))]

    return dict(
        ok=.85 <= median(values) <= 1.15,
        change_pct=round(100*(median(values)-1), 3),
        abs_pct=errors(values),
        mirror_abs_pct=errors(whole),
    )


def misses(rows, lanes):
    require(all(min(r["cpu"], r["usage"]) > 0 for r in rows), "nonpositive accounting")
    return sum(
        10 * r["cpu"] > 11 * lanes * r["wall"] + 500000
        or 10 * abs(r["cpu"] - r["usage"]) > r["cpu"] + 200000
        for r in rows
    )


def replay(path):
    if __package__:
        from . import vm
    else:
        import vm

    lines = iter(path.read_bytes().splitlines(keepends=True))

    def take():
        line = next(lines, None)
        require(line is not None, "truncated")
        obj = json.loads(line)
        require(line == (vm.canonical(obj) + "\n").encode(), "noncanonical")
        return obj

    header = take()
    require(vm.canonical(header["design"]) == vm.canonical(vm.design()), "design")
    require("AMD EPYC" in header["host"]["cpu"] and header["host"]["quota"] == "400000 100000"
            and header["host"]["affinity"] == [0, 1, 2, 3, 4], "vm host")
    data = defaultdict(list)
    for b in range(vm.BLOCKS):
        for arm, tag in vm.order(b):
            policy, pools, count, warm = vm.ARMS[arm]
            parts = []
            for i in range(pools):
                row = take()
                require(len(row) == 5 and vm.canonical(row[:4]) == vm.canonical(
                    [b, arm, tag, i]), "order")
                p = parse(row[4], policy, vm.K, vm.WORKERS, count, warm, vm.OBS[tag])
                parts.append(p)
                if pools > 1:
                    data[f"{arm}.{i}", tag].append(p)
            total = {field: sum(x[field] for x in parts) for field in FIELDS[:11]}
            total["claims"] = list(map(sum, zip(*(p["claims"] for p in parts), strict=True)))
            require(100*abs(total["wall"] - total["mono"]) <= 300000 + total["wall"],
                    "total clocks")
            data[arm, tag].append(total)
    end = take()
    require(list(end) == ["elapsed_ns"] and type(end["elapsed_ns"]) == int
            and end["elapsed_ns"] > 0 and next(lines, None) is None, "trailer")

    report = dict(elapsed_ns=end["elapsed_ns"], sha256=vm.sha(path), cells={}, ratios={}, failures=[])
    for (arm, tag), obs in sorted(data.items()):
        name = f"{arm}/{tag}"
        cell = report["cells"][name] = dict(
            accounting_misses=misses(obs, len(vm.LANES)),
            min_claims=min(min(x["claims"]) for x in obs),
            max_claims=max(max(x["claims"]) for x in obs),
            returns=[min(x["returns"] for x in obs), max(x["returns"] for x in obs)],
        )
        if cell["accounting_misses"] > 2:
            report["failures"].append(f"{name}/accounting")
        for key in ("wall", "cpu"):
            v = [x[key] for x in obs]
            cell[key] = stability(v)
            if not cell[key]["ok"]:
                report["failures"].append(f"{name}/{key}/stability")
            if tag != "a":
                ref = [x[key] for x in data[arm, "a"]]
                pair = report["ratios"].setdefault(name, {})
                pair[key] = ratios(ref, v)
                if not pair[key]["ok"]:
                    report["failures"].append(f"{name}/{key}/ratio")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", nargs="?", type=Path, default=Path(__file__).with_name("vm.jsonl"))
    print(json.dumps(replay(parser.parse_args().file), sort_keys=True, indent=2))
