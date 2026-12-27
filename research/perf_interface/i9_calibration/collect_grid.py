"""Collect the frozen grids or exercise the same naming, wall conversion and scoring offline."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from collections import Counter
from pathlib import Path

if __package__:
    from .grid import CORPORA, FROZEN, GATES, LAYOUTS, Run, fingerprint, plan
    from .score_i9_cal import REQUIRED_PMU_EVENTS, parse_perf_stat_detailed, score_bundle, validate_pmu_events
else:
    from grid import CORPORA, FROZEN, GATES, LAYOUTS, Run, fingerprint, plan
    from score_i9_cal import REQUIRED_PMU_EVENTS, parse_perf_stat_detailed, score_bundle, validate_pmu_events

# Two fixed counters and four programmable events. No seventh competing counter or -r CSV variance column.
EVENTS = ("duration_time,cycles,instructions,branches,branch-misses,"
          "cpu/event=0x2e,umask=0x4f,name=LONGEST_LAT_CACHE.REFERENCE/,"
          "cpu/event=0x2e,umask=0x41,name=LONGEST_LAT_CACHE.MISS/")


def dump(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True, allow_nan=False) + "\n")


def child_wall(run: Run, stdout: str, kind: str) -> dict:
    """Never synthesize a missing fresh release, or subtract one process wall from another."""
    record = json.loads(stdout)
    identity = run.identity()
    for key in ("decoder", "backing", "threads", "chunk_bytes", "raw_bytes"):
        if identity[key] != record[key]:
            raise ValueError(f"child identity mismatch {key}")
    if record["raw_sha256"] != CORPORA[run.corpus]["raw_sha256"]:
        raise ValueError(f"wrong output for {run}")
    call, drop = record["call_ns"], record["drop_ns"]
    if type(call) is not int or call <= 0 or type(drop) is not int or drop < 0:
        raise ValueError("missing or invalid child wall")
    if run.backing == "stream" and drop:
        raise ValueError("stream includes scratch release")
    return dict(identity, source="fixture" if kind == "synthetic" else "child_ns",
                raw_sha256=record["raw_sha256"], call_wall_s=call / 1e9,
                drop_wall_s=drop / 1e9, drop_inc_wall_s=(call + drop) / 1e9)


def fixture(run: Run):
    """Deliberately oblivious to forecast values and verdicts. These are not observations."""
    raw = CORPORA[run.corpus]["raw_bytes"]
    token = hashlib.sha256(f"{run.decoder}/{run.backing}/{run.chunk_bytes}".encode()).digest()[0]
    call = raw * (60 + token) // (100 * min(run.threads, 10)) + 1000
    if run.layout == "jcc32":
        call += call // 100
    drop = 0 if run.backing == "stream" else raw // (24 if run.backing == "calloc_4k" else 400)
    record = dict(run.identity(), raw_sha256=CORPORA[run.corpus]["raw_sha256"], call_ns=call, drop_ns=drop)
    cycles = call * 5 * run.threads
    counts = (cycles, raw * 13, raw * 2, raw // 25, raw // 12, raw // 60)
    lines = [f"{call * 3},ns,duration_time,0,100.00"]
    lines += [f"{count},,{ev},{call},98.50" for ev, count in zip(REQUIRED_PMU_EVENTS, counts, strict=True)]
    return (json.dumps(record) + "\n", "\n".join(lines) + "\n")


def roundtrip_fixture(frozen):
    """Identity test for the v4 boundary joins. Has no statistical meaning."""
    cells = {row["cell"]: row for row in frozen["cells"]}
    runs = plan(frozen)

    def observe(run):
        stdout, perf = fixture(run)
        wall = json.loads(stdout)
        times = {
            b.rsplit("_", 1)[-1]: round(wall["raw_bytes"] / cells[key]["gbs_central"])
            for key, b in runs[run]
        }
        call = times.get("call", times.get("streaming"))
        wall.update(call_ns=call, drop_ns=times.get("drop", call) - call)
        return json.dumps(wall) + "\n", perf
    return observe


def measure(run, corpora_dir, bin_dir):
    argv = run.argv(bin_dir / f"child_{run.layout}", corpora_dir)
    with tempfile.TemporaryDirectory() as td:
        path = Path(td)
        ctl, ack, perf = (path / name for name in ("ctl", "ack", "pmu.csv"))
        os.mkfifo(ctl)
        os.mkfifo(ack)
        cmd = ["perf", "stat", "-x,", "--no-big-num", "--delay=-1",
               f"--control=fifo:{ctl},{ack}", "-e", EVENTS, "-o", str(perf), "--", *argv]
        # Enable counters only around one measured call. Exclude startup, warm-up, hashing and release.
        proc = subprocess.run(cmd, check=True, stdout=subprocess.PIPE, text=True, timeout=180,
                              env=dict(os.environ, LC_ALL="C", CFAR_CONTROL=td))
        return proc.stdout, perf.read_text()


def collect(out, forecast, observe, kind):
    """The only writer of perf/wall/child filenames, used by both modes."""
    frozen = json.loads(forecast.read_text())
    runs = plan(frozen)
    for run, cells in runs.items():
        stdout, perf = observe(run)
        wall = child_wall(run, stdout, kind)
        errors = validate_pmu_events(parse_perf_stat_detailed(perf))
        if errors:
            raise ValueError(f"{run} invalid counters {errors}")
        for key, b in cells:
            name = f"{key}_{run.layout}"
            (out / f"stdout_{name}.txt").write_text(stdout)
            (out / f"perf_{name}.csv").write_text(perf)
            dump(out / f"wall_{name}.json", dict(wall, cell=key, boundary=b))
    dump(out / "grid.json", {"kind": kind, "forecast_sha256": fingerprint(frozen),
                              "layouts": list(LAYOUTS), "processes": len(runs)})
    return len(runs)


def pair_identities(forecast):
    # A valid subgrid could contain every cell but omit, reverse or reclassify contrasts.
    fields = ("id", "cell_a", "cell_b", "group", "corpus", "boundary")
    return Counter(tuple(p.get(field) for field in fields) for p in forecast.get("contrasts", []))


def dry_run(out, version, v5=None):
    forecast = v5 if version == "v5" else FROZEN[version]
    if version == "v5":
        original = json.loads(FROZEN["v4"].read_text())
        candidate = json.loads(forecast.read_text()) if forecast else None
        if not candidate or plan(candidate) != plan(original):
            raise ValueError("v5 grid differs from CP11")
        if pair_identities(candidate) != pair_identities(original):
            raise ValueError("v5 contrasts differ from CP11")
    gates = GATES if version == "v4" else None
    out.mkdir()
    (out / "probe_idle.tsv").write_text(
        "ghz\t5.00\nchase\tkib=2048\tmin_ns=10\tmed_ns=11\n"
        "chase\tkib=65536\tmin_ns=72\tmed_ns=80\ncoherence_pingpong\troundtrip_half_ns=37\n"
        "alloc_drop\tmib=64\tthreads=4\ttouch_ns_b=0.10\tdrop_ns_b=0.06\ttotal_ns_b=0.16\n"
    )
    for k in (1, 2, 4, 6, 8, 10):
        (out / f"probe_l3_k{k}.tsv").write_text(f"chase\tkib=2048\tmin_ns=10\tmed_ns={10+k}\n")
    processes = collect(out, forecast, fixture, "synthetic")
    score = score_bundle(out, forecast, gates)
    if score["status"] != "SCORED":
        raise ValueError(score)
    dump(out / "score.json", score)
    frozen = json.loads(forecast.read_text())
    summary = {"kind": "synthetic", "forecast_sha256": fingerprint(frozen),
               "processes": processes, "layouts": {}, "status": score["status"],
               "alignment_pairs": len(score["alignment_checks"])}
    for layout, prefix in zip(LAYOUTS, ("", "jcc32_"), strict=True):
        cells = score[prefix + "band_checks"]
        g = score[prefix + "gates"]
        counts = Counter(d["outcome"] for d in g["contrast_details"])
        if (len(cells) != len(frozen["cells"]) or counts["UNMEASURED"] or
                len(g["contrast_details"]) != len(frozen.get("contrasts", [])) or
                any(c["in_band"] is None for c in cells.values())):
            raise ValueError(f"incomplete dry run {layout}")
        summary["layouts"][layout] = {
            "cells": len(cells), "boundaries": dict(Counter(c["boundary"] for c in cells.values())),
            "contrasts": len(g["contrast_details"]), "abstentions": counts["ABSTAIN"],
            "directions_exercised": counts["HIT"] + counts["MISS"], "unmeasured": counts["UNMEASURED"],
            "gate_status": {k: v["status"] for k, v in g.items() if k.startswith("G")},
        }
    if version in ("v4", "v5"):
        positive = out / "roundtrip"
        positive.mkdir()
        (positive / "probe_idle.tsv").write_bytes((out / "probe_idle.tsv").read_bytes())
        collect(positive, forecast, roundtrip_fixture(frozen), "synthetic")
        scored = score_bundle(positive, forecast, gates)
        if scored["status"] != "SCORED":
            raise ValueError(scored)
        for layout, prefix in zip(LAYOUTS, ("", "jcc32_"), strict=True):
            g = scored[prefix + "gates"]
            rows = scored[prefix + "band_checks"]
            if (any(not c["in_band"] or abs(c["wall_error_pct"]) > 0.001 for c in rows.values())
                    or any(v["status"] != "PASS" for k, v in g.items() if k.startswith("G"))):
                raise ValueError(f"failed central round trip {layout}")
            summary["layouts"][layout]["central_roundtrip"] = {
                "all_four_gates": "PASS", "in_band": len(rows),
                "direction_hits": g["G2_directional_rank"]["n_correct"]}
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--v5", type=Path, help="additional v5 forecast for offline replay only")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--corpora", type=Path)
    parser.add_argument("--bin-dir", type=Path)
    args = parser.parse_args()
    if args.dry_run:
        with tempfile.TemporaryDirectory() as td:
            root = args.out or Path(td)
            root.mkdir(parents=True, exist_ok=True)
            result = {v: dry_run(root / v, v) for v in FROZEN}
            if args.v5:
                result["v5"] = dry_run(root / "v5", "v5", args.v5)
            print(json.dumps(result, indent=2, sort_keys=True))
        return
    if args.v5:
        parser.error("--v5 is for --dry-run only")
    if not all((args.out, args.corpora, args.bin_dir)):
        parser.error("need --out, --corpora and --bin-dir, or --dry-run")
    for entry in CORPORA.values():
        path = args.corpora / entry["filename"]
        if hashlib.sha256(path.read_bytes()).hexdigest() != entry["gz_sha256"]:
            raise ValueError(f"wrong corpus {path}")
    for layout in LAYOUTS:
        path = args.bin_dir / f"child_{layout}"
        if not os.access(path, os.X_OK):
            raise ValueError(f"missing executable {path}")
    # The v2 pages include the original t=6/7 pair, W5 dispatcher and explicit ablation.
    for version, dest in (("v2", args.out / "legacy_v2"), ("v4", args.out)):
        if version == "v2":
            dest.mkdir()
            for probe in args.out.glob("probe_*.tsv"):
                (dest / probe.name).write_bytes(probe.read_bytes())
        collect(dest, FROZEN[version], lambda r: measure(r, args.corpora, args.bin_dir), "measured")
        report = score_bundle(dest, FROZEN[version], GATES if version == "v4" else None)
        dump(dest / "score.json", report)
        if report["status"] != "SCORED":
            raise ValueError(report.get("reason"))


if __name__ == "__main__":
    main()
