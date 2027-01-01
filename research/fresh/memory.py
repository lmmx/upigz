"""Standalone cost check. Cold and warm phases each include thread lifecycle."""

import os
import random
import subprocess as sp
from pathlib import Path

lab = Path(os.environ["LAB"])
lib = lab / "hint-D/release/deps"
args = ["rustc", "-O", "--edition=2021", "-C", "target-cpu=x86-64-v3"]
for dep in ("kevy_madvise", "bytemuck"):
    (path,) = lib.glob("lib" + dep + "-*.rlib")
    args += ["--extern", dep + "=" + str(path)]
sp.run([*args, "research/fresh/memory.rs", "-o", lab / "memory"], check=True)
os.sched_setaffinity(0, range(4))
rng = random.Random(648)
cells = [
    (n, t, shape)
    for n in (268385295, 211957760)
    for t in (4, 10, 16, 20)
    for shape in ("stride", "fill")
]
print("bytes workers first pair arm alloc advise cold warm repeat free", flush=True)
for i in range(6):
    rng.shuffle(cells)
    for size, t, shape in cells:
        arms = ["base", "hint"]
        rng.shuffle(arms)
        for arm in arms + arms[::-1]:
            sample = sp.check_output([lab / "memory", str(size), str(t), arm, shape], text=True)
            print(size, t, shape, i, arm, sample.strip(), flush=True)
