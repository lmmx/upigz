"""Read a sealed VM forecast, then run only the local reference child. No benchmark runner."""
from __future__ import annotations

import argparse
import json
import math
import os
import random
import re
import shutil
import subprocess
import tarfile
import tempfile
import time
from collections import defaultdict
from pathlib import Path

from i9_calibration.build_child import FLAGS, JCC

from .calibrate import LAYOUTS, host
from .design import CALL, M3, REPEATS, SEED, STREAM, VM_TIMED, VM_WARM, Cell, local
from .frozen import Panel, records
from .inputs import EVIDENCE, PIN, ROOT, VALIDATION, check, manifest, read, sha, write
from .observe import compact, need


def build(directory: Path):
    """Unmodified release child and crates. Keep the workload isolated from the source tree."""
    directory.mkdir(parents=True)
    meta = dict(pin=PIN, rustc=subprocess.check_output(["rustc", "-Vv"], text=True).strip(), binaries={})
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        archive = root/"sources.tar"
        subprocess.run(["git", "archive", "-o", archive, PIN, "research/integration_candidate",
                        "research/w5_candidate", "research/w6_retained", "bench/physical_w6/child"],
                       check=True, cwd=ROOT.parents[1])
        with tarfile.open(archive) as f:
            f.extractall(root, filter="data")
        child = root/"bench/physical_w6/child"
        meta["source_sha256"] = sha((child/"src/main.rs").read_bytes())
        for layout in LAYOUTS:
            flags = FLAGS + (JCC if layout == "jcc32" else "")
            target = root/"build"/layout
            env = dict(os.environ, RUSTFLAGS=flags)
            env.pop("CARGO_ENCODED_RUSTFLAGS", None)
            subprocess.run(["cargo", "build", "--offline", "--locked", "--release",
                            "--target-dir", target], env=env, check=True, cwd=child)
            exe = directory/("reference_"+layout)
            shutil.copy2(target/"release/child", exe)
            meta["binaries"][layout] = dict(sha256=sha(exe.read_bytes()), flags=flags)
    write(directory/"reference.json", meta)


def cells():
    return sorted({c.call for c in local().cells})


def schedule():
    """Within a corpus and mode, mirror each shuffled block and reverse the order of layouts."""
    groups = defaultdict(list)
    for c in cells():
        groups[c.corpus, c.boundary].append((c, False))
        if c.decoder == M3 and c.kib == 256 and c.t == 4:
            groups[c.corpus, c.boundary].append((c, True))
    need(REPEATS % 2 == 0, "unpaired design")
    rng = random.Random(SEED)
    for j in range(0, REPEATS, 2):
        keys = sorted(groups)
        rng.shuffle(keys)
        for group in keys:
            items = list(groups[group])
            rng.shuffle(items)
            seq = []
            for cell, same in items:
                for layout in rng.choice([LAYOUTS, LAYOUTS[::-1]]):
                    seq.append(dict(key=cell.key, aa=same, layout=layout))
            for offset, batch in enumerate((seq, reversed(seq))):
                for position, task in enumerate(batch):
                    yield dict(task, block=j+offset, position=position)


def cpu_stat():
    data = Path("/sys/fs/cgroup/cpu.stat").read_text()
    return {line.split()[0]: int(line.split()[1]) for line in data.splitlines()}


def command(exe, cell, same, path, n, checking):
    count = "1/1" if checking else f"{VM_WARM}/{VM_TIMED}"
    spec = count if cell.stream else "calloc_4k"
    return [exe, "stream" if cell.stream else "oneshot", "same" if same else "cand",
            f"{spec},{cell.spec},{cell.spec}", str(cell.t), str(cell.kib), path, str(n)]


def execute(bins, data, cell, layout, meta, same=False, checking=False):
    need(cell.corpus in VALIDATION and cell.boundary in (STREAM, CALL) and 1 <= cell.t <= 4,
         "outside VM design")
    exe = bins/("reference_"+layout)
    cmd = command(exe, cell, same, data/meta["filename"], meta["raw_bytes"], checking)
    env = os.environ.copy()
    env.pop("PHYSICAL_SHA256", None)
    if checking:
        env["PHYSICAL_SHA256"] = "1"
    start = time.monotonic_ns()
    output = subprocess.check_output(cmd, env=env, text=True)
    elapsed = time.monotonic_ns()-start
    result = json.loads(output)
    need(result["out_bytes"] == meta["raw_bytes"] and re.fullmatch("[0-9a-f]{16}", result["hash"]),
         "bad output length or digest")
    if checking:
        need(result["sha256"] == meta["raw_sha256"], "incorrect output")
        # In particular do not retain any API timings from a verification run.
        return {k: result[k] for k in ("path", "hash", "out_bytes", "sha256", "chunks_kept",
                                       "fp_recoveries", "direct_c0") if k in result}
    result["process_ns"] = elapsed
    return result


def valid_result(r, key, expected):
    cell = Cell.decode(key)
    need(r["hash"] == expected["hash"] and r["out_bytes"] == expected["out_bytes"],
         "timed process output changed")
    nr = VM_TIMED if cell.stream else 1
    for name in ("api_ms", "minflt", "cpu_ms", "nivcsw", "warm_ms"):
        count = nr if name != "warm_ms" else (VM_WARM if cell.stream else 0)
        need(len(r[name]) == count and all(math.isfinite(x) and x >= 0 for x in r[name]),
             "wrong trial length or negative observation")
    need(min(r["api_ms"]) > 0 and min(r["cpu_ms"]) > 0 and r["process_ns"] > 0
         and math.isfinite(r["drop_ms"]) and (r["drop_ms"] == 0 if cell.stream else r["drop_ms"] >= 0),
         "invalid trial clock or release")


