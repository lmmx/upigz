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
from functools import cache
from pathlib import Path

from i9_calibration.build_child import FLAGS, JCC

from .calibrate import LAYOUTS, host
from .design import CALL, HUGE, M0, REPEATS, SEEDS, STREAM, STUDIES, VM_TIMED, VM_WARM, Cell
from .design import experiment, is_replica, w3_plan
from .frozen import Panel, records
from .inputs import EVIDENCE, PIN, ROOT, check, manifest, read, sha, write
from .observe import compact, need


W3_SHA = "28a6d2c4e2a673c18a1f4e312605b1978bdded0d4a66dd2be711b1cd334b9dd0"
W6_SHA = "3cd65fd9d3bf7509dc88a7c45a4b64cc0a2106d063eccca7432e61693aea3e27"


def build(directory: Path, study="vm"):
    """Unmodified release child and crates. Keep the workload isolated from the source tree."""
    directory.mkdir(parents=True)
    meta = dict(pin=PIN, rustc=subprocess.check_output(["rustc", "-Vv"], text=True).strip(), binaries={})
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        archive = root/"sources.tar"
        child_path = "bench/physical/child" if study == "matched_w3" else "bench/physical_w6/child"
        subprocess.run(["git", "archive", "-o", archive, PIN, "research/integration_candidate",
                        "research/w5_candidate", "research/w6_retained", child_path],
                       check=True, cwd=ROOT.parents[1])
        with tarfile.open(archive) as f:
            f.extractall(root, filter="data")
        child = root/child_path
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


@cache
def cells(study="vm"):
    return tuple(sorted({c.call for c in experiment(study).cells}))


def schedule(study="vm"):
    """Within a corpus and mode, mirror each shuffled block and reverse the order of layouts."""
    groups = defaultdict(list)
    for c in cells(study):
        groups[c.corpus, c.boundary].append((c, False))
        if is_replica(study, c):
            groups[c.corpus, c.boundary].append((c, True))
    need(REPEATS % 2 == 0, "unpaired design")
    rng = random.Random(SEEDS[study])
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


@cache
def repetitions(study, cell):
    if cell.fresh:
        return 0, 1
    if study == "matched_w3":
        how, = [p["how"] for p in w3_plan()["panels"] if p["mode"] == "stream" and
                p["corpus"] == cell.corpus and p["threads"] == cell.t]
        return tuple(map(int, how.split("/")))
    return VM_WARM, VM_TIMED


def command(exe, cell, same, path, n, checking, study="vm"):
    warm, timed = (1, 1) if checking else repetitions(study, cell)
    spec = f"{warm}/{timed}" if cell.stream else "madv_hugepage" if cell.thp else "calloc_4k"
    arm = "same" if same else "cand"
    if study == "matched_w3":
        arm = "ctrl" if cell.decoder == M0 else arm
    else:
        spec = f"{spec},{cell.spec},{cell.spec}"
    return [exe, "stream" if cell.stream else "oneshot", arm, spec,
            str(cell.t), str(cell.kib), path, str(n)]


def execute(bins, data, cell, layout, meta, same=False, checking=False, study="vm"):
    need(cell in cells(study) and cell.boundary in (STREAM, CALL, HUGE) and 1 <= cell.t <= 4 and
         (not same or is_replica(study, cell)) and layout in LAYOUTS and
         (not cell.thp or study == "matched_w3"),
         "outside VM design")
    exe = bins/("reference_"+layout)
    cmd = command(exe, cell, same, data/meta["filename"], meta["raw_bytes"], checking, study)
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


def valid_result(r, key, expected, study="vm"):
    cell = Cell.decode(key)
    need(r["hash"] == expected["hash"] and r["out_bytes"] == expected["out_bytes"],
         "timed process output changed")
    warm, nr = repetitions(study, cell)
    for name in ("api_ms", "minflt", "cpu_ms", "nivcsw", "warm_ms"):
        count = nr if name != "warm_ms" else warm
        need(len(r[name]) == count and all(math.isfinite(x) and x >= 0 for x in r[name]),
             "wrong trial length or negative observation")
    need(min(r["api_ms"]) > 0 and min(r["cpu_ms"]) > 0 and r["process_ns"] > 0
         and math.isfinite(r["drop_ms"]) and (r["drop_ms"] == 0 if cell.stream else r["drop_ms"] >= 0),
         "invalid trial clock or release")


