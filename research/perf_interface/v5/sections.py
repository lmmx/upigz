"""Measure exclusive W6 pipeline intervals in temporary copies on the original VM."""
from __future__ import annotations

import argparse
import os
import random
import shutil
import subprocess
import tarfile
import tempfile
from itertools import product
from pathlib import Path

from . import chunk_probe as cp
from .frozen import verify
from .inputs import EVIDENCE, PIN, ROOT, read, sha, write
from .observe import compact, need
from .validate_vm import cpu_stat, valid_result, verify_binary

SOURCE = ROOT/"v5/checks/sections.rs"
FIELDS = ("span_ns", "held_ns", "drain_ns", "progress_ns", "wait_sum_ns", "visits",
          "late_visits", "commits", "late_commits")
SEED = 150188
NAMES = ("test5-noise", *cp.CONTROLS)
BUILDS = ("reference", "off", "on")
CELLS = tuple(product(NAMES, cp.LAYOUTS, cp.SIZES, BUILDS))


def instrument(pipeline, main):
    """Wrap the state lock only. Keep the same critical sections, predicates, waits and data."""
    def change(text, old, new, n=1):
        need(text.count(old) == n, "source anchor changed "+old)
        return text.replace(old, new)

    main = cp.expose(main)
    main = change(main, "fn main() {", 'fn main() {\n    upigz_w6_retained::pipeline::cfar_observe('
                  'std::env::var("CFAR_W6_TRACE").unwrap() == "1");')
    main = change(main, f"[[0u64; {len(cp.FIELDS)}];", f"[[0u64; {len(cp.FIELDS)+len(FIELDS)}];")
    end = "st."+cp.FIELDS[-1]+" as u64"
    main = change(main, end+"];", end+", "+", ".join("st."+k for k in FIELDS)+"];")

    s = change(pipeline, "pub struct RunStats {", "pub struct RunStats {\n"+
               "".join("    pub "+name+": u64,\n" for name in FIELDS))
    s = change(s, "struct StreamState {", "struct StreamState {\n    visits: Vec<Section>,")
    s = change(s, "    StreamState {\n        starts,", "    StreamState {\n        visits: Vec::with_capacity(256),\n        starts,")
    # The worker, writer and C0 functions borrow the mutex. The enclosing scope owns it.
    front, back = s.split("fn make_initial_stream_state(")
    front = change(front, "shared.lock().unwrap()", "Visit::take(shared)", 16)
    front = change(front, "drain_commits(&mut st)", "st.drain_queue()", 2)
    for cv in ("worker_cv", "writer_cv"):
        front = change(front, cv+".wait(st).unwrap()", "st.park("+cv+")")
    back = change(back, "shared.lock().unwrap()", "Visit::take(&shared)", 2)
    back = change(back, "shared_r.lock().unwrap()", "Visit::take(shared_r)")
    back = change(back, "let t_f = Instant::now();\n            let first_scan_from",
                  "let t_f = Instant::now();\n            let mut cut = t_f;\n            let first_scan_from")
    back = change(back, "                    c0_us_member = t_c0.elapsed().as_micros() as u64;",
                  "                    c0_us_member = t_c0.elapsed().as_micros() as u64;\n"
                  "                    cut = Instant::now();")
    back = change(back, "            stats.finder_us += finder_us_member;",
                  "            let joined = Instant::now();\n            stats.finder_us += finder_us_member;")
    back = change(back, "            let st = shared.into_inner().unwrap();",
                  "            let st = shared.into_inner().unwrap();\n"
                  "            measure_sections(&st.visits, cut, joined, &mut stats);")
    return front+"fn make_initial_stream_state("+back+"\n"+SOURCE.read_text(), main


