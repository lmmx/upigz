"""Cachegrind whole process, including setup, construction, all frees. No output hash."""

from screen import root, plan, sha
from pathlib import Path
import gzip, json, os, subprocess, sys, tempfile
import concurrent.futures as futures


def work(d, arms, keys):
    """Run deterministic parity and profile constructor and full processes separately."""
    dest = Path(d)
    dest.mkdir(parents=True, exist_ok=True)
    binary = Path("target/release/cuts")
    digest = sha(binary.read_bytes())
    with tempfile.TemporaryDirectory() as tmp:
        tasks = []
        for k in keys:
            c = plan["corpora"]["wd-64" if k == "wd8" else k]
            gz = (root / c["file"]).read_bytes()
            assert sha(gz) == c["gz_sha256"]
            raw = gzip.decompress(gz)
            assert sha(raw) == c["raw_sha256"]
            if k == "wd8":
                raw = raw[: 8 << 20]
                gz = gzip.compress(raw, compresslevel=6, mtime=0)
            file = Path(tmp) / k
            ref = Path(tmp) / (k + ".raw")
            file.write_bytes(gz)
            ref.write_bytes(raw)
            for arm in arms:
                for cb in (
                    [int(b) for b in os.environ["CUTS"].split(",")]
                    if "CUTS" in os.environ
                    else ([256, 512] if k == "wd8" else [256])
                ):
                    args = [binary, file, arm, str(cb), ref, str(len(raw))]
                    exact = json.loads(subprocess.check_output(args, timeout=120))
                    for mode in ("build", "full"):
                        tasks.append((k, sha(gz), arm, cb, mode, args, exact))

        def one(job):
            k, gzsha, arm, cb, mode, args, exact = job
            path = dest / f"{k}-{arm}-{cb}-{mode}"
            out = Path(tmp) / path.name
            cmd = (
                [
                    "valgrind",
                    "--tool=cachegrind",
                    "--cache-sim=yes",
                    "--branch-sim=yes",
                    "--D1=32768,8,64",
                    "--I1=32768,8,64",
                    "--LL=262144,8,64",
                    "--cachegrind-out-file=" + str(out),
                ]
                + args[:-2]
                + [mode, args[-1]]
            )
            p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=600)
            if p.returncode:
                raise RuntimeError(p.stderr.decode())
            info = json.loads(p.stdout)
            assert info == exact and sha(binary.read_bytes()) == digest
            lines = out.read_text().splitlines()
            metrics = dict(
                zip(
                    next(x for x in lines if x.startswith("events:")).split()[1:],
                    map(int, lines[-1].split()[1:]),
                    strict=True,
                )
            )
            row = dict(
                binary=digest,
                key=k,
                compressed=gzsha,
                arm=arm,
                cb=cb,
                mode=mode,
                exact=True,
                **info,
                **metrics,
                log=p.stderr.decode().splitlines(),
            )
            path.with_suffix(".json").write_text(json.dumps(row, indent=2) + "\n")
            print(
                path,
                *[round(metrics[f] / info["bytes"], 4) for f in ("Ir", "Dr", "Dw", "DLmr", "DLmw")],
                flush=True,
            )

        with futures.ThreadPoolExecutor(3) as pool:
            list(pool.map(one, tasks))


if __name__ == "__main__":
    work(sys.argv[1], sys.argv[2].split(","), sys.argv[3:])