def verify_binary(bins):
    meta = read(bins/"reference.json")
    need(meta["pin"] == PIN, "wrong reference commit")
    for layout in LAYOUTS:
        r = meta["binaries"][layout]
        need(r["flags"] == FLAGS+(JCC if layout == "jcc32" else "") and
             r["sha256"] == sha((bins/("reference_"+layout)).read_bytes()), "incorrect binary")
    return meta


def collect(bins: Path, data: Path, out: Path):
    machine = host()
    base = read(EVIDENCE/"calibration/calibration.json")["host"]
    need(machine["cpu"] == base["cpu"] and "EPYC" in machine["cpu"] and
         machine["cpu_max"] == base["cpu_max"], "local VM validation requires the calibration machine")
    panel = Panel("vm")
    need(set(panel.cells) == {c.key for c in local().cells}, "VM panel changed since freeze")
    identity = verify_binary(bins)
    inputs = manifest()
    for name in VALIDATION:
        check(data/inputs[name]["filename"], inputs[name])
    out.mkdir(parents=True)
    tasks = list(schedule())
    write(out/"experiment.json", dict(seal=panel.seal, machine=machine, build=identity, seed=SEED,
                                    blocks=REPEATS, warm=VM_WARM, timed=VM_TIMED,
                                    trials=len(tasks), schedule_sha256=sha(compact(tasks).encode())))
    known = {}
    with (out/"exact.jsonl").open("x") as f:
        for c in cells():
            for layout in LAYOUTS:
                info = execute(bins, data, c, layout, inputs[c.corpus], checking=True)
                need(known.setdefault(c.corpus, info["hash"]) == info["hash"], "arm disagreement")
                known[c.key, layout] = info
                print(compact(dict(key=c.key, layout=layout, result=info)), file=f, flush=True)
    print(f"Exact SHA-256 verified in both layouts for {len(cells())} calls", flush=True)
    t0 = time.monotonic_ns()
    first = before = cpu_stat()
    with (out/"trials.jsonl").open("x") as f:
        for i, task in enumerate(tasks):
            c = Cell.decode(task["key"])
            layout = task["layout"]
            result = execute(bins, data, c, layout, inputs[c.corpus], same=task["aa"])
            valid_result(result, c.key, known[c.key, layout])
            after = cpu_stat()
            usage = {k: after.get(k, 0)-before.get(k, 0) for k in ("nr_throttled", "throttled_usec")}
            print(compact(dict(task, step=i, result=result, quota=usage)), file=f, flush=True)
            before = after
            if (i+1) % 400 == 0:
                print(i+1, "of", len(tasks), flush=True)
    write(out/"completion.json", dict(measurement_ns=time.monotonic_ns()-t0,
                                      usage={k: before[k]-v for k, v in first.items()},
                                      sha256={k: sha((out/k).read_bytes()) for k in
                                              ("experiment.json", "exact.jsonl", "trials.jsonl")}))
    exact, data = load(out, panel)
    print("validation complete", len(exact), len(data), flush=True)


def load(directory: Path, panel):
    meta = read(directory/"experiment.json")
    completion = read(directory/"completion.json")
    for k in ("experiment.json", "exact.jsonl", "trials.jsonl"):
        need(sha((directory/k).read_bytes()) == completion["sha256"][k], "VM receipt changed")
    tasks = list(schedule())
    need(meta["seal"] == panel.seal and meta["build"]["pin"] == PIN and
         meta["trials"] == len(tasks) and meta["schedule_sha256"] == sha(compact(tasks).encode()),
         "wrong experiment identity")
    inputs = manifest()
    exact = {}
    hashes = {}
    for row in records(directory/"exact.jsonl"):
        c = Cell.decode(row["key"])
        key = c.key, row["layout"]
        info = row["result"]
        need(key not in exact and info["sha256"] == inputs[c.corpus]["raw_sha256"] and
             info["out_bytes"] == inputs[c.corpus]["raw_bytes"] and
             hashes.setdefault(c.corpus, info["hash"]) == info["hash"], "failed exactness audit")
        exact[key] = info
    need(exact.keys() == {(c.key, layout) for c in cells() for layout in LAYOUTS}, "incomplete exactness")
    trials = list(records(directory/"trials.jsonl"))
    for i, (task, trial) in enumerate(zip(tasks, trials, strict=True)):
        need(i == trial["step"] and all(task[k] == trial[k] for k in task), "wrong trial order")
        valid_result(trial["result"], trial["key"], exact[task["key"], task["layout"]])
    return exact, trials


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    cmds = parser.add_subparsers(required=True)
    a = cmds.add_parser("build")
    a.add_argument("directory", type=Path)
    a.set_defaults(action=build)
    b = cmds.add_parser("collect")
    b.add_argument("bins", type=Path)
    b.add_argument("data", type=Path)
    b.add_argument("out", type=Path)
    b.set_defaults(action=collect)
    args = vars(parser.parse_args())
    args.pop("action")(**args)
