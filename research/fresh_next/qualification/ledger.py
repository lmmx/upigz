"""Offline replay of trusted append-only workstation receipts. No execution."""

from progress import verify_trace
from collections import defaultdict
import re
import math
from statistics import fmean
from grid import (
    ARMS,
    warmups,
    life,
    coop,
    require,
    digest,
    check_row,
    expected,
    panel_plan,
    old,
    positive,
    make,
)


def pin(x, n=64):
    """Recognize an exact lowercase hexadecimal identifier."""
    return isinstance(x, str) and re.fullmatch("[a-f0-9]{" + str(n) + "}", x)


def start(plan, stamp, head):
    """Build the irreversible attempt identity from a pin and the fixed research plan."""
    require(digest(plan) == digest(make()), "unfrozen plan")
    require(pin(head, 40) and life.ts(stamp), "start identity")
    reg = life.registration_digest(plan)
    attempt = plan["recipe"] + "/" + life.ts(stamp).strftime("%Y%m%dT%H%M%SZ") + "-" + head[:12]
    return dict(
        cooperative=True,
        started_at=stamp,
        attempt=attempt,
        pin=head,
        registration=reg,
        experiment=life.experiment_id(plan["recipe"], head, reg),
        recipe=plan["recipe"],
        lane="exploratory",
        **{
            k: plan[k]
            for k in (
                "investigation",
                "purpose",
                "roles",
                "batches",
                "batch_seconds",
                "budget_seconds",
            )
        },
    )


def check_setup(plan, st, env, preflight):
    """Check machine and executable fingerprints, input set and preflight records."""
    require(env["machine"] == "i9-10900K" and env["cpus"] == list(range(20)), "wrong CPU")
    old.verify_machine(env)
    require(all(type(cpu) is int for cpu in env["cpus"]), "malformed CPU set")
    require(env["rustc"] == plan["runtime"]["rustc"], "wrong Rust toolchain")
    for k in (
        "host",
        "kernel",
        "microcode",
        "rustc",
        "driver",
        "governor",
        "epp",
        "thp",
        "boot_id",
    ):
        require(isinstance(env[k], str) and env[k].strip(), k)
    require(env["files"] == {c["file"]: c["gz_sha256"] for c in plan["corpora"].values()}, "files")
    builds = env["executables"]
    require(
        set(builds) == set("DJ")
        and all(pin(v) for v in builds.values())
        and builds["D"] != builds["J"],
        "builds",
    )
    layout = env["crossings"]
    require(
        all(type(layout[x]) is int and layout[x] >= 0 for x in "DJ")
        and all(
            type(env["branches"][x]) is int and env["branches"][x] >= max(layout[x], 1)
            for x in "DJ"
        )
        and layout["D"] > 0
        and 20 * layout["J"] <= layout["D"],
        "layouts",
    )
    rows = [(p, a) for p in plan["panels"] for a in ARMS]
    for (p, a), r in zip(rows, preflight, strict=True):
        require((r["panel"], r["arm"]) == (p["id"], a), "exactness order")
        check_row(plan, p, a, r, True)
    return dict(started=digest(st), identity=digest(env), exactness=digest(preflight))


def quiet_interval(plan, probes):
    """Recompute the quiet gate, including rejected waits before it."""
    runtime = plan["runtime"]
    require(type(probes) is list and probes, "absent quiet gate")
    for i, p in enumerate(probes):
        require(
            positive(p["seconds"]) and p["seconds"] >= runtime["quiet_probe_seconds"],
            "short quiet probe",
        )
        require(
            all(type(p[k]) in (float, int) for k in ("total", "peak"))
            and 0 <= p["peak"] <= min(p["total"], 1)
            and p["total"] <= 20 * p["peak"] + 1e-6,
            "invalid load sample",
        )
        good = p["total"] <= runtime["max_quiet_total"] and p["peak"] <= runtime["max_quiet_core"]
        require(good == (i == len(probes) - 1), "unquiet or extra gate")
    return math.ceil(math.fsum(p["seconds"] for p in probes))


