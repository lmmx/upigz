"""Preregistered orthogonal Xeon VM development controls (S1-S5) and offline replay.

Establishes which costs are identifiable without physical calibration by breaking
every algebraic null-space vector identified in CP72's recovered EPYC traces:
  S1 (closure)  : Clock-closure gate on Xeon (raw at 0/1/4, yield at 1/2-spread/2-packed/4).
  S2 (firstuse) : Cache first-use deconfounding: aligned (offset 0) vs staggered
                  (offset = (id % 16) * 128 KiB) vs lane-shared, plus spread vs packed walks.
  S3 (signal)   : Cross-CPU wake fraction (0, 0.667, 1.0), same-core sibling (0->1) vs
                  cross-core (0->2), policy (signal/broadcast/direct), and oversubscription (3 vs 12).
  S4 (commit)   : Serialized commit & allocation deconfounding: outside vs outside_alloc vs
                  inside vs inside_alloc x stage_bytes (0, 32 KiB, 128 KiB) x n (1, 2-spread,
                  2-packed, 4).
  S5 (pages)    : First-touch vs rewrite vs unmap on base/huge x contiguous/striped (reuses
                  unmodified independent_i9/probe.c without changing any frozen hardware file).

Strictly cloud/VM compute only. Preserves #39 INVALID and CP71 calibration HOLD.
Never outputs calibrated hardware prices or dispatches workstation runs.
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from statistics import median
import subprocess
import sys
import tempfile
import time

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
    from composable.identifiability import design_identifiability
    from composable.inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
        canon,
        require,
    )
else:
    from ..identifiability import design_identifiability
    from ..inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
        canon,
        require,
    )

HERE = Path(__file__).resolve().parent
COMP_ROOT = HERE.parent
PERF_ROOT = COMP_ROOT.parent
REPO_ROOT = PERF_ROOT.parents[1]

FLAGS = ["-O2", "-std=gnu11", "-pthread", "-Wall", "-Wextra", "-Werror"]
BLOCKS = 24
SCHEDULE_SEED = 7400
CHAIN_NODES = 2048
WALK_STEPS = 1 << 22
PAGE_BYTES = 80 * 1024 * 1024
S3_JOBS = 1800  # divisible by 3, 12, and EVERY=200
S3_WARM = 240  # divisible by 3 and 12

SOURCES = {
    "closure": "../../stable/cpu/probe.c",
    "firstuse": "firstuse_probe.c",
    "signal": "signal_ctrl.c",
    "commit": "commit_ctrl.c",
    "pages": "../../independent_i9/probe.c",
}

DIRTY_CHECK_PATHS = [
    *SOURCES.values(),
    "xeon_controls.py",
    "PLAN.md",
    "test_controls.py",
    "../inventory.py",
    "../identifiability.py",
    "../models.py",
    "../xeon_eval.py",
]

# Sealed CP74 collector identity (exact revision that produced xeon-vm/raw.jsonl;
# allows post-collection Linux 6.18 S1 X-arm zero-entry parser fix without mutating
# any C probe, schedule, PLAN.md, or sealed collection receipt).
CP74_COLLECTOR_REVISION = "b5b3d0b4bf3af87439756f0922199a45b71d6d2b"
CP74_COLLECTOR_SHA256 = "dcbd05699ec9da2d76e35bed409a8df9dec8203438a02b60067d364e72e2f2a2"



def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_digests() -> dict[str, str]:
    out = {}
    for rel in (*SOURCES.values(), "xeon_controls.py", "PLAN.md"):
        p = (HERE / rel).resolve()
        out[rel] = sha256_file(p)
    return out


def _sibling_pairs() -> list[list[int]]:
    """Detect L2-sharing CPU groups from sysfs (for spread vs packed topology verification)."""
    groups: set[tuple[int, ...]] = set()
    base = Path("/sys/devices/system/cpu")
    for cpu_dir in sorted(base.glob("cpu[0-9]*")):
        idx2 = cpu_dir / "cache/index2/shared_cpu_list"
        if not idx2.exists():
            continue
        raw = idx2.read_text().strip()
        cpus: list[int] = []
        for part in raw.split(","):
            if "-" in part:
                lo, hi = map(int, part.split("-"))
                cpus.extend(range(lo, hi + 1))
            else:
                cpus.append(int(part))
        groups.add(tuple(sorted(cpus)))
    return [list(g) for g in sorted(groups)]


def _read_cgroup_quota() -> str:
    p = Path("/sys/fs/cgroup/cpu.max")
    return p.read_text().strip() if p.exists() else "unavailable"


def _read_throttle_counters() -> list[int]:
    p = Path("/sys/fs/cgroup/cpu.stat")
    if not p.exists():
        return [time.monotonic_ns(), 0, 0]
    d = dict(line.split() for line in p.read_text().splitlines() if len(line.split()) == 2)
    return [
        time.monotonic_ns(),
        int(d.get("nr_throttled", "0")),
        int(d.get("throttled_usec", "0")),
    ]


def host_info() -> dict:
    model = next(
        s.split(":", 1)[1].strip()
        for s in Path("/proc/cpuinfo").read_text().splitlines()
        if s.startswith("model name")
    )
    return {
        "model": model,
        "cpus": sorted(os.sched_getaffinity(0)),
        "l2_groups": _sibling_pairs(),
        "kernel": platform.release(),
        "quota": _read_cgroup_quota(),
        "page": os.sysconf("SC_PAGE_SIZE"),
        "thp": Path("/sys/kernel/mm/transparent_hugepage/enabled").read_text().strip(),
    }


def check_xeon_vm(info: dict) -> None:
    require(
        "Xeon" in info["model"]
        and info["cpus"] == [0, 1, 2, 3]
        and info["l2_groups"] == [[0, 1], [2, 3]]
        and info["page"] == 4096
        and info["thp"] == "always [madvise] never"
        and bool(info["kernel"]),
        f"independent 4-vCPU Xeon VM with [[0,1],[2,3]] sibling groups required, got {info}",
    )


@dataclass(frozen=True)
class ControlCase:
    study: str  # "S1_closure", "S2_firstuse", "S3_signal", "S4_commit", "S5_pages"
    binary: str  # key in SOURCES
    mode: str
    n: int
    k: int
    count: int
    warm: int
    seed: int
    tours: int
    stage_bytes: int
    placement: str
    issuer_cpu: int
    lane_cpus: tuple[int, ...]

    def key(self) -> str:
        return "/".join(
            map(
                str,
                (
                    self.study,
                    self.mode,
                    self.n,
                    self.k,
                    self.count,
                    self.warm,
                    self.seed,
                    self.tours,
                    self.stage_bytes,
                    self.placement,
                ),
            )
        )

    def arms(self) -> str:
        if self.study == "S1_closure":
            return "ABEX"
        if self.study == "S2_firstuse" and self.mode == "walk":
            return "ABO"
        if self.study == "S3_signal":
            return "ABO"
        return "AB"

    def argv(self, arm: str) -> list[str]:
        require(arm in self.arms(), "arm")
        if self.study == "S1_closure":
            obs = {"A": "plain", "B": "plain", "E": "exit", "X": "both"}[arm]
            return list(map(str, [self.mode, obs, self.k, self.count, self.n, *self.lane_cpus]))
        if self.study == "S2_firstuse":
            if self.mode == "walk":
                return list(
                    map(
                        str,
                        ["walk", "huge", self.n, self.count, self.seed, int(arm == "O"), *self.lane_cpus],
                    )
                )
            return list(
                map(
                    str,
                    [
                        self.mode,
                        "huge",
                        self.n,
                        self.k,
                        self.count,
                        self.warm,
                        self.seed,
                        self.tours,
                        *self.lane_cpus,
                    ],
                )
            )
        if self.study == "S3_signal":
            return list(
                map(
                    str,
                    [
                        self.mode,
                        self.k,
                        self.n,
                        self.count,
                        self.warm,
                        int(arm == "O"),
                        self.issuer_cpu,
                        *self.lane_cpus,
                    ],
                )
            )
        if self.study == "S4_commit":
            return list(
                map(
                    str,
                    [
                        self.mode,
                        self.n,
                        self.k,
                        self.stage_bytes,
                        self.count,
                        self.warm,
                        self.seed,
                        *self.lane_cpus,
                    ],
                )
            )
        if self.study == "S5_pages":
            p_mode = 6 if self.mode == "base" else 7
            return list(map(str, [p_mode, self.k, *self.lane_cpus]))
        raise ValueError(self.study)


def all_cases() -> list[ControlCase]:
    """Closed predeclared factorial design covering S1-S5 (full rank 18/18 deterministic features)."""
    cases: list[ControlCase] = []

    # S1: Clock-closure gate on Xeon VM (14 cases x 4 arms = 56 children/block)
    for k_iter, waves in ((1 << 16, 16), (1 << 19, 4)):
        cases.append(ControlCase("S1_closure", "closure", "raw", 0, k_iter, waves, 0, 0, 0, 0, "solo", 0, (0,)))
        for boundary in ("raw", "yield"):
            cases.append(ControlCase("S1_closure", "closure", boundary, 1, k_iter, waves, 0, 0, 0, 0, "solo", 0, (0,)))
            cases.append(ControlCase("S1_closure", "closure", boundary, 4, k_iter, waves, 0, 0, 0, 0, "all4", 0, (0, 1, 2, 3)))
        cases.append(ControlCase("S1_closure", "closure", "yield", 2, k_iter, waves, 0, 0, 0, 0, "spread", 0, (0, 2)))
        cases.append(ControlCase("S1_closure", "closure", "yield", 2, k_iter, waves, 0, 0, 0, 0, "packed", 0, (0, 1)))

    # S2: Cache first-use: set-index alignment conflict vs working-set capacity vs lane sharing + SMT walk
    # Walk controls (4 cases x 3 arms = 12 children/block)
    cases.append(ControlCase("S2_firstuse", "firstuse", "walk", 1, 128, WALK_STEPS, 0, 7403, 0, 0, "solo", 0, (0,)))
    cases.append(ControlCase("S2_firstuse", "firstuse", "walk", 2, 128, WALK_STEPS, 0, 7403, 0, 0, "spread", 0, (0, 2)))
    cases.append(ControlCase("S2_firstuse", "firstuse", "walk", 2, 128, WALK_STEPS, 0, 7403, 0, 0, "packed", 0, (0, 1)))
    cases.append(ControlCase("S2_firstuse", "firstuse", "walk", 4, 128, WALK_STEPS, 0, 7403, 0, 0, "all4", 0, (0, 1, 2, 3)))

    # Queue first-use cases (24 cases x 2 arms = 48 children/block; seed 7401 for t=0,1; seed 7402 for t=5)
    for tours in (0, 1, 5):
        sd = 7402 if tours == 5 else 7401
        cases.append(ControlCase("S2_firstuse", "firstuse", "aligned", 1, 4096, 400, 100, sd, tours, 0, "solo", 0, (0,)))
        cases.append(ControlCase("S2_firstuse", "firstuse", "aligned", 4, 4096, 400, 100, sd, tours, 0, "all4", 0, (0, 1, 2, 3)))
        for n in (8, 20):
            for mode in ("aligned", "staggered", "lane"):
                cases.append(ControlCase("S2_firstuse", "firstuse", mode, n, 4096, 400, 100, sd, tours, 0, "all4", 0, (0, 1, 2, 3)))

    # S3: Signalling deconfounding (12 cases x 3 arms = 36 children/block; jobs=1800, warm=240)
    cases.append(ControlCase("S3_signal", "signal", "signal", 1, 4096, S3_JOBS, S3_WARM, 0, 0, 0, "shared", 0, (0,)))
    cases.append(ControlCase("S3_signal", "signal", "signal", 1, 4096, S3_JOBS, S3_WARM, 0, 0, 0, "same_core", 0, (1,)))
    cases.append(ControlCase("S3_signal", "signal", "signal", 1, 4096, S3_JOBS, S3_WARM, 0, 0, 0, "cross_core", 0, (2,)))
    for n in (3, 12):
        for pol in ("signal", "broadcast"):
            cases.append(ControlCase("S3_signal", "signal", pol, n, 4096, S3_JOBS, S3_WARM, 0, 0, 0, "shared", 0, (0, 1, 2)))
            cases.append(ControlCase("S3_signal", "signal", pol, n, 4096, S3_JOBS, S3_WARM, 0, 0, 0, "dedicated", 3, (0, 1, 2)))
    cases.append(ControlCase("S3_signal", "signal", "direct", 3, 4096, S3_JOBS, S3_WARM, 0, 0, 0, "shared", 0, (0, 1, 2)))

    # S4: Serialized commit + allocator + BW + SMT deconfounding (48 cases x 2 arms = 96 children/block)
    for pol in ("outside", "outside_alloc", "inside", "inside_alloc"):
        for stage in (0, 32768, 131072):
            cases.append(ControlCase("S4_commit", "commit", pol, 1, 4096, 480, 120, 7404, 0, stage, "solo", 0, (0,)))
            cases.append(ControlCase("S4_commit", "commit", pol, 2, 4096, 480, 120, 7404, 0, stage, "spread", 0, (0, 2)))
            cases.append(ControlCase("S4_commit", "commit", pol, 2, 4096, 480, 120, 7404, 0, stage, "packed", 0, (0, 1)))
            cases.append(ControlCase("S4_commit", "commit", pol, 4, 4096, 480, 120, 7404, 0, stage, "all4", 0, (0, 1, 2, 3)))

    # S5: Page first-touch vs rewrite vs unmap (6 cases x 2 arms = 12 children/block)
    for backing in ("base", "huge"):
        for stripe in (0, 1):
            cases.append(ControlCase("S5_pages", "pages", backing, 2, stripe, 0, 0, 0, 0, 0, "spread", 0, (0, 2)))
        cases.append(ControlCase("S5_pages", "pages", backing, 2, 0, 0, 0, 0, 0, 0, "packed", 0, (0, 1)))

    return cases


def schedule_block(block: int) -> list[tuple[ControlCase, str]]:
    def rank(item: object) -> bytes:
        return hashlib.sha256(canon([SCHEDULE_SEED, block // 2, item]).encode()).digest()

    ordered_cases = sorted(all_cases(), key=lambda c: rank(c.key()))
    pairs = [
        (c, arm)
        for c in ordered_cases
        for arm in sorted(c.arms(), key=lambda a: rank([c.key(), a]))
    ]
    return pairs[::-1] if block % 2 else pairs


def _physical_cores_and_smt(lane_cpus: tuple[int, ...]) -> tuple[int, float]:
    by_core: dict[int, int] = defaultdict(int)
    for c in lane_cpus:
        by_core[c // 2] += 1
    packed_lanes = sum(cnt for cnt in by_core.values() if cnt > 1)
    return len(by_core), (packed_lanes / len(lane_cpus) if lane_cpus else 0.0)


def _cross_cpu_frac(n: int, issuer_cpu: int, lane_cpus: tuple[int, ...]) -> float:
    if n <= 0:
        return 0.0
    same = sum(1 for i in range(n) if lane_cpus[i % len(lane_cpus)] == issuer_cpu)
    return max(0.0, (n - same) / n)


def parse_child(case: ControlCase, arm: str, raw: object) -> dict[str, dict]:
    """Validate every counter and arithmetic invariant for one child process."""
    if case.study == "S1_closure":
        require(type(raw) is dict, "S1 json object required")
        scalars = (
            "wall",
            "mono",
            "cpu",
            "usage",
            "minor",
            "major",
            "voluntary",
            "involuntary",
            "issuer",
            "loops",
            "threads",
            "product",
            "jobs",
            "parked",
        )
        arrays = ("spans", "entry", "leave", "processors")
        require(set(raw) == set(scalars + arrays), "S1 exact fields")
        n = max(1, case.n)
        cnt = n * case.count
        for k in scalars:
            require(type(raw[k]) is int and 0 <= raw[k] < (1 << 64), f"S1 scalar {k}")
        for k in arrays:
            require(
                type(raw[k]) is list
                and len(raw[k]) == cnt
                and all(type(v) is int and 0 <= v < (1 << 64) for v in raw[k]),
                f"S1 array {k}",
            )
        require(
            raw["jobs"] == cnt
            and raw["parked"] == 0
            and raw["major"] == 0
            and raw["product"] == pow(3, 4 * case.k, 1 << 64)
            and raw["processors"] == list(case.lane_cpus) * case.count
            and raw["wall"] > 0
            and raw["mono"] > 0
            and raw["cpu"] > 0
            and raw["usage"] > 0
            and raw["usage"] % 1000 == 0
            and 0 < raw["issuer"] <= raw["cpu"]
            and abs(raw["wall"] - raw["mono"]) <= 3000 + 0.01 * raw["wall"]
            and min(raw["spans"]) > 0
            and raw["loops"] == sum(raw["spans"]) > 0
            and raw["loops"] <= n * raw["wall"],
            "S1 core invariants",
        )
        for en, lv in zip(raw["entry"], raw["leave"], strict=True):
            if arm in ("A", "B"):
                require(en == 0 and lv == 0, "S1 plain entry/leave")
            elif arm == "E":
                require(en == 0 and lv > 0, "S1 exit entry/leave")
            else:  # X (both): Linux 6.18 can report 0 ns on immediate thread entry
                require(en >= 0 and lv > en, "S1 both entry/leave")
        if arm == "X":
            require(any(en > 0 for en in raw["entry"]), "S1 both entry nonzero")
        exp_threads = sum(raw["leave"]) - sum(raw["entry"]) if arm == "X" else 0
        require(raw["threads"] == exp_threads, "S1 threads sum")
        return {"run": raw}

    require(
        type(raw) is list and all(type(x) is int and 0 <= x < (1 << 64) for x in raw),
        "integer vector",
    )

    if case.study == "S5_pages":
        require(len(raw) == 27, "S5 len")
        first_thp, second_thp, total_bytes = raw[24:27]
        expected_thp = (PAGE_BYTES // 1024) if case.mode == "huge" else 0
        require(
            first_thp == expected_thp
            and second_thp == expected_thp
            and total_bytes == 2 * PAGE_BYTES,
            "S5 backing/bytes",
        )
        out = {}
        for idx, ph in enumerate(("first", "rewrite", "unmap")):
            w, m, c, u, minf, majf, nvcsw, nivcsw = raw[8 * idx : 8 * idx + 8]
            require(
                majf == 0 and min(w, m, c, u) > 0 and abs(w - m) <= 3000 + 0.01 * w,
                f"S5 {ph} clock/fault",
            )
            out[ph] = dict(
                wall=w, mono=m, cpu=c, usage=u, minor=minf, major=majf, voluntary=nvcsw, involuntary=nivcsw
            )
        return out

    w, m, c, u, minf, majf, nvcsw, nivcsw = raw[:8]
    require(
        majf == 0 and min(w, m, c, u) > 0 and abs(w - m) <= 3000 + 0.01 * w,
        "clock/fault",
    )
    row = dict(wall=w, mono=m, cpu=c, usage=u, minor=minf, major=majf, voluntary=nvcsw, involuntary=nivcsw)

    if case.study == "S2_firstuse":
        if case.mode == "walk":
            require(len(raw) == 12, "S2 walk len")
            steps, thp, sw, sc = raw[8:12]
            require(steps == case.n * case.count and thp == case.n * 2048, "S2 walk work/thp")
            if arm == "O":
                require(
                    0 < sw <= case.n * w
                    and 0 < sc <= 1.1 * sw + 50000 * case.n
                    and sc <= 1.05 * c + 50000 * case.n,
                    "S2 walk obs",
                )
            else:
                require(sw == 0 and sc == 0, "S2 walk plain")
            row.update(steps=steps, thp=thp, loops=sw, threads=sc)
        else:
            require(len(raw) == 14 + case.n, "S2 queue len")
            jobs, bursts, wakes, checksum, completed, thp = raw[8:14]
            claims = raw[14:]
            factor = pow(3, case.k, 1 << 64)
            total_seed = case.count * (2 * case.warm + case.count + 1) // 2
            require(
                jobs == case.count == sum(claims)
                and bursts == case.count
                and wakes >= bursts
                and checksum == (total_seed * factor) % (1 << 64)
                and completed == case.count * case.tours * CHAIN_NODES
                and thp == case.n * 2048,
                "S2 queue checks",
            )
            row.update(jobs=jobs, bursts=bursts, returns=wakes, completed=completed, thp=thp, claims=claims)
        return {"run": row}

    if case.study == "S3_signal":
        require(len(raw) == 15 + case.n, "S3 len")
        jobs, bursts, wakes, checksum, stamps, longest, issuer_cpu_ns = raw[8:15]
        claims = raw[15:]
        expected_ck = (case.count * (case.count + 1) // 2 * pow(3, case.k, 1 << 64)) % (1 << 64)
        exp_stamps = (case.count + 199) // 200 if arm == "O" else 0
        require(
            jobs == case.count == bursts == sum(claims)
            and wakes >= bursts
            and checksum == expected_ck
            and stamps == exp_stamps
            and (0 < longest <= w if arm == "O" else longest == 0)
            and 0 < issuer_cpu_ns <= c,
            "S3 checks",
        )
        row.update(
            jobs=jobs,
            bursts=bursts,
            returns=wakes,
            stamps=stamps,
            longest=longest,
            issuer_cpu=issuer_cpu_ns,
            claims=claims,
        )
        return {"run": row}

    if case.study == "S4_commit":
        require(len(raw) == 13 + case.n, "S4 len")
        jobs, bursts, wakes, checksum, allocs = raw[8:13]
        claims = raw[13:]
        factor = pow(3, case.k, 1 << 64)
        total_seed = case.count * (2 * case.warm + case.count + 1) // 2
        exp_allocs = case.count if "alloc" in case.mode else 0
        require(
            jobs == case.count == sum(claims)
            and bursts == case.count // case.n
            and wakes >= bursts
            and checksum == (total_seed * factor) % (1 << 64)
            and allocs == exp_allocs,
            "S4 checks",
        )
        row.update(jobs=jobs, bursts=bursts, returns=wakes, allocs=allocs, claims=claims)
        return {"run": row}

    raise ValueError(case.study)


def to_observation_records(
    case: ControlCase,
    arm: str,
    block: int,
    parsed: dict[str, dict],
    *,
    throttled: bool = False,
    aa_by_phase: dict[str, tuple[float | None, float | None]] | None = None,
    closure_override: str | None = None,
) -> list[ObservationRecord]:
    """Convert one parsed child into typed StructuralInventory ObservationRecord(s)."""
    phys, smt = _physical_cores_and_smt(case.lane_cpus)
    lanes = len(case.lane_cpus)
    aa_map = aa_by_phase or {}
    out: list[ObservationRecord] = []

    if case.study == "S1_closure":
        r = parsed["run"]
        aa_w, aa_c = aa_map.get("run", (None, None))
        if closure_override is not None:
            closure = closure_override
        else:
            cov = r["cpu"] / r["loops"]
            upper = 2.0 if case.k <= (1 << 16) else 1.5
            closure = "failed_short_exit" if (case.n > 0 and not (0.85 <= cov <= upper)) else "verified"
        inv = StructuralInventory(
            inherent=InherentWork(mult_ops=max(1, case.n) * case.count * case.k * 4),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(
                workers=case.n,
                active_lanes=lanes,
                physical_cores=phys,
                smt_packed_fraction=smt,
                barrier_width=lanes,
            ),
            signalling=Signalling(voluntary_switches=r["voluntary"], involuntary_switches=r["involuntary"]),
            commit=SerializedCommit(),
            observability=Observability(
                host_id="xeon_vm",
                study_id="xeon_S1_closure",
                arm=arm,
                clock_closure_status=closure,
                calibration_eligible=False,
                throttled=throttled,
                aa_wall_mad=aa_w,
                aa_cpu_mad=aa_c,
            ),
        )
        out.append(ObservationRecord(f"{case.key()}/{arm}/run", "cpu", block, r["wall"], r["cpu"], inv))
        return out

    if case.study == "S2_firstuse":
        r = parsed["run"]
        aa_w, aa_c = aa_map.get("run", (None, None))
        if case.mode == "walk":
            closure = closure_override or ("verified" if arm == "O" else "unverified_live_pool")
            inv = StructuralInventory(
                inherent=InherentWork(steady_steps=r["steps"]),
                first_use=CacheFirstUse(
                    working_set_bytes_per_chain=128 * 1024,
                    backing="huge",
                    distinct_chains=case.n,
                    chains_per_lane=1.0,
                    colliding_peers=0,  # walk places each lane at disjoint 128 KiB slot
                ),
                occupancy=ParallelOccupancy(
                    workers=case.n,
                    active_lanes=lanes,
                    physical_cores=phys,
                    smt_packed_fraction=smt,
                    barrier_width=lanes,
                ),
                signalling=Signalling(voluntary_switches=r["voluntary"], involuntary_switches=r["involuntary"]),
                commit=SerializedCommit(),
                observability=Observability(
                    host_id="xeon_vm",
                    study_id="xeon_S2_firstuse",
                    arm=arm,
                    clock_closure_status=closure,
                    calibration_eligible=False,
                    throttled=throttled,
                    aa_wall_mad=aa_w,
                    aa_cpu_mad=aa_c,
                ),
            )
        else:
            claims = r["claims"]
            max_share = max(claims) / r["jobs"]
            imbalance = max(1.0, max_share * case.n)
            distinct = lanes if case.mode == "lane" else case.n
            cpl = distinct / lanes
            if case.tours == 0 or case.mode == "lane":
                peers = 0
            elif case.mode == "aligned":
                peers = max(0, case.n - 1)
            else:  # staggered across 16 disjoint 128 KiB slots per 2 MiB page
                peers = max(0, (case.n + 15) // 16 - 1)
            first_steps = r["jobs"] * CHAIN_NODES if case.tours >= 1 else 0
            steady_steps = r["jobs"] * max(0, case.tours - 1) * CHAIN_NODES
            # Single-ticket serial queue: only 1 worker runs at a time, so smt_packed_fraction = 0.0
            inv = StructuralInventory(
                inherent=InherentWork(mult_ops=r["jobs"] * case.k, steady_steps=steady_steps),
                first_use=CacheFirstUse(
                    first_tour_steps=first_steps,
                    working_set_bytes_per_chain=128 * 1024 if case.tours > 0 else 0,
                    backing="huge",
                    distinct_chains=distinct if case.tours > 0 else 0,
                    chains_per_lane=cpl if case.tours > 0 else 0.0,
                    colliding_peers=peers,
                    expected_intervening_jobs=max(0.0, cpl - 1.0) if case.tours > 0 else 0.0,
                ),
                occupancy=ParallelOccupancy(
                    workers=case.n,
                    active_lanes=lanes,
                    physical_cores=phys,
                    smt_packed_fraction=0.0,
                    oversubscription=max(1.0, case.n / lanes),
                    max_claim_share=max_share,
                    claim_imbalance=imbalance,
                ),
                signalling=Signalling(
                    policy="signal",
                    bursts=r["bursts"],
                    jobs=r["jobs"],
                    observed_returns=r["returns"],
                    unproductive_wakes=max(0, r["returns"] - r["jobs"]),
                    issuer_on_worker_lane=True,
                    cross_cpu_wake_fraction=_cross_cpu_frac(case.n, case.issuer_cpu, case.lane_cpus),
                    voluntary_switches=r["voluntary"],
                    involuntary_switches=r["involuntary"],
                ),
                commit=SerializedCommit(
                    policy="outside",
                    mutex_acquisitions=r["jobs"] + r["returns"],
                    ordered_commits=r["jobs"],
                    burst_contention_width=1,
                ),
                observability=Observability(
                    host_id="xeon_vm",
                    study_id="xeon_S2_firstuse",
                    arm=arm,
                    clock_closure_status="unverified_live_pool",
                    calibration_eligible=False,
                    throttled=throttled,
                    aa_wall_mad=aa_w,
                    aa_cpu_mad=aa_c,
                ),
            )
        out.append(
            ObservationRecord(
                f"{case.key()}/{arm}/run",
                "cache" if case.mode == "walk" else "mix",
                block,
                r["wall"],
                r["cpu"],
                inv,
            )
        )
        return out

    if case.study == "S3_signal":
        r = parsed["run"]
        aa_w, aa_c = aa_map.get("run", (None, None))
        claims = r["claims"]
        max_share = max(claims) / r["jobs"]
        imbalance = max(1.0, max_share * case.n)
        issuer_shared = case.issuer_cpu in case.lane_cpus
        # Single-ticket serial queue: active worker lanes = lanes, smt_packed_fraction = 0.0
        inv = StructuralInventory(
            inherent=InherentWork(mult_ops=r["jobs"] * case.k),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(
                workers=case.n,
                active_lanes=lanes,
                physical_cores=phys,
                smt_packed_fraction=0.0,
                oversubscription=max(1.0, case.n / lanes),
                max_claim_share=max_share,
                claim_imbalance=imbalance,
            ),
            signalling=Signalling(
                policy=case.mode,
                bursts=r["bursts"],
                jobs=r["jobs"],
                observed_returns=r["returns"],
                unproductive_wakes=max(0, r["returns"] - r["jobs"]),
                issuer_on_worker_lane=issuer_shared,
                cross_cpu_wake_fraction=_cross_cpu_frac(case.n, case.issuer_cpu, case.lane_cpus),
                voluntary_switches=r["voluntary"],
                involuntary_switches=r["involuntary"],
            ),
            commit=SerializedCommit(
                policy="outside",
                mutex_acquisitions=r["jobs"] + r["returns"],
                ordered_commits=r["jobs"],
                burst_contention_width=1 if case.mode != "broadcast" else case.n,
            ),
            observability=Observability(
                host_id="xeon_vm",
                study_id="xeon_S3_signal",
                arm=arm,
                clock_closure_status="observer_perturbed" if arm == "O" else "unverified_live_pool",
                calibration_eligible=False,
                throttled=throttled,
                aa_wall_mad=aa_w,
                aa_cpu_mad=aa_c,
            ),
        )
        out.append(ObservationRecord(f"{case.key()}/{arm}/run", "queue", block, r["wall"], r["cpu"], inv))
        return out

    if case.study == "S4_commit":
        r = parsed["run"]
        aa_w, aa_c = aa_map.get("run", (None, None))
        claims = r["claims"]
        max_share = max(claims) / r["jobs"]
        imbalance = max(1.0, max_share * case.n)
        total_stage = r["jobs"] * 2 * case.stage_bytes
        is_inside = case.mode in ("inside", "inside_alloc")
        has_alloc = "alloc" in case.mode
        commit_pol = (
            "allocate" if case.mode == "inside_alloc" else ("inside" if is_inside else "outside")
        )
        concurrent_bw = (
            lanes if (not is_inside and case.stage_bytes > 0) else (1 if case.stage_bytes > 0 else 0)
        )
        inv = StructuralInventory(
            inherent=InherentWork(
                mult_ops=r["jobs"] * case.k,
                stage_bytes=total_stage,
                out_of_lock_alloc_ops=r["allocs"] if (not is_inside and has_alloc) else 0,
            ),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(
                workers=case.n,
                active_lanes=lanes,
                physical_cores=phys,
                smt_packed_fraction=smt,
                concurrent_bw_lanes=concurrent_bw,
                max_claim_share=max_share,
                claim_imbalance=imbalance,
            ),
            signalling=Signalling(
                policy="signal" if case.n == 1 else "broadcast",
                bursts=r["bursts"],
                jobs=r["jobs"],
                observed_returns=r["returns"],
                unproductive_wakes=max(0, r["returns"] - r["jobs"]),
                issuer_on_worker_lane=True,
                cross_cpu_wake_fraction=_cross_cpu_frac(case.n, case.issuer_cpu, case.lane_cpus),
                voluntary_switches=r["voluntary"],
                involuntary_switches=r["involuntary"],
            ),
            commit=SerializedCommit(
                policy=commit_pol,
                mutex_acquisitions=r["jobs"] + r["returns"],
                ordered_commits=r["jobs"],
                serial_commit_bytes=total_stage if is_inside else 0,
                in_lock_alloc_ops=r["allocs"] if (is_inside and has_alloc) else 0,
                burst_contention_width=case.n,
            ),
            observability=Observability(
                host_id="xeon_vm",
                study_id="xeon_S4_commit",
                arm=arm,
                clock_closure_status="unverified_live_pool",
                calibration_eligible=False,
                throttled=throttled,
                aa_wall_mad=aa_w,
                aa_cpu_mad=aa_c,
            ),
        )
        out.append(ObservationRecord(f"{case.key()}/{arm}/run", "mix", block, r["wall"], r["cpu"], inv))
        return out

    if case.study == "S5_pages":
        striped = bool(case.k)
        for ph in ("first", "rewrite", "unmap"):
            r = parsed[ph]
            aa_w, aa_c = aa_map.get(ph, (None, None))
            ph_lanes = 1 if ph == "unmap" else lanes
            ph_phys = 1 if ph == "unmap" else phys
            ph_smt = 0.0 if ph == "unmap" else smt
            inv = StructuralInventory(
                inherent=InherentWork(
                    rewrite_bytes=PAGE_BYTES if ph == "rewrite" else 0,
                    unmap_bytes=PAGE_BYTES if ph == "unmap" else 0,
                ),
                first_use=CacheFirstUse(
                    backing=case.mode,
                    first_touch_bytes=PAGE_BYTES if ph == "first" else 0,
                    striped=striped,
                ),
                occupancy=ParallelOccupancy(
                    workers=0 if ph == "unmap" else case.n,
                    active_lanes=ph_lanes,
                    physical_cores=ph_phys,
                    smt_packed_fraction=ph_smt,
                    concurrent_bw_lanes=0 if ph == "unmap" else ph_lanes,
                    barrier_width=0 if ph == "unmap" else ph_lanes,
                ),
                signalling=Signalling(voluntary_switches=r["voluntary"], involuntary_switches=r["involuntary"]),
                commit=SerializedCommit(),
                observability=Observability(
                    host_id="xeon_vm",
                    study_id="xeon_S5_pages",
                    arm=arm,
                    clock_closure_status="unverified_live_pool",
                    calibration_eligible=False,
                    throttled=throttled,
                    aa_wall_mad=aa_w,
                    aa_cpu_mad=aa_c,
                ),
            )
            out.append(ObservationRecord(f"{case.key()}/{arm}/{ph}", "pages", block, r["wall"], r["cpu"], inv))
        return out

    raise ValueError(case.study)


def design_plan() -> dict:
    """Offline plan + mathematical proof that S1-S5 achieves full 18/18 deterministic rank before data."""
    cases = all_cases()
    synth_records: list[ObservationRecord] = []
    for c in cases:
        if c.study == "S1_closure":
            dummy = {"run": {"wall": 1000, "cpu": 1000, "loops": 1000, "voluntary": 0, "involuntary": 0}}
        elif c.study == "S2_firstuse" and c.mode == "walk":
            dummy = {"run": {"wall": 1000, "cpu": 1000, "steps": c.n * c.count, "voluntary": 0, "involuntary": 0}}
        elif c.study == "S2_firstuse":
            dummy = {
                "run": {
                    "wall": 1000,
                    "cpu": 1000,
                    "jobs": c.count,
                    "bursts": c.count,
                    "returns": c.count,
                    "claims": [c.count // c.n] * c.n,
                    "voluntary": 0,
                    "involuntary": 0,
                }
            }
        elif c.study == "S3_signal":
            ret = c.count * (c.n if c.mode == "broadcast" else 1)
            dummy = {
                "run": {
                    "wall": 1000,
                    "cpu": 1000,
                    "jobs": c.count,
                    "bursts": c.count,
                    "returns": ret,
                    "claims": [c.count // c.n] * c.n,
                    "voluntary": 0,
                    "involuntary": 0,
                }
            }
        elif c.study == "S4_commit":
            dummy = {
                "run": {
                    "wall": 1000,
                    "cpu": 1000,
                    "jobs": c.count,
                    "bursts": c.count // c.n,
                    "returns": c.count,
                    "allocs": c.count if "alloc" in c.mode else 0,
                    "claims": [c.count // c.n] * c.n,
                    "voluntary": 0,
                    "involuntary": 0,
                }
            }
        else:
            dummy = {
                ph: {"wall": 1000, "cpu": 1000, "voluntary": 0, "involuntary": 0}
                for ph in ("first", "rewrite", "unmap")
            }
        synth_records.extend(to_observation_records(c, "A", 0, dummy))

    rank_audit = design_identifiability(synth_records)
    rows = [[b, c.key(), arm] for b in range(BLOCKS) for c, arm in schedule_block(b)]
    by_study = defaultdict(int)
    for _b, k, _a in rows:
        by_study[k.split("/")[0]] += 1
    return {
        "status": "HOLD",
        "scope": "Independent Xeon VM development controls (no hardware calibration)",
        "blocks": BLOCKS,
        "cases": len(cases),
        "children_per_block": len(schedule_block(0)),
        "total_children": len(rows),
        "by_study": dict(sorted(by_study.items())),
        "order_sha256": hashlib.sha256(canon(rows).encode()).hexdigest(),
        "sources": source_digests(),
        "pre_collection_rank_audit": rank_audit,
    }


def _stability(values: list[int]) -> tuple[float, float, float]:
    m = median(values)
    mad = median(abs(x - m) for x in values) / m
    drift = abs(median(values[:12]) - median(values[12:])) / m
    alt = abs(
        median(values[::4] + values[1::4]) - median(values[2::4] + values[3::4])
    ) / m
    return mad, drift, alt


def _compare_aa(a_vals: list[int], b_vals: list[int]) -> dict:
    ratios = [b / a for a, b in zip(a_vals, b_vals, strict=True)]
    errs = sorted(abs(r - 1.0) for r in ratios)
    mirror = sorted((x + y) / 2.0 for x, y in zip(ratios[::2], ratios[1::2], strict=True))
    return {
        "ratio": round(median(ratios), 6),
        "mad_from_one": round(median(errs), 6),
        "p90": round(errs[21], 6),
        "mirror": [round(mirror[2], 6), round(median(mirror), 6), round(mirror[9], 6)],
    }


def build_all(dst: Path) -> dict[str, str]:
    bins = {}
    for name, rel in SOURCES.items():
        src = (HERE / rel).resolve()
        out_bin = dst / name
        subprocess.run(["gcc", *FLAGS, str(src), "-o", str(out_bin)], check=True)
        bins[name] = sha256_file(out_bin)
    return bins


def collect(out_dir: Path) -> None:
    """Run all 24 mirrored blocks ONCE from clean committed sources. Never overwrite."""
    info = host_info()
    check_xeon_vm(info)
    dirty = subprocess.check_output(
        ["git", "status", "--porcelain", "--", *[str((HERE / f).resolve()) for f in DIRTY_CHECK_PATHS]],
        cwd=REPO_ROOT,
        text=True,
    )
    require(not dirty.strip(), f"uncommitted control/interface sources:\n{dirty}")
    out_dir.mkdir(parents=False, exist_ok=False)
    rev = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO_ROOT, text=True).strip()
    compiler = subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0]

    with tempfile.TemporaryDirectory() as tmp, open("/tmp/cfar_xeon_controls.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        tmp_path = Path(tmp)
        bins = build_all(tmp_path)
        meta = {
            "vm": info,
            "revision": rev,
            "compiler": compiler,
            "flags": FLAGS,
            "sources": source_digests(),
            "binaries": bins,
            "blocks": BLOCKS,
            "schedule_seed": SCHEDULE_SEED,
        }
        (out_dir / "manifest.json").write_text(canon(meta) + "\n")
        with (out_dir / "raw.jsonl").open("x") as f:
            def emit(*fields: object) -> None:
                print(canon(list(fields)), file=f, flush=True)

            for b in range(BLOCKS):
                require(host_info() == info, "host drift mid-run")
                emit(b, _read_throttle_counters())
                for case, arm in schedule_block(b):
                    args = case.argv(arm)
                    t0 = time.monotonic_ns()
                    txt = subprocess.check_output(
                        [str(tmp_path / case.binary), *args], timeout=30, text=True
                    )
                    dt = time.monotonic_ns() - t0
                    raw = json.loads(txt) if case.study == "S1_closure" else list(map(int, txt.split()))
                    emit(b, case.key(), arm, args, raw, dt)
                emit(b, _read_throttle_counters())
                print(f"xeon block {b + 1}/{BLOCKS} done", flush=True)

    comp = {k: sha256_file(out_dir / k) for k in ("manifest.json", "raw.jsonl")}
    (out_dir / "complete.json").write_text(canon(comp) + "\n")
    review = replay(out_dir)[0]
    (out_dir / "review.json").write_text(canon(review) + "\n")


def replay(out_dir: Path) -> tuple[dict, list[ObservationRecord]]:
    """Verify receipt digests, parse every child, score quality gates, and return records."""
    def read_canon(name: str) -> object:
        raw_txt = (out_dir / name).read_text()
        obj = json.loads(raw_txt)
        require(canon(obj) + "\n" == raw_txt, f"noncanonical {name}")
        return obj

    comp = read_canon("complete.json")
    require(
        comp == {k: sha256_file(out_dir / k) for k in ("manifest.json", "raw.jsonl")},
        "completion digest mismatch",
    )
    meta = read_canon("manifest.json")
    check_xeon_vm(meta["vm"])
    cur_digests = source_digests()
    meta_sources = meta["sources"]
    require(set(meta_sources) == set(cur_digests), "manifest source keys mismatch")
    for k, expected in cur_digests.items():
        if k == "xeon_controls.py":
            ok_collector = meta_sources[k] == expected or (
                meta["revision"] == CP74_COLLECTOR_REVISION
                and meta_sources[k] == CP74_COLLECTOR_SHA256
            )
            require(ok_collector, "manifest collector digest mismatch")
        else:
            require(meta_sources[k] == expected, f"manifest source digest mismatch: {k}")
    require(
        meta["flags"] == FLAGS
        and set(meta["binaries"]) == set(SOURCES)
        and meta["blocks"] == BLOCKS
        and meta["schedule_seed"] == SCHEDULE_SEED
        and re.fullmatch("[0-9a-f]{40}", meta["revision"]),
        "manifest identity mismatch",
    )

    data: dict[tuple[ControlCase, str], list[dict[str, dict]]] = defaultdict(list)
    throttled_blocks: list[int] = []
    block_ns: list[int] = []
    with (out_dir / "raw.jsonl").open() as f:
        def take() -> list:
            line = f.readline()
            require(bool(line), "truncated raw.jsonl")
            obj = json.loads(line)
            require(canon(obj) + "\n" == line, "noncanonical raw line")
            return obj

        prev_c = [0, 0, 0]
        for b in range(BLOCKS):
            idx_s, c_start = take()
            require(
                idx_s == b
                and len(c_start) == 3
                and all(x >= y for x, y in zip(c_start, prev_c, strict=True)),
                "start boundary",
            )
            total_child = 0
            for case, arm in schedule_block(b):
                ib, key, a, args, raw, dt = take()
                require(
                    canon([ib, key, a, args]) == canon([b, case.key(), arm, case.argv(arm)])
                    and type(dt) is int
                    and dt > 0,
                    "sample order/args",
                )
                parsed = parse_child(case, arm, raw)
                require(sum(p["mono"] for p in parsed.values()) <= dt, "enclosing wall")
                total_child += dt
                data[(case, arm)].append(parsed)
            idx_e, c_end = take()
            require(
                idx_e == b
                and len(c_end) == 3
                and all(x >= y for x, y in zip(c_end, c_start, strict=True)),
                "end boundary",
            )
            dur = c_end[0] - c_start[0]
            require(0 < total_child <= dur, "block duration")
            block_ns.append(dur)
            if c_end[1:] != c_start[1:]:
                throttled_blocks.append(b)
            prev_c = c_end
        require(not f.read(), "trailing raw data")

    failures: list[str] = []
    tails: list[str] = []
    diagnostics: dict[str, dict] = {}
    aa_lookup: dict[str, dict[str, tuple[float | None, float | None]]] = defaultdict(dict)
    closure_map: dict[tuple[str, str], str] = {}

    for case in all_cases():
        phases = ("first", "rewrite", "unmap") if case.study == "S5_pages" else ("run",)
        for arm in case.arms():
            samples = data[(case, arm)]
            require(len(samples) == BLOCKS, "block count")
            for ph in phases:
                label = f"{case.key()}/{arm}/{ph}"
                rows = [s[ph] for s in samples]
                d = diagnostics[label] = {}
                lanes = (
                    1
                    if ph == "unmap"
                    else len(set(case.lane_cpus) | ({case.issuer_cpu} if case.study == "S3_signal" else set()))
                )
                misses = sum(
                    r["cpu"] > 1.1 * lanes * r["wall"] + 50000
                    or abs(r["cpu"] - r["usage"]) > 0.1 * r["cpu"] + 20000
                    for r in rows
                )
                d["misses"] = misses
                if misses > 2:
                    failures.append(f"{label} accounting")
                for clock in ("wall", "cpu"):
                    vals = [r[clock] for r in rows]
                    mad, drift, alt = _stability(vals)
                    d[clock] = [round(mad, 6), round(drift, 6), round(alt, 6)]
                    if median(vals) < 1000 or mad > 0.15 or max(drift, alt) > 0.20:
                        failures.append(f"{label} {clock} stability")
                    if arm != "A":
                        ref_vals = [s[ph][clock] for s in data[(case, "A")]]
                        pair = d[f"{clock}_vs_A"] = _compare_aa(ref_vals, vals)
                        if not 0.85 <= pair["ratio"] <= 1.15:
                            failures.append(f"{label} {clock} ratio")
                        if arm == "B":
                            if pair["mad_from_one"] > 0.085:
                                failures.append(f"{label} {clock} A/A precision")
                            if pair["p90"] > 0.15:
                                tails.append(f"{label} {clock}")
                if case.study == "S1_closure":
                    cov = median(r["cpu"] / r["loops"] for r in rows)
                    d["cpu_over_loops"] = round(cov, 6)
                    upper = 2.0 if case.k <= (1 << 16) else 1.5
                    ok_cov = 0.85 <= cov <= upper
                    if not ok_cov:
                        failures.append(f"{label} loops coverage")
                    closure_map[(case.key(), arm)] = (
                        "failed_short_exit" if (case.n > 0 and not ok_cov) else "verified"
                    )
                if case.study == "S2_firstuse" and case.mode == "walk" and arm == "O":
                    cov_l = median(r["cpu"] / r["loops"] for r in rows)
                    cov_t = median(r["cpu"] / r["threads"] for r in rows)
                    d["cpu_over_loops"] = round(cov_l, 6)
                    d["cpu_over_threads"] = round(cov_t, 6)
                    ok_o = (0.85 <= cov_l <= 1.5) and (0.85 <= cov_t <= 1.5)
                    if not ok_o:
                        failures.append(f"{label} walk observer coverage")
                    closure_map[(case.key(), arm)] = "verified" if ok_o else "unverified_live_pool"
                if arm == "B":
                    aa_lookup[case.key()][ph] = (
                        d["wall_vs_A"]["mad_from_one"],
                        d["cpu_vs_A"]["mad_from_one"],
                    )

    obs_records: list[ObservationRecord] = []
    for b in range(BLOCKS):
        throt = b in throttled_blocks
        for case, arm in schedule_block(b):
            parsed = data[(case, arm)][b]
            obs_records.extend(
                to_observation_records(
                    case,
                    arm,
                    b,
                    parsed,
                    throttled=throt,
                    aa_by_phase=aa_lookup.get(case.key()),
                    closure_override=closure_map.get((case.key(), arm)),
                )
            )

    arm_a = [r for r in obs_records if r.inventory.observability.arm == "A"]
    rank_audit = design_identifiability(arm_a)

    def _is_s1_raw_4w_closure_failure(msg: str) -> bool:
        if not msg.startswith("S1_closure/raw/4/"):
            return False
        return msg.endswith(" loops coverage") or (
            ("/E/" in msg or "/X/" in msg) and msg.endswith(" cpu ratio")
        )

    s1_raw_failures = [f for f in failures if _is_s1_raw_4w_closure_failure(f)]
    non_s1_raw_failures = [f for f in failures if not _is_s1_raw_4w_closure_failure(f)]
    s1_x_zero_entry_threads = sum(
        sum(1 for en in s["run"]["entry"] if en == 0)
        for (case, arm), samples in data.items()
        if case.study == "S1_closure" and arm == "X"
        for s in samples
    )

    review = {
        "status": "HOLD",
        "scope": "Independent Xeon VM development controls (no hardware calibration)",
        "calibration": {},
        "paired": {},
        "throttled_blocks": throttled_blocks,
        "elapsed_s": round(sum(block_ns) / 1e9, 3),
        "failure_count": len(failures),
        "s1_raw_4w_expected_closure_failures": len(s1_raw_failures),
        "other_failure_count": len(non_s1_raw_failures),
        "s1_x_zero_entry_threads": s1_x_zero_entry_threads,
        "tail_count": len(tails),
        "failures": failures,
        "tails": tails,
        "quality_pass": (not failures) and (not throttled_blocks),
        "realized_rank_audit": rank_audit,
        "diagnostics": diagnostics,
    }
    return review, obs_records


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["plan", "collect", "check"])
    parser.add_argument("directory", nargs="?", type=Path, default=HERE / "xeon-vm")
    args = parser.parse_args()
    if args.action == "plan":
        print(json.dumps(design_plan(), indent=2, sort_keys=True))
    elif args.action == "collect":
        collect(args.directory)
        rev, _ = replay(args.directory)
        print(
            "Collected Xeon controls:",
            "elapsed_s=",
            rev["elapsed_s"],
            "failures=",
            rev["failure_count"],
            "throttled=",
            rev["throttled_blocks"],
        )
    else:
        rev, recs = replay(args.directory)
        stored = json.loads((args.directory / "review.json").read_text())
        require(canon(stored) == canon(rev), "review.json mismatch")
        print(
            json.dumps(
                {
                    "status": rev["status"],
                    "quality_pass": rev["quality_pass"],
                    "elapsed_s": rev["elapsed_s"],
                    "failure_count": rev["failure_count"],
                    "s1_raw_4w_expected_closure_failures": rev["s1_raw_4w_expected_closure_failures"],
                    "other_failure_count": rev["other_failure_count"],
                    "tail_count": rev["tail_count"],
                    "throttled_blocks": rev["throttled_blocks"],
                    "records": len(recs),
                    "realized_full_rank": rev["realized_rank_audit"]["full_rank"],
                    "realized_rank": rev["realized_rank_audit"]["rank"],
                    "realized_nullity": rev["realized_rank_audit"]["nullity"],
                },
                indent=2,
                sort_keys=True,
            )
        )


if __name__ == "__main__":
    main()
