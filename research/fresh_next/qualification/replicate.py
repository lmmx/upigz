"""Audit a clean rebuild against the retained N38 parity and fixed-cut results."""

import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from bindings import dry
from grid import HERE, load, require
from readback import parse

DATA = HERE.parent / "data"
REF = DATA / "chosen"
RERUN = DATA / "rebuild"
HEAD = "425735463678fe6dfbd0bf342fc41b3b71e78b04"
MATCH = (
    "key",
    "compressed",
    "arm",
    "cb",
    "mode",
    "exact",
    "bytes",
    "chunks",
    "literals",
    "cmd_bytes",
    "peak_token",
    "slot_capacity",
)
RAW = ("Ir", "Dr", "Dw", "Bc", "Bcm", "D1mr", "D1mw", "DLmr", "DLmw")


def hashes(d):
    """Read a list of whole binary pins."""
    return {
        Path(path).name: sha
        for sha, path in (x.split() for x in (d / "binaries.sha256").read_text().splitlines())
    }


def rows(d):
    """Select only untimed exact calls."""
    exact = {}
    for raw in (d / "raw.jsonl").read_bytes().splitlines():
        r = parse(raw)
        if r["rep"] == -1:
            key = r["corpus"], r["arm"]
            require(r["parity"] is True and key not in exact, "parity")
            exact[key] = r
    require(len(exact) == 60, "screen shape")
    return exact


def compare(d):
    """Retain all routing changes and count deltas without consulting elapsed time."""
    p = load()
    log = (d / "build.log").read_text().splitlines()
    require(
        log[0] == HEAD and log[1:3] == (REF / "build.log").read_text().splitlines()[-2:], "trees"
    )
    a, b = hashes(REF), hashes(d)
    require(set(a) == set(b) == {"fresh_next", "cuts", "qual"}, "binary names")
    meta = [parse((x / "meta.json").read_bytes()) for x in (REF, d / "parity")]
    require(
        meta[0]["binary"] == a["fresh_next"] and meta[1]["binary"] == b["fresh_next"], "native pin"
    )
    require(
        meta[1]["reps"] == 0
        and all(meta[0][k] == meta[1][k] for k in ("grid", "rust", "host", "kernel")),
        "preflight conditions",
    )
    old, new = rows(REF), rows(d / "parity")
    require(old.keys() == new.keys(), "parity roster")
    changes = []
    for k in sorted(old):
        x, y = old[k], new[k]
        require(x["n"] == y["n"] == p["corpora"][k[0]]["raw_bytes"], "output size")
        diff = {
            key: [x[key], y[key]]
            for key in ("members", "path", "eff", "spills", "chunks", "front", "fp")
            if x[key] != y[key]
        }
        if diff:
            changes.append(dict(corpus=k[0], arm=k[1], changed=diff))
    dry_a = dry(p, DATA / "dry-v5")
    dry_b = dry(p, d / "dry")
    require(dry_b[0]["builds"]["D"] == b["qual"], "D pin")
    require(
        (d / "dry/inputs.json").read_bytes() == (DATA / "dry-v5/inputs.json").read_bytes(),
        "preflight pins",
    )
    dry_changes = []
    for x, y in zip(dry_a[1], dry_b[1], strict=True):
        diff = {
            key: [x.get(key), y.get(key)]
            for key in ("path", "members", "eff_cb", "chunks_kept", "fp_recoveries", "spills")
            if x.get(key) != y.get(key)
        }
        if diff:
            dry_changes.append(
                dict(panel=x["panel"], arm=x["arm"], decoder=x["decoder"], changed=diff)
            )
    pairs = []
    deltas = []
    require(len(list((d / "cuts").glob("*.json"))) == 16, "rebuild coverage")
    for file in ("wd-64", "wd-256"):
        for t, cb in ((10, 192), (20, 160)):
            for mode in ("build", "full"):
                points = {}
                for arm in ("next", "po"):
                    name = f"{file}-{arm}-{cb}-{mode}.json"
                    x, y = [parse((root / "cuts" / name).read_bytes()) for root in (REF, d)]
                    require(
                        x["exact"] is True
                        and y["exact"] is True
                        and all(x[k] == y[k] for k in MATCH),
                        "fixed geometry",
                    )
                    require(x["binary"] == a["cuts"] and y["binary"] == b["cuts"], "profile pins")
                    deltas.append(dict(profile=name, change={k: y[k] - x[k] for k in RAW}))
                    points[arm] = x, y
                changes_pct = {
                    k: [
                        100 * (n[k] / ctrl[k] - 1)
                        for n, ctrl in zip(points["next"], points["po"], strict=True)
                    ]
                    for k in RAW
                }
                pairs.append(
                    dict(file=file, threads=t, cb=cb, mode=mode, percent_vs_po=changes_pct)
                )
    out = dict(
        rebuilt_checkout=HEAD,
        binaries=[a, b],
        parity=len(old),
        route_deltas=changes,
        layouts=[x[0] for x in (dry_a, dry_b)],
        preflight=len(dry_b[1]),
        dry_route_deltas=dry_changes,
        order=["selected", "clean rebuild"],
        profiles=pairs,
        count_deltas=deltas,
        max_absolute_count_drift={k: max(abs(x["change"][k]) for x in deltas) for k in RAW},
        max_percentage_point_drift={
            k: max(abs(x["percent_vs_po"][k][1] - x["percent_vs_po"][k][0]) for x in pairs)
            for k in RAW
        },
    )
    print(json.dumps(out, indent=2, allow_nan=False))


if __name__ == "__main__":
    compare(Path(sys.argv[1]) if len(sys.argv) > 1 else RERUN)
