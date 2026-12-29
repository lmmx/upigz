"""Exploratory Linux screen. No runner, queue, external publication or physical decision."""

import gzip, hashlib, json, os, platform, random, subprocess, sys, tempfile
from pathlib import Path

plan = json.loads(Path("../../bench/physical_pay_once/plan.json").read_text())
exe = Path("target/release/fresh_next")
root = Path(os.environ.get("CORP", "/tmp/corp"))


def sha(b):
    """Identify the exact compressed or uncompressed content."""
    return hashlib.sha256(b).hexdigest()


def cases(variants):
    """Map registered panels to unique local executions without pooling controls."""
    grid = {}
    for p in plan["panels"]:
        k = p["corpus"]
        args = p["cand"].split(":", 1)[1]
        arms = grid.setdefault(k, [])
        for v in variants:
            arm = p["ctrl"] if v == "control" else v + ":" + args
            if "@" in v:
                name, cb = v.split("@")
                arm = f"{name}:{p['threads']}:{cb}"
            if arm not in arms:
                arms.append(arm)
    return grid


def screen(dest, variants, reps, subset=None):
    """Run parity, then separately time fresh calls through immediate release."""
    grid = cases(variants)
    if subset:
        grid = {k: [a for a in grid[k] if a.split(":")[1] in ("10", "20")] for k in subset}
    dest = Path(dest)
    dest.mkdir(exist_ok=False)
    meta = dict(
        binary=sha(exe.read_bytes()),
        host=platform.uname().machine,
        kernel=platform.release(),
        rust=subprocess.check_output(["rustc", "-Vv"], text=True),
        grid=grid,
        reps=reps,
        seed=371,
    )
    (dest / "meta.json").write_text(json.dumps(meta, indent=2) + "\n")
    rng = random.Random(371)
    with tempfile.TemporaryDirectory() as tmp, (dest / "raw.jsonl").open("x") as f:
        ref = Path(tmp) / "ref"
        for k, arms in grid.items():
            c = plan["corpora"][k]
            file = root / c["file"]
            gz = file.read_bytes()
            raw = gzip.decompress(gz)
            assert (
                sha(gz) == c["gz_sha256"]
                and sha(raw) == c["raw_sha256"]
                and len(raw) == c["raw_bytes"]
            )
            ref.write_bytes(raw)
            del gz, raw

            def run(a, i):
                row = json.loads(
                    subprocess.check_output(
                        [exe, file, a, ref if i < 0 else "-", str(c["raw_bytes"])], timeout=120
                    )
                )
                assert row["parity"] == (i < 0) and row["arm"] == a
                if i < 0:
                    for field in list(row):
                        if field.endswith(("_ns", "_cpu", "_fault", "_kib")) or field == "major":
                            del row[field]
                print(json.dumps(dict(corpus=k, rep=i, **row)), file=f, flush=True)

            for a in arms:
                run(a, -1)
            for i in range(reps):
                order = arms[:]
                if k == "wd-64" and "control" in variants:
                    order += ["alloc:1:0", "pages:1:0", "fill:1:0"]
                rng.shuffle(order)
                for a in order:
                    run(a, i)
            print(k, flush=True)


if __name__ == "__main__":
    screen(sys.argv[1], sys.argv[2].split(","), int(sys.argv[3]), sys.argv[4:])
