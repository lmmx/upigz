"""Frozen descriptive design. No queue entry and no release decision."""

import hashlib
from itertools import product

from build import PIN, need

# perf_event_attr (type, config), for family 6 model 0xa5 only.
EVENTS = {
    "core": {"cycles": (0, 0), "instructions": (0, 1), "branches": (0, 4), "branch_misses": (0, 5)},
    "cache": {
        "cycles": (0, 0),
        "l1d_replacement": (4, 0x151),
        "l2_lines_in": (4, 0x1FF1),
        "l2_writebacks": (4, 0x40F0),
    },
    "loads": {
        "cycles": (0, 0),
        "load_l1_miss": (4, 0x08D1),
        "load_l2_miss": (4, 0x10D1),
        "load_l3_miss": (4, 0x20D1),
    },
    "stall": {
        "cycles": (0, 0),
        "instructions": (0, 1),
        "stalls_mem_any": (4, 0x140014A3),
        "stalls_l3_miss": (4, 0x060006A3),
    },
}
EVENTS["coarse_core"] = EVENTS["core"]
EVENTS["coarse_stall"] = EVENTS["stall"]
EVENT_ORDER = {group: list(events) for group, events in EVENTS.items()}
BLOCKS = 6
TRACKS = ("fresh", "stream", "cli")
NAME = "bench-i9-stage-0-1-5"


def arms():
    for track, t in product(TRACKS, PIN["threads"]):
        for profile in ("stock", "duplicate", "coarse", "clock", *EVENTS):
            yield track, t, "all", profile
        if t in (1, 10, 20):
            yield track, t, "all", "sched"
            if track != "cli":
                targets = ["checksum"]
                if t > 1:
                    targets.extend(["pass1", "replay"])
                if track == "stream":
                    targets.append("delivery")
                for target, delay in product(targets, (0, 25000, 75000)):
                    yield track, t, "all", f"{target}-{delay}"
        if t == 10 and track != "cli":
            for placement, profile in product(
                ("spread", "paired"), ("stock", "clock", "stall", "sched")
            ):
                yield track, t, placement, profile


def plan():
    for block in range(BLOCKS + 1):
        ordered = sorted(
            arms(), key=lambda a: hashlib.sha256(f"stage1/{block}/{a}".encode()).digest()
        )
        for a in ordered:
            yield (block, 0, *a)
        if block:
            for a in reversed(ordered):
                yield (block, 1, *a)


def control(profile):
    return profile in ("stock", "duplicate")


def environment(profile, trace, check):
    events = EVENTS.get(profile, {})
    target, _, delay = profile.partition("-")
    return dict(
        LC_ALL="C",
        MODE="check" if check else "sample",
        TRACE=str(trace),
        EVENTS=" ".join(f"{kind}/{code}" for kind, code in events.values()),
        TARGET_STAGE=target if delay else "",
        DELAY_NS=delay or "0",
        DETAIL="coarse" if profile.startswith("coarse") else "fine",
    )


def placements(cores):
    pairs = sorted(
        sorted(cpu for cpu in cores if cores[cpu] == core) for core in set(cores.values())
    )
    need(
        sorted(cores) == list(range(20)) and len(pairs) == 10 and all(len(p) == 2 for p in pairs),
        "bad sibling map",
    )
    return dict(all=sorted(cores), spread=[p[0] for p in pairs], paired=sorted(sum(pairs[:5], [])))


def validate_labels(parsed, arm):
    track, t, _, profile = arm
    threads, caller, _ = parsed
    if control(profile):
        need(len(threads) == 1 and len(threads[caller]["points"]) == 2, "contaminated control")
        return
    roles = [v["role"] for v in threads.values()]
    need(roles.count("worker") == (0 if t == 1 else t - (track == "fresh")), "worker shortfall")
    need(roles.count("finder") == t - 1, "finder shortfall")
    labels = {p[3] for v in threads.values() for p in v["points"]}
    required = {"direct"} if t == 1 else {"finder", "pass1", "replay", "join", "schedule"}
    if not profile.startswith("coarse"):
        required.update(["checksum", "placement", "combine"])
        need(("delivery" in labels) == (track != "fresh"), "wrong delivery contract")
        if t > 1:
            required.update(["window", "commit", "lock"])
    need(required | {"teardown"} <= labels, "missing stage")
    need(("dose" in labels) == ("-" in profile), "intervention mismatch")
