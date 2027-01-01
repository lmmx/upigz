#!/usr/bin/env python3
"""Export upigz's performance model for the site (perf-model-readout/v1).

    python3 docs/scripts/performance_model.py [--ref REF]   write the page's data
    python3 docs/scripts/performance_model.py --due         say what a release still has to measure

It reads research/resource_model/readout.toml and the evidence that file names, and writes:

- docs/site/assets/performance-model.json, read by docs/site/assets/javascripts/perf-model.js. The
  schema is shared with mibz2 (docs/site/assets/data/performance-model-schema.json, its file);
- docs/generated/performance-model.md, the same figures as tables, included by the page.

Nothing here is measured or estimated. Each figure is copied from a frozen forecast or a receipt, or is
arithmetic on them. The i9 receipts are replayed from their raw rows. The same commit and evidence
give the same bytes. An absent observation is null, never zero, and a missing or altered receipt
stops the build.
"""

import argparse
import ast
import hashlib
import importlib.util
import io
import json
import re
import statistics
import subprocess
import sys
import tarfile
import tomllib
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "bench"), str(ROOT / "docs/scripts")]
import release_scaling  # noqa: E402
from scaling import protocol as scaling  # noqa: E402

REGISTRY = "research/resource_model/readout.toml"
MODEL = "research/resource_model/evidence/"
STAGES = "research/timing_model/published/"
STAGE_ACCOUNT, STAGE_SCORE, STAGE_CAUSES, STAGE_ADDED = (
    STAGES + f"{n}-0.1.6-i9.json" for n in ("account", "score", "causes", "exposure")
)
OUT = ROOT / "docs/site/assets/performance-model.json"
TABLES = ROOT / "docs/generated/performance-model.md"
REPO = "https://github.com/lmmx/upigz"
CONTRACTS = {
    "fresh": ("Fresh whole-output API", "Decoder::decode returns a new vector."),
    "streaming": ("Bounded streaming API", "Decoder::decode_to writes to a sink as it goes."),
    "cli": ("CLI end-to-end", "The upigz command, from launch to exit."),
}
TRACKS = {"fresh": "fresh", "streaming": "stream", "cli": "cli"}  # (the receipts' names)

need = scaling.need


def git(*args, check=True):
    """A git command's output, or None if it fails and check is off."""
    p = subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True)
    if p.returncode:
        need(not check, f"git {' '.join(args)}: {p.stderr.decode().strip()}")
        return None
    return p.stdout


def text(*args, check=True):
    """A git command's output as stripped text."""
    out = git(*args, check=check)
    return None if out is None else out.decode().strip()


def load(path):
    """A JSON file of the repository."""
    return json.loads((ROOT / path).read_text())


def when(iso):
    """A git date in UTC, to the second."""
    return datetime.fromisoformat(iso).astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def bundle_time(path):
    """The start of an i9 run, from its bundle's name."""
    stamp = re.search(r"(\d{8}T\d{6})Z", path)[1]
    return datetime.strptime(stamp, "%Y%m%dT%H%M%S").strftime("%Y-%m-%dT%H:%M:%SZ")


# ------------------------------------------------------------------ i9 receipts


def read_evidence(commit, path):
    return git("show", f"{commit}:{path}")


def release_curves():
    """Each release's verified scaling run, replayed from its raw rows."""
    out = {}
    for r in scaling.SERIES["releases"]:
        if r["receipt"]:
            tracks = release_scaling.replay(r["version"], r["receipt"], read_evidence)
            out[r["version"]] = {
                "source": r["source"],
                "date": r["date"],
                "measured": bundle_time(r["receipt"]["bundle"]),
                "bundle": f"{REPO}/blob/{r['receipt']['commit']}/{r['receipt']['bundle']}",
                "tracks": {
                    c: [{"threads": p["threads"], "gbps": p["gbps"]} for p in tracks[t]["points"]]
                    for c, t in TRACKS.items()
                },
            }
    return out


def replay_paired(entry, blob, sidecar):
    """A paired qualification's report, checked and recomputed by its own frozen protocol."""
    sha = hashlib.sha256(blob).hexdigest()
    name = Path(entry["bundle"]).name
    need(sha == entry["sha256"], "wrong evidence digest")
    need(sidecar == f"{sha}  {name}\n".encode(), "bad sidecar")
    spec = importlib.util.spec_from_file_location("paired_protocol", ROOT / entry["protocol"])
    protocol = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(protocol)
    root = name.removesuffix(".tar.gz") + "/"
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
        files = {m.name.removeprefix(root): tar.extractfile(m).read() for m in tar if m.isfile()}
    for line in files["SHA256SUMS"].decode().splitlines():
        digest, item = line.split("  ")
        need(hashlib.sha256(files[item]).hexdigest() == digest, f"bad inner digest: {item}")
    identity = json.loads(files["identity.json"])
    need(identity["dry"] is False and identity["head"] == entry["head"], "wrong head")
    protocol.check_machine(identity["machine"])

    def rows(item):
        return [json.loads(line) for line in files[item].splitlines()]

    protocol.check_health(rows("health.jsonl"))
    report = json.loads(files["report.json"])
    need(protocol.score(rows("samples.jsonl")) == report, "summary does not replay")
    need(report["valid"] is True, "an invalid run has no figures")
    # (a run with more than two arms says which two the page shows)
    if hasattr(protocol, "site_report"):
        return protocol.site_report(report, rows("samples.jsonl"))
    return report


