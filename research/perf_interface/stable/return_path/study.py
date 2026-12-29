"""Test reentry into a private cycle after a queue handoff. No price output."""

import fcntl
import hashlib
import json
import re
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
BASE = HERE.parent
sys.path.insert(0, str(BASE))
import panel
from interface import Case, CLOCKS, STEPS, old, handoff, canon, require, compare

WIDTHS = [(1, "single"), (4, "single"), (8, "single"), (8, "lane"), (20, "single"), (20, "lane")]
CONTROL = (1, "walk", 0)


def source():
    """Keep CP62 immutable. Build one binary with a runtime choice of owner."""
    code = (BASE / "mix.c").read_text()
    for before, after in (
        ("static enum policy policy;", "static enum policy policy;\nstatic int lane_mode;"),
        (
            'if (!strcmp(argv[1], "single")) policy = SINGLE;',
            'lane_mode = !strcmp(argv[1], "lane");\n    if (lane_mode || !strcmp(argv[1], "single")) policy = SINGLE;',
        ),
        ("warm(p);", "warm(p);\n    int owner = lane_mode ? p->id % lanes : p->id;"),
        (
            "const volatile U *chain = p->chain;",
            "const volatile U *chain = team[owner].chain;",
        ),
    ):
        require(code.count(before) == 1, "source drift")
        code = code.replace(before, after)
    return code


def sources():
    return dict(
        panel.inputs(),
        study=old.sha(HERE / "study.py"),
        plan=old.sha(HERE / "PLAN.md"),
        generated=hashlib.sha256(source().encode()).hexdigest(),
    )


