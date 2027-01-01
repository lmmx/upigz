"""Public write recovery and constrained-memory checks, outside the timing programme."""

import argparse
import gzip
import itertools
import json
import os
from pathlib import Path
import resource
import shutil
import subprocess
import tempfile

from screen import CORPORA, ROOT, digest, need

HERE = Path(__file__).resolve().parent
ENV = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}


def compile_probe(work, arm, layout, probe):
    """Link a safe public caller against the measured library."""
    target = work / f"cargo-{arm}-{layout}/release"
    out = work / f"bin/{probe}-{arm}-{layout}"
    if probe in ("memory", "capacity"):
        src = HERE / "memory.rs"
    elif probe == "overlap":
        src = HERE / "overlap.rs"
    else:
        src = work / "writers.rs"
        orig = (ROOT / "research/decode_budget/writers.rs").read_text()
        old = "for t in [4, 10, 20]"
        need(orig.count(old) == 1, old)
        src.write_text(orig.replace(old, "for t in [1, 4, 10, 16, 20]"))
    flags = ["-C", "target-cpu=x86-64-v3"]
    if layout == "j":
        flags += [
            "-C",
            "llvm-args=-x86-align-branch-boundary=32",
            "-C",
            "llvm-args=-x86-align-branch=jcc+fused+jmp",
        ]
    subprocess.run(
        [
            "rustc",
            "--edition=2021",
            "-O",
            *flags,
            "-C",
            "lto=fat",
            "-C",
            "codegen-units=1",
            "-L",
            f"dependency={target}/deps",
            "--extern",
            f"upigz={target}/libupigz.rlib",
            src,
            "-o",
            out,
        ],
        check=True,
    )
    return out


def limit(mib):
    """Return the child setup function for this address space cap."""

    def child():
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        resource.setrlimit(resource.RLIMIT_AS, (mib << 20, mib << 20))

    return child


def compare(files, path, partial):
    """Compare a complete output or the exposed prefix of a failed call."""
    left = path.stat().st_size
    with path.open("rb") as seen:
        for file in files:
            with file.open("rb") as src:
                while chunk := src.read(1 << 20):
                    if partial and left < len(chunk):
                        need(seen.read() == chunk[:left], "wrong partial bytes")
                        return
                    need(seen.read(len(chunk)) == chunk, "wrong output")
                    left -= len(chunk)
    need(left == 0, "trailing bytes")


def cells():
    """Cover normal and tight limits, concurrent calls and multiple members."""
    # Include deliberate clean refusals. Apply separate caps to input-only and allocating calls.
    for f in CORPORA:
        for c in ("stream", "fresh", "cli"):
            for t in (1, 4, 10, 16, 20):
                yield (f, c, t, 400 if c == "fresh" else 100)
            for mib in (200, 500, 900, 1500) if c == "fresh" else (44, 51, 78, 300, 900):
                yield (f, c, 20, mib)
        for t, mib in itertools.product((4, 20), (900, 1500)):
            yield (f, "shared", t, mib)
    for c, t in itertools.product(("stream", "fresh", "cli"), (1, 4, 10, 16, 20)):
        yield ("multi", c, t, 1200 if c == "fresh" else 300)


def run(work, names, guards, layouts):
    """Run every requested check with the pinned inputs and callers."""
    corpus = work / "corpus"
    raw = {f: [corpus / (f + ".raw")] for f in CORPORA}
    gz = {f: corpus / (f + ".gz") for f in CORPORA}
    for f in CORPORA:
        need(
            digest(raw[f][0]) == CORPORA[f]["decoded_sha256"]
            and digest(gz[f]) == CORPORA[f]["gzip_sha256"],
            f,
        )
    print(
        json.dumps(
            {
                "arms": {a: (work / "bin" / (a + ".id")).read_text().split() for a in names},
                "layouts": layouts,
                "guards": guards,
            }
        ),
        flush=True,
    )
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        dest = Path(tmp) / "decoded"
        # Final empty member defeats using the last ISIZE as a total size hint.
        with (Path(tmp) / "multi.gz").open("wb") as combined:
            for f in ("wd-256", "silesia"):
                with gz[f].open("rb") as src:
                    shutil.copyfileobj(src, combined)
            combined.write(gzip.compress(b"", mtime=0))
        raw["multi"] = raw["wd-256"] + raw["silesia"]
        gz["multi"] = Path(tmp) / "multi.gz"
        for l in layouts:
            if "writers" in guards:
                for a in names:
                    prog = compile_probe(work, a, l, "writers")
                    log = subprocess.check_output([prog, corpus], env=ENV, text=True, timeout=360)
                    rows = log.splitlines()[1:]
                    need(len(rows) == 60 and all(",true,true," in r for r in rows), "writer check")
                    print(json.dumps(["writers", a, l, digest(prog), rows]), flush=True)
            if "memory" not in guards:
                continue
            probes = {a: compile_probe(work, a, l, "memory") for a in names}
            print(json.dumps(["memory", l, {a: digest(p) for a, p in probes.items()}]), flush=True)
            for f, c, t, mib in cells():
                total = sum(p.stat().st_size for p in raw[f])
                for a in names:
                    if c == "cli":
                        cmd = [work / "bin" / f"{a}-{l}", "-p", str(t), gz[f]]
                    else:
                        cmd = [probes[a], gz[f], c, str(t), str(total)]
                    with dest.open("wb") as output:
                        p = subprocess.run(
                            cmd,
                            stdout=output,
                            stderr=subprocess.PIPE,
                            env=ENV,
                            preexec_fn=limit(mib),
                            timeout=180,
                        )
                    error = p.stderr.decode(errors="replace").strip()
                    row = [a, l, f, c, t, mib, p.returncode, dest.stat().st_size, error]
                    print(json.dumps(row), flush=True)
                    need(p.returncode in (0, 1) and bool(error) == (p.returncode == 1), row)
                    if c == "shared":
                        need(not error and not dest.stat().st_size, row)
                    else:
                        compare(raw[f], dest, p.returncode == 1)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    p.add_argument(
        "--guards", nargs="+", choices=["memory", "writers"], default=["writers", "memory"]
    )
    p.add_argument("--layouts", default="dj")
    a = p.parse_args()
    run(a.work.resolve(), a.arms, a.guards, a.layouts)
