"""Cold subprocesses. One invocation per sample, raw JSONL to stdout."""
from pathlib import Path
import json
import os
import resource
import subprocess as sp
import sys

root = Path("target/owned")
inputs = json.loads((root / "inputs.json").read_text())
metrics = "bytes ns incl_ns cpu_ns faults load_ns load_cpu_ns load_kib retained_kib final_kib teardown_ns teardown_cpu_ns".split()
workers = [1, 4, 10, 16, 20]


def sample(exe, case, w, mode, i, limit=0, check=False):
    n = inputs[case][0]
    args = [root / exe, root / (case + ".gz"), str(w),
            "stream" if mode == "stream" else "fresh", mode]
    if mode in ("oracle", "resident"):
        args += [str(n)]
    env = os.environ.copy()
    if check:
        env["CHECK"] = "1"
    dest = root / "result"
    rec = dict(exe=exe, case=case, w=w, mode=mode, i=i, limit=limit)
    with open(dest if check else os.devnull, "wb") as f:
        p = sp.run(args, stdout=f, stderr=sp.PIPE, text=True, timeout=30, env=env,
                   preexec_fn=(lambda: resource.setrlimit(resource.RLIMIT_AS, (limit << 20,)*2))
                   if limit else None)
    if p.returncode != 0:
        if not limit:
            raise RuntimeError((args, p.stderr, p.returncode))
        return dict(rec, rc=p.returncode, error=p.stderr.strip())
    if check:
        sp.run(["cmp", dest, root / case], check=True)
        return dict(rec, exact=True)
    lines = p.stderr.splitlines()
    rec.update(zip(metrics, map(int, lines.pop().split()), strict=True))
    assert rec["bytes"] == n
    for line in lines:
        key, *cols = line.split()
        vals = list(map(int, cols))
        if key == "stitch":
            rec.setdefault(key, []).append(vals)
        else:
            rec[key.rstrip(":")] = vals[0] if len(vals) == 1 else vals
    return rec


def emit(*args, **kwargs):
    print(json.dumps(sample(*args, **kwargs), separators=(",", ":")), flush=True)


def price():
    for case in ("wd256", "wd96", "wd32", "sil", "equal", "eight", "tiny", "lead",
                 "empty", "halves", "split_sil"):
        single = case.startswith("wd") or case == "sil"
        for w in ([4, 10] if case == "wd256" else [4]):
            modes = ["cold", "resident"] if single else ["cold", "oracle"]
            for mode in modes:
                emit("diagD", case, w, mode, -1, check=True)
            for i in range(6 if case == "wd256" else 4):
                for mode in modes[::1 if i % 2 == 0 else -1]:
                    emit("diagD", case, w, mode, i)


if __name__ == "__main__":
    globals()[sys.argv[1]]()
