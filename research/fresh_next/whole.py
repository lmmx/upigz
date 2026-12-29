"""Whole-process attribution on registered sizes. The VM is not an i9."""

import concurrent.futures, gzip, json, subprocess, sys, tempfile
from pathlib import Path
from screen import root, cases, plan, exe, sha


def whole(dest):
    """Record separate parity, syscall and simulated instruction processes."""
    dest = Path(dest)
    dest.mkdir()
    digest = sha(exe.read_bytes())
    with tempfile.TemporaryDirectory() as tmp:
        jobs = []
        for k, arms in cases(["next", "po", "control"]).items():
            if k not in ("wd-64", "wd-256", "binary", "heldout-docs"):
                continue
            c = plan["corpora"][k]
            f = root / c["file"]
            assert sha(f.read_bytes()) == c["gz_sha256"]
            ref = Path(tmp) / "ref"
            ref.write_bytes(gzip.decompress(f.read_bytes()))
            assert sha(ref.read_bytes()) == c["raw_sha256"]
            for a in arms:
                if a.split(":")[1] not in ("10", "20"):
                    continue
                args = [exe, f, a, "-", str(c["raw_bytes"])]
                pre = json.loads(subprocess.check_output(args[:3] + [ref, args[-1]], timeout=120))
                assert pre["parity"]
                key = k + "-" + a.replace(":", "-")
                trace = Path(tmp) / key
                actual = json.loads(
                    subprocess.check_output(
                        [
                            "strace",
                            "-qq",
                            "-f",
                            "-e",
                            "trace=mmap,mremap,munmap,madvise,brk,clone,clone3",
                            "-o",
                            trace,
                        ]
                        + args,
                        timeout=120,
                    )
                )
                text = trace.read_text()
                (dest / (key + ".trace.gz")).write_bytes(gzip.compress(text.encode(), mtime=0))
                counts = {
                    name: text.count(name + "(")
                    for name in ("mmap", "mremap", "munmap", "madvise", "brk", "clone", "clone3")
                }
                jobs.append((key, args, pre, actual, counts))

        def one(job):
            key, args, pre, actual, counts = job
            out = Path(tmp) / key
            cmd = [
                "valgrind",
                "--tool=cachegrind",
                "--cache-sim=yes",
                "--branch-sim=yes",
                "--D1=32768,8,64",
                "--I1=32768,8,64",
                "--LL=20971520,20,64",
                "--cachegrind-out-file=" + str(out),
            ] + args
            p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=900)
            if p.returncode:
                raise RuntimeError(p.stderr.decode())
            cg = json.loads(p.stdout)
            assert sha(exe.read_bytes()) == digest and cg["n"] == pre["n"]
            lines = out.read_text().splitlines()
            metrics = dict(
                zip(
                    next(x for x in lines if x.startswith("events:")).split()[1:],
                    map(int, lines[-1].split()[1:]),
                    strict=True,
                )
            )
            record = dict(
                binary=digest,
                exact=pre,
                strace=actual,
                calls=counts,
                observed=cg,
                **metrics,
                log=p.stderr.decode().splitlines(),
            )
            (dest / (key + ".json")).write_text(json.dumps(record, indent=2) + "\n")
            print(
                key,
                cg["chunks"],
                counts["mremap"],
                *[
                    round(metrics[f] / cg["n"], 4)
                    for f in ("Ir", "Dr", "Dw", "Bcm", "DLmr", "DLmw")
                ],
                flush=True,
            )

        with concurrent.futures.ThreadPoolExecutor(3) as pool:
            list(pool.map(one, jobs))


if __name__ == "__main__":
    whole(sys.argv[1])
