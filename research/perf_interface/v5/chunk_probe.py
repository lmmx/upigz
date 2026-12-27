"""Independent post-freeze VM check of the W6 streaming chunk reversal. No price fitting."""
from __future__ import annotations

import argparse
import gzip
import json
import os
import random
import shutil
import struct
import subprocess
import tarfile
import tempfile
import time
import zlib
from itertools import product
from pathlib import Path

from .calibrate import LAYOUTS, host
from .design import STREAM, VM_TIMED, W6, Cell
from .frozen import verify
from .inputs import EVIDENCE, MIB, PIN, ROOT, check, describe, generate, manifest, read, sha, write
from .observe import compact, need
from .validate_vm import W6_SHA, command, cpu_stat, valid_result, verify_binary

ORIGINAL = ("test5-dictionary", "test5-events", "test5-interleave", "test5-noise", "test5-object")
SEEDS = (15227, 17239, 21757)
KINDS = ("ordinary", "immediate", "delayed", "tokens")
BLOCKS, ORDER = 16, 150187
CONTROLS = tuple(f"{kind}-{seed}" for seed in SEEDS for kind in KINDS)
LABELS = ORIGINAL+CONTROLS
SIZES, BUILDS = (256, 1024), ("reference", "report")
CELLS = tuple(product(LABELS, LAYOUTS, SIZES, BUILDS))
FIELDS = ("finder_us", "c0_us", "cv_waits", "cv_wakes", "notify_all_calls", "chunks_kept",
          "fp_recoveries", "direct_c0_chunks", "extinct_chunks", "extinct_by_stored", "prefix_bytes",
          "tail_bytes", "tok_bytes", "members", "spawned_workers_max")


def encode(raw, kind):
    """Change the position of the first >=32 KiB block without moving any 64 KiB stripe."""
    need(kind in KINDS and len(raw) == 6*MIB, "wrong control")
    if kind == "ordinary":
        return gzip.compress(raw, compresslevel=0, mtime=0)
    gz = bytearray.fromhex("1f8b08000000000000ff")
    pos = 0
    for i in range(96):
        trigger = kind == "immediate" or (kind == "delayed" and i % 4 == 2)
        sizes = (32768, 32758) if trigger else (32763, 32763)
        for j, n in enumerate(sizes):
            gz.extend(struct.pack("<BHH", int(i == 95 and j == 1), n, n ^ 65535))
            gz.extend(raw[pos:pos+n])
            pos += n
        need(len(gz) == 10+(i+1)*65536, "moved stripe")
    gz.extend(struct.pack("<II", zlib.crc32(raw[:pos]), pos))
    need(pos == 6*MIB-960 and gzip.decompress(gz) == raw[:pos], "stored encoding")
    return bytes(gz)


def controls():
    for seed in SEEDS:
        raw = generate("stored", seed, 6)
        for kind in KINDS:
            yield f"{kind}-{seed}", encode(raw, kind)


def make_data(root, data):
    inputs = manifest()
    result = {k: check(data/inputs[k]["filename"], inputs[k]) for k in ORIGINAL}
    for name, gz in controls():
        path = root/(name+".gz")
        path.write_bytes(gz)
        result[name] = describe(path, "diagnostic")
    return result


def schedule():
    rng = random.Random(ORDER)
    for b in range(0, BLOCKS, 2):
        # Interleave sizes and binaries on one file. Reverse the entire block on the next pass.
        files = list(LABELS)
        rng.shuffle(files)
        seq = []
        for k in files:
            items = [cell for cell in CELLS if cell[0] == k]
            rng.shuffle(items)
            seq.extend(items)
        for offset, block in enumerate((seq, reversed(seq))):
            for name, layout, kib, binary in block:
                yield dict(block=b+offset, name=name, layout=layout, kib=kib, binary=binary)


def expose(text):
    """Preserve the decoder and every clock boundary. Retain stats only after each call."""
    need(sha(text.encode()) == W6_SHA, "unexpected W6 child")
    values = ", ".join("st."+field+" as u64" for field in FIELDS)
    replacements = [
        ("let mut pools = Pools::default();",
         f"let mut phases = [[0u64; {len(FIELDS)}]; {VM_TIMED}];\n            let mut pools = Pools::default();"),
        ("                run_stream(\n                    d.arm, &padded, len, d.threads, d.chunk, &mut sink, &mut pools,",
         "                let (_, st) = run_stream(\n                    d.arm, &padded, len, d.threads, d.chunk, &mut sink, &mut pools,"),
        ("calls.push((api, u));", "calls.push((api, u));\n                    phases[i - w] = ["+values+"];"),
        ('.expect("decode, hashed");', '.expect("decode, hashed");\n            eprintln!("{phases:?}");')]
    for before, after in replacements:
        need(text.count(before) == 1, "ambiguous driver edit")
        text = text.replace(before, after)
    return text


