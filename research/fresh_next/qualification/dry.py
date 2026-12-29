"""Local exactness only. No sample collector or workstation authority."""

import sys, json, gzip, hashlib, subprocess
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import ARMS, check_row, require, old, load, coop


def exact(plan, bin_dir, corpora, out):
    out.mkdir()
    for c in plan["corpora"].values():
        f = corpora / c["file"]
        require(coop.sha256_file(f) == c["gz_sha256"], "gzip pin")
        raw = gzip.decompress(f.read_bytes())
        require(
            len(raw) == c["raw_bytes"] and hashlib.sha256(raw).hexdigest() == c["raw_sha256"],
            "plaintext pin",
        )
        del raw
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


if __name__ == "__main__":
    exact(load(), *map(Path, sys.argv[1:]))
