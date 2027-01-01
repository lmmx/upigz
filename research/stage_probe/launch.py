"""Parent clock, inside the optional scheduler recorder, outside the decoder process."""

import json
import os
import resource
import subprocess
import sys
import time
from pathlib import Path


def children_ns():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return round(1e9 * (usage.ru_utime + usage.ru_stime))


def launch(cmd, env, cpus):
    os.sched_setaffinity(0, cpus)
    if sorted(os.sched_getaffinity(0)) != cpus:
        raise ValueError("wrong mask")
    with open(os.devnull, "wb") as sink:
        before = children_ns()
        start = time.monotonic_ns()
        child = subprocess.run(cmd, env=env, stdout=sink, stderr=subprocess.PIPE, timeout=60)
        end = time.monotonic_ns()
        cpu = children_ns() - before
    if child.returncode or child.stderr:
        raise RuntimeError(f"decoder failed or warned {child.returncode}: {child.stderr!r}")
    return dict(start=start, end=end, child_cpu_ns=cpu, affinity=cpus)


if __name__ == "__main__":
    receipt, env, cpus, *command = sys.argv[1:]
    Path(receipt).write_text(json.dumps(launch(command, json.loads(env), json.loads(cpus))))
