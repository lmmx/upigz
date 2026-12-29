"""Fresh-only repair guard. Reuse the original rule after checking the whole receipt."""

import json
import math
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent / "fresh_followup"))
import fresh as draft  # noqa: E402

m3a = draft.m3a
panels = m3a.panels
REGISTRATION = "docs/journal/2026-12-29-m3a-fresh-qualification.md"
FULL = {
    **draft.plan(),
    "question": "Does the selected fresh decoder with all repairs meet the same-chunk guard against qualified M3a?",
    "registration": REGISTRATION,
}
DRY = draft.dry(FULL)


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def canonical(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def unique(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate JSON key")
    return result


def parse(s):
    return json.loads(s, object_pairs_hook=unique)


def read(path):
    return parse(path.read_text())


def rows(path):
    return [parse(line) for line in path.read_text().splitlines()]


def check_plan(plan, dry):
    require(type(dry) is bool, "missing run kind")
    require(
        canonical(plan) == canonical(DRY if dry else FULL),
        "foreign plan or wrong run kind",
    )
    errors = panels.check(plan) + m3a.check(plan)
    require(not errors, str(errors))


def number(v, minimum=0):
    return type(v) in (int, float) and math.isfinite(v) and v >= minimum


def check_child(p, arm, row, exact):
    pin = FULL["corpora"][p["corpus"]]
    require(row["termination"] == "success" and row["err"] == "", "unsuccessful child")
    require(
        row["hash"] == pin["hash"] and row["out_bytes"] == pin["raw_bytes"],
        "wrong output",
    )
    if exact:
        require(row["sha256"] == pin["raw_sha256"], "wrong SHA-256")
        require(not m3a.misrouted(p, arm, row), "wrong path or missing chunks")
        if not arm.startswith("ctrl"):
            require(
                all(
                    type(row[k]) is int and row[k] >= 0
                    for k in ("chunks_kept", "stretches", "fp_recoveries")
                ),
                "bad path counts",
            )
    require(
        number(row["wall"]) and row["wall"] > 0 and number(row["cpu"]),
        "bad child timing",
    )
    require(
        number(row["read_ms"]) and number(row["others_s"], -math.inf),
        "bad read or load",
    )
    require(type(row["rss_kb"]) is int and row["rss_kb"] > 0, "bad RSS")
    require(
        row["warm_ms"] == []
        and len(row["api_ms"]) == 1
        and m3a.score.number(row["api_ms"][0])
        and m3a.score.number(row["drop_ms"]),
        "bad fresh timing",
    )
    require(len(row["cpu_ms"]) == 1 and number(row["cpu_ms"][0]), "bad CPU record")
    for k in ("minflt", "nivcsw"):
        require(
            len(row[k]) == 1 and type(row[k][0]) is int and row[k][0] >= 0,
            "bad resource record",
        )
    require(
        row["read_ms"] + row["api_ms"][0] + row["drop_ms"] <= row["wall"] * 1000 + 0.001,
        "impossible child times",
    )


def layout_ok(layout):
    require(set(layout) == set(panels.LAYOUTS), "missing layout")
    for total, bad in layout.values():
        require(
            type(total) is int and type(bad) is int and 0 <= bad <= total and total > 0,
            "branch count",
        )
    require(layout["D"][1] > 0 and 20 * layout["J"][1] <= layout["D"][1], "branch alignment")


def check_grid(plan, dry, builds, cpus, exact, samples, batches, complete, timeline):
    """Check order *between* panels as well as the original within-panel checks."""
    check_plan(plan, dry)
    require(
        set(builds) == set(panels.LAYOUTS)
        and len(set(builds.values())) == 2
        and all(re.fullmatch("[0-9a-f]{64}", h) for h in builds.values()),
        "two build digests required",
    )
    expected = {arm: builds[arm[-1]] for arm in panels.ARMS}
    if not dry:
        require(cpus == list(range(20)), "i9 requires all 20 logical CPUs")
    preflights = [(p, a) for p in plan["panels"] for a in panels.ARMS]
    for (p, arm), r in zip(preflights, exact, strict=True):
        require((r["panel"], r["arm"]) == (panels.name(p), arm), "wrong preflight order")
        check_child(p, arm, r, True)
    order = panels.schedule(plan)
    size = plan["rounds_per_batch"] * panels.CYCLE
    require(len(samples) == len(order) * size, "incomplete measured calls")
    elapsed, first, waited = (timeline[k] for k in ("elapsed", "first_batch", "waited"))
    require(number(waited) and waited <= plan["wait_seconds"], "busy-wait ceiling")
    require(
        number(elapsed) and number(first) and first <= elapsed <= plan["budget_seconds"],
        "total time ceiling",
    )
    require(first >= sum(r["wall"] for r in exact), "impossible time to first batch")
    require(
        complete == f"{len(order)} batches, {waited:.0f} s waited for a quiet machine\n",
        "missing completion or wrong waits",
    )
    require(
        timeline["children"] == len(exact) + len(order) * (size + panels.CYCLE),
        "wrong process count",
    )
    prev = 0
    effort = minimum = 0
    ends = timeline["batch_ends"]
    require(len(ends) == len(order), "missing monotonic batch ends")
    last = first
    for pos, ((p, i), b) in enumerate(zip(order, batches, strict=True)):
        name = panels.name(p)
        require((b["panel"], b["index"]) == (name, i), "wrong batch sequence")
        require(number(b["at"]) and b["at"] > prev, "batch timestamp")
        prev = b["at"]
        tick = b["effort_seconds"]
        require(number(tick) and tick > 0, "batch effort")
        end = ends[pos]
        require(
            number(end) and last + tick <= end + 0.001 and end <= elapsed,
            "inconsistent batch duration",
        )
        last = end
        require(
            number(b["others_before"]) and b["others_before"] <= m3a.run.MAX_BUSY,
            "quiet gate",
        )
        require(
            type(b["core_throttles"]) is int and b["core_throttles"] >= 0,
            "missing throttle counter",
        )
        require(b["package_c"] is None or number(b["package_c"]), "bad temperature")
        mach = b["machine"]
        pin = plan["corpora"][p["corpus"]]
        require(mach["files"] == {pin["file"]: pin["gz_sha256"]}, "wrong batch input")
        require(mach["executables"] == expected, "wrong batch executables")
        require(
            mach["cpus"] == cpus and mach["machine"] == "x86_64",
            "changed CPU set or architecture",
        )
        if not dry:
            require(mach["quota"] == "unlimited", "CPU restriction")
        part = samples[pos * size : (pos + 1) * size]
        for row in part:
            require(
                (row["panel"], row["batch"]) == (name, i),
                "noncontiguous samples or wrong batch order",
            )
            check_child(p, row["arm"], row, False)
            clocks = row["mhz"]
            require(
                len(clocks) == 2
                and all((v is None and dry) or m3a.score.number(v) for v in clocks),
                "missing clock",
            )
        # Minimum time already accounted for. Batch effort includes the busy wait.
        floor = m3a.run.SAMPLE_S + (size + panels.CYCLE) * plan["prespin_ms"] / 1000
        floor += sum(r["wall"] for r in part)
        require(tick + 0.001 >= floor, "impossible batch effort")
        minimum += floor
        effort += tick
    require(
        effort <= elapsed - first and minimum + waited <= effort + 0.001 * len(order),
        "inconsistent attempt duration",
    )
    require(
        batches[-1]["at"] - batches[0]["at"] <= elapsed - first + 1,
        "inconsistent epoch span",
    )


def judge(plan, dry, **records):
    check_grid(plan, dry, **records)
    samples, batches = records["samples"], records["batches"]
    result = m3a.judge_all(plan, samples, batches)
    require(
        len(result["cells"]) == 2 * len(plan["panels"])
        and set(result["decisions"]) == {"guard oneshot"},
        result["outcome"],
    )
    if dry:
        result["outcome"] = "DRY ONLY. No qualification. " + result["outcome"]
    return result
