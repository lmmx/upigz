"""Untimed Linux failure screen, children only. Run check.sh first."""

import hashlib
import json
import os
import resource
import subprocess as sp
import sys
from pathlib import Path

lab = Path(os.environ["LAB"])


def build(arm):
    """Link one measured decoder to the constrained process driver."""
    lib = lab / (arm + "-D") / "release"
    sp.run(
        [
            "rustc",
            "--edition=2021",
            "-O",
            "-C",
            "target-cpu=x86-64-v3",
            "-L",
            "dependency=" + str(lib / "deps"),
            "--extern",
            "upigz=" + str(lib / "libupigz.rlib"),
            "research/fresh/pressure.rs",
            "-o",
            lab / (arm + "-pressure"),
        ],
        check=True,
    )


def limit():
    """Apply hard limits to this child alone."""
    resource.setrlimit(resource.RLIMIT_AS, (mib << 20,) * 2)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


arms = ["base", *sys.argv[1:]]
for arm in arms:
    build(arm)
raw = (lab / "own.raw").read_bytes()
digest = hashlib.sha256(raw).hexdigest()
for mode in ("fresh", "stream"):
    for t in (4, 20):
        for mib in (10, 20, 32, 44, 51, 78, 100, 160, 300, 700, 900, 1500, 3000):
            for i in range(3):
                for arm in arms if i % 2 == 0 else arms[::-1]:
                    cmd = [lab / (arm + "-pressure"), lab / "own.gz", str(t), mode]
                    r = sp.run(cmd, capture_output=True, preexec_fn=limit, timeout=60)
                    result = {0: "exact", 2: "oom", 3: "error"}.get(r.returncode, "abort")
                    if r.returncode == 0:
                        assert hashlib.sha256(r.stdout).hexdigest() == digest
                    if mode == "fresh" and r.returncode != 0:
                        assert not r.stdout
                    print(
                        json.dumps(
                            [
                                mode,
                                t,
                                mib,
                                i,
                                arm,
                                result,
                                r.returncode,
                                len(r.stdout),
                                r.stderr.decode(errors="replace")[:512],
                            ]
                        ),
                        flush=True,
                    )
