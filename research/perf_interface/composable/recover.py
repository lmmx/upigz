"""Hash-pinned recovery of all existing CP56-CP71 traces into structural inventories.

Recovers 12 preserved trace datasets without duplicating raw data or mutating any
pinned artifact:
  1. panel_vm         (CP65, EPYC VM, 2,256 children -> 2,640 phase records)
  2. return_path      (CP68, EPYC VM, 936 children)
  3. rotation         (CP71, EPYC VM, 192 children / 3,456 windows -> 576 arm sums)
  4. cache_vm         (CP59, EPYC VM, 864 children)
  5. cache_stress     (CP61, EPYC VM, 864 children)
  6. signal_vm        (CP59, EPYC VM, 528 children -> 384 logical arms)
  7. signal_length    (CP60, EPYC VM, 216 children)
  8. cpu_vm           (CP59, EPYC VM, 1,824 children)
  9. cpu_trains       (CP60, EPYC VM, 576 children)
 10. cpu_cross        (CP66, EPYC VM, 96 children -> 384 arm sums)
 11. v5_sections      (CP56, EPYC VM, 2,496 children / 7,488 W6 post-C0 calls)
 12. i9_39_diagnostic (CP57, spent #39 i9 archive @ 9d395291, INVALID, diagnostic only)

Every file digest is verified before parsing. Spent #39 records are permanently
tagged host_id="i9_39_invalid", calibration_eligible=False.
"""

from __future__ import annotations

from collections import defaultdict
import gzip
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
        require,
    )
else:
    from .inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
        require,
    )

HERE = Path(__file__).resolve().parent
PERF_ROOT = HERE.parent
REPO_ROOT = PERF_ROOT.parents[1]
STABLE = PERF_ROOT / "stable"
V5_EVIDENCE = PERF_ROOT / "evidence" / "v5"

AUDIT39_COMMIT = "9d39529146403dd95ab99f9babcebeff8c23f098"
AUDIT39_RUN = "20261229T003531Z"
AUDIT39_DIGEST = "8307b11a4dbbca760d7002584f6892d3560791d47d8265ca5d3eaafa5fac2adb"

HISTORY_BYTES = 32768
PAGE_BYTES = 80 * 1024 * 1024
CHAIN_NODES_128K = 128 * 1024 // 64  # 2048 lines


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _receipts() -> dict[str, str]:
    return json.loads((STABLE / "receipts.json").read_text())


def _verify_stable(relpath: str) -> Path:
    expected = _receipts()[relpath]
    path = STABLE / relpath
    actual = sha256_file(path)
    require(actual == expected, f"digest mismatch for stable/{relpath}")
    return path


def _claim_stats(claims: list[int], jobs: int, workers: int) -> tuple[float, float]:
    if not claims or jobs <= 0 or workers <= 0:
        return 0.0, 1.0
    max_share = max(claims) / jobs
    imbalance = max(1.0, max_share * workers)
    return max_share, imbalance


def _cross_cpu_fraction(workers: int, lanes: int, issuer_on_worker_lane: bool) -> float:
    if workers <= 0:
        return 0.0
    if not issuer_on_worker_lane:
        return 1.0
    same_lane = (workers + lanes - 1) // lanes
    return max(0.0, (workers - same_lane) / workers)


def _aa_map_from_review(review_path: Path) -> dict[str, tuple[float | None, float | None]]:
    """Extract per-(case, phase) B/A median absolute errors from a panel/return_path review.json."""
    rev = json.loads(review_path.read_text())
    diag = rev.get("diagnostics", {})
    out: dict[str, tuple[float | None, float | None]] = {}
    for label, entry in diag.items():
        if "wall_vs_A" in entry and "/B/" in label:
            wall_mad = entry["wall_vs_A"].get("mad_from_one")
            cpu_mad = entry.get("cpu_vs_A", {}).get("mad_from_one")
            out[label.replace("/B/", "/")] = (wall_mad, cpu_mad)
        elif "wall_vs_A" in entry and label.endswith("/B"):
            wall_mad = entry["wall_vs_A"].get("mad_from_one")
            cpu_mad = entry.get("cpu_vs_A", {}).get("mad_from_one")
            out[label[:-2]] = (wall_mad, cpu_mad)
    return out


