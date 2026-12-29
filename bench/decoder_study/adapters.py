"""Linux process boundary, validation and negative controls."""

import hashlib
import json
import os
import select
import signal
import time
from pathlib import Path

from inputs import DATA, HERE, PINS, require
from plan import arms, command, panels

BIN = HERE / "target/bin"
ENV = {"LC_ALL": "C", "PATH": "/usr/bin:/bin", "TZ": "UTC"}


def spawn(argv, mask, observe=False):
    """No wrapper or pipe in timed path. Anonymous RAM file consumed after exit."""
    original = os.sched_getaffinity(0)
    out = os.memfd_create("output")
    err = os.memfd_create("diagnostics")
    actions = [(os.POSIX_SPAWN_DUP2, out, 1), (os.POSIX_SPAWN_DUP2, err, 2)]
    peak = 0
    try:
        os.sched_setaffinity(0, mask)
        require(os.sched_getaffinity(0) == set(mask), "incomplete CPU budget")
        exe = str(BIN / argv[0])
        start = time.perf_counter_ns()
        pid = os.posix_spawn(exe, argv, ENV, file_actions=actions)
        try:
            fd = os.pidfd_open(pid)
            try:
                while not select.select([fd], [], [], 0.003 if observe else 30)[0]:
                    require(time.perf_counter_ns() - start < 30_000_000_000, f"timeout: {argv}")
                    if observe:
                        tasks = list(Path(f"/proc/{pid}/task").iterdir())
                        peak = max(peak, len(tasks))
                        for task in tasks:
                            try:
                                require(
                                    os.sched_getaffinity(int(task.name)) <= set(mask),
                                    "escaped CPU set",
                                )
                            except ProcessLookupError:
                                pass
            finally:
                os.close(fd)
        except BaseException:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
            raise
        _, status, usage = os.wait4(pid, 0)
        wall = time.perf_counter_ns() - start
        os.sched_setaffinity(0, original)
        msg = os.pread(err, 4096, 0).decode(errors="replace").strip()
        os.lseek(out, 0, os.SEEK_SET)
        with os.fdopen(out, "rb", closefd=False) as f:
            digest = hashlib.file_digest(f, "sha256").hexdigest()
        return dict(
            status=os.waitstatus_to_exitcode(status),
            stdout_bytes=os.fstat(out).st_size,
            sha256=digest,
            stderr=msg,
            wall_ns=wall,
            peak_kib=usage.ru_maxrss,
            process_us=round((usage.ru_utime + usage.ru_stime) * 1e6),
            threads_seen=peak,
        )
    finally:
        os.sched_setaffinity(0, original)
        os.close(out)
        os.close(err)


def run_one(cell, cpus, observe=False):
    name, budget, mode, arm = (cell[k] for k in ("corpus", "cpus", "mode", "arm"))
    require(len(set(cpus[:budget])) == budget, "short affinity mask")
    pin = PINS[name]
    cmd = command(arm, mode, budget, str(DATA / pin["file"]), pin["raw_bytes"])
    result = spawn(cmd, cpus[:budget], observe)
    msg = result.pop("stderr")
    require(
        result["status"] == 0
        and result["stdout_bytes"] == pin["raw_bytes"]
        and result["sha256"] == pin["raw_sha256"],
        (cell, result, msg),
    )
    if mode == "cli":
        require(not msg, (cell, msg))
        native = dict(
            ns=result["wall_ns"],
            cpu_us=result["process_us"],
            release_ns=0,
            chunks=0,
            bytes=pin["raw_bytes"],
        )
    else:
        native = json.loads(msg)
        require(set(native) == {"ns", "cpu_us", "release_ns", "chunks", "bytes"}, native)
    return {**cell, **result, **native}


def exact_cells(profile):
    for name, budget, mode in panels(profile):
        for arm in arms(mode, budget):
            if arm != "duplicate":
                yield dict(corpus=name, cpus=budget, mode=mode, arm=arm)


def controls(profile):
    # Exercise the real multi-chunk path for all configurations, including P1.
    for cell in exact_cells(profile):
        if cell["corpus"] == "wd-256":
            yield {**cell, "corpus": "heldout-docs"}


def negatives(profile, cpus, directory):
    pin = PINS["heldout-docs"]
    source = DATA / pin["file"]
    path = directory / "probe.gz"
    try:
        for fault, off in (("crc", -8), ("isize", -4), ("short", -1)):
            with source.open("rb") as f, path.open("wb") as dest:
                while data := f.read(65536):
                    dest.write(data)
                if fault == "short":
                    dest.truncate(dest.tell() - 1)
                else:
                    f.seek(off, 2)
                    dest.seek(off, 2)
                    dest.write(bytes([f.read(1)[0] ^ 1]))
            for cell in controls(profile):
                n = cell["cpus"]
                cmd = command(cell["arm"], cell["mode"], n, str(path), pin["raw_bytes"])
                r = spawn(cmd, cpus[:n])
                yield {
                    **cell,
                    "fault": fault,
                    "status": r["status"],
                    "stderr": r["stderr"][:300],
                    "stdout_bytes": r["stdout_bytes"],
                }
                require(r["status"] in (1, 2), (cell, fault, r))
    finally:
        path.unlink(missing_ok=True)