def verify_binary(bins, study="vm"):
    meta = read(bins/"reference.json")
    need(meta["pin"] == PIN and meta["source_sha256"] == (W3_SHA if study == "matched_w3" else W6_SHA),
         "wrong reference commit or child")
    for layout in LAYOUTS:
        r = meta["binaries"][layout]
        need(r["flags"] == FLAGS+(JCC if layout == "jcc32" else "") and
             r["sha256"] == sha((bins/("reference_"+layout)).read_bytes()), "incorrect binary")
    return meta


def collect(bins: Path, data: Path, out: Path, study="vm"):
    machine = host()
    base = read(EVIDENCE/"calibration/calibration.json")["host"]
    need(machine["cpu"] == base["cpu"] and "EPYC" in machine["cpu"] and
         machine["cpu_max"] == base["cpu_max"], "local VM validation requires the calibration machine")
    need(study in STUDIES, "unknown study")
    panel = Panel(study)
    need(set(panel.cells) == {c.key for c in experiment(study).cells}, "VM panel changed since freeze")
    identity = verify_binary(bins, study)
    inputs = manifest()
    for name in sorted({c.corpus for c in cells(study)}):
        check(data/inputs[name]["filename"], inputs[name])
    out.mkdir(parents=True)
    tasks = list(schedule(study))
    write(out/"experiment.json", dict(seal=panel.seal, machine=machine, build=identity, seed=SEEDS[study],
                                    blocks=REPEATS, study=study,
                                    repetitions={c.key: repetitions(study, c) for c in cells(study)},
                                    trials=len(tasks), schedule_sha256=sha(compact(tasks).encode())))
    known = {}
    with (out/"exact.jsonl").open("x") as f:
        for c in cells(study):
            for layout in LAYOUTS:
                info = execute(bins, data, c, layout, inputs[c.corpus], checking=True, study=study)
                need(known.setdefault(c.corpus, info["hash"]) == info["hash"], "arm disagreement")
                known[c.key, layout] = info
                print(compact(dict(key=c.key, layout=layout, result=info)), file=f, flush=True)
    print(f"Exact SHA-256 verified in both layouts for {len(cells(study))} calls", flush=True)
    t0 = time.monotonic_ns()
    first = before = cpu_stat()
    with (out/"trials.jsonl").open("x") as f:
        for i, task in enumerate(tasks):
            c = Cell.decode(task["key"])
            layout = task["layout"]
            result = execute(bins, data, c, layout, inputs[c.corpus], same=task["aa"], study=study)
            valid_result(result, c.key, known[c.key, layout], study)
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
    study = panel.target
    tasks = list(schedule(study))
    need(meta["study"] == study and meta["blocks"] == REPEATS and meta["seed"] == SEEDS[study] and
         meta["repetitions"] == {c.key: list(repetitions(study, c)) for c in cells(study)} and
         meta["build"]["source_sha256"] == (W3_SHA if study == "matched_w3" else W6_SHA) and
         meta["seal"] == panel.seal and meta["build"]["pin"] == PIN and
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
    need(exact.keys() == {(c.key, layout) for c in cells(study) for layout in LAYOUTS}, "incomplete exactness")
    if study == "matched_w3":
        need(hashes == {k: v["hash"] for k, v in w3_plan()["corpora"].items()}, "wrong W3 hash")
    trials = list(records(directory/"trials.jsonl"))
    for i, (task, trial) in enumerate(zip(tasks, trials, strict=True)):
        need(i == trial["step"] and all(task[k] == trial[k] for k in task), "wrong trial order")
        valid_result(trial["result"], trial["key"], exact[task["key"], task["layout"]], study)
    for k in ("nr_throttled", "throttled_usec"):
        need(sum(row["quota"][k] for row in trials) == completion["usage"][k], "quota counter mismatch")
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
    for sub in (a, b):
        sub.add_argument("--study", choices=STUDIES, default="vm")
    args = vars(parser.parse_args())
    args.pop("action")(**args)
