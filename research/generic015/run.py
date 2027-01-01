"""Linux. Run in scratch, with binaries and data/ prepared as described."""

import csv
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bench"))
from qual_0_1_5.protocol import CORPORA


def cases(stage):
    if stage == "identical":
        yield "silesia", "cli", 4, "v fix-v"
        return
    for corpus in CORPORA:
        if stage == "base":
            for p in [1, 4]:
                for mode in ["stream", "fresh", "cli"]:
                    yield corpus, mode, p, "g v n"
            yield corpus, "cli", 0, "g wheel v"
            for p in [1, 4]:
                yield corpus, "stream", p, "g-j v-j"
        elif stage == "repeat":
            for p in [2, 4]:
                yield corpus, "stream", p, "g v n same"
            yield corpus, "fresh", 1, "g v n same"
            yield corpus, "cli", 0, "g v n wheel"
        elif stage == "profiles":
            yield corpus, "stream", 4, "dep-g one-g fat-g g"
            yield corpus, "stream", 2, "dep-g dep-g-j fat-g dep-v"
        elif stage == "short":
            yield corpus, "stream", 4, "g short-g"
            yield corpus, "stream", 4, "g-j short-g-j"
            yield corpus, "stream", 4, "v short-v"
            yield corpus, "cli", 0, "g short-g"
        elif stage == "registry":
            yield corpus, "stream", 4, "reg-g fix-reg-g dep-g"
        elif stage == "library":
            for p in [2, 4]:
                yield corpus, "stream", p, "dep-g fix-dep-g"
                yield corpus, "stream", p, "dep-g-j fix-dep-g-j"
            yield corpus, "fresh", 4, "dep-g fix-dep-g"
            yield corpus, "stream", 4, "dep-v fix-dep-v"
            yield corpus, "stream", 1, "dep-g fix-dep-g"
        elif stage == "packaged":
            for arm in ["g", "v", "g-j", "n"]:
                yield corpus, "stream", 4, f"{arm} fix-{arm}"
            yield corpus, "fresh", 4, "g fix-g"
            yield corpus, "cli", 0, "g fix-g"
            yield corpus, "cli", 4, "v fix-v"
        elif stage == "dep":
            for p in [1, 4]:
                yield corpus, "stream", p, "dep-g dep-v"
        elif stage == "isa":
            for p in [1, 4]:
                yield corpus, "stream", p, "g b a ab m v"
        else:
            raise ValueError(stage)


def invoke(case, arm, check):
    corpus, mode, p, _ = case
    raw = Path("data") / ("wd-256.json" if corpus == "wd-256" else corpus)
    gz = str(raw) + ".gz"
    os.sched_setaffinity(0, {1: {2}, 2: {2, 4}}.get(p, {1, 2, 3, 4}))
    cli = mode == "cli"
    if cli:
        cmd = ["./" + arm] + (["-p", str(p)] if p else []) + [gz]
    else:
        cmd = ["./" + arm + "-api", gz, str(p), mode] + (["check"] if check else [])
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        child = subprocess.Popen(cmd, stdout=out if check else subprocess.DEVNULL, stderr=err)
        _, status, ru = os.wait4(child.pid, 0)
        wall = time.perf_counter_ns() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        err.seek(0)
        msg = err.read()
        if status:
            raise RuntimeError((cmd, status, msg))
        ns = wall
        if not cli:
            n, ns = map(int, msg.split())
            assert n == CORPORA[corpus]["decoded_bytes"]
        if check:
            out.seek(0)
            subprocess.run(["cmp", "-", raw], stdin=out, check=True)
        return ns, wall, ru.ru_maxrss, round(1e6 * (ru.ru_utime + ru.ru_stime)), ru.ru_minflt


def main():
    stage, reps = sys.argv[1:]
    if stage == "identical":
        assert os.path.samefile("v", "fix-v")
    rng = random.Random(1515)
    cells = list(cases(stage))
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow("corpus mode p round order arm ns wall_ns peak_kib cpu_us minflt".split())
    orders = {}
    for r in range(int(reps) + 1):
        rng.shuffle(cells)
        for case in cells:
            arms = case[-1].split()
            if stage not in {"base", "dep", "isa"} and r:
                if (r - 1) % len(arms) == 0:
                    rng.shuffle(arms)
                    orders[case] = arms
                arms = orders[case]
                j = (r - 1) % len(arms)
                arms = arms[j:] + arms[:j]
            else:
                rng.shuffle(arms)
            for k, arm in enumerate(arms):
                writer.writerow([*case[:3], r, k, arm, *invoke(case, arm, r == 0)])
                sys.stdout.flush()


if __name__ == "__main__":
    main()