def paired_cells(entry):
    """The paired run's cells, by contract, with what the machine recorded for each."""
    path, commit = entry["bundle"], entry["commit"]
    report = replay_paired(
        entry, read_evidence(commit, path), read_evidence(commit, path + ".sha256")
    )
    out = {c: [] for c in CONTRACTS}
    for key, cells in report["cells"].items():
        corpus, _, track = key.partition(":")
        contract = {t: c for c, t in TRACKS.items()}.get(track)
        if contract is None:  # (cli-jcc: a diagnostic build, not a shipped one)
            continue
        for c in cells:
            out[contract].append(
                {
                    "corpus": corpus,
                    "threads": c["threads"],
                    "time_ratio": c["ratio"],
                    "cpu_ratio": c["cpu_ratio"],
                    "rss_ratio": c["rss_ratio"],
                    "minflt_ratio": c["minflt_ratio"],
                    "cpus": [c["base_cpus"], c["cand_cpus"]],
                    "gbps": [c["base_gbps"], c["cand_gbps"]],
                    "rss_mib": [c["base_rss_med_mib"], c["cand_rss_med_mib"]],
                    "minflt": [c["base_minflt_med"], c["cand_minflt_med"]],
                }
            )
    return {
        "candidate": entry["candidate"],
        "baseline": entry["baseline"],
        "verdict": report["verdict"],
        "finding": entry["finding"],
        "measured": bundle_time(path),
        "bundle": f"{REPO}/blob/{commit}/{path}",
        "result": f"{REPO}/blob/master/{entry['result']}",
        "contracts": out,
    }


# ------------------------------------------------------------------ forecasts and their scores


def fresh_curve(study, ctx):
    """GB/s at each thread count of the release run."""
    release = ctx["curves"].get(study["release"])
    need(release, f"no verified release run for {study['release']}")
    measured = {p["threads"]: p["gbps"] for p in release["tracks"]["fresh"]}
    curve = load(study["forecast"])["i9_10900k_wd256_forecast"]["curve"]
    cells = [
        {
            "workload": "wd-256",
            "threads": r["threads"],
            "split": None,
            "predicted": r[study["strategy"] + "_gbs"],
            "measured": measured[r["threads"]][0],
            "ci95": measured[r["threads"]][1:],
        }
        for r in curve
    ]
    return "gbps", cells, release["measured"], release["bundle"]


def fresh_paired(study, ctx):
    """The same curve as a time ratio to the model's own 0.1.2, against the paired run."""
    curve = load(study["forecast"])["i9_10900k_wd256_forecast"]["curve"]
    rows = {r["threads"]: r for r in curve}
    paired = ctx["paired_by_cand"]["0.1.3"]
    cells = []
    for c in paired["contracts"]["fresh"]:
        if c["corpus"] == "wd-256":
            r = rows[c["threads"]]
            cells.append(
                {
                    "workload": "wd-256",
                    "threads": c["threads"],
                    "split": None,
                    "predicted": r[study["strategy"] + "_ms"] / r["F0_v012_baseline_ms"],
                    "measured": c["time_ratio"][0],
                    "ci95": c["time_ratio"][1:],
                }
            )
    return "ratio", cells, paired["measured"], paired["bundle"]


def vm_fresh(study, _ctx):
    """scripts/price_fresh.py score's comparison."""
    frozen = load(study["forecast"])["workloads"]
    cells = [
        {
            "workload": r["workload"],
            "threads": r["threads"],
            "split": "train" if r["split"] == "train" else "heldout",
            "predicted": frozen[r["workload"]]["threads"][str(r["threads"])][study["strategy"]][
                "call_ratio"
            ],
            "measured": r["call_ratio"],
            "ci95": [r["call_lo"], r["call_hi"]],
        }
        for r in load(study["observed"])
        if r["contract"] == "fresh"
    ]
    return "ratio", cells, None, None


def vm_candidates(study, _ctx):
    """scripts/score_forecasts.py's comparison, one contract at a time."""
    frozen = load(study["forecast"])["workloads"]
    keys = {
        ("stream", 1): "C2_s_t1_ratio",
        ("fresh", 1): "C2_f_t1_ratio",
        ("stream", 4): "C1_s_t4_ratio",
        ("fresh", 4): "C1_f_t4_ratio",
    }
    cells = [
        {
            "workload": r["workload"],
            "threads": r["threads"],
            "split": frozen[r["workload"]]["split"],
            "predicted": frozen[r["workload"]]["calibrated_vm_forecasts"][
                keys[(r["contract"], r["threads"])]
            ],
            "measured": r["wall_ratio"],
            "ci95": [r["wall_lo"], r["wall_hi"]],
        }
        for r in load(study["observed"])
        if r["contract"] == TRACKS[study["contract"]]
    ]
    return "ratio", cells, None, None


def direct(unit, predicted, observed):
    """0.1.2's write forecast. The receipt scored it, and the forecast is read from its own file."""

    def adapter(study, _ctx):
        frozen = load(study["forecast"])
        chosen = {
            f["workload"]: f
            for f in frozen["forecasts"]
            if f["policy"] == frozen["selected_primary_candidate"]
        }
        cells = [
            {
                "workload": r["workload"],
                "threads": 1,
                "split": None,
                "predicted": chosen[r["workload"]][predicted],
                "measured": r[observed],
                "ci95": None,
            }
            for r in load(study["observed"])["forecast_score"]
        ]
        return unit, cells, None, None

    return adapter


def generic(study, _ctx):
    """The format for new studies (readout.toml's header)."""
    forecast = load(study["forecast"])
    need(forecast["schema"] == "upigz-forecast-cells/v1", f"{study['id']}: wrong forecast schema")
    seen = {}
    measured_at = None
    receipt_url = None
    if study["state"] == "measured":
        observed = load(study["observed"])
        need(observed["schema"] == "upigz-observed-cells/v1", f"{study['id']}: wrong schema")
        seen = {(c["workload"], c["threads"]): c for c in observed["cells"]}
        extra = seen.keys() - {(c["workload"], c["threads"]) for c in forecast["cells"]}
        need(not extra, f"{study['id']}: measured but never forecast: {sorted(extra)}")
        if observed.get("bundle"):
            measured_at = bundle_time(observed["bundle"])
            receipt_url = observed["bundle"]
    cells = []
    for c in forecast["cells"]:
        o = seen.get((c["workload"], c["threads"]), {})
        cells.append(
            {
                "workload": c["workload"],
                "threads": c["threads"],
                "split": c.get("split"),
                "predicted": c["predicted"],
                "measured": o.get("measured"),
                "ci95": o.get("ci95"),
            }
        )
    return forecast["quantity"], cells, measured_at, receipt_url