def build(out):
    reference = read(ROOT/"v5/reference_builds.json")["w6"]
    out.mkdir(parents=True)
    meta = dict(pin=PIN, rustc=subprocess.check_output(["rustc", "-Vv"], text=True).strip(), binaries={})
    need(meta["rustc"] == reference["rustc"], "wrong compiler")
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        archive = root/"code.tar"
        subprocess.run(["git", "archive", "-o", archive, PIN, "research/integration_candidate",
                        "research/w5_candidate", "research/w6_retained", "bench/physical_w6/child"],
                       cwd=ROOT.parents[1], check=True)
        with tarfile.open(archive) as source:
            source.extractall(root, filter="data")
        child = root/"bench/physical_w6/child"
        main, module = child/"src/main.rs", root/"research/w6_retained/src/pipeline.rs"
        a, b = instrument(module.read_text(), main.read_text())
        module.write_text(a)
        main.write_text(b)
        meta.update(module_sha256=sha(a.encode()), driver_sha256=sha(b.encode()))
        for layout in cp.LAYOUTS:
            flags = reference["binaries"][layout]["flags"]
            env = dict(os.environ, RUSTFLAGS=flags)
            env.pop("CARGO_ENCODED_RUSTFLAGS", None)
            target = root/"target"/layout
            subprocess.run(["cargo", "build", "--release", "--offline", "--locked", "--target-dir", target],
                           env=env, cwd=child, check=True)
            exe = out/("sections_"+layout)
            shutil.copy2(target/"release/child", exe)
            meta["binaries"][layout] = dict(sha256=sha(exe.read_bytes()), flags=flags)
    write(out/"sections.json", meta)


def schedule():
    rng = random.Random(SEED)
    for b in range(0, cp.BLOCKS, 2):
        seq = list(CELLS)
        rng.shuffle(seq)
        for offset, block in enumerate((seq, reversed(seq))):
            for name, layout, kib, mode in block:
                yield dict(block=b+offset, name=name, layout=layout, kib=kib, mode=mode)


def collect(ref, probe, data, out):
    machine = read(EVIDENCE/"calibration/calibration.json")["host"]
    need(cp.host() == machine and "EPYC" in machine["cpu"], "original analysis VM required")
    baseline, trace = verify_binary(ref), read(probe/"sections.json")
    need(baseline == read(ROOT/"v5/reference_builds.json")["w6"] and trace["pin"] == PIN
         and trace["rustc"] == baseline["rustc"], "wrong binary records")
    for layout in cp.LAYOUTS:
        need(sha((probe/("sections_"+layout)).read_bytes()) == trace["binaries"][layout]["sha256"]
             and trace["binaries"][layout]["flags"] == baseline["binaries"][layout]["flags"], "wrong binary")
    seal = verify()
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as td:
        temp = Path(td)
        inputs = cp.make_data(temp, data)
        need(inputs == read(EVIDENCE/"chunks/run.json")["inputs"], "different stored controls")
        write(out/"run.json", dict(host=machine, blocks=cp.BLOCKS, seed=SEED, fields=FIELDS, seal=seal,
                                    script_sha256=sha(Path(__file__).read_bytes()), probe_sha256=sha(SOURCE.read_bytes()),
                                    previous=read(EVIDENCE/"chunks/completion.json"), trace=trace, reference=baseline,
                                    schedule_sha256=sha(compact(list(schedule())).encode())))

        def invoke(name, layout, kib, mode, exact):
            path = (data if name in cp.ORIGINAL else temp)/inputs[name]["filename"]
            ref_mode = mode == "reference"
            exe = (ref if ref_mode else probe)/(("reference_" if ref_mode else "sections_")+layout)
            spec = name, layout, kib, "reference" if ref_mode else "report"
            os.environ["CFAR_W6_TRACE"] = str(int(mode == "on"))
            return cp.run_once(exe, spec, inputs[name], path, exact)

        known = {}
        with (out/"exact.jsonl").open("x") as f:
            for spec in CELLS:
                result = invoke(*spec, True)
                known[spec] = result
                print(compact(dict(cell=spec, result=result)), file=f, flush=True)
        print(len(known), "exact checks", flush=True)
        before = cpu_stat()
        with (out/"samples.jsonl").open("x") as f:
            for i, task in enumerate(schedule()):
                spec = tuple(task[k] for k in ("name", "layout", "kib", "mode"))
                result = invoke(*spec, False)
                after = cpu_stat()
                valid_result(result, cp.Cell(spec[0], cp.W6, 4, spec[2], cp.STREAM).key, known[spec])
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
    for key in ("reference", "probe", "data", "output"):
        trial.add_argument(key, type=Path)
    args = parser.parse_args()
    if args.mode == "build":
        build(args.output)
    else:
        collect(args.reference, args.probe, args.data, args.output)
