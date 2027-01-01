"""Consume a separately verified B1 readout. No instrumentation dependency or refitting."""
import json
import math
import sys

from inputs import HERE, ROOT
from measure import WORKERS
from score import load, need

BOUNDARY = {"fresh": "decode to Vec return", "streaming": "decode_to to return before flush",
            "cli": "parent launch through exit"}
FLAGS = "-C target-cpu=x86-64-v3"


def pin():
    series = json.loads((ROOT / "bench/scaling/series.json").read_text())
    release = next(r for r in series.pop("releases") if r["version"] == "0.1.5")
    return series | {k: release[k] for k in ("version", "source", "crate_sha256")}


def valid(point):
    return (len(point) == 3 and all(math.isfinite(v) for v in point)
            and 0 < point[1] <= point[0] <= point[2])


def inspect(data):
    expected = pin()
    need(data.get("schema") == "perf-model-readout/v1", "missing timed readout")
    ext, project = data["extensions"], data["project"]
    identity = ext["identity"]
    need(identity["schema"] == "upigz-stage/v1" and identity["dry"] is False
         and identity["pin"] == expected and identity["build"]["flags"] == FLAGS
         and project["current_commit"] == expected["source"] and ext["diagnostic_only"] is True,
         "wrong probe scope")
    need(ext["aa_ok"] is True and ext["calibration_tracks"] is not None, "bad A/A controls")
    tracks = ext["calibration_tracks"]
    paired = ext["paired"]
    obs = data["machine_observations"]["stage_measurements"]
    reference = json.loads((HERE / "audit.json").read_text())["wd256"]
    f = load()
    stock, probes = {}, {}
    for c, boundary in BOUNDARY.items():
        by_t = {row["threads"]: row["gbps"] for row in tracks[c]}
        need(sorted(by_t) == expected["threads"] and len(by_t) == len(tracks[c]), "missing workers")
        for t, point in by_t.items():
            base = f"{c}/{t}/all/"
            aa = paired[base + "duplicate"]
            ratio = aa["vs_stock"]["ratio"]
            need(aa["aa_ok"] is True and valid(ratio) and ratio[1] >= .95 and ratio[2] <= 1.05,
                 "bad control")
            for profile in ("stock", "clock"):
                k = base + profile
                s = data["scopes"][k]
                need(s["machine"] == expected["cpu"] and s["corpus"] == "wd-256"
                     and s["route"] == c and s["workers"] == t and s["placement"] == "all"
                     and s["trace_identity"] == profile and s["build"] == FLAGS
                     and s["decoder_commit"] == expected["source"] and s["timing_boundary"] == boundary
                     and s["measurement_identity"] == project["inputs_digest"], "scope mismatch")
            need(valid(point) and obs[base + "stock"]["gbps"] == point, "bad calibration track")
            if t not in WORKERS:
                continue
            k = f"wd-256/v3/{c.removesuffix('ing')}/{t}"
            y = f["i9_scenario_ms"][k][0]
            u = expected["decoded_bytes"] / 1e6
            prior = next(r["gbps"][0] for r in reference[c] if r["threads"] == t)
            stock[k] = dict(scenario_ms=y, published_ms=u/prior,
                            stock_ms=[u/point[i] for i in (0, 2, 1)],
                            diagnostic_error_pct=100*(y*point[0]/u-1))
            clock = base + "clock"
            change = paired[clock]["vs_stock"]["ratio"]
            need(valid(change), "invalid perturbation")
            probes[k] = dict(clock_over_stock=change, within_band=change[1] >= .95 and change[2] <= 1.05,
                             exclusive=obs[clock]["mean_per_call"],
                             wall_partition_ns=obs[clock]["wall_partition_ns"])
    return dict(diagnostic_only=True, measurement=project["inputs_digest"], stock=stock, probes=probes,
                missing=data["provenance"]["missing_coverage"],
                exposure={k: x["vs_sham"] for k, x in paired.items() if "vs_sham" in x},
                placement={k: x["vs_spread"] for k, x in paired.items() if "vs_spread" in x})


if __name__ == "__main__":
    print(json.dumps(inspect(json.load(sys.stdin)), indent=2, allow_nan=False))