def build(destination):
    reference = read(ROOT/"v5/reference_builds.json")["w6"]
    destination.mkdir(parents=True)
    meta = dict(pin=PIN, rustc=subprocess.check_output(["rustc", "-Vv"], text=True).strip(), binaries={})
    need(meta["rustc"] == reference["rustc"], "wrong Rust toolchain")
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        archive = root/"code.tar"
        subprocess.run(["git", "archive", "-o", archive, PIN, "research/integration_candidate",
                        "research/w5_candidate", "research/w6_retained", "bench/physical_w6/child"],
                       cwd=ROOT.parents[1], check=True)
        with tarfile.open(archive) as source:
            source.extractall(root, filter="data")
        child = root/"bench/physical_w6/child"
        main = child/"src/main.rs"
        main.write_text(expose(main.read_text()))
        meta.update(source_sha256=sha(main.read_bytes()), reference_sha256=W6_SHA)
        for layout in LAYOUTS:
            flags = reference["binaries"][layout]["flags"]
            env = dict(os.environ, RUSTFLAGS=flags)
            env.pop("CARGO_ENCODED_RUSTFLAGS", None)
            target = root/"target"/layout
            subprocess.run(["cargo", "build", "--release", "--offline", "--locked", "--target-dir", target],
                           env=env, cwd=child, check=True)
            exe = destination/("report_"+layout)
            shutil.copy2(target/"release/child", exe)
            meta["binaries"][layout] = dict(sha256=sha(exe.read_bytes()), flags=flags)
    write(destination/"report.json", meta)


def run_once(exe, spec, identity, path, exact):
    name, layout, kib, binary = spec
    cell = Cell(name, W6, 4, kib, STREAM)
    need(spec in CELLS and cell.path(identity["gz_bytes"]) == W6, "off-grid diagnostic")
    env = dict(os.environ)
    env.pop("PHYSICAL_SHA256", None)
    if exact:
        env["PHYSICAL_SHA256"] = "1"
    cmd = command(exe, cell, False, path, identity["raw_bytes"], exact)
    start = time.monotonic_ns()
    child = subprocess.run(cmd, env=env, capture_output=True, text=True, check=True)
    r = json.loads(child.stdout)
    r["process_ns"] = time.monotonic_ns()-start
    if exact:
        need(r["sha256"] == identity["raw_sha256"] and r["out_bytes"] == identity["raw_bytes"]
             and r["path"] == "HighThread", "wrong diagnostic output")
        return {k: r[k] for k in ("sha256", "hash", "out_bytes", "path", "chunks_kept", "fp_recoveries", "direct_c0")}
    if binary == "report":
        r["phases"] = json.loads(child.stderr)
    else:
        need(not child.stderr, "unexpected reference diagnostics")
    return r


def collect(ref, report, data, out):
    machine = read(EVIDENCE/"calibration/calibration.json")["host"]
    need(host() == machine and "EPYC" in machine["cpu"], "only on the matching analysis VM")
    baseline = verify_binary(ref)
    other = read(report/"report.json")
    need(baseline == read(ROOT/"v5/reference_builds.json")["w6"] and other["pin"] == PIN
         and other["reference_sha256"] == W6_SHA and other["rustc"] == baseline["rustc"], "wrong build")
    for layout in LAYOUTS:
        need(sha((report/("report_"+layout)).read_bytes()) == other["binaries"][layout]["sha256"] and
             other["binaries"][layout]["flags"] == baseline["binaries"][layout]["flags"], "wrong reporting child")
    seal = verify()
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as td:
        controls_dir = Path(td)
        inputs = make_data(controls_dir, data)
        write(out/"run.json", dict(host=machine, inputs=inputs, blocks=BLOCKS, seed=ORDER, fields=FIELDS,
                                    script_sha256=sha(Path(__file__).read_bytes()), seal=seal, reference=baseline,
                                    report=other, schedule_sha256=sha(compact(list(schedule())).encode())))

        def invoke(spec, exact):
            name, layout, _, binary = spec
            path = (data if name in ORIGINAL else controls_dir)/inputs[name]["filename"]
            exe = (ref if binary == "reference" else report)/(binary+"_"+layout)
            return run_once(exe, spec, inputs[name], path, exact)

        known = {}
        with (out/"exact.jsonl").open("x") as f:
            for spec in CELLS:
                r = invoke(spec, True)
                known[spec] = r
                print(compact(dict(cell=spec, result=r)), file=f, flush=True)
        print(len(known), "exact controls", flush=True)
        before = cpu_stat()
        with (out/"samples.jsonl").open("x") as f:
            for i, task in enumerate(schedule()):
                spec = tuple(task[k] for k in ("name", "layout", "kib", "binary"))
                result = invoke(spec, False)
                after = cpu_stat()
                valid_result(result, Cell(spec[0], W6, 4, spec[2], STREAM).key, known[spec])
                print(compact(dict(task, result=result, throttled_us=after["throttled_usec"]-before["throttled_usec"])),
                      file=f, flush=True)
                before = after
                if (i+1) % len(CELLS) == 0:
                    print("block", 1+i//len(CELLS), flush=True)
    write(out/"completion.json", {k: sha((out/k).read_bytes()) for k in ("run.json", "samples.jsonl", "exact.jsonl")})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    commands.add_parser("build").add_argument("output", type=Path)
    trial = commands.add_parser("collect")
    for key in ("reference", "report", "data", "output"):
        trial.add_argument(key, type=Path)
    args = parser.parse_args()
    if args.mode == "build":
        build(args.output)
    else:
        collect(args.reference, args.report, args.data, args.output)