def recover_panel_vm() -> list[ObservationRecord]:
    """Recover CP65 combined VM panel (2,256 children -> 2,640 phase records)."""
    raw_path = _verify_stable("panel-vm/raw.jsonl")
    rev_path = _verify_stable("panel-vm/review.json")
    rev = json.loads(rev_path.read_text())
    throttled_blocks = set(rev["throttled"])
    aa_map = _aa_map_from_review(rev_path)

    records: list[ObservationRecord] = []
    with raw_path.open() as f:
        for line in f:
            row = json.loads(line)
            if len(row) != 6:
                continue
            block, key, arm, _args, raw, _elapsed = row
            parts = key.split("/")
            fam, mode = parts[0], parts[1]
            n, k, count, warm, _seed, tours = map(int, parts[2:8])
            lanes = min(4, max(1, n))
            throttled = block in throttled_blocks

            if fam == "cpu":
                aa_w, aa_c = aa_map.get(f"{key}/run", (None, None))
                closure = "verified" if (mode == "yield" or n <= 1) else "failed_short_exit"
                inv = StructuralInventory(
                    inherent=InherentWork(mult_ops=max(1, n) * count * k * 4),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=lanes,
                        oversubscription=max(1.0, n / lanes) if n else 1.0,
                        barrier_width=lanes,
                    ),
                    signalling=Signalling(
                        voluntary_switches=raw["voluntary"],
                        involuntary_switches=raw["involuntary"],
                    ),
                    commit=SerializedCommit(),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="panel_vm",
                        arm=arm,
                        clock_closure_status=closure,
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{key}/{arm}/run",
                        family="cpu",
                        block=block,
                        wall_ns=raw["wall"],
                        cpu_ns=raw["cpu"],
                        inventory=inv,
                    )
                )
            elif fam == "cache":
                aa_w, aa_c = aa_map.get(f"{key}/run", (None, None))
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw, steps, _thp, _sw, _sc = raw
                inv = StructuralInventory(
                    inherent=InherentWork(steady_steps=steps),
                    first_use=CacheFirstUse(
                        first_tour_steps=0,
                        working_set_bytes_per_chain=k * 1024,
                        backing=mode,
                        distinct_chains=n,
                        chains_per_lane=n / lanes,
                        colliding_peers=(n - 1) if (mode == "huge" and n > 1) else 0,
                    ),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=lanes,
                        oversubscription=max(1.0, n / lanes),
                        barrier_width=lanes,
                    ),
                    signalling=Signalling(
                        voluntary_switches=nvcsw,
                        involuntary_switches=nivcsw,
                    ),
                    commit=SerializedCommit(),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="panel_vm",
                        arm=arm,
                        clock_closure_status="verified" if arm == "O" else "unverified_live_pool",
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{key}/{arm}/run",
                        family="cache",
                        block=block,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            elif fam == "queue":
                aa_w, aa_c = aa_map.get(f"{key}/run", (None, None))
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw = raw[:8]
                jobs, bursts, wakes = raw[8:11]
                claims = raw[14:]
                max_share, imbalance = _claim_stats(claims, jobs, n)
                inv = StructuralInventory(
                    inherent=InherentWork(mult_ops=jobs * k),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=lanes,
                        oversubscription=n / lanes,
                        max_claim_share=max_share,
                        claim_imbalance=imbalance,
                    ),
                    signalling=Signalling(
                        policy=mode,
                        bursts=bursts,
                        jobs=jobs,
                        observed_returns=wakes,
                        unproductive_wakes=max(0, wakes - jobs),
                        issuer_on_worker_lane=True,
                        cross_cpu_wake_fraction=_cross_cpu_fraction(n, lanes, True),
                        voluntary_switches=nvcsw,
                        involuntary_switches=nivcsw,
                    ),
                    commit=SerializedCommit(
                        policy="outside",
                        mutex_acquisitions=jobs + wakes,
                        ordered_commits=jobs,
                        burst_contention_width=1 if mode == "signal" else n,
                    ),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="panel_vm",
                        arm=arm,
                        clock_closure_status="observer_perturbed" if arm == "O" else "unverified_live_pool",
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{key}/{arm}/run",
                        family="queue",
                        block=block,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            elif fam == "mix":
                aa_w, aa_c = aa_map.get(f"{key}/run", (None, None))
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw = raw[:8]
                jobs, bursts, wakes = raw[8:11]
                claims = raw[14:]
                max_share, imbalance = _claim_stats(claims, jobs, n)
                first_steps = jobs * CHAIN_NODES_128K if tours >= 1 else 0
                steady_steps = jobs * max(0, tours - 1) * CHAIN_NODES_128K
                has_stage = mode != "single"
                stage_bytes = jobs * 2 * HISTORY_BYTES if has_stage else 0
                serial_bytes = stage_bytes if mode in ("inside", "allocate") else 0
                in_lock_alloc = jobs if mode == "allocate" else 0
                concurrent_bw = lanes if mode == "outside" else (1 if has_stage else 0)
                sig_policy = "signal" if mode == "single" else "broadcast"
                cpl = n / lanes
                inv = StructuralInventory(
                    inherent=InherentWork(
                        mult_ops=jobs * k,
                        steady_steps=steady_steps,
                        stage_bytes=stage_bytes,
                        out_of_lock_alloc_ops=0,
                    ),
                    first_use=CacheFirstUse(
                        first_tour_steps=first_steps,
                        working_set_bytes_per_chain=128 * 1024 if tours > 0 else 0,
                        backing="huge",
                        distinct_chains=n if tours > 0 else 0,
                        chains_per_lane=cpl if tours > 0 else 0.0,
                        colliding_peers=(n - 1) if (tours > 0 and n > 1) else 0,
                        expected_intervening_jobs=max(0.0, cpl - 1.0) if tours > 0 else 0.0,
                    ),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=lanes,
                        oversubscription=n / lanes,
                        concurrent_bw_lanes=concurrent_bw,
                        max_claim_share=max_share,
                        claim_imbalance=imbalance,
                    ),
                    signalling=Signalling(
                        policy=sig_policy,
                        bursts=bursts,
                        jobs=jobs,
                        observed_returns=wakes,
                        unproductive_wakes=max(0, wakes - jobs),
                        issuer_on_worker_lane=True,
                        cross_cpu_wake_fraction=_cross_cpu_fraction(n, lanes, True),
                        voluntary_switches=nvcsw,
                        involuntary_switches=nivcsw,
                    ),
                    commit=SerializedCommit(
                        policy="outside" if mode == "single" else mode,
                        mutex_acquisitions=jobs + wakes,
                        ordered_commits=jobs,
                        serial_commit_bytes=serial_bytes,
                        in_lock_alloc_ops=in_lock_alloc,
                        burst_contention_width=1 if mode == "single" else n,
                    ),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="panel_vm",
                        arm=arm,
                        clock_closure_status="unverified_live_pool",
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{key}/{arm}/run",
                        family="mix",
                        block=block,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            elif fam == "pages":
                striped = bool(k)
                for idx, phase in enumerate(("first", "rewrite", "unmap")):
                    aa_w, aa_c = aa_map.get(f"{key}/{phase}", (None, None))
                    w, _m, c, _u, _minf, _majf, nvcsw, nivcsw = raw[8 * idx : 8 * idx + 8]
                    ph_lanes = 1 if phase == "unmap" else lanes
                    inv = StructuralInventory(
                        inherent=InherentWork(
                            rewrite_bytes=PAGE_BYTES if phase == "rewrite" else 0,
                            unmap_bytes=PAGE_BYTES if phase == "unmap" else 0,
                        ),
                        first_use=CacheFirstUse(
                            backing=mode,
                            first_touch_bytes=PAGE_BYTES if phase == "first" else 0,
                            striped=striped,
                        ),
                        occupancy=ParallelOccupancy(
                            workers=0 if phase == "unmap" else n,
                            active_lanes=ph_lanes,
                            concurrent_bw_lanes=0 if phase == "unmap" else ph_lanes,
                            barrier_width=0 if phase == "unmap" else ph_lanes,
                        ),
                        signalling=Signalling(
                            voluntary_switches=nvcsw,
                            involuntary_switches=nivcsw,
                        ),
                        commit=SerializedCommit(),
                        observability=Observability(
                            host_id="epyc_vm",
                            study_id="panel_vm",
                            arm=arm,
                            clock_closure_status="unverified_live_pool",
                            calibration_eligible=False,
                            throttled=throttled,
                            aa_wall_mad=aa_w,
                            aa_cpu_mad=aa_c,
                        ),
                    )
                    records.append(
                        ObservationRecord(
                            key=f"{key}/{arm}/{phase}",
                            family="pages",
                            block=block,
                            wall_ns=w,
                            cpu_ns=c,
                            inventory=inv,
                        )
                    )
    require(len(records) == 2640, f"panel_vm expected 2640 phase records, got {len(records)}")
    return records


