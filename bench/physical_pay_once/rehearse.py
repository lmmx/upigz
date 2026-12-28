"""Run 132 untimed exactness checks and score a full, explicitly synthetic grid.

This never calls the benchmark runner or starts a timed batch.
"""

import argparse
import gzip
import hashlib
import json
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
import pay_once as po  # noqa: E402
import test_physical as phys  # noqa: E402

QUAL = HERE.parents[1] / "research/fresh_output_pay_once/qualification"


def check_corpora(plan, directory):
    pins = json.loads((QUAL / "qualification_frozen.json").read_text())["corpora"]
    po.require(
        pins == json.loads((QUAL / "plan_frozen.json").read_text())["corpora"], "inconsistent pins"
    )
    po.require(pins.keys() == plan["corpora"].keys(), "corpus set")
    for key, pin in pins.items():
        c = plan["corpora"][key]
        for field in ("file", "gz_sha256", "raw_bytes", "raw_sha256", "primary"):
            po.require(c[field] == pin[field], f"{key} {field}")
        path = directory / c["file"]
        for opener, kind in ((open, "gz"), (gzip.open, "raw")):
            with opener(path, "rb") as f:
                h = hashlib.sha256()
                for block in iter(lambda: f.read(1 << 20), b""):
                    h.update(block)
                digest = h.hexdigest()
                po.require(
                    (f.tell(), digest) == (pin[kind + "_bytes"], pin[kind + "_sha256"]),
                    f"{key} {kind} size or digest",
                )
        print(key, "compressed and decoded pins OK", flush=True)


def preflight(plan, builds, directory, out):
    paths = {x: builds / x for x in po.panels.LAYOUTS}
    layout = {x: po.branches(path) for x, path in paths.items()}
    print("layout", layout, flush=True)
    po.require(layout["D"][1] > 0 and 20 * layout["J"][1] <= layout["D"][1], "layout gate")
    (out / "layout.json").write_text(json.dumps(layout))
    hashes = {x: po.run.digest(path) for x, path in paths.items()}
    po.require(hashes["D"] != hashes["J"], "identical builds")
    (out / "builds.json").write_text(json.dumps(hashes))

    def decode(p, arm):
        c = plan["corpora"][p["corpus"]]
        args = [
            paths[arm[-1]],
            p["mode"],
            arm[:4],
            ",".join([p["how"], p["cand"], p["ctrl"]]),
            str(p["threads"]),
            str(c["chunk_kib"]),
            directory / c["file"],
            str(c["raw_bytes"]),
        ]
        q = subprocess.run(
            args,
            env={"LC_ALL": "C", "PHYSICAL_SHA256": "1"},
            check=True,
            capture_output=True,
            timeout=120,
        )
        row = dict(
            json.loads(q.stdout),
            panel=po.name(p),
            arm=arm,
            termination="success",
            err=q.stderr.decode(),
        )
        po.verify_process(p, row, c)
        po.require(row["sha256"] == c["raw_sha256"], f"{po.name(p)} {arm} SHA-256")
        if why := po.misrouted(p, arm, row):
            raise ValueError(why)
        return row

    # Only untimed checks may overlap. Keep the registered order in the record.
    with (out / "exactness.jsonl").open("x") as f, ThreadPoolExecutor(max_workers=3) as pool:
        for p in plan["panels"]:
            for row in pool.map(decode, [p] * len(po.panels.ARMS), po.panels.ARMS):
                print(json.dumps(row), file=f, flush=True)
            print(po.name(p), "6/6 exact", flush=True)
    po.require(
        hashes == {x: po.run.digest(path) for x, path in paths.items()}, "changed executable"
    )
    return hashes


def fixture(plan, hashes, out):
    """Known answers exercise all controls, separate metrics and a memory warning."""
    samples, batches = phys.synthetic(plan, phys.speed(8), sd=0.004, seed=42)
    for b in batches:
        b["machine"].update(
            host="SYNTHETIC",
            thp="always [madvise] never",
            executables={a: hashes[a[-1]] for a in po.panels.ARMS},
        )
    for s in samples:
        candidate = not s["arm"].startswith("ctrl")
        s.update(mhz=[4100, 4200], minflt=[80 if candidate else 100])
        if candidate and s["panel"].startswith("fresh_2t-"):
            s["drop_ms"] = 4.0
        if candidate and s["panel"].startswith("fresh_mm-"):
            s["rss_kb"] = 106000
    (out / "plan.json").write_text(json.dumps(plan))
    for name, rows in (("samples", samples), ("batches", batches)):
        with (out / f"{name}.jsonl").open("x") as f:
            for r in rows:
                print(json.dumps(r), file=f)
    (out / "complete.txt").write_text(f"{len(batches)} batches, 0 s waited for a quiet machine\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--check-corpora", type=Path, help="verify all frozen inputs and exit")
    source.add_argument("--bin", type=Path, help="directory holding D and J")
    source.add_argument(
        "--replay", type=Path, help="reuse archived exactness records for a scorer-only check"
    )
    parser.add_argument("--corpora", type=Path)
    parser.add_argument("--out", type=Path)
    a = parser.parse_args()
    if a.check_corpora:
        check_corpora(po.reference(), a.check_corpora)
        return
    if not a.out:
        parser.error("--out is required for rehearsal")
    if bool(a.corpora) != bool(a.bin):
        parser.error("--corpora is required with --bin and excluded with --replay")
    plan = po.reference()
    a.out.mkdir(parents=True)
    if a.replay:
        for file in ("layout.json", "builds.json", "exactness.jsonl"):
            shutil.copyfile(a.replay / file, a.out / file)
        hashes = json.loads((a.out / "builds.json").read_text())
    else:
        check_corpora(plan, a.corpora)
        hashes = preflight(plan, a.bin, a.corpora, a.out)
    fixture(plan, hashes, a.out)
    subprocess.run([sys.executable, "-I", HERE / "pay_once.py", "score", a.out], check=True)
    r = json.loads((a.out / "report.json").read_text())
    po.require(r["outcome"].startswith("SYNTHETIC / NOT EVIDENCE: VALID: 3 of 3"), r["outcome"])
    po.require(len(r["cells"]) == 44 and all(c["aa_pass"] for c in r["cells"]), "A/A coverage")
    for route in po.ROUTES:
        d = r["decisions"][route + " oneshot"]
        want = "LOSS" if route == "fresh_2t" else "PASS"
        po.require(
            d["by_metric"] == {"api": "PASS", "drop_inc": want} and d["verdict"] == want, route
        )
    po.require(
        len(r["over_1.05"]) == 5 and all(c["minflt_ratio"] == 0.8 for c in r["cells"]),
        "diagnostics",
    )
    po.require(
        (a.out / "outcome.txt").read_text().strip() == r["outcome"]
        and r["outcome"] in (a.out / "report.md").read_text(),
        "inconsistent reports",
    )


if __name__ == "__main__":
    main()