def stage_times(study, _ctx):
    """One contract's absolute times by the stage model (research/timing_model/), as its own score has them."""
    done = load(study["observed"])
    digest = hashlib.sha256((ROOT / study["forecast"]).read_bytes()).hexdigest()
    need(done["forecast_sha256"] == digest, f"{study['id']}: the score is of another forecast")
    if study.get("frozen_in_run"):
        need(
            done["forecast_commit"] == f"in-run sha256:{digest}",
            f"{study['id']}: timed against another forecast",
        )
    else:
        need(
            done["forecast_commit"] == study["frozen_at"],
            f"{study['id']}: timed against another commit",
        )
    cells = [
        {
            "workload": c["file"],
            "threads": c["workers"],
            "split": "heldout",
            "predicted": c["stages"][0] / 1e6,
            "measured": c["ns"] / 1e6,
            "ci95": [v / 1e6 for v in c["sure"]],
        }
        for c in done["cells"]
        if c["contract"] == study["track"]
    ]
    return "wall_ms", cells, None, None


ADAPTERS = {
    "i9_fresh_curve": fresh_curve,
    "i9_fresh_paired": fresh_paired,
    "vm_fresh": vm_fresh,
    "vm_candidates": vm_candidates,
    "direct_writes": direct("count", "cand_writes", "obs_writes"),
    "direct_null": direct("ms", "pred_d_null_wall_ms", "obs_d_null_ms"),
    "direct_pipe": direct("ms", "pred_d_pipe_wall_ms", "obs_d_pipe_ms"),
    "cells": generic,
    "stage_times": stage_times,
}
KINDS = {
    "ratio": ("ratio_change", "time ratio"),
    "rss_ratio": ("ratio_change", "peak RSS ratio"),
    "gbps": ("absolute_time", "GB/s"),
    "ms": ("absolute_time", "ms"),
    "wall_ms": ("absolute_time", "ms of wall time"),
    "count": ("count_check", "calls"),
}


def score(quantity, cells):
    """Errors over the measured cells. Relative errors only where zero isn't a normal value."""
    done = [c for c in cells if c["measured"] is not None]
    out = {"n_cells": len(cells), "n_measured": len(done)}
    if not done:
        return out
    for c in done:
        c["error"] = c["predicted"] - c["measured"]
        if quantity != "ms":
            c["error_pct"] = 100 * c["error"] / c["measured"]
    out["mae"] = statistics.mean(abs(c["error"]) for c in done)
    if quantity != "ms":
        apes = [abs(c["error_pct"]) for c in done]
        out["mean_ape_pct"] = statistics.mean(apes)
        out["median_ape_pct"] = statistics.median(apes)
    held = [abs(c["error_pct"]) for c in done if c["split"] == "heldout" and quantity != "ms"]
    if held:
        out["n_heldout"] = len(held)
        out["heldout_median_ape_pct"] = statistics.median(held)
    if quantity == "count":
        out["exact"] = sum(c["error"] == 0 for c in done)
    if quantity in ("ratio", "rss_ratio"):
        # The right side of 1. A measured interval that includes 1 has no side to get wrong.
        decided = [c for c in done if c["ci95"] and not c["ci95"][0] <= 1 <= c["ci95"][1]]
        out["direction_decided"] = len(decided)
        out["direction_right"] = sum(
            (c["predicted"] - 1) * (c["measured"] - 1) > 0 for c in decided
        )
    inside = [c for c in done if c["ci95"]]
    if inside:
        out["inside_ci95"] = sum(c["ci95"][0] <= c["predicted"] <= c["ci95"][1] for c in inside)
    return out


def frozen_since(path, commit):
    """When a forecast was committed, if git shows it there and unchanged since. Else None."""
    then = text("rev-parse", "-q", "--verify", f"{commit}:{path}", check=False)
    if then is None:
        return None
    need(then == text("hash-object", path), f"{path} differs from its frozen copy at {commit[:8]}")
    return when(text("log", "-1", "--format=%cI", commit))


def first_seen(path, ref):
    """When a receipt was first committed: no earlier than its measurement."""
    dates = text("log", "--diff-filter=A", "--format=%cI", ref, "--", path)
    need(dates, f"{path} is not committed")
    return when(dates.splitlines()[-1])


def frozen_in_run(study):
    """A forecast that the run itself wrote, before it timed what the forecast is scored on.

    The run's log has its digest ahead of the held-out files. The bundle's digest is pinned.
    """
    run = study["frozen_in_run"]
    blob = read_evidence(run["commit"], run["bundle"])
    need(hashlib.sha256(blob).hexdigest() == run["sha256"], f"{study['id']}: wrong bundle")
    root = Path(run["bundle"]).name.removesuffix(".tar.gz") + "/"
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
        log = tar.extractfile(root + "console.log").read().decode()
        head = tar.extractfile(root + "commits.txt").read().decode().split()
        need(head == ["head", study["frozen_at"]], f"{study['id']}: the run was of another commit")
        made, timed = (
            tar.getmember(root + n).mtime for n in ("forecast.json", "time-heldout.json")
        )
        for path, name in ((study["forecast"], "forecast.json"), (study["observed"], "score.json")):
            need(
                tar.extractfile(root + name).read() == (ROOT / path).read_bytes(),
                f"{path} isn't the run's own {name}",
            )
    digest = hashlib.sha256((ROOT / study["forecast"]).read_bytes()).hexdigest()
    line = f"FORECAST FROZEN in-run sha256:{digest}\n"
    need(line in log and "\nround 0\n" in log.split(line)[1], f"{study['id']}: no forecast first")
    need(made < timed, f"{study['id']}: the forecast is newer than its data")
    stamp = [datetime.fromtimestamp(t, timezone.utc).isoformat() for t in (made, timed)]
    return when(stamp[0]), when(stamp[1]), f"{REPO}/blob/{run['commit']}/{run['bundle']}"


