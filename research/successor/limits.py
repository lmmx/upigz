"""Check fallible allocation in the released and review CLIs. No timing samples."""

import csv
import json
from pathlib import Path
import resource
import subprocess
import sys

from binaries import digest, binaries
from identity import inspect

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1] / "bench/qual_group"))
from protocol import CORPORA


def check(root):
    """Retain every limit and exit. Reject any abort, silent error or output in test mode."""
    programs = [root / "guard" / "upigz-base", root / "guard-review" / "upigz-cand"]
    original = json.loads((here / "data/identity.json").read_text())["guard/upigz-cand"]
    pins = json.loads((here / "data/binaries.json").read_text())
    assert pins["guard/upigz-base"]["sha256"] == binaries()["guard/upigz-base"]
    assert inspect(programs[0])[".text"]["sha256"] == pins["guard/upigz-base"]["text_sha256"]
    assert inspect(programs[1]) == original["equal"]
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow(["corpus", "threads", "address_mib", "arm", "exit", "stderr"])
    ok = True
    mib = 1 << 20
    for corpus, spec in CORPORA.items():
        path = root / "corpus" / (corpus + ".gz")
        assert digest(path) == spec["gzip_sha256"]
        for workers in (1, 4, 10, 16, 20):
            for extra in (3, 12, 28, 64):
                limit = (path.stat().st_size + mib - 1) // mib + extra

                def restrict(n=limit * mib):
                    resource.setrlimit(resource.RLIMIT_AS, (n, n))

                for arm, binary in zip(("base", "review"), programs, strict=True):
                    r = subprocess.run(
                        [binary, "-t", "-p", str(workers), path.name],
                        cwd=path.parent,
                        env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"},
                        capture_output=True,
                        preexec_fn=restrict,
                        timeout=30,
                    )
                    msg = r.stderr.decode().strip()
                    out.writerow([corpus, workers, limit, arm, r.returncode, msg])
                    ok &= r.stdout == b"" and (
                        (r.returncode == 0 and not msg)
                        or (r.returncode == 1 and bool(msg) and "panicked" not in msg)
                    )
    assert ok


if __name__ == "__main__":
    assert __debug__
    check(Path(sys.argv[1]).resolve())