def verify_batch(plan, st, setup, i, b):
    """Recompute order, workload, duration and machine gates for one entire unit."""
    require(
        type(b["index"]) is int
        and b["index"] == i
        and b["attempt"] == st["attempt"]
        and b["registration"] == st["registration"],
        "batch identity",
    )
    require(
        digest(b["machine"]) == setup["identity"]
        and digest(b["machine_after"]) == setup["identity"],
        "regime drift",
    )
    builds = b["machine"]["executables"]
    require(b["copies"] == {a: builds[a[-1]] for a in ARMS}, "executable drift")
    require(b["setup"] == digest(setup), "setup drift")
    require(
        digest(b["completeness"])
        == digest(life.completeness_record(st["attempt"], st["registration"], i, plan["batches"])),
        "completeness drift",
    )
    begin, end = map(life.ts, [b["active_started_at"], b["active_ended_at"]])
    require(begin and end and begin >= life.ts(st["started_at"]) and end > begin, "time")
    elapsed = (end - begin).total_seconds()
    require(
        positive(b["effort_seconds"]) and elapsed == b["effort_seconds"] <= plan["batch_seconds"],
        "overrun",
    )
    require(
        type(b["quiet_seconds"]) is int
        and quiet_interval(plan, b["quiet_probes"]) == b["quiet_seconds"] < elapsed
        and b["quiet"] is True,
        "quiet gate",
    )
    require(
        type(b["throttle_delta"]) is int and b["throttle_delta"] == 0 and b["overran"] is False,
        "throttle or overrun",
    )
    require(type(b["outside"]) in (int, float) and 0 <= b["outside"] <= 20, "outside load")
    people = {p["id"]: p for p in plan["panels"]}
    # Warming is separate and exactly one row per cell and arm.
    for (pid, a), r in zip(warmups(plan, i), b["warmup"], strict=True):
        require((r["panel"], r["arm"]) == (pid, a), "warm-up order")
        check_row(plan, people[pid], a, r)
    grouped = defaultdict(list)
    for want, r in zip(expected(plan, i), b["samples"], strict=True):
        got = tuple(r[k] for k in ("panel", "round", "file", "threads", "arm", "position"))
        require(
            got == want and all(type(r[k]) is int for k in ("round", "threads", "position")),
            "process order",
        )
        check_row(plan, people[r["panel"]], r["arm"], r)
        grouped[r["panel"]].append(r)
    minimum = sum(
        r["wall"] + r["prespin_ms"] / 1000 for part in ("warmup", "samples") for r in b[part]
    )
    require(minimum + b["quiet_seconds"] <= elapsed + 1, "impossible duration")
    calls = b["warmup"] + b["samples"]
    actual = max(0, math.fsum(r["others_s"] for r in calls) / math.fsum(r["wall"] for r in calls))
    require(abs(b["outside"] - actual) < 1e-6, "outside CPU drift")
    return grouped


def checked_receipt(plan, st, setup, prior, b, archive_commit, archived_at):
    """Validate a complete unit and charge verified archival before returning its receipt."""
    i = len(prior)
    grouped = verify_batch(plan, st, setup, i, b)
    require(pin(archive_commit, 40), "archive commit")
    require(archive_commit not in {r["evidence_commit"] for r in prior}, "duplicate archive commit")
    prev = prior[-1] if prior else st
    verify_trace(plan, st, i, prev, b["progress"], life.ts(b["active_ended_at"]), bundle=b)
    require(
        life.ts(b["active_started_at"]) >= life.ts(prev.get("archived_at", st["started_at"])),
        "overlap",
    )
    published = life.ts(archived_at)
    require(published and published >= life.ts(b["active_ended_at"]), "archive before completion")
    occupancy = int((published - life.ts(b["active_started_at"])).total_seconds())
    require(occupancy <= plan["batch_seconds"], "archive overrun")
    total = prev.get("total_seconds", 0) + occupancy
    wait = prev.get("total_wait", 0) + b["quiet_seconds"]
    require(total <= plan["budget_seconds"] and wait <= plan["wait_seconds"], "budget")
    # An impossible aggregate load gate is terminal even with zero outside
    # load in every remaining unit. This check never examines arm times.
    rt = plan["runtime"]
    load = [r["outside"] for r in prior] + [b["outside"]]
    require(
        math.fsum(load) <= rt["max_outside"] * plan["batches"]
        and sum(v > rt["high_threshold"] for v in load) <= rt["max_high_share"] * plan["batches"],
        "irrecoverable outside load",
    )
    mark = life.completeness_record(st["attempt"], st["registration"], i, plan["batches"])
    run = life.batch_id(st["attempt"], i)
    rec = dict(
        index=i,
        run=run,
        registration=st["registration"],
        completeness=mark["completeness"],
        previous=digest(prev),
        bundle=run + ".json",
        sha256=digest(b),
        evidence_commit=archive_commit,
        active_started_at=b["active_started_at"],
        active_ended_at=b["active_ended_at"],
        archived_at=archived_at,
        occupancy_seconds=occupancy,
        attempt=st["attempt"],
        batch_seconds=plan["batch_seconds"],
        effort_seconds=b["effort_seconds"],
        overran=False,
        total_seconds=total,
        total_wait=wait,
        remaining_seconds=plan["budget_seconds"] - total,
        processes=len(b["samples"]),
        completed_processes=prev.get("completed_processes", 0) + len(b["samples"]),
        completed_warmups=prev.get("completed_warmups", 0) + len(b["warmup"]),
        last_marker=digest(b["progress"][-1]),
        markers=len(b["progress"]),
        outside=b["outside"],
        completed_batches=i + 1,
        planned_batches=plan["batches"],
        next_batch=None
        if life.bundle_is_final(mark)
        or plan["budget_seconds"] - total < plan["batch_seconds"]
        or plan["wait_seconds"] - wait < rt["quiet_probe_seconds"]
        else i + 1,
    )
    return rec, grouped


