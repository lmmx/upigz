"""Cold subprocesses. One invocation per sample, raw JSONL to stdout."""
from pathlib import Path
import json
import os
import resource
import subprocess as sp
import sys

root = Path("target/owned")
inputs = json.loads((root / "inputs.json").read_text())
if (root / "growth.json").exists():
    inputs["growth"] = json.loads((root / "growth.json").read_text())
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
    env.pop("OVERLAP", None)
    if mode == "on":
        env["OVERLAP"] = "1"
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


def pair(case, w, layout, i, limit=0, check=False):
    for name in (["stock", "overlap"] if i % 2 == 0 else ["overlap", "stock"]):
        emit(name + layout, case, w, "cold", i, limit, check)


def screen():
    for case in ("tiny", "empty", "equal", "halves"):
        for layout in "DJ":
            pair(case, 4, layout, -1, check=True)
    for i in range(16):
        for case in ("tiny", "empty", "equal", "halves"):
            for layout in ("DJ" if (i // 2) % 2 == 0 else "JD"):
                pair(case, 4, layout, i)


def guards():
    for case in ("wd4", "wd32", "wd96", "wd256", "sil", "lead", "tiny", "empty",
                 "equal", "halves", "split_sil", "eight", "growth"):
        for w in workers:
            if w == 4 and case in ("tiny", "empty", "equal", "halves"):
                continue
            for layout in "DJ":
                pair(case, w, layout, -1, check=True)
                for i in range(2):
                    pair(case, w, layout, i)


def contract():
    for layout in "DJ":
        for w in (4, 10):
            for mode in ("cold", "stream"):
                emit("stock" + layout, "wd256", w, mode, -1, check=True)
            for i in range(6):
                for mode in (["cold", "stream"] if i % 2 == 0 else ["stream", "cold"]):
                    emit("stock" + layout, "wd256", w, mode, i)


def memory():
    for case, limits in (("growth", [360, 448, 544, 640]), ("tiny", [160, 224, 288]),
                         ("empty", [352, 576, 672]), ("equal", [128, 160, 224]),
                         ("halves", [352, 448, 576]), ("eight", [128, 160, 224])):
        for w in workers:
            for layout in "DJ":
                for limit in limits:
                    pair(case, w, layout, 0, limit, True)


def confirm():
    # Re-run the four-worker failure, and allow a glibc arena per extra
    # helper so higher worker counts also have a chance to reach output growth.
    for i in range(12):
        for layout in "DJ":
            pair("growth", 4, layout, i, 544, True)
    for w in (10, 16, 20):
        for room in (352, 400, 464):
            for layout in "DJ":
                for i in range(2):
                    pair("growth", w, layout, i, (w - 1) * 64 + room, True)


    for w in workers:
        for case, limits in (("empty", [560, 640]), ("tiny", [224, 288])):
            for layout in "DJ":
                for room in limits:
                    pair(case, w, layout, 0, (w - 1) * 64 + room, True)


def control():
    for case in ("wd256", "tiny", "empty", "equal"):
        for layout in "DJ":
            for mode in ("off", "on"):
                emit("toggle" + layout, case, 4, mode, -1, check=True)
            for i in range(12):
                for tag, a, b in (("stock", "aa1", "aa2"), ("toggle", "off", "on")):
                    for mode in ([a, b] if i % 2 == 0 else [b, a]):
                        emit(tag + layout, case, 4, mode, i)


def ownership():
    # Both receive an already allocated Vec of identical length and capacity.
    # Only resident has written the pages. Include prep in a separate total.
    for layout in "DJ":
        for w in (4, 10):
            for mode in ("oracle", "resident"):
                emit("account" + layout, "wd256", w, mode, -1, check=True)
            for i in range(12):
                for mode in (["oracle", "resident"] if i % 2 == 0 else ["resident", "oracle"]):
                    emit("account" + layout, "wd256", w, mode, i)


if __name__ == "__main__":
    globals()[sys.argv[1]]()
