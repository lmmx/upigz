"""Archive/replay the calibration trace summaries, PCs and exact assembly used by MCA."""
from __future__ import annotations

import argparse
import gzip
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

from .inputs import sha, write
from .observe import binary, compact, need
from .trace import JOBS, build_chains, disasm, intel, project


def pcs(s):
    for line in s.splitlines():
        if line.startswith("window "):
            yield from json.loads(line.split(" ", 1)[1])


def archive(bins: Path, spool: Path, path: Path, jobs=JOBS):
    exe = binary(bins, "default")
    tables = {"att": disasm(exe), "intel": intel(exe)}
    rows = {f"{name}.{route}": (spool / f"{name}.{route}").read_text() for name, route in jobs}
    used = sorted({x for row in rows.values() for x in pcs(row)})
    data = {"schema": "cfar-executed-windows-1", "kernel_sha256": sha(exe.read_bytes()),
            "valgrind": subprocess.check_output(["valgrind", "--version"], text=True).strip(),
            "paths": rows, "code": {k: {str(x): table[x] for x in used} for k, table in tables.items()}}
    with path.open("xb") as f:
        with gzip.GzipFile(filename="", fileobj=f, mode="wb", mtime=0) as dest:
            dest.write(compact(data).encode())


def replay(path: Path, mca: str, output: Path, jobs=JOBS):
    data = json.loads(gzip.decompress(path.read_bytes()))
    need(data["schema"] == "cfar-executed-windows-1" and
         set(data["paths"]) == {f"{k}.{r}" for k, r in jobs}, "incomplete traces")
    tables = {k: {int(pc): asm for pc, asm in v.items()} for k, v in data["code"].items()}
    result = {"mca": subprocess.check_output([mca, "--version"], text=True).splitlines()[0],
              "valgrind": data["valgrind"], "kernel_sha256": data["kernel_sha256"], "rows": []}
    with tempfile.TemporaryDirectory() as td:
        tmp = Path(td)
        build_chains(tmp)
        for name, route in jobs:
            print("project", name, route, flush=True)
            f = tmp/"trace"
            f.write_text(data["paths"][name+"."+route])
            result["rows"].append(dict(corpus=name, route=route, digest=sha(f.read_bytes()),
                                       **project(f, tables["att"], mca, tables["intel"], tmp/"chains")))
    write(output, result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--capture", nargs=2, type=Path, metavar=("PROBES", "SPOOL"))
    p.add_argument("--mca", default=shutil.which("llvm-mca-19") or "llvm-mca")
    args = p.parse_args()
    if args.capture:
        archive(*args.capture, args.archive)
    replay(args.archive, args.mca, args.output)
