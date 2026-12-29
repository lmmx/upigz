"""Local exactness only. No sample collector or workstation authority."""

import sys, json, gzip, hashlib, subprocess
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import ARMS, check_row, require, old, load, coop, ROOT


def exact(plan, bin_dir, corpora, out):
    """Check all files, layouts and preflight outputs without sampling or dispatch."""
    out.mkdir()
    original = (ROOT / "research/fresh_output_pay_once/qualification/plan_frozen.json").read_bytes()
    require(
        hashlib.sha256(original).hexdigest()
        == "ce9f93d511d343842bfc1aeeca446d404980b04d21fb60ef776479ee363a6e73",
        "input registration",
    )
    frozen = json.loads(original)["corpora"]
    inputs = {}
    for key, c in plan["corpora"].items():
        f = corpora / c["file"]
        require(f.stat().st_size == frozen[key]["gz_bytes"], "compressed size")
        require(coop.sha256_file(f) == c["gz_sha256"] == frozen[key]["gz_sha256"], "gzip pin")
        inputs[key] = dict(
            file=c["file"],
            gz_bytes=f.stat().st_size,
            gz_sha256=c["gz_sha256"],
            raw_bytes=c["raw_bytes"],
            raw_sha256=c["raw_sha256"],
        )
        raw = gzip.decompress(f.read_bytes())
        require(
            len(raw) == c["raw_bytes"] and hashlib.sha256(raw).hexdigest() == c["raw_sha256"],
            "plaintext pin",
        )
        del raw
    (out / "inputs.json").write_text(json.dumps(inputs, indent=2) + "\n")
    files = {k: bin_dir / k for k in "DJ"}
    builds = {k: coop.sha256_file(v) for k, v in files.items()}
    require(builds["J"] != builds["D"], "identical binaries")
    before = old.CRATES
    try:
        old.CRATES = (*before, "fresh_next")
        layout = {k: old.branches(v) for k, v in files.items()}
    finally:
        old.CRATES = before
    print(layout, flush=True)
    require(layout["D"][1] > 0 and 20 * layout["J"][1] <= layout["D"][1], "branch crossings")
    (out / "layout.json").write_text(
        json.dumps(dict(builds=builds, crossings=layout), indent=2) + "\n"
    )

    def one(job):
        p, arm = job
        c = plan["corpora"][p["corpus"]]
        argv = [
            files[arm[-1]],
            p["mode"],
            arm[:4],
            ",".join((p["how"], p["cand"], p["ctrl"])),
            str(p["threads"]),
            "0",
            corpora / c["file"],
            str(c["raw_bytes"]),
        ]
        q = subprocess.run(
            argv,
            env={"LC_ALL": "C", "PHYSICAL_SHA256": "1"},
            capture_output=True,
            check=True,
            timeout=120,
        )
        row = dict(
            json.loads(q.stdout),
            panel=p["id"],
            file=c["file"],
            input_sha256=c["gz_sha256"],
            arm=arm,
            termination="success",
            err=q.stderr.decode(),
        )
        check_row(plan, p, arm, row, True)
        return row

    with (out / "exactness.jsonl").open("x") as f, ThreadPoolExecutor(3) as pool:
        for r in pool.map(one, [(p, a) for p in plan["panels"] for a in ARMS]):
            print(json.dumps(r), file=f, flush=True)
    require(builds == {k: coop.sha256_file(v) for k, v in files.items()}, "binary drift")
    for c in inputs.values():
        require(coop.sha256_file(corpora / c["file"]) == c["gz_sha256"], "input drift")


if __name__ == "__main__":
    exact(load(), *map(Path, sys.argv[1:]))
