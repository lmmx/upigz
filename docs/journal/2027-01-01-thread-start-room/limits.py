"""Launch two upigz commands under limits on address space, alternating, and count how each ends.

    python3 limits.py BASE FIXED OUT.csv FILE.gz...

Nothing is timed. The launches counted are -t, which checks each member's CRC-32 and length. One more in
each cell writes its output, which is compared with gzip's.
"""

import collections
import csv
import hashlib
import resource
import subprocess
import sys

THREADS = [2, 4, 10, 16, 20]
MIB = [44, 48, 51, 55, 60, 70, 78, 100, 140, 200, 300, 500, 900, 1500, 3000]
LAUNCHES = 20


def limited(mib):
    def set_limit():
        resource.setrlimit(resource.RLIMIT_AS, (mib << 20, mib << 20))
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

    return set_limit


def launch(exe, threads, mib, path, test=True):
    cmd = [exe, *(["-t"] if test else []), "-p", str(threads), path]
    p = subprocess.run(cmd, capture_output=True, preexec_fn=limited(mib), timeout=300)
    end = {0: "ok", 1: "error"}.get(p.returncode, "abort")
    return end, hashlib.sha256(p.stdout).hexdigest()


def main():
    base, fixed, out, *files = sys.argv[1:]
    arms = {"base": base, "fixed": fixed}
    with open(out, "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow("file threads mib arm ok error abort wrong_output".split())
        for path in files:
            plain = subprocess.run(["gzip", "-dc", path], capture_output=True, check=True).stdout
            want = hashlib.sha256(plain).hexdigest()
            del plain
            for threads in THREADS:
                for mib in MIB:
                    ends = {a: collections.Counter() for a in arms}
                    for i in range(LAUNCHES):
                        for a in list(arms) if i % 2 else reversed(list(arms)):
                            ends[a][launch(arms[a], threads, mib, path)[0]] += 1
                    for a, c in ends.items():
                        end, got = launch(arms[a], threads, mib, path, test=False)
                        wrong = int(end == "ok" and got != want)
                        row = [
                            path.split("/")[-1],
                            threads,
                            mib,
                            a,
                            c["ok"],
                            c["error"],
                            c["abort"],
                        ]
                        w.writerow([*row, wrong])
                    f.flush()


main()