def evaluate(study, ctx, ref):
    """One study: its cells, its score, and whether git shows the forecast came first."""
    out = {
        "id": study["id"],
        "title": study["title"],
        "scope_id": study["id"],
        "contract": study["contract"],
        "machine": study["machine"],
        "state": study["state"],
        "note": study["note"],
        "finding": study.get("finding"),
        "release": study.get("release"),
        "source": study.get("forecast", REGISTRY),
    }
    if study["state"] == "planned":
        need("forecast" not in study and "observed" not in study, f"{study['id']}: not planned")
        return out | {
            "metric_kind": "ratio_change",
            "unit": "undecided",
            "validation_class": "none",
            "cells": [],
            "summary": {"n_cells": 0, "n_measured": 0},
        }
    quantity, cells, measured, receipt = ADAPTERS[study["adapter"]](study, ctx)
    if study.get("frozen_in_run"):
        frozen, measured, receipt = frozen_in_run(study)
    else:
        frozen = frozen_since(study["forecast"], study["frozen_at"])
    if study["state"] == "measured":
        measured = measured or first_seen(study["observed"], ref)
        receipt = receipt or f"{REPO}/blob/master/{study['observed']}"
    prospective = frozen is not None and (measured is None or frozen < measured)
    kind, unit = KINDS[quantity]
    return out | {
        "metric_kind": kind,
        "unit": unit,
        "validation_class": "frozen_prediction" if prospective else "retrospective_replay",
        "frozen_at": study["frozen_at"],
        "frozen": frozen,
        "measured": measured,
        "receipt": receipt,
        "summary": score(quantity, cells),
        "cells": cells,
    }


def fitted_curve(frozen, curves):
    """The model's 0.1.2, beside the 0.1.2 curve that set its prices. A fit, not a forecast."""
    measured = {p["threads"]: p["gbps"] for p in curves["0.1.2"]["tracks"]["fresh"]}
    cells = [
        {
            "workload": "wd-256",
            "threads": r["threads"],
            "split": None,
            "predicted": r["F0_v012_baseline_gbs"],
            "measured": measured[r["threads"]][0],
            "ci95": measured[r["threads"]][1:],
        }
        for r in frozen["i9_10900k_wd256_forecast"]["curve"]
    ]
    return {
        "id": "i9-fresh-0.1.2-fit",
        "title": "Fresh output on the i9, 0.1.2",
        "scope_id": "i9-fresh-0.1.2-fit",
        "contract": "fresh",
        "machine": "i9-10900K",
        "state": "measured",
        "note": "The curve that set the i9 prices, so agreement here is no test.",
        "source": MODEL + "fresh_forecasts_frozen.json",
        "metric_kind": "absolute_time",
        "unit": "GB/s",
        "validation_class": "calibration_fit",
        "frozen_at": None,
        "frozen": None,
        "measured": curves["0.1.2"]["measured"],
        "receipt": curves["0.1.2"]["bundle"],
        "summary": score("gbps", cells),
        "cells": cells,
    }


# ------------------------------------------------------------------ counted work

WORK = [
    ("ring", "Pass 1 history", ["marker_ring_rw"]),
    ("symbols", "Symbols between passes", ["token_stream_rw", "carry_handoff_rw"]),
    ("replay", "Pass 2 and CRC", ["p2_replay_rw"]),
    ("buffers", "Zero-filling", ["chunk_out_zero_fill_bytes", "userspace_zero_fill_bytes"]),
    ("copy", "Copying into the vector", ["serial_writer_memcpy_rw"]),
    ("join", "Joining and regrowing", []),
    ("input", "Reading the input", ["compressed_bytes", "finder_scan_bytes"]),
]
SCHEDULE = {
    "parallelism": "byte_w_eff",
    "workers_busy": "byte_worker_busy",
    "writer_busy": "byte_writer_busy",
    "handoff_wait_bytes": "byte_stall_handoff",
}


def counted_work():
    """Bytes moved by each contract in the executable model, 0.1.2's design and 0.1.3's.

    Streaming and the command run 0.1.2's many-thread route without the vector: the model's 0.1.2
    row less its copy, and for the command plus one more read of the file (its page cache copy).
    """
    rows = {
        (r["workload"], r["threads"], r["strategy"]): r
        for r in load(MODEL + "fresh_model_0_1_2.json")
    }
    out = []
    for (workload, threads, strategy), base in rows.items():
        if strategy != "F0_v012_baseline" or threads == 1:
            continue
        new = rows[workload, threads, "F1_direct_carve"]

        def parts(r):
            p = {k: sum(r[f] for f in fields) for k, _, fields in WORK}
            p["join"] = r["total_fresh_physical_bytes"] - sum(p.values())
            need(min(p.values()) >= 0, f"negative work: {workload} {threads}")
            return p

        old, direct_ = parts(base), parts(new)
        stream = old | {"copy": 0, "join": 0}
        variants = {
            "fresh-0.1.2": old,
            "fresh-0.1.3": direct_,
            "streaming": stream,
            "cli": stream | {"input": stream["input"] + base["compressed_bytes"]},
        }
        out.append(
            {
                "workload": workload,
                "split": "train" if base["split"] == "train" else "heldout",
                "threads": threads,
                "decoded_bytes": base["decoded_bytes"],
                "floor_bytes": base["useful_min_traffic"],
                "variants": variants,
                "schedule": {
                    name: {k: max(0.0, r[f]) for k, f in SCHEDULE.items()}
                    | {
                        "peak_live_bytes": r["fresh_peak_live_bytes"],
                        "faults_4k": r["useful_fresh_faults_4k"] + r["chunk_out_faults_4k"],
                    }
                    for name, r in (("0.1.2", base), ("0.1.3", new))
                },
            }
        )
    return out


