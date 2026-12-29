"""VM-only UBSan smoke and counter-corruption review of the composed queue paths."""

import fcntl
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import interface as spec
from stable.signal import vm


def corruptions(family, raw):
    for index in [1, 5, 8, 9, 10, 11, 12, 13, 14]:
        bad = raw.copy()
        bad[index] = 0 if index in [1, 10] else bad[index] + 1
        if family == "queue" and index == 13:
            bad[index] = raw[0] + 1
        yield index, bad


def smoke(directory, family, modes):
    exe = directory / family
    flags = ["-std=gnu11", "-Wall", "-Wextra", "-Werror", "-pthread", "-O2",
             "-fsanitize=undefined", "-fno-sanitize-recover=all"]
    subprocess.run(["gcc", *flags, ROOT / spec.SOURCES[family], "-o", exe], check=True)
    passed = rejected = 0
    for mode in modes:
        for n in (1, 3, 20):
            for tours in ([0, 1] if family == "mix" else [0]):
                case = spec.Case(family, mode, n, 19, 2*n, n, 173, tours)
                for arm in case.arms():
                    r = subprocess.run([exe, *case.args(arm, [])], check=True, text=True,
                                       capture_output=True, timeout=10)
                    vm.require(not r.stderr, r.stderr)
                    raw = list(map(int, r.stdout.split()))
                    row = case.parse(arm, [], raw)["run"]
                    vm.require(row["jobs"] == 2*n and len(row["claims"]) == n, "shape")
                    passed += 1
                    for index, bad in corruptions(family, raw):
                        try:
                            case.parse(arm, [], bad)
                        except ValueError:
                            rejected += 1
                            continue
                        raise ValueError(f"accepted altered field {index}, {case.key()}, {arm}")
    print(family, passed, "children,", rejected, "counter corruptions rejected")
    return passed, rejected


if __name__ == "__main__":
    vm.vm()
    with tempfile.TemporaryDirectory() as tmp, open("/tmp/cfarbench", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        m = smoke(Path(tmp), "mix", ["single", "outside", "inside", "allocate"])
        q = smoke(Path(tmp), "queue", ["signal", "broadcast"])
        vm.require(m == (48, 432) and q == (18, 162), "review coverage")