def recover_return_path() -> list[ObservationRecord]:
    """Recover CP68 first-tour ownership study (936 children)."""
    raw_path = _verify_stable("return_path/vm/raw.jsonl")
    rev_path = _verify_stable("return_path/vm/review.json")
    rev = json.loads(rev_path.read_text())
    throttled_blocks = set(rev.get("throttled", []))
    aa_map = _aa_map_from_review(rev_path)

    records: list[ObservationRecord] = []
    with raw_path.open() as f:
        for line in f:
            row = json.loads(line)
            if len(row) != 6:
                continue
            block, key_list, arm, _args, raw, _elapsed = row
            n, mode, tours = key_list
            lanes = min(4, n)
            label = f"{n}/{mode}/{tours}"
            aa_w, aa_c = aa_map.get(label, (None, None))
            throttled = block in throttled_blocks
            if mode == "walk":
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw, steps, _thp, _sw, _sc = raw
                inv = StructuralInventory(
                    inherent=InherentWork(steady_steps=steps),
                    first_use=CacheFirstUse(
                        working_set_bytes_per_chain=128 * 1024,
                        backing="huge",
                        distinct_chains=1,
                        chains_per_lane=1.0,
                        colliding_peers=0,
                    ),
                    occupancy=ParallelOccupancy(workers=1, active_lanes=1, barrier_width=1),
                    signalling=Signalling(voluntary_switches=nvcsw, involuntary_switches=nivcsw),
                    commit=SerializedCommit(),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="return_path",
                        arm=arm,
                        clock_closure_status="verified" if arm == "O" else "unverified_live_pool",
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{label}/{arm}",
                        family="cache",
                        block=block,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            else:
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw = raw[:8]
                jobs, bursts, wakes = raw[8:11]
                claims = raw[14:]
                max_share, imbalance = _claim_stats(claims, jobs, n)
                distinct = lanes if mode == "lane" else n
                cpl = distinct / lanes
                first_steps = jobs * CHAIN_NODES_128K if tours >= 1 else 0
                steady_steps = jobs * max(0, tours - 1) * CHAIN_NODES_128K
                inv = StructuralInventory(
                    inherent=InherentWork(mult_ops=jobs * 6144, steady_steps=steady_steps),
                    first_use=CacheFirstUse(
                        first_tour_steps=first_steps,
                        working_set_bytes_per_chain=128 * 1024 if tours > 0 else 0,
                        backing="huge",
                        distinct_chains=distinct if tours > 0 else 0,
                        chains_per_lane=cpl if tours > 0 else 0.0,
                        colliding_peers=(distinct - 1) if (tours > 0 and distinct > 1) else 0,
                        expected_intervening_jobs=max(0.0, cpl - 1.0) if tours > 0 else 0.0,
                    ),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=lanes,
                        oversubscription=n / lanes,
                        max_claim_share=max_share,
                        claim_imbalance=imbalance,
                    ),
                    signalling=Signalling(
                        policy="signal",
                        bursts=bursts,
                        jobs=jobs,
                        observed_returns=wakes,
                        unproductive_wakes=max(0, wakes - jobs),
                        issuer_on_worker_lane=True,
                        cross_cpu_wake_fraction=_cross_cpu_fraction(n, lanes, True),
                        voluntary_switches=nvcsw,
                        involuntary_switches=nivcsw,
                    ),
                    commit=SerializedCommit(
                        policy="outside",
                        mutex_acquisitions=jobs + wakes,
                        ordered_commits=jobs,
                        burst_contention_width=1,
                    ),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="return_path",
                        arm=arm,
                        clock_closure_status="unverified_live_pool",
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{label}/{arm}",
                        family="mix",
                        block=block,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
    require(len(records) == 936, f"return_path expected 936 records, got {len(records)}")
    return records


def recover_rotation() -> list[ObservationRecord]:
    """Recover CP71 issuer placement & rotation study (192 children -> 576 6-window sums)."""
    raw_path = _verify_stable("rotation/placement/raw.jsonl")
    rev_path = _verify_stable("rotation/placement/review.json")
    rev = json.loads(rev_path.read_text())
    cases_diag = rev.get("cases", {})

    records: list[ObservationRecord] = []
    with raw_path.open() as f:
        for line in f:
            block, case, pattern, t0, rows, t1 = json.loads(line)
            policy, order_mode, placement = case
            issuer_shared = placement == "shared"
            case_label = "/".join(case)
            diag_b = cases_diag[case_label]["diagnostics"]["B"]
            aa_w = diag_b["wall_ratio"]["mad_from_one"]
            aa_c = diag_b["cpu_ratio"]["mad_from_one"]
            throttled = t0[1:] != t1[1:]
            by_arm: dict[str, list[list[int]]] = defaultdict(list)
            for ch, r in zip(pattern, rows[:-1], strict=True):
                by_arm[ch].append(r)
            for arm in ("A", "B", "O"):
                obs = by_arm[arm]
                w = sum(r[0] for r in obs)
                c = sum(r[2] for r in obs)
                nvcsw = sum(r[6] for r in obs)
                nivcsw = sum(r[7] for r in obs)
                jobs = sum(r[8] for r in obs)
                bursts = sum(r[9] for r in obs)
                wakes = sum(r[10] for r in obs)
                claims = [sum(r[14 + i] for r in obs) for i in range(20)]
                max_share, imbalance = _claim_stats(claims, jobs, 20)
                lanes = 4
                inv = StructuralInventory(
                    inherent=InherentWork(mult_ops=jobs * 16384),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(
                        workers=20,
                        active_lanes=lanes if issuer_shared else 5,
                        oversubscription=20 / lanes,
                        max_claim_share=max_share,
                        claim_imbalance=imbalance,
                    ),
                    signalling=Signalling(
                        policy=policy,
                        bursts=bursts,
                        jobs=jobs,
                        observed_returns=wakes,
                        unproductive_wakes=max(0, wakes - jobs),
                        issuer_on_worker_lane=issuer_shared,
                        cross_cpu_wake_fraction=_cross_cpu_fraction(20, lanes, issuer_shared),
                        voluntary_switches=nvcsw,
                        involuntary_switches=nivcsw,
                    ),
                    commit=SerializedCommit(
                        policy="outside",
                        mutex_acquisitions=jobs + wakes,
                        ordered_commits=jobs,
                        burst_contention_width=1 if policy == "signal" else 20,
                    ),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="rotation",
                        arm=arm,
                        clock_closure_status="observer_perturbed" if arm == "O" else "verified",
                        calibration_eligible=False,
                        throttled=throttled,
                        aa_wall_mad=aa_w,
                        aa_cpu_mad=aa_c,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{case_label}/{arm}",
                        family="queue",
                        block=block,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
    require(len(records) == 576, f"rotation expected 576 arm sums, got {len(records)}")
    return records


def recover_cache_screens() -> tuple[list[ObservationRecord], list[ObservationRecord]]:
    """Recover CP59 cache/vm (864 children) and CP61 cache/stress-vm (864 children)."""
    vm_path = _verify_stable("cache/vm/raw.jsonl")
    vm_meta = json.loads(_verify_stable("cache/vm/manifest.json").read_text())
    vm_rev = json.loads(_verify_stable("cache/vm/review.json").read_text())
    vm_any_throttled = vm_meta["after"] > vm_meta["before"]

    stress_path = _verify_stable("cache/stress-vm/raw.jsonl")
    stress_meta = json.loads(_verify_stable("cache/stress-vm/manifest.json").read_text())
    stress_rev = json.loads(_verify_stable("cache/stress-vm/review.json").read_text())
    stress_throttled = {
        i for i, entry in enumerate(stress_meta["blocks"]) if entry[1] > 0
    }

    vm_records: list[ObservationRecord] = []
    with vm_path.open() as f:
        for line in f:
            key, row = json.loads(line)
            block, backing, power, n, arm = key
            w, _m, c, _u, _minf, _majf, nvcsw, nivcsw, steps, _thp, _sw, _sc = row
            w_diag = vm_rev["cases"][f"{backing}-{power}"]["widths"][str(n)]
            aa_w = w_diag["B_over_A_wall"][1]
            aa_c = w_diag["B_over_A_cpu"][1]
            inv = StructuralInventory(
                inherent=InherentWork(steady_steps=steps),
                first_use=CacheFirstUse(
                    working_set_bytes_per_chain=128 * 1024,
                    backing=backing,
                    distinct_chains=n,
                    chains_per_lane=1.0,
                    colliding_peers=(n - 1) if (backing == "huge" and n > 1) else 0,
                ),
                occupancy=ParallelOccupancy(workers=n, active_lanes=n, barrier_width=n),
                signalling=Signalling(voluntary_switches=nvcsw, involuntary_switches=nivcsw),
                commit=SerializedCommit(),
                observability=Observability(
                    host_id="epyc_vm",
                    study_id="cache_vm",
                    arm=arm,
                    clock_closure_status="verified" if arm == "O" else "unverified_live_pool",
                    calibration_eligible=False,
                    throttled=vm_any_throttled,
                    aa_wall_mad=aa_w,
                    aa_cpu_mad=aa_c,
                ),
            )
            vm_records.append(
                ObservationRecord(
                    key=f"cache/{backing}/{power}/{n}/{arm}",
                    family="cache",
                    block=block,
                    wall_ns=w,
                    cpu_ns=c,
                    inventory=inv,
                )
            )

    stress_records: list[ObservationRecord] = []
    with stress_path.open() as f:
        for line in f:
            key, _elapsed, row = json.loads(line)
            block, order_mode, power, n, arm = key
            w, _m, c, _u, _minf, _majf, nvcsw, nivcsw, steps, _thp, _sw, _sc = row
            w_diag = stress_rev["cases"][f"{order_mode}-{power}"]["widths"][str(n)]
            aa_w = w_diag["B_over_A_wall"][1]
            aa_c = w_diag["B_over_A_cpu"][1]
            inv = StructuralInventory(
                inherent=InherentWork(steady_steps=steps),
                first_use=CacheFirstUse(
                    working_set_bytes_per_chain=128 * 1024,
                    backing="huge",
                    distinct_chains=n,
                    chains_per_lane=1.0,
                    colliding_peers=(n - 1) if n > 1 else 0,
                ),
                occupancy=ParallelOccupancy(workers=n, active_lanes=n, barrier_width=n),
                signalling=Signalling(voluntary_switches=nvcsw, involuntary_switches=nivcsw),
                commit=SerializedCommit(),
                observability=Observability(
                    host_id="epyc_vm",
                    study_id="cache_stress",
                    arm=arm,
                    clock_closure_status="verified" if arm == "O" else "unverified_live_pool",
                    calibration_eligible=False,
                    throttled=block in stress_throttled,
                    aa_wall_mad=aa_w,
                    aa_cpu_mad=aa_c,
                ),
            )
            stress_records.append(
                ObservationRecord(
                    key=f"stress/{order_mode}/{power}/{n}/{arm}",
                    family="cache",
                    block=block,
                    wall_ns=w,
                    cpu_ns=c,
                    inventory=inv,
                )
            )
    require(len(vm_records) == 864 and len(stress_records) == 864, "cache screen counts")
    return vm_records, stress_records


def recover_signal_screens() -> tuple[list[ObservationRecord], list[ObservationRecord]]:
    """Recover CP59 signal/vm.jsonl (384 logical arms) and CP60 signal/length.jsonl (216)."""
    vm_path = _verify_stable("signal/vm.jsonl")
    len_path = _verify_stable("signal/length.jsonl")

    grouped: dict[tuple[int, str, str], list[list[int]]] = defaultdict(list)
    with vm_path.open() as f:
        header = json.loads(f.readline())
        arms_cfg = header["design"]["arms"]
        k_val = header["design"]["k"]
        n_workers = header["design"]["workers"]
        for line in f:
            obj = json.loads(line)
            if isinstance(obj, list):
                block, arm_name, tag, _part, vals = obj
                grouped[(block, arm_name, tag)].append(vals)

    sig_vm: list[ObservationRecord] = []
    for (block, arm_name, tag), parts in sorted(grouped.items()):
        policy = arms_cfg[arm_name][0]
        w = sum(p[0] for p in parts)
        c = sum(p[2] for p in parts)
        nvcsw = sum(p[6] for p in parts)
        nivcsw = sum(p[7] for p in parts)
        jobs = sum(p[8] for p in parts)
        bursts = sum(p[9] for p in parts)
        wakes = sum(p[10] for p in parts)
        # Note: for multi-pool reset arms, per-worker claim sums aggregate independent worker IDs.
        claims = [sum(p[14 + i] for p in parts) for i in range(n_workers)]
        max_share, imbalance = _claim_stats(claims, jobs, n_workers)
        closure = "observer_perturbed" if tag in ("sparse", "dense") else "unverified_live_pool"
        inv = StructuralInventory(
            inherent=InherentWork(mult_ops=jobs * k_val),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(
                workers=n_workers,
                active_lanes=4,
                oversubscription=n_workers / 4,
                max_claim_share=max_share,
                claim_imbalance=imbalance,
            ),
            signalling=Signalling(
                policy=policy,
                bursts=bursts,
                jobs=jobs,
                observed_returns=wakes,
                unproductive_wakes=max(0, wakes - jobs),
                issuer_on_worker_lane=True,
                cross_cpu_wake_fraction=_cross_cpu_fraction(n_workers, 4, True),
                voluntary_switches=nvcsw,
                involuntary_switches=nivcsw,
            ),
            commit=SerializedCommit(
                policy="outside",
                mutex_acquisitions=jobs + wakes,
                ordered_commits=jobs,
                burst_contention_width=1 if policy != "broadcast" else n_workers,
            ),
            observability=Observability(
                host_id="epyc_vm",
                study_id="signal_vm",
                arm=tag,
                clock_closure_status=closure,
                calibration_eligible=False,
                throttled=False,
            ),
        )
        sig_vm.append(
            ObservationRecord(
                key=f"{arm_name}/{tag}",
                family="queue",
                block=block,
                wall_ns=w,
                cpu_ns=c,
                inventory=inv,
            )
        )

    sig_len_raw: list[tuple[int, int, str, list[int]]] = []
    len_throttled: set[int] = set()
    with len_path.open() as f:
        header = json.loads(f.readline())
        k_val = header["design"]["parent"]["k"]
        n_workers = header["design"]["parent"]["workers"]
        for line in f:
            obj = json.loads(line)
            if isinstance(obj, list) and len(obj) == 4:
                block, count, tag, vals = obj
                sig_len_raw.append((block, count, tag, vals))
            elif isinstance(obj, list) and len(obj) == 3:
                block, _dur_ns, throttle_delta = obj
                if throttle_delta > 0:
                    len_throttled.add(block)

    sig_len: list[ObservationRecord] = []
    for block, count, tag, vals in sig_len_raw:
        w, _m, c, _u, _minf, _majf, nvcsw, nivcsw = vals[:8]
        jobs, bursts, wakes = vals[8:11]
        claims = vals[14:]
        max_share, imbalance = _claim_stats(claims, jobs, n_workers)
        inv = StructuralInventory(
            inherent=InherentWork(mult_ops=jobs * k_val),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(
                workers=n_workers,
                active_lanes=4,
                oversubscription=n_workers / 4,
                max_claim_share=max_share,
                claim_imbalance=imbalance,
            ),
            signalling=Signalling(
                policy="signal",
                bursts=bursts,
                jobs=jobs,
                observed_returns=wakes,
                unproductive_wakes=max(0, wakes - jobs),
                issuer_on_worker_lane=True,
                cross_cpu_wake_fraction=_cross_cpu_fraction(n_workers, 4, True),
                voluntary_switches=nvcsw,
                involuntary_switches=nivcsw,
            ),
            commit=SerializedCommit(
                policy="outside",
                mutex_acquisitions=jobs + wakes,
                ordered_commits=jobs,
                burst_contention_width=1,
            ),
            observability=Observability(
                host_id="epyc_vm",
                study_id="signal_length",
                arm=tag,
                clock_closure_status="observer_perturbed" if tag == "o" else "unverified_live_pool",
                calibration_eligible=False,
                throttled=block in len_throttled,
            ),
        )
        sig_len.append(
            ObservationRecord(
                key=f"signal/{count}/{tag}",
                family="queue",
                block=block,
                wall_ns=w,
                cpu_ns=c,
                inventory=inv,
            )
        )
    require(len(sig_vm) == 384 and len(sig_len) == 216, "signal screen counts")
    return sig_vm, sig_len


def recover_cpu_studies() -> tuple[
    list[ObservationRecord], list[ObservationRecord], list[ObservationRecord]
]:
    """Recover CP59 cpu/vm (1,824), CP60 cpu/trains (576), and CP66 cpu/cross (384 arm sums)."""

    def parse_single(relpath: str, study_id: str) -> list[ObservationRecord]:
        path = _verify_stable(relpath)
        raw_rows: list[tuple[int, list, dict]] = []
        throttled_blocks: set[int] = set()
        with gzip.open(path, "rt") as f:
            _header = json.loads(f.readline())
            for line in f:
                obj = json.loads(line)
                if isinstance(obj[1], list):
                    raw_rows.append((obj[0], obj[1], obj[3]))
                else:
                    block, _dur, before, after = obj
                    if before != after:
                        throttled_blocks.add(block)
        out: list[ObservationRecord] = []
        for block, cell, rec in raw_rows:
            boundary, obs, iters, waves, n = cell
            lanes = max(1, n)
            # In both cpu_vm and cpu_trains, raw 4-worker plain/replica loses CPU at exit
            # (coverage < 0.85 or exit/plain > 1.15, including 16x2^21 raw trains at 1.21x).
            is_failed_closure = (
                boundary == "raw"
                and n == 4
                and obs in ("plain", "replica")
                and (iters <= (1 << 17) or study_id == "cpu_trains")
            )
            closure = (
                "failed_short_exit"
                if is_failed_closure
                else (
                    "verified"
                    if (obs in ("exit", "both") or boundary != "raw" or n <= 1)
                    else "unverified_live_pool"
                )
            )
            inv = StructuralInventory(
                inherent=InherentWork(mult_ops=lanes * waves * iters * 4),
                first_use=CacheFirstUse(),
                occupancy=ParallelOccupancy(
                    workers=n,
                    active_lanes=lanes,
                    barrier_width=lanes,
                ),
                signalling=Signalling(
                    voluntary_switches=rec["voluntary"],
                    involuntary_switches=rec["involuntary"],
                ),
                commit=SerializedCommit(),
                observability=Observability(
                    host_id="epyc_vm",
                    study_id=study_id,
                    arm=obs,
                    clock_closure_status=closure,
                    calibration_eligible=False,
                    throttled=block in throttled_blocks,
                ),
            )
            out.append(
                ObservationRecord(
                    key=f"{boundary}/{obs}/{iters}/{waves}/{n}",
                    family="cpu",
                    block=block,
                    wall_ns=rec["wall"],
                    cpu_ns=rec["cpu"],
                    inventory=inv,
                )
            )
        return out

    vm_rec = parse_single("cpu/vm.jsonl.gz", "cpu_vm")
    tr_rec = parse_single("cpu/trains.jsonl.gz", "cpu_trains")

    cross_path = _verify_stable("cpu/cross.jsonl.gz")
    cross_rec: list[ObservationRecord] = []
    with gzip.open(cross_path, "rt") as f:
        _header = json.loads(f.readline())
        for line in f:
            block, case, pattern, _lw, _lc, t0, t1, all_windows = json.loads(line)
            windows = all_windows[:-1]
            order_mode, iters, waves_per_win = case
            throttled = t0 != t1
            by_arm: dict[str, list[dict]] = defaultdict(list)
            for ch, wobj in zip(pattern, windows, strict=True):
                by_arm[ch].append(wobj)
            for arm in ("A", "B", "E", "X"):
                ws = by_arm[arm]
                w_sum = sum(x["wall"] for x in ws)
                c_sum = sum(x["cpu"] for x in ws)
                nvcsw = sum(x["voluntary"] for x in ws)
                nivcsw = sum(x["involuntary"] for x in ws)
                inv = StructuralInventory(
                    inherent=InherentWork(mult_ops=4 * len(ws) * waves_per_win * iters * 4),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(workers=4, active_lanes=4, barrier_width=4),
                    signalling=Signalling(voluntary_switches=nvcsw, involuntary_switches=nivcsw),
                    commit=SerializedCommit(),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="cpu_cross",
                        arm=arm,
                        clock_closure_status="verified",
                        calibration_eligible=False,
                        throttled=throttled,
                    ),
                )
                cross_rec.append(
                    ObservationRecord(
                        key=f"{order_mode}/{iters}/{waves_per_win}/{arm}",
                        family="cpu",
                        block=block,
                        wall_ns=w_sum,
                        cpu_ns=c_sum,
                        inventory=inv,
                    )
                )
    require(
        len(vm_rec) == 1824 and len(tr_rec) == 576 and len(cross_rec) == 384,
        "cpu study counts",
    )
    return vm_rec, tr_rec, cross_rec


def recover_v5_sections() -> list[ObservationRecord]:
    """Recover CP56 W6 post-C0 mutex & ordered-commit trace (2,496 children -> 7,488 calls).

    Keeps full API wall_ns and cpu_ns consistent across reference/off/on modes while
    storing post-C0 span_ns, held_ns, drain_ns, wait_sum_ns, late_visits, and late_commits
    in SerializedCommit (matching v5/section_effect.py clipped post-C0 semantics).
    """
    sec_dir = V5_EVIDENCE / "sections"
    comp = json.loads((sec_dir / "completion.json").read_text())
    for fname, expected in comp.items():
        require(sha256_file(sec_dir / fname) == expected, f"v5/sections/{fname} digest mismatch")

    records: list[ObservationRecord] = []
    with (sec_dir / "samples.jsonl").open() as f:
        for line in f:
            row = json.loads(line)
            block = row["block"]
            name = row["name"]
            layout = row["layout"]
            kib = row["kib"]
            mode = row["mode"]
            throttled = row.get("throttled_us", 0) > 0
            res = row["result"]
            phases = res.get("phases")
            for call_idx, (api_ms, cpu_ms) in enumerate(
                zip(res["api_ms"], res["cpu_ms"], strict=True)
            ):
                api_ns = int(round(api_ms * 1_000_000))
                cpu_ns = int(round(cpu_ms * 1_000_000))
                if mode == "reference" or phases is None:
                    span_ns = held_ns = drain_ns = wait_sum_ns = 0
                    late_visits = late_commits = 0
                    cv_wakes = notify_all = 0
                    spawned_workers = 3
                    tok_bytes = 0
                    closure = "unverified_live_pool"
                else:
                    ph = phases[call_idx]
                    # ph[:15] = finder_us, c0_us, cv_waits, cv_wakes, notify_all_calls,
                    #           chunks_kept, ..., tok_bytes(12), members(13), spawned_workers_max(14)
                    cv_wakes = ph[3]
                    notify_all = ph[4]
                    chunks_kept = ph[5]
                    tok_bytes = ph[12]
                    spawned_workers = ph[14]
                    (
                        span_ns,
                        held_ns,
                        drain_ns,
                        _prog_ns,
                        wait_sum_ns,
                        _visits,
                        late_visits,
                        _commits,
                        late_commits,
                    ) = ph[-9:]
                    if mode == "off":
                        late_commits = max(0, chunks_kept - 1)
                        held_ns = drain_ns = wait_sum_ns = late_visits = 0
                        closure = "unverified_live_pool"
                    else:
                        closure = "observer_perturbed"
                inv = StructuralInventory(
                    inherent=InherentWork(
                        stage_bytes=tok_bytes,
                    ),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(
                        workers=spawned_workers,
                        active_lanes=max(1, min(4, spawned_workers + 1)),
                    ),
                    signalling=Signalling(
                        policy="w6_condvar" if (cv_wakes or notify_all) else "none",
                        bursts=notify_all,
                        observed_returns=cv_wakes,
                    ),
                    commit=SerializedCommit(
                        policy="w6_mutex",
                        mutex_acquisitions=late_visits,
                        ordered_commits=late_commits,
                        serial_commit_bytes=late_commits * HISTORY_BYTES,
                        burst_contention_width=max(1, spawned_workers + 1),
                        span_ns=span_ns,
                        held_ns=held_ns,
                        drain_ns=drain_ns,
                        wait_sum_ns=wait_sum_ns,
                    ),
                    observability=Observability(
                        host_id="epyc_vm",
                        study_id="v5_sections",
                        arm=f"{mode}/{layout}/call{call_idx}",
                        clock_closure_status=closure,
                        calibration_eligible=False,
                        throttled=throttled,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{name}/{layout}/{kib}/{mode}/c{call_idx}",
                        family="w6_sections",
                        block=block,
                        wall_ns=api_ns,
                        cpu_ns=cpu_ns,
                        inventory=inv,
                    )
                )
    require(len(records) == 7488, f"v5_sections expected 7488 calls, got {len(records)}")
    return records


def recover_i9_39_diagnostic() -> list[ObservationRecord]:
    """Recover spent #39 i9 archive strictly as INVALID diagnostic-only records.

    NEVER calibration_eligible. Preserves #39 INVALID permanently.
    """
    blob = subprocess.check_output(
        ["git", "show", f"{AUDIT39_COMMIT}:i9-independent/{AUDIT39_RUN}.tar.gz"],
        cwd=REPO_ROOT,
    )
    require(hashlib.sha256(blob).hexdigest() == AUDIT39_DIGEST, "#39 archive digest mismatch")
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tf:
        raw_lines = [
            json.loads(line)
            for line in tf.extractfile(f"{AUDIT39_RUN}/raw.jsonl").read().decode().splitlines()
        ]
        review = json.loads(tf.extractfile(f"{AUDIT39_RUN}/review.json").read().decode())
    require(len(raw_lines) == 24 * 87, f"#39 raw line count expected {24 * 87}, got {len(raw_lines)}")
    require(
        review["valid"] is False and review["calibration"] == {} and review["paired"] == {},
        "#39 review must remain INVALID with empty maps",
    )

    records: list[ObservationRecord] = []
    for b in range(24):
        for row in raw_lines[b * 87 + 1 : b * 87 + 86]:
            block, key, _lanes_used, _heat, _mhz, vals = row
            require(block == b, "#39 block index")
            mode, k, n, place = key
            active_lanes = max(1, n)
            phys_cores = (n // 2) if place == "packed" else min(active_lanes, 10)
            smt_frac = (
                1.0
                if place == "packed"
                else (max(0.0, 2.0 * (active_lanes - 10) / active_lanes) if active_lanes > 10 else 0.0)
            )

            if mode in ("plain", "exit"):
                w, _u, c, _loops, _prod = vals
                is_failed = mode == "plain" and n == 4 and k == 262144
                inv = StructuralInventory(
                    inherent=InherentWork(mult_ops=active_lanes * k * 4),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=active_lanes,
                        physical_cores=phys_cores,
                        smt_packed_fraction=smt_frac,
                        barrier_width=active_lanes,
                    ),
                    signalling=Signalling(),
                    commit=SerializedCommit(),
                    observability=Observability(
                        host_id="i9_39_invalid",
                        study_id="audit39_diagnostic",
                        arm=mode,
                        clock_closure_status="failed_short_exit" if is_failed else "verified",
                        calibration_eligible=False,
                        throttled=False,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{mode}/{k}/{n}/{place}/clock",
                        family="cpu",
                        block=b,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            elif mode == "chase":
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw, steps = vals
                inv = StructuralInventory(
                    inherent=InherentWork(steady_steps=steps),
                    first_use=CacheFirstUse(
                        working_set_bytes_per_chain=k * 1024,
                        backing="base",
                        distinct_chains=n,
                        chains_per_lane=1.0,
                        colliding_peers=0,
                    ),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=n,
                        physical_cores=phys_cores,
                        smt_packed_fraction=smt_frac,
                        barrier_width=n,
                    ),
                    signalling=Signalling(voluntary_switches=nvcsw, involuntary_switches=nivcsw),
                    commit=SerializedCommit(),
                    observability=Observability(
                        host_id="i9_39_invalid",
                        study_id="audit39_diagnostic",
                        arm="A",
                        clock_closure_status="unverified_live_pool",
                        calibration_eligible=False,
                        throttled=False,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"chase/{k}/{n}/{place}/run",
                        family="cache",
                        block=b,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            elif mode in ("signal", "broadcast", "outside", "inside", "allocate"):
                w, _m, c, _u, _minf, _majf, nvcsw, nivcsw, jobs, starts, wakes, _sum = vals
                has_stage = mode in ("outside", "inside", "allocate")
                stage_bytes = jobs * 2 * HISTORY_BYTES if has_stage else 0
                serial_bytes = stage_bytes if mode in ("inside", "allocate") else 0
                in_lock_alloc = jobs if mode == "allocate" else 0
                concurrent_bw = n if mode == "outside" else (1 if has_stage else 0)
                sig_pol = "signal" if mode == "signal" else "broadcast"
                inv = StructuralInventory(
                    inherent=InherentWork(
                        mult_ops=jobs * k,
                        stage_bytes=stage_bytes,
                        out_of_lock_alloc_ops=0,
                    ),
                    first_use=CacheFirstUse(),
                    occupancy=ParallelOccupancy(
                        workers=n,
                        active_lanes=n,
                        physical_cores=phys_cores,
                        smt_packed_fraction=smt_frac,
                        concurrent_bw_lanes=concurrent_bw,
                    ),
                    signalling=Signalling(
                        policy=sig_pol,
                        bursts=starts,
                        jobs=jobs,
                        observed_returns=wakes,
                        unproductive_wakes=max(0, wakes - jobs),
                        issuer_on_worker_lane=True,
                        cross_cpu_wake_fraction=_cross_cpu_fraction(n, n, True),
                        voluntary_switches=nvcsw,
                        involuntary_switches=nivcsw,
                    ),
                    commit=SerializedCommit(
                        policy=mode if has_stage else "outside",
                        mutex_acquisitions=jobs + wakes,
                        ordered_commits=jobs,
                        serial_commit_bytes=serial_bytes,
                        in_lock_alloc_ops=in_lock_alloc,
                        burst_contention_width=1 if mode == "signal" else n,
                    ),
                    observability=Observability(
                        host_id="i9_39_invalid",
                        study_id="audit39_diagnostic",
                        arm="A",
                        clock_closure_status="unverified_live_pool",
                        calibration_eligible=False,
                        throttled=False,
                    ),
                )
                records.append(
                    ObservationRecord(
                        key=f"{mode}/{k}/{n}/{place}/run",
                        family="mix" if has_stage else "queue",
                        block=b,
                        wall_ns=w,
                        cpu_ns=c,
                        inventory=inv,
                    )
                )
            elif mode in ("base", "huge"):
                striped = bool(k)
                for idx, phase in enumerate(("first", "rewrite", "unmap")):
                    w, _m, c, _u, _minf, _majf, nvcsw, nivcsw = vals[8 * idx : 8 * idx + 8]
                    ph_lanes = 1 if phase == "unmap" else n
                    inv = StructuralInventory(
                        inherent=InherentWork(
                            rewrite_bytes=PAGE_BYTES if phase == "rewrite" else 0,
                            unmap_bytes=PAGE_BYTES if phase == "unmap" else 0,
                        ),
                        first_use=CacheFirstUse(
                            backing=mode,
                            first_touch_bytes=PAGE_BYTES if phase == "first" else 0,
                            striped=striped,
                        ),
                        occupancy=ParallelOccupancy(
                            workers=0 if phase == "unmap" else n,
                            active_lanes=ph_lanes,
                            physical_cores=1 if phase == "unmap" else phys_cores,
                            smt_packed_fraction=0.0 if phase == "unmap" else smt_frac,
                            concurrent_bw_lanes=0 if phase == "unmap" else ph_lanes,
                            barrier_width=0 if phase == "unmap" else ph_lanes,
                        ),
                        signalling=Signalling(
                            voluntary_switches=nvcsw,
                            involuntary_switches=nivcsw,
                        ),
                        commit=SerializedCommit(),
                        observability=Observability(
                            host_id="i9_39_invalid",
                            study_id="audit39_diagnostic",
                            arm="A",
                            clock_closure_status="unverified_live_pool",
                            calibration_eligible=False,
                            throttled=False,
                        ),
                    )
                    records.append(
                        ObservationRecord(
                            key=f"{mode}/{k}/{n}/{place}/{phase}",
                            family="pages",
                            block=b,
                            wall_ns=w,
                            cpu_ns=c,
                            inventory=inv,
                        )
                    )
    require(len(records) == 2712, f"#39 expected 2712 phase rows, got {len(records)}")
    return records


def recover_all() -> dict[str, list[ObservationRecord]]:
    """Recover and hash-verify all 12 preserved datasets."""
    cache_vm, cache_stress = recover_cache_screens()
    sig_vm, sig_len = recover_signal_screens()
    cpu_vm, cpu_trains, cpu_cross = recover_cpu_studies()
    return {
        "panel_vm": recover_panel_vm(),
        "return_path": recover_return_path(),
        "rotation": recover_rotation(),
        "cache_vm": cache_vm,
        "cache_stress": cache_stress,
        "signal_vm": sig_vm,
        "signal_length": sig_len,
        "cpu_vm": cpu_vm,
        "cpu_trains": cpu_trains,
        "cpu_cross": cpu_cross,
        "v5_sections": recover_v5_sections(),
        "i9_39_diagnostic": recover_i9_39_diagnostic(),
    }


def recovery_summary(datasets: dict[str, list[ObservationRecord]] | None = None) -> dict:
    ds = recover_all() if datasets is None else datasets
    summary = {}
    for name, recs in ds.items():
        families = sorted({r.family for r in recs})
        hosts = sorted({r.inventory.observability.host_id for r in recs})
        elig = sum(1 for r in recs if r.inventory.observability.calibration_eligible)
        throttled = sum(1 for r in recs if r.inventory.observability.throttled)
        aa_pop = sum(1 for r in recs if r.inventory.observability.aa_wall_mad is not None)
        summary[name] = {
            "records": len(recs),
            "unique_keys": len({r.key for r in recs}),
            "families": families,
            "hosts": hosts,
            "calibration_eligible": elig,
            "throttled_records": throttled,
            "aa_mad_populated": aa_pop,
        }
    return {
        "status": "HOLD",
        "audit39_status": "INVALID",
        "total_records": sum(v["records"] for v in summary.values()),
        "datasets": summary,
    }


if __name__ == "__main__":
    print(json.dumps(recovery_summary(), indent=2, sort_keys=True))