def receipts(kind, contracts):
    """0.1.2 beside 0.1.3's design, from two receipts of the same tool, matched cell by cell."""
    files = [MODEL + f"{kind}_fresh_{v}.json" for v in ("v012", "cand_f3")]
    old, new = (
        {(r["workload"], r["threads"], r.get("contract", "fresh")): r for r in load(f)}
        for f in files
    )
    out = []
    for key in old:
        need(key in new, f"{kind}: unmatched {key}")
        workload, threads, track = key
        keep = [k for k, v in old[key].items() if isinstance(v, (int, float)) and k != "threads"]
        out.append(
            {
                "workload": workload,
                "threads": threads,
                "contract": contracts[track],
                "counters": {k: [old[key][k], new[key][k]] for k in keep},
            }
        )
    # (the versions these files counted, which the newest paired run's are not)
    return {"baseline": "0.1.2", "candidate": "0.1.3", "sources": files, "cells": out}


# ------------------------------------------------------------------ prices

# (unit, value from GB/s by contract and threads). GB/s inverted is ms per decoded MB.
ANCHORS = {
    "stream_1t": ("ms/MB", [("streaming", 1, 1)]),
    "stream_10t_core": ("ms/MB", [("streaming", 10, 10)]),
    "fresh_extra_1t": ("ms/MB", [("fresh", 1, 1), ("streaming", 1, -1)]),
    "fresh_extra_10t": ("ms/MB", [("fresh", 10, 1), ("streaming", 10, -1)]),
    "cli_extra_1t": ("ms/MB", [("cli", 1, 1), ("streaming", 1, -1)]),
    "cli_extra_10t": ("ms/MB", [("cli", 10, 1), ("streaming", 10, -1)]),
}


def anchor(name, tracks):
    """An anchor price and its approximate 95% half-width, from one release run."""
    value = var = 0.0
    for contract, threads, factor in ANCHORS[name][1]:
        g, lo, hi = next(p["gbps"] for p in tracks[contract] if p["threads"] == threads)
        value += factor / g
        var += (factor * (1 / lo - 1 / hi) / 2) ** 2
    return [value, var**0.5]


def script_table(path, name):
    """A table written as a literal in the pricing script."""
    found = [
        ast.literal_eval(node.value)
        for node in ast.walk(ast.parse((ROOT / path).read_text()))
        if isinstance(node, ast.Assign) and getattr(node.targets[0], "id", None) == name
    ]
    need(len(found) == 1, f"{name}: not one table in {path}")
    return {str(k): v for k, v in found[0].items()}


def live(valid_at, ref, paths):
    """Whether a price's code is still the code it was measured on."""
    if not paths:
        return "applies", []
    changed = text("diff", "--name-only", valid_at, ref, "--", *paths, check=False)
    if changed is None:
        return "UNKNOWN", []
    return ("INVALIDATED" if changed else "applies"), changed.split()


def price_entries(registry, curves, ref):
    """Every registered price, its value from its own source, and whether it still applies."""
    latest = list(curves)[-1]
    out = []
    for group in registry["price_set"]:
        table = None
        if not group.get("anchors"):
            table = load(group["source"])
            for key in group["pointer"]:
                table = table[key]
        for p in group["price"]:
            source = p.get("source", group["source"])
            if group.get("anchors"):
                value, half = anchor(p["id"], curves[latest]["tracks"])
                unit, on, at = ANCHORS[p["id"]][0], latest, curves[latest]["source"]
            else:
                half, unit, on, at = None, p["unit"], group["measured_on"], group["measured_at"]
                value = script_table(source, p["id"]) if "source" in p else table[p["id"]]
            valid = p.get("valid_at", at)
            need(
                not (p["kind"] == "assumed" and p.get("status") == "current"),
                "assumed: never current",
            )
            status = p.get("status", "provisional" if p["kind"] == "assumed" else "current")
            state, changed = live(valid, ref, p.get("paths", []))
            effective = {"INVALIDATED": "invalidated", "UNKNOWN": "unknown"}.get(state, status)
            if status == "stale":  # (known wrong or gone: the code check adds nothing)
                effective = "stale"
            out.append(
                {
                    "price": f"{group['id']}/{p['id']}",
                    "label": p["label"],
                    "set": group["id"],
                    "kind": p["kind"],
                    "contracts": p["contracts"],
                    "value": value,
                    "half_width": half,
                    "unit": unit,
                    "measured_on": on,
                    "registered_status": status,
                    "live_state": state,
                    "effective_status": effective,
                    "measured_at": at,
                    "valid_at": valid,
                    "changed": changed,
                    "source": source,
                    "note": p.get("note"),
                    "revalidated_by": p.get("revalidated_by"),
                    "replaced_by": p.get("replaced_by"),
                }
            )
    labels = {p["price"]: p["label"] for p in out}
    for p in out:
        if p["replaced_by"]:
            need(p["replaced_by"] in labels, f"{p['price']}: replaced by no registered price")
            p["replaced_by_label"] = labels[p["replaced_by"]]
    return out


def stages():
    """The stage account and the forecast's score, without the columns the page doesn't draw."""
    account, done = load(STAGE_ACCOUNT), load(STAGE_SCORE)
    causes, added = load(STAGE_CAUSES), load(STAGE_ADDED)
    need(added["holds"], "no savings from a schedule that failed its test")
    keep = (
        "file",
        "contract",
        "workers",
        "threads",
        "wall_ns",
        "wall",
        "idle",
        "occupancy",
        "waits_ns",
        "halved",
    )
    counted = []
    for key, by_stage in causes["bound"].items():
        name, contract, workers = key.split("/")
        if not workers.isdigit():  # (a run with its threads placed: only its times are shown)
            continue
        for stage, b in by_stage.items():
            rates = causes["rates"][key][stage]
            counted.append(
                {
                    "file": name,
                    "contract": {"stream": "streaming"}.get(contract, contract),
                    "workers": int(workers),
                    "stage": stage,
                    "instructions": rates["instructions"],
                    "used": b["retiring"],
                    "wrong_guesses": b["bad_speculation"],
                    "stopped": rates["stalls_total"],
                    "past_l2": b["memory"],
                }
            )
    return {
        "crate": account["crate"],
        "machine": "i9-10900K",
        "tracing_cost": account["tracing_cost"],
        "source": STAGE_ACCOUNT,
        "cells": [
            {k: c[k] for k in keep}
            | {"contract": {"stream": "streaming"}.get(c["contract"], c["contract"])}
            for c in account["cells"]
        ],
        "overlaps": account["overlaps"],
        "added_work": {
            "source": STAGE_ADDED,
            "error": added["median_error"]["600000"],
            "by_workers": {
                str(w): 100
                * statistics.median(
                    abs(c["600000"]["said_ns"] / c["600000"]["seen_ns"] - 1)
                    for c in added["cells"]
                    if c["workers"] == w
                )
                for w in sorted({c["workers"] for c in added["cells"]})
            },
        },
        "counters": {
            "source": STAGE_CAUSES,
            "cells": counted,
            "sharing": causes["sharing"],
        },
        "score": {
            "source": STAGE_SCORE,
            "verdict": done["verdict"],
            "models": {
                m: {
                    k: v[k]
                    for k in (
                        "all",
                        "within_cpus",
                        "over_cpus",
                        "by_workers",
                        "by_file",
                        "direction",
                    )
                }
                for m, v in done["models"].items()
            },
        },
    }