def final_record(st, receipts):
    """Bind a final publication to the complete ordered receipt chain and roles."""
    require(
        len(receipts) == st["batches"] and receipts[-1]["completeness"] == "final", "incomplete"
    )
    return dict(
        attempt=st["attempt"],
        registration=st["registration"],
        roles=st["roles"],
        run=receipts[-1]["run"],
        completeness="final",
        chain=digest(receipts),
        total_seconds=receipts[-1]["total_seconds"],
    )


def witness(events, inflight):
    """For the trusted writer. The reader must obtain the latest value independently."""
    return digest({"events": events, "inflight": inflight})


def replay(plan, env, preflight, events, bundles, now, *, trusted, inflight):
    """Reconstruct trusted progress and expose a grid only after final verification."""
    require(
        pin(trusted) and trusted == witness(events, inflight), "stale or incomplete receipt log"
    )
    require(
        all(life.EVENT.fullmatch(k) and type(v) is dict and v for k, v in events.items()),
        "malformed event",
    )
    require("started" in events, "no started receipt")
    st = events["started"]
    require(
        digest(st) == digest(start(plan, st["started_at"], st["pin"])),
        "start mismatch",
    )
    require(life.ts(st["started_at"]) <= now, "future start")
    if "suspended" in events:
        suspend = events["suspended"]
        require(
            "evidence" not in events
            and "ended" not in events
            and suspend.get("reason") in life.SUSPEND_REASONS
            and suspend.get("attempt") == st["attempt"],
            "bad suspension",
        )
    if "ended" in events:
        require(
            events["ended"].get("attempt") == st["attempt"]
            and type(events["ended"].get("exit")) is int,
            "bad end",
        )
    setup = check_setup(plan, st, env, preflight)
    status = life.interpret(events, now, st["attempt"])
    require(
        status["state"] != "malformed" and len(bundles) == status["batches_done"],
        "malformed or missing archive",
    )
    prior = []
    grid = defaultdict(list)
    for i, b in enumerate(bundles):
        got = events[f"batch-{i:04}"]
        want, grouped = checked_receipt(
            plan, st, setup, prior, b, got["evidence_commit"], got["archived_at"]
        )
        require(life.ts(want["archived_at"]) <= now, "future batch")
        require(digest(got) == digest(want), "receipt drift")
        prior.append(got)
        for k, rows in grouped.items():
            grid[k].append(
                dict(samples=rows, machine=env, index=i, effort_seconds=b["effort_seconds"])
            )
    if inflight is not None:
        require("evidence" not in events, "inflight conflict")
        cursor = verify_trace(plan, st, len(prior), prior[-1] if prior else st, inflight, now)
        status["unsealed"] = cursor
        status["unsealed_elapsed_lower_bound"] = cursor["elapsed_seconds"]
        status["state"] = "recovery-required"
        status["detail"] = "unsealed progress, no replay or retry"
    if prior and status["state"] in ("yielded", "stalled") and prior[-1]["next_batch"] is None:
        status.update(
            state="recovery-required",
            detail="insufficient active or quiet budget for the next batch",
        )
    status.update(
        completed_processes=prior[-1]["completed_processes"] if prior else 0,
        completed_warmups=prior[-1]["completed_warmups"] if prior else 0,
        latest_receipt=digest(prior[-1] if prior else st),
        charged_seconds=prior[-1]["total_seconds"] if prior else 0,
        remaining_quiet_seconds=plan["wait_seconds"] - (prior[-1]["total_wait"] if prior else 0),
        remaining_seconds=prior[-1]["remaining_seconds"] if prior else plan["budget_seconds"],
        next_batch=len(prior) if status["state"] in ("yielded", "stalled") else None,
    )
    if status["state"] != "complete":
        return status, None
    require(
        digest(events["evidence"]) == digest(final_record(st, prior)) and "suspended" not in events,
        "bad final",
    )
    require(
        fmean(b["outside"] for b in bundles) <= plan["runtime"]["max_outside"]
        and fmean(b["outside"] > plan["runtime"]["high_threshold"] for b in bundles)
        <= plan["runtime"]["max_high_share"],
        "outside load",
    )
    for p in plan["panels"]:
        coop.verify_grid(panel_plan(plan, p), grid[p["id"]])
    return status, grid
