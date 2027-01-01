"""THP allocations include unrelated processes. smaps belongs to the tested child."""

import os
import subprocess as sp
import sys
from pathlib import Path

lab = Path(os.environ["LAB"])
root = lab.parent / "corpus"
os.sched_setaffinity(0, range(4))


def counter():
    """Read machine-wide 2 MiB anonymous fault allocations."""
    return int(
        Path(
            "/sys/kernel/mm/transparent_hugepage/hugepages-2048kB/stats/anon_fault_alloc"
        ).read_text()
    )


arms = sys.argv[1:]
for arm in arms:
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
            "research/fresh/mapping.rs",
            "-o",
            lab / (arm + "-map"),
        ],
        check=True,
    )
print(
    "file workers disabled trial arm len capacity interior rss_kib anon_huge_kib hg_vmas system_fault_alloc",
    flush=True,
)
for name in ["wd-256", "silesia"]:
    for n in [4, 20]:
        for i in range(5):
            off = i == 4
            for arm in arms if i % 2 == 0 else arms[::-1]:
                cmd = ([lab / "disable"] if off else []) + [
                    lab / (arm + "-map"),
                    root / (name + ".gz"),
                    str(n),
                    root / (name + ".raw"),
                ]
                before = counter()
                out = sp.check_output(cmd, text=True).strip()
                print(name, n, int(off), i, arm, out, counter() - before, flush=True)