def due(registry, curves, prices):
    """What the newest release still needs. Prices whose code hasn't moved need nothing."""
    published = [r["version"] for r in scaling.SERIES["releases"]]
    latest, measured = published[-1], list(curves)[-1]
    done = {f["release"]: f for f in registry["followup"]}
    moved = {"invalidated", "unknown"}
    return {
        "release": latest,
        "receipt": latest in curves,
        "recorded": done.get(latest),
        "status": "done" if latest in done and latest in curves else "due",
        "measured_release": measured,
        "anchors_moved": [
            p["price"]
            for p in prices
            if p["set"] == "i9-anchors" and p["effective_status"] in moved
        ],
        "refit_before_next_forecast": [
            p["price"]
            for p in prices
            if p["set"] != "i9-anchors" and p["effective_status"] in moved
        ],
        "reused": [
            p["price"] for p in prices if p["effective_status"] in ("current", "provisional")
        ],
    }


# ------------------------------------------------------------------ the readout


def inputs(registry):
    """The files that decide the figures, whatever commit is being documented."""
    paths = {
        REGISTRY,
        "bench/scaling/series.json",
        "research/resource_model/scripts/price_fresh.py",
    }
    paths |= {
        p.as_posix()
        for p in map(
            Path,
            (
                MODEL + n
                for n in (
                    "fresh_model_0_1_2.json",
                    "storage_effects.json",
                    "cachegrind_fresh_v012.json",
                    "cachegrind_fresh_cand_f3.json",
                    "strace_fresh_v012.json",
                    "strace_fresh_cand_f3.json",
                )
            ),
        )
    }
    paths |= {STAGE_ACCOUNT, STAGE_SCORE, STAGE_CAUSES, STAGE_ADDED}
    for s in registry["study"]:
        paths |= {s[k] for k in ("forecast", "observed") if k in s}
    paths |= {g["source"] for g in registry["price_set"]}
    return sorted(paths)


