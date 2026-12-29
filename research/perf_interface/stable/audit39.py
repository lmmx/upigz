"""Offline readback only. Emit diagnostics in ratios, counts and percentages."""

import hashlib
import io
import json
import subprocess
import tarfile
import tempfile
from collections import defaultdict
from itertools import combinations
from pathlib import Path
from statistics import median as med

ROOT = Path(__file__).resolve().parents[3]
SOURCE = "a736602b9e44f22a28463681bbc039075b9be169"
EVIDENCE = "9d39529146403dd95ab99f9babcebeff8c23f098"
RUN = "20261229T003531Z"
DIGEST = "8307b11a4dbbca760d7002584f6892d3560791d47d8265ca5d3eaafa5fac2adb"


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def receipt(blob):
    require(hashlib.sha256(blob).hexdigest() == DIGEST, "archive hash")
    with tempfile.TemporaryDirectory() as tmp:
        out, tree = Path(tmp) / "run", Path(tmp) / "source"
        out.mkdir()
        with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
            for name in (
                "clock",
                "probe",
                "commit.txt",
                "manifest.json",
                "complete.json",
                "review.json",
                "raw.jsonl",
                "outcome.txt",
            ):
                (out / name).write_bytes(archive.extractfile(f"{RUN}/{name}").read())
        require(
            (out / "outcome.txt").read_text().strip() == "INVALID or incomplete, attempt spent",
            "outcome",
        )
        # No archived executable bits, no modification of identity() or replay().
        subprocess.run(["git", "clone", "-q", "--shared", "-n", ROOT, tree], check=True)
        subprocess.run(["git", "checkout", "-q", "--detach", SOURCE], cwd=tree, check=True)
        p = subprocess.run(
            ["python3", "-I", "research/perf_interface/independent_i9/recipe.py", "check", out],
            cwd=tree,
            text=True,
            capture_output=True,
        )
        require(
            p.returncode == 1
            and p.stderr.splitlines()[-1] == "ValueError: quality failure, no calibration",
            p.stderr,
        )
        review = json.loads((out / "review.json").read_text())
        require(
            review["valid"] is False and review["calibration"] == review["paired"] == {},
            "not the spent attempt",
        )
        return review, list(map(json.loads, (out / "raw.jsonl").read_text().splitlines()))


def series(lines):
    data = defaultdict(list)
    for b in range(24):
        for pos, (block, key, lanes, heat, mhz, values) in enumerate(
            lines[b * 87 + 1 : b * 87 + 86]
        ):
            require(block == b, "block index")
            mode, k, n, place = key
            common = dict(position=pos, temp=heat[0], mhz=mhz)
            if mode in ("plain", "exit"):
                w, u, c, loops, _ = values
                data[(*key, "clock")].append(
                    dict(common, wall=w, cpu=c, usage=u * 1000, loops=loops)
                )
            else:
                phases = ("first", "rewrite", "unmap") if mode in ("base", "huge") else ("run",)
                for i, phase in enumerate(phases):
                    w, m, c, u, minor, major, vol, inv = values[8 * i : 8 * i + 8]
                    obs = dict(common, wall=w, cpu=c, usage=u, voluntary=vol, involuntary=inv)
                    if mode in ("signal", "broadcast"):
                        obs["returns"] = values[10]
                    data[(*key, phase)].append(obs)
    require(
        len(lines) == 24 * 87 and len(data) == 113 and all(len(r) == 24 for r in data.values()),
        "coverage",
    )
    return data


def split(v, indices):
    return abs(
        med(x for i, x in enumerate(v) if i in indices)
        - med(x for i, x in enumerate(v) if i not in indices)
    ) / med(v)


def stability(v):
    m = med(v)
    return (
        med(abs(x - m) for x in v) / m,
        split(v, range(12)),
        split(v, {i for i in range(24) if i // 2 % 2 == 0}),
    )


def sensitivity(v):
    # All labelled 6 vs 6 splits of the 12 whole mirrored pairs.
    return sum(
        split(v, {j for i in a for j in (2 * i, 2 * i + 1)}) > 0.20
        for a in combinations(range(12), 6)
    )


def name(cell):
    return "/".join(map(str, cell))


def audit(review, data):
    failed = {"wall": [], "cpu": []}
    stats = {}
    for cell, rows in sorted(data.items()):
        mode, k, n, place, phase = cell
        label = name(cell)
        record = stats[label] = {}
        for metric in failed:
            v = [r[metric] for r in rows]
            mad, drift, alt = stability(v)
            record[metric] = [round(100 * x, 4) for x in (mad, drift, alt)]
            if med(v) < 1000 or mad > 0.15 or max(drift, alt) > 0.20:
                failed[metric].append(label + " unstable " + metric)
                record[metric + "_splits_over_20"] = sensitivity(v)
        lanes = 1 if phase == "unmap" else max(1, n)
        misses = sum(
            abs(r["usage"] - r["cpu"]) > 0.1 * r["cpu"] + 20000
            or r["cpu"] > 1.1 * lanes * r["wall"] + 50000
            for r in rows
        )
        record["misses"] = misses
        if misses > 2 or any(min(r["usage"], r["cpu"]) <= 0 for r in rows):
            failed["cpu"].append(label + " accounting")
        if phase == "clock":
            coverage = med(r["cpu"] / r["loops"] for r in rows)
            record["coverage"] = round(coverage, 6)
            if not 0.85 <= coverage <= (2 if k == 262144 else 1.5):
                failed["cpu"].append(label + " busy loop coverage")
            if mode == "plain":
                other = data[("exit", *cell[1:])]
                for metric in ("cpu", "wall", "loops", "usage"):
                    ratio = med(o[metric] / r[metric] for o, r in zip(other, rows, strict=True))
                    record["exit_" + metric] = round(ratio, 6)
                    if metric in failed and not 0.85 <= ratio <= 1.15:
                        failed[metric].append(label + " exit observer " + metric)
    for metric, failures in failed.items():
        require(sorted(failures) == sorted(review[metric + "_failures"]), "failure mismatch")
    return stats


def signs(data):
    """Count direction across whole order pairs. No per-unit timings."""
    for (mode, k, n, place, phase), rows in sorted(data.items()):
        refs = []
        if mode in ("broadcast", "inside", "allocate"):
            refs.append(
                (
                    dict(broadcast="signal", inside="outside", allocate="inside")[mode],
                    k,
                    n,
                    place,
                    phase,
                )
            )
        if place == "packed":
            refs.append((mode, k, n, "spread", phase))
        if phase == "first":
            refs.append((mode, k, n, place, "rewrite"))
            if k:
                refs.append((mode, 0, n, place, phase))
        for ref in refs:
            counts = []
            for metric in ("wall", "cpu"):
                d = [r[metric] - s[metric] for r, s in zip(rows, data[ref], strict=True)]
                sums = [a + b for a, b in zip(d[::2], d[1::2], strict=True)]
                counts.append([sum(x > 0 for x in sums), sum(x == 0 for x in sums)])
            yield name((mode, k, n, place, phase)) + " vs " + name(ref), counts


def report():
    blob = subprocess.check_output(
        ["git", "show", f"{EVIDENCE}:i9-independent/{RUN}.tar.gz"], cwd=ROOT
    )
    review, lines = receipt(blob)
    data = series(lines)
    return dict(review=review, diagnostics=audit(review, data), positive_tie=dict(signs(data)))


if __name__ == "__main__":
    print(json.dumps(report(), sort_keys=True, indent=2))