def schedule(b):
    def rank(key):
        return hashlib.sha256(canon([6604, b // 2, key]).encode()).digest()

    keys = [(n, mode, t) for n, mode in WIDTHS for t in (0, 1, 5)] + [CONTROL]
    ordered = [
        (key, a)
        for key in sorted(keys, key=rank)
        for a in sorted("ABO" if key == CONTROL else "AB", key=lambda arm: rank([key, arm]))
    ]
    return ordered[::-1] if b % 2 else ordered


def command(key, arm):
    n, mode, t = key
    if key == CONTROL:
        c = Case("cache", "huge", 1, 128, STEPS, seed=6603)
        return c, c.args(arm, [])
    # Both variants use SINGLE issue and checksum semantics.
    c = Case("mix", "single", n, 6144, 800, 160, 6602 if t == 5 else 6601, t)
    return c, [mode, *c.args(arm, [])[1:]]


def collect(path):
    vm = panel.machine()
    panel.check_machine(vm)
    require(
        not old.git(
            "status",
            "--porcelain",
            "--",
            *[str(BASE / k) for k in panel.FILES],
            str(HERE / "study.py"),
            str(HERE / "PLAN.md"),
        ),
        "uncommitted source",
    )
    with tempfile.TemporaryDirectory() as tmp, open("/tmp/cfarbench", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        root = Path(tmp)
        path.mkdir()
        (root / "new.c").write_text(source())
        for name, src in (("mix", root / "new.c"), ("cache", BASE / "cache/chase.c")):
            subprocess.run(["gcc", *old.FLAGS, "-I", BASE, src, "-o", root / name], check=True)
        meta = dict(
            vm=vm,
            revision=old.git("rev-parse", "HEAD"),
            sources=sources(),
            flags=old.FLAGS,
            compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
            bins={k: old.sha(root / k) for k in ("mix", "cache")},
        )
        panel.write(path / "manifest.json", meta)
        with (path / "raw.jsonl").open("x") as f:

            def emit(*v):
                print(canon(v), file=f, flush=True)

            for b in range(24):
                require(panel.machine() == vm, "host drift")
                emit(b, panel.counters())
                for key, a in schedule(b):
                    c, args = command(key, a)
                    start = time.monotonic_ns()
                    out = subprocess.check_output([root / c.family, *args], timeout=20, text=True)
                    emit(b, key, a, args, list(map(int, out.split())), time.monotonic_ns() - start)
                emit(b, panel.counters())
                print("block", b, flush=True)
    panel.write(
        path / "complete.json", {k: old.sha(path / k) for k in ("manifest.json", "raw.jsonl")}
    )
    panel.write(path / "review.json", replay(path))


def assess(data):
    errors, flags, diag = [], [], {}
    require(set(data) == set(schedule(0)), "incomplete keys")
    for key, a in schedule(0):
        rows = data[key, a]
        label = "/".join(map(str, (*key, a)))
        require(len(rows) == 24, "incomplete block")
        d = diag[label] = {}
        d["misses"] = handoff.misses(rows, min(key[0], 4))
        if d["misses"] > 2:
            errors.append(label + " accounting")
        if key != CONTROL:
            d["min_participants"] = min(sum(j > 0 for j in r["claims"]) for r in rows)
            d["largest_claim"] = max(max(r["claims"]) for r in rows)
            d["returns"] = [min(r["returns"] for r in rows), max(r["returns"] for r in rows)]
        for m in CLOCKS:
            v = [r[m] for r in rows]
            d[m] = handoff.stability(v)
            if not d[m]["ok"]:
                errors.append(label + " " + m + " stability")
            if a != "A":
                p = d[m + "_vs_A"] = compare([r[m] for r in data[key, "A"]], v)
                if not 0.85 <= p["ratio"] <= 1.15:
                    errors.append(label + " " + m + " ratio")
                if a == "B":
                    if p["mad_from_one"] > 0.085:
                        errors.append(label + " " + m + " precision")
                    if p["p90"] > 0.15:
                        flags.append(label + " " + m)
        if a == "O":
            for field in ("loops", "threads"):
                d[field] = median(r["cpu"] / r[field] for r in rows)
                if not 0.85 <= d[field] <= 1.5:
                    errors.append(label + " " + field + " coverage")
    return dict(failures=errors, tails=flags, diagnostics=diag)


def spread(v):
    paired = sorted((x + y) / 2 for x, y in zip(v[::2], v[1::2], strict=True))
    return [paired[2], median(paired), paired[9]]


def challenge(data, clean):
    results = {}
    for m in CLOCKS:

        def values(key):
            return [r[m] for r in data[key, "A"]]

        d = [v * (800 * 2048 / STEPS) for v in values(CONTROL)]
        tests, locality = {}, {}
        for n, mode in WIDTHS:
            target = values((n, mode, 5))
            row = tests[f"{n}/{mode}"] = {}
            for t, name in ((0, "warm"), (1, "first")):
                base = values((n, mode, t))
                residual = [
                    (x + (5 - t) * z) / y - 1 for x, y, z in zip(base, target, d, strict=True)
                ]
                row[name] = (median(base) + (5 - t) * median(d)) / median(target) - 1
                row[name + "_mirror"] = spread(residual)
            if mode == "lane":
                for t in (0, 1, 5):
                    private = values((n, "single", t))
                    shared = values((n, "lane", t))
                    locality[f"{n}/{t}"] = compare(shared, private)
        errors = {k: median(abs(v[k]) for v in tests.values()) for k in ("warm", "first")}
        better = all(
            abs(tests[k]["first"]) < abs(tests[k]["warm"]) for k in ("8/single", "20/single")
        )
        local = all(
            0.85 <= locality[f"{n}/0"]["ratio"] <= 1.15 and locality[f"{n}/1"]["ratio"] > 1
            for n in (8, 20)
        )
        results[m] = dict(
            tests=tests,
            private_over_lane=locality,
            median_absolute=errors,
            locality_pattern=local,
            private_improved=better,
        )
    w = results["wall"]
    err = w["median_absolute"]
    return dict(
        results=results,
        quality_pass=clean,
        calibration={},
        paired={},
        transfer_supported=clean
        and w["private_improved"]
        and err["first"] < min(0.15, err["warm"]),
    )


def replay(path):
    m = panel.read(path / "manifest.json")
    panel.check_machine(m["vm"])
    require(
        m["sources"] == sources()
        and m["flags"] == old.FLAGS
        and re.fullmatch("[0-9a-f]{40}", m["revision"])
        and m["compiler"].startswith("gcc ")
        and set(m["bins"]) == {"mix", "cache"}
        and all(re.fullmatch("[0-9a-f]{64}", x) for x in m["bins"].values()),
        "identity",
    )
    for name, digest in m["sources"].items():
        if name == "generated":
            continue
        source_path = {"study": HERE / "study.py", "plan": HERE / "PLAN.md"}.get(name, BASE / name)
        content = subprocess.check_output(
            ["git", "show", f"{m['revision']}:{source_path.resolve().relative_to(old.ROOT)}"],
            cwd=old.ROOT,
        )
        require(hashlib.sha256(content).hexdigest() == digest, "revision mismatch")
    require(
        panel.read(path / "complete.json")
        == {k: old.sha(path / k) for k in ("manifest.json", "raw.jsonl")},
        "completion",
    )
    data, hot, elapsed = defaultdict(list), [], 0
    with (path / "raw.jsonl").open() as f:

        def take():
            line = f.readline()
            item = json.loads(line)
            require(canon(item) + "\n" == line, "canonical")
            return item

        last = [0] * 3
        for b in range(24):
            index, start = take()
            require(type(index) is int and index == b, "index")
            time_sum = 0
            for key, a in schedule(b):
                c, args = command(key, a)
                i, k, arm, argv, raw, ns = take()
                require(canon([i, k, arm, argv]) == canon([b, key, a, args]), "order")
                row = c.parse(a, [], raw)["run"]
                require(type(ns) is int and ns >= row["mono"] > 0, "parent envelope")
                time_sum += ns
                data[key, a].append(row)
            index, end = take()
            require(
                type(index) is int
                and index == b
                and len(start) == len(end) == 3
                and all(
                    type(x) is type(y) is int and z <= x <= y
                    for x, y, z in zip(start, end, last, strict=True)
                )
                and end[0] - start[0] >= time_sum,
                "timing",
            )
            if start[1:] != end[1:]:
                hot.append(b)
            elapsed += end[0] - start[0]
            last = end
        require(not f.read(), "extra")
    r = assess(data)
    return dict(r, elapsed_ns=elapsed, throttled=hot, **challenge(data, not (r["failures"] or hot)))


if __name__ == "__main__":
    if sys.argv[1:] == ["vm"]:
        collect(HERE / "vm")
    else:
        require(sys.argv[1:] == ["check"], "usage: study.py vm|check")
    review = replay(HERE / "vm")
    require(canon(review) == canon(panel.read(HERE / "vm/review.json")), "review drift")
    print(canon({k: v for k, v in review.items() if k != "diagnostics"}))
