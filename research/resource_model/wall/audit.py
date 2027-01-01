"""Replay physical receipts and export the price and work lineage at the published tag."""
import collections
import csv
import json
import sys
import tomllib

from inputs import HERE, ROOT, CORPORA, FIELDS, validate

sys.path.insert(0, str(ROOT / "docs/scripts"))
import performance_model as pm  # noqa: E402

SOURCE = "82faf6d60cc887c1d3dec695ffca30dd523f5ca1"
TREE = "e41cd979e57fbaff517f6beaa05e81945743b290"
BUDGET = ROOT / "research/decode_budget/evidence"


def read(path):
    return json.loads(path.read_text())


def lineage(series):
    result = {}
    for release in series["releases"]:
        v, src = release["version"], release["source"]
        tag = ("py-" if v == "0.1.0" else "v") + v
        tree = pm.text("rev-parse", src + ":src")
        pm.need(pm.text("rev-parse", tag + ":src") == tree, tag)
        result[v] = dict(source=src, src=tree, tag_commit=pm.text("rev-parse", tag + "^{}"),
                         crate=release["crate_sha256"], receipt=release["receipt"],
                         changed=pm.text("diff", "--name-only", src, SOURCE, "--", "src").split())
    pm.need(result["0.1.5"]["source"] == SOURCE and result["0.1.5"]["src"] == TREE, "release")
    pm.need(pm.text("rev-parse", "d529610426e4a6118775b05aa6e3724a9680f25a:src") == TREE,
            "candidate tree changed")
    return result


def prices(curves, versions):
    registry = tomllib.loads((ROOT / pm.REGISTRY).read_text())
    rows = pm.price_entries(registry, curves, SOURCE)
    groups = {g["id"]: g for g in registry["price_set"]}
    for row in rows:
        g = groups[row["set"]]
        version = versions[row["measured_on"]]
        pm.need(version["source"] == row["measured_at"], row["price"])
        row.update(machine=g["machine"], corpus=g["corpus"], src=version["src"],
                   build="x86-64-v3 / release or curve-derived" if g["machine"].startswith("i9")
                   else "historical VM study / v3 recipe, exact binary linkage unverified")
        row["use"] = ("aggregate diagnostic only, rederive from matched receipt"
                      if g.get("anchors") else "excluded from 0.1.5 fit")
        row["dependencies"] = next(p.get("paths", []) for p in g["price"]
                                   if g["id"] + "/" + p["id"] == row["price"])
    counts = collections.Counter(r["effective_status"] for r in rows)
    pm.need(counts["invalidated"] == 16 and counts["stale"] == 8, "registry drift")
    return rows, counts


def verify_counts(work):
    validate(work)
    checked = {}
    for name, spec in CORPORA.items():
        x = work[name]
        pm.need(x["gzip_sha256"] == spec["gzip_sha256"] and
                x["decoded_sha256"] == spec["decoded_sha256"], name)
        ledger = read(BUDGET / (name + "-ledger.json"))
        chunks = x["chunks"]["262144"]
        for c, old in zip(chunks, ledger["chunks"], strict=True):
            pm.need(c[2:6] == [old[k] for k in ("out_len", "literals", "matches", "match_bytes")],
                    "semantic chunk mismatch")
        for run in (1, 2):
            with (BUDGET / f"{name}-ship-m{run}.csv").open() as f:
                seen = set()
                for row in csv.DictReader(f):
                    i = int(row["chunk"])
                    c = chunks[i]
                    pm.need((int(row["out"]), int(row["lits"]), int(row["cmds"])) ==
                            (c[2], c[3] + c[6], ledger["chunks"][i]["cmds"]), "stage mismatch")
                    seen.add((int(row["round"]), i))
                pm.need(len(seen) == 5 * len(chunks), "missing probe rows")
        with (BUDGET / (name + "-surplus.csv")).open() as f:
            excess = {r["lane"]: int(r["new_surplus_rw_bytes"]) for r in csv.DictReader(f)}
        checked[name] = dict(chunks=len(chunks), alternative_surplus_rw_bytes=excess)
    return checked


def historical():
    pairs = {}
    for attempt in ("qualification", "recheck"):
        a = read(BUDGET / (attempt + ".json"))
        path = a["archive"]
        report = pm.replay_paired(dict(bundle=path, head=a["head"], sha256=a["sha256"],
                                       protocol="bench/qual_0_1_5/protocol.py"),
                                  pm.read_evidence(a["ref"], path),
                                  pm.read_evidence(a["ref"], path + ".sha256"))
        pm.need(report["verdict"] == a["verdict"], "verdict")
        pairs[attempt] = dict(commit=a["ref"], bundle=path, sha256=a["sha256"],
                              verdict=a["verdict"], cells=[
            [r["file"], r["contract"], r["threads"], r["cand_gbps"], r["ratio"]]
            for cells in report["cells"].values() for r in cells])
    return pairs


def compete():
    # The competition reader imports its own measure.py. Isolate that module.
    import subprocess
    script = """
import competition as c
import json
r = json.loads(c.RECEIPTS.read_text())["receipts"][-1]
files = c.unpack(c.git("show", f"{r['commit']}:{r['bundle']}"), r)
plan = json.loads(c.git("show", f"{r['head']}:bench/compete/i9.json"))
board = c.Board("i9", r["version"], c.replay(files, r, plan))
c.need(board.settled, "A/A failed")
print(json.dumps(dict(receipt=r, release=plan["release"], cells=[
    [f, contract, t, p["gbps"]] for (contract, f, t), rows in board.cells.items()
    for p in rows if p["arm"] == "upigz"])))
"""
    result = json.loads(subprocess.check_output([sys.executable, "-c", script],
                                               cwd=ROOT / "docs/scripts"))
    pm.need(result["release"]["commit"] == SOURCE, "wrong competition source")
    return result


def audit():
    versions = lineage(pm.scaling.SERIES)
    curves = pm.release_curves()
    ledger, counts = prices(curves, versions)
    evidence = HERE.parent / "evidence"
    stream = read(evidence / "stream_forecasts_frozen.json")
    first = read(evidence / "candidate_forecasts_frozen.json")
    extra = {"0.1.0/" + k: first[k] for k in ("fresh_extra_ms_per_mb", "zero_fill_prior_ms_per_mb")}
    extra["0.1.3/stream"] = dict(zip(
        "symbol traffic finder handoff spawn l3 stale_copy serial_replay".split(),
        stream["throughput_fit"]["weights"], strict=True))
    return dict(versions=versions, prices=ledger, status=counts, excluded_unregistered=extra,
                fields=FIELDS, checks=verify_counts(read(HERE / "work.json")),
                wd256=curves["0.1.5"]["tracks"], paired=historical(), comparison=compete())


if __name__ == "__main__":
    print(json.dumps(audit(), indent=2))