def tidy(value):
    """Floats to seven significant figures, so that no build differs in the last bit."""
    if isinstance(value, float):
        return float(f"{value:.7g}")
    if isinstance(value, dict):
        return {k: tidy(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [tidy(v) for v in value]
    return value


def build(ref="HEAD", registry=None):
    """The whole readout."""
    registry = registry or tomllib.loads((ROOT / REGISTRY).read_text())
    commit = text("rev-parse", f"{ref}^{{commit}}")
    curves = release_curves()
    paired_list = [paired_cells(e) for e in registry["paired"]]
    paired = paired_list[-1]
    paired_by_cand = {p["candidate"]: p for p in paired_list}
    frozen = load(MODEL + "fresh_forecasts_frozen.json")
    ctx = {"curves": curves, "paired": paired, "paired_by_cand": paired_by_cand}
    studies = [evaluate(s, ctx, commit) for s in registry["study"]]
    planned = [s for s in studies if s["state"] == "planned"]
    evaluations = [s for s in studies if s["state"] != "planned"] + [fitted_curve(frozen, curves)]
    prices = price_entries(registry, curves, commit)
    counts = {}
    for p in prices:
        counts[p["effective_status"]] = counts.get(p["effective_status"], 0) + 1
    witnesses = load(MODEL + "storage_effects.json")
    need(witnesses and all(w["passed"] is True for w in witnesses), "a storage witness failed")
    need(
        {w["name"] for w in witnesses} == set(registry["witness"]),
        "the storage witnesses differ from the registry's",
    )
    witnesses = [w | {"claim": registry["witness"][w["name"]]} for w in witnesses]

    missing = []
    for c, (label, _) in CONTRACTS.items():
        if not any(
            e["contract"] == c
            and e["machine"] == "i9-10900K"
            and e["validation_class"] == "frozen_prediction"
            for e in evaluations
        ):
            missing.append(
                {
                    "id": f"i9-{c}-forecast",
                    "contract": c,
                    "missing_item": f"An i9 forecast for the {label}",
                    "status": "missing",
                    "reason": "Measured on the i9, but no forecast was frozen first.",
                    "source": REGISTRY,
                }
            )
    for m in registry["missing"]:
        missing.append({k: v for k, v in m.items() if k != "item"} | {"missing_item": m["item"]})
    for m in missing:
        m["scope"] = "All contracts" if m["contract"] == "all" else CONTRACTS[m["contract"]][0]

    scopes = {
        s["id"]: {
            "id": s["id"],
            "label": s["title"],
            "machine": s["machine"],
            "corpus": ", ".join(dict.fromkeys(c["workload"] for c in s["cells"])) or "undecided",
            "route": CONTRACTS[s["contract"]][0],
            "threads": ", ".join(str(t) for t in sorted({c["threads"] for c in s["cells"]}))
            or None,
            "timing_boundary": CONTRACTS[s["contract"]][1],
        }
        for s in evaluations + planned
    }
    version = tomllib.loads(text("show", f"{commit}:Cargo.toml"))["package"]["version"]
    digest = hashlib.sha256()
    for path in inputs(registry):
        digest.update(path.encode() + b"\0" + (ROOT / path).read_bytes() + b"\0")
    export = "python3 docs/scripts/performance_model.py"
    return tidy(
        {
            "schema": "perf-model-readout/v1",
            "project": {
                "name": "upigz",
                "repo": REPO,
                "subject": "A parallel gzip/DEFLATE decoder",
                "current_version": version,
                "current_ref": ref,
                "current_commit": commit,
                "inputs_digest": digest.hexdigest(),
            },
            "scopes": scopes,
            "model_revisions": [
                {
                    "id": s["id"],
                    "name": s["title"],
                    "date": (s["frozen"] or s["measured"])[:10],
                    "family": "executable resource model",
                    "commit": s["frozen_at"],
                    "validation_class": s["validation_class"],
                    "scope_id": s["id"],
                    "summary": s["note"],
                    "source_files": [s["source"]],
                }
                for s in evaluations
            ],
            "evaluations": evaluations,
            "resource_counts": {
                "unit": "bytes",
                "source": MODEL + "fresh_model_0_1_2.json",
                "parts": [{"id": k, "label": label} for k, label, _ in WORK],
                "workloads": counted_work(),
            },
            "projections": {
                "i9_fresh_designs": {
                    "scope_id": "i9-fresh-0.1.3",
                    "unit": "GB/s",
                    "source": MODEL + "fresh_forecasts_frozen.json",
                    "curve": [
                        {"threads": r["threads"]}
                        | {k[:2]: v for k, v in r.items() if re.fullmatch(r"F[1-5]_\w+_gbs", k)}
                        for r in frozen["i9_10900k_wd256_forecast"]["curve"]
                    ],
                }
            },
            "machine_observations": {"release_curves": curves, "paired": paired},
            "provenance": {
                "target_ref": ref,
                "target_version": version,
                "target_commit": commit,
                "summary_counts": counts,
                "price_entries": prices,
                "missing_coverage": missing,
                "historical_snapshots": [
                    {
                        "id": v,
                        "date": c["date"],
                        "commit": c["source"],
                        "anchors": {a: anchor(a, c["tracks"]) for a in ANCHORS},
                    }
                    for v, c in curves.items()
                ],
            },
            "source_lineage": [
                {"section": section, "field": field, "source_path": path, "command": export}
                for section, field, path in (
                    ("evaluations", "cells", REGISTRY),
                    ("resource_counts", "workloads", MODEL + "fresh_model_0_1_2.json"),
                    ("machine_observations", "release_curves", "bench/scaling/series.json"),
                    ("machine_observations", "paired", registry["paired"][-1]["result"]),
                    ("provenance", "price_entries", REGISTRY),
                    ("extensions", "storage_witnesses", MODEL + "storage_effects.json"),
                    ("extensions", "stages", STAGE_ACCOUNT),
                )
            ],
            "extensions": {
                "contracts": {k: {"label": a, "boundary": b} for k, (a, b) in CONTRACTS.items()},
                "planned_studies": planned,
                "workload_labels": registry["workload"],
                "price_sets": [
                    {k: g[k] for k in ("id", "title", "machine", "corpus")}
                    for g in registry["price_set"]
                ],
                "storage_witnesses": witnesses,
                "cachegrind_counters": receipts(
                    "cachegrind", {"fresh": "fresh", "stream": "streaming"}
                ),
                "system_calls": receipts("strace", {"fresh": "fresh"}),
                "stages": stages(),
                "release_followup": due(registry, curves, prices),
                # (the paired run that the fresh forecast is scored on, not the newest)
                "fresh_forecast_run": {
                    k: paired_by_cand["0.1.3"][k] for k in ("candidate", "verdict", "result")
                },
            },
        }
    )


# ------------------------------------------------------------------ the page's tables

CLASSES = {
    "frozen_prediction": "Forecast",
    "retrospective_replay": "Retrospective",
    "calibration_fit": "Fitted",
}


def figure(value, unit=""):
    """A number for a table: enough digits to compare, and no more."""
    if value is None:
        return "not measured"
    if isinstance(value, dict):
        return ", ".join(f"{k}: {v:g}" for k, v in value.items())
    return f"{value:,.0f}{unit}" if abs(value) >= 1000 else f"{value:.4g}{unit}"


def error_text(s):
    """A study's error in its own unit."""
    m = s["summary"]
    if not m["n_measured"]:
        return "not measured"
    if "exact" in m:
        return f"{m['exact']} of {m['n_measured']} exact"
    if s["unit"] == "ms":
        return f"{m['mae']:.0f} ms mean"
    return f"{m['median_ape_pct']:.1f}% median, {m['mean_ape_pct']:.1f}% mean"


def table(head, rows):
    """A Markdown table."""

    def line(cells):
        return "| " + " | ".join(str(c).replace("|", "\\|") for c in cells) + " |"

    return "\n".join([line(head), "|" + "---|" * len(head), *map(line, rows)]) + "\n"


def tables(data):
    """The page's figures as Markdown, for readers without JavaScript and for llms.txt."""
    labels = {k: v["label"] for k, v in data["extensions"]["contracts"].items()}
    studies = data["evaluations"] + data["extensions"]["planned_studies"]
    out = ["### Forecasts\n"]
    out.append(
        table(
            ["Study", "Contract", "Machine", "Kind", "Cells", "Error"],
            [
                [
                    s["title"],
                    labels[s["contract"]],
                    s["machine"],
                    CLASSES.get(s["validation_class"], "Planned"),
                    f"{s['summary']['n_measured']} of {s['summary']['n_cells']}"
                    if s["cells"]
                    else "none yet",
                    error_text(s) if s["cells"] else "no forecast yet",
                ]
                for s in studies
            ],
        )
    )
    for id_ in ("i9-fresh-0.1.3", "i9-fresh-paired-0.1.3"):
        s = next(e for e in data["evaluations"] if e["id"] == id_)
        out.append(f"\n### {s['title']}\n")
        out.append(
            table(
                ["Threads", f"Forecast, {s['unit']}", "Measured [95% interval]", "Error"],
                [
                    [
                        c["threads"],
                        f"{c['predicted']:.3f}",
                        f"{c['measured']:.3f} [{c['ci95'][0]:.3f}, {c['ci95'][1]:.3f}]",
                        f"{c['error_pct']:+.1f}%",
                    ]
                    for c in s["cells"]
                ],
            )
        )
    paired = data["machine_observations"]["paired"]
    for contract, cells in paired["contracts"].items():
        out.append(
            f"\n### {labels[contract]}: {paired['candidate']} against {paired['baseline']} on the i9\n"
        )
        out.append(
            table(
                [
                    "File",
                    "Threads",
                    "Time ratio [95% interval]",
                    "CPU time ratio",
                    "CPUs busy",
                    "Peak memory, MiB",
                    "Page faults",
                ],
                [
                    [
                        c["corpus"],
                        c["threads"],
                        "{:.3f} [{:.3f}, {:.3f}]".format(*c["time_ratio"]),
                        f"{c['cpu_ratio'][0]:.3f}",
                        "{:.1f} to {:.1f}".format(*c["cpus"]),
                        "{:.0f} to {:.0f}".format(*c["rss_mib"]),
                        "{:,.0f} to {:,.0f}".format(*c["minflt"])
                        if None not in c["minflt"]
                        else "not recorded",
                    ]
                    for c in cells
                ],
            )
        )
    st = data["extensions"]["stages"]
    out.append(
        f"\n### Where {st['crate']}'s time goes on the i9, mean of {len({c['file'] for c in st['cells']})} files\n"
    )
    shown = {
        "Search": ("search",),
        "Huffman and tables": ("huffman", "tables"),
        "One pass": ("one_pass",),
        "Replay": ("replay",),
        "Checksum": ("checksum",),
        "Buffers and writing": ("placement", "write"),
        "Start, end, hand-over": ("startup", "teardown", "handover"),
    }

    def columns(workers):
        """One worker builds its tables inside the one pass."""
        if workers > 1:
            return shown.values()
        return [
            {"Huffman and tables": (), "One pass": ("one_pass", "tables")}.get(k, ids)
            for k, ids in shown.items()
        ]

    rows = []
    for c in labels:
        for t in sorted({k["workers"] for k in st["cells"]}):
            own = [k for k in st["cells"] if (k["contract"], k["workers"]) == (c, t)]
            part = [
                statistics.mean(sum(k["wall"].get(i, 0) for i in ids) for k in own)
                for ids in columns(t)
            ]
            part.append(statistics.mean(k["idle"] for k in own))
            busy = statistics.mean(k["occupancy"] for k in own)
            rows.append([labels[c], t, *(f"{v:.1%}" for v in part), f"{busy:.0%}"])
    out.append(table(["Contract", "Workers", *shown, "No thread at work", "Threads at work"], rows))
    out.append("\n### Stage model against bytes alone, 120 held-out results\n")
    out.append(
        table(
            ["Model", "Median error", "Mean error", "Bias", "Inside the 90% range"],
            [
                [
                    {"stages": "Stages", "rate": "One rate", "fixed+rate": "Fixed cost and a rate"}[
                        m
                    ],
                    *(f"{v['all'][k]:.1f}%" for k in ("median_ape", "mean_ape")),
                    f"{v['all']['bias']:+.1f}%",
                    f"{v['all']['held']:.0%}",
                ]
                for m, v in st["score"]["models"].items()
            ],
        )
    )
    out.append("\n### Prices\n")
    sets = {g["id"]: g for g in data["extensions"]["price_sets"]}
    out.append(
        table(
            ["Price", "Set", "Contract", "Value", "Kind", "Measured on", "Status"],
            [
                [
                    p["label"],
                    sets[p["set"]]["title"],
                    ", ".join(p["contracts"]),
                    f"{figure(p['value'])} {p['unit']}",
                    p["kind"],
                    p["measured_on"],
                    p["effective_status"],
                ]
                for p in data["provenance"]["price_entries"]
            ],
        )
    )
    out.append("\n### Not measured\n")
    out.append(
        table(
            ["What", "Contract", "Why"],
            [
                [m["missing_item"], m["scope"], m["reason"]]
                for m in data["provenance"]["missing_coverage"]
            ],
        )
    )
    return "\n".join(out)


def report_due(data):
    """The release follow-up, for docs/RELEASING.md §6."""
    f = data["extensions"]["release_followup"]
    print(f"Follow-up for {f['release']}: {f['status']}")
    if not f["receipt"]:
        print(
            "- run its release scaling (docs/RELEASING.md §5): the receipt reprices the i9 anchors"
        )
    elif not f["recorded"]:
        print(f"- add its [[followup]] to {REGISTRY}, once each price below is settled")
    moved = f["anchors_moved"]
    print(
        f"- i9 anchors, from {f['measured_release']}: "
        + (
            f"{len(moved)} moved since: {', '.join(moved)}"
            if moved
            else "all current, no run needed"
        )
    )
    stale = f["refit_before_next_forecast"]
    print(f"- refit before the next forecast that uses them: {len(stale)}")
    for p in stale:
        print(f"    {p}")
    print(f"- reused as they are: {len(f['reused'])}")


def main():
    """Write the readout and its tables, or say what is due."""
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--ref", default="HEAD", help="the source whose prices are checked")
    ap.add_argument("--due", action="store_true", help="print the release follow-up, write nothing")
    a = ap.parse_args()
    data = build(a.ref)
    if a.due:
        report_due(data)
        return
    OUT.write_text(json.dumps(data, separators=(",", ":"), allow_nan=False) + "\n")
    TABLES.parent.mkdir(parents=True, exist_ok=True)
    TABLES.write_text(tables(data))
    print(
        f"{OUT.relative_to(ROOT)}: {len(data['evaluations'])} studies, "
        f"{len(data['provenance']['price_entries'])} prices {data['provenance']['summary_counts']}",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
