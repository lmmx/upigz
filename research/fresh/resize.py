"""Test an unmodified return value, plus a 64 KiB leading member causing a spill."""

import os, gzip, subprocess as sp, resource, re, json
from pathlib import Path

lab = Path(os.environ["LAB"])
root = lab.parent / "corpus"
os.sched_setaffinity(0, range(4))


def compile_driver(arm):
    """Use the exact D library under test."""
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
            "research/fresh/resize.rs",
            "-o",
            lab / (arm + "-resize"),
        ],
        check=True,
    )


for arm in ["base", "hint", "share"]:
    compile_driver(arm)
for file in ("wd-256", "silesia"):
    plain = (root / (file + ".raw")).read_bytes()
    first = b"x" * 65536
    concat = lab / "concat.gz"
    path = root / (file + ".gz")
    concat.write_bytes(gzip.compress(first, mtime=0) + path.read_bytes())
    for mode in ["grow", "concat"]:
        for limited in [False, True] if mode == "grow" else [False]:
            for arm in ["base", "hint", "share"]:
                trace = lab / "remap.trace"
                cmd = [lab / (arm + "-resize"), path if mode == "grow" else concat, mode]
                if not limited:
                    cmd = ["strace", "-o", trace, "-e", "trace=mremap,madvise", *cmd]
                with sp.Popen(cmd, stdin=sp.PIPE, stdout=sp.PIPE) as p:
                    info = p.stdout.readline().decode().strip().split()
                    assert info[0] == "decoded", info
                    if limited:
                        cap = (int(info[3]) + 8192) * 1024
                        resource.prlimit(p.pid, resource.RLIMIT_AS, (cap, cap))
                    after = []
                    if mode == "grow":
                        p.stdin.write(b"go\n")
                        p.stdin.flush()
                        after = p.stdout.readline().decode().strip().split()
                        assert after[0] in ["moved", "same", "refused"]
                    got = p.stdout.read()
                    assert p.wait() == 0 and got == (plain if mode == "grow" else first + plain)
                ev = (
                    []
                    if limited
                    else [
                        re.sub(r"0x[0-9a-f]+", "PTR", s)
                        for s in trace.read_text().splitlines()
                        if "mremap(" in s or "MADV_HUGEPAGE" in s
                    ]
                )
                print(json.dumps([file, mode, limited, arm, info, after, ev]), flush=True)
