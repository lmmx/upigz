"""Run a physical benchmark: every sample a fresh process of one arm (bench/physical/README.md).

  python3 -I bench/physical/run.py OUT --plan PLAN --bin DIR --corpora DIR --seconds S

DIR holds the two builds, `D` (the ordinary layout) and `J` (branches kept inside 32-byte
boundaries). OUT is new. Before any timing every arm decodes every cell once, checked by SHA-256.
Nothing is retried and nothing is dropped: the first failure ends the run, and what it wrote stays.
"""

import argparse
import glob
import json
import os
import platform
import re
import shutil
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import panels  # noqa: E402

digest = panels.coop_measure.sha256_file
HZ = os.sysconf("SC_CLK_TCK")
CPU = "/sys/devices/system/cpu/"
# mibz2's gate (examples/ab.rs): over a 2 s sample, other work keeps at most 1.5 CPUs busy in all
# and no one CPU over half. 2 s is also the shortest pause that left its clock alone; 0.2 s did not.
SAMPLE_S, MAX_BUSY, MAX_ONE = 2.0, 1.5, 0.5


def read(path, default=None):
    try:
        with open(path) as f:
            return f.read().strip()
    except OSError:
        return default


def cpu_list(s):
    out = []
    for part in s.split(","):
        a, _, b = part.partition("-")
        out += range(int(a), int(b or a) + 1)
    return out


def busy():
    """Seconds each CPU, and all of them, have been busy since boot (guest time is in user's)."""
    out = {}
    for line in read("/proc/stat").split("\n"):
        f = line.split()
        if f[0].startswith("cpu"):
            v = [int(x) for x in f[1:9]]
            out[f[0]] = (sum(v) - v[3] - v[4]) / HZ
    return out


def clock_mhz(cpus):
    v = [read(f"{CPU}cpu{c}/cpufreq/scaling_cur_freq") for c in cpus]
    v = [int(x) / 1000 for x in v if x]
    return round(sum(v) / len(v)) if v else None


def package_c():
    for lab in glob.glob("/sys/class/hwmon/hwmon*/temp*_label"):
        if (read(lab) or "").startswith("Package"):
            return int(read(lab.replace("_label", "_input"), "0")) / 1000
    return None


def throttles():
    v = [read(p) for p in glob.glob(CPU + "cpu[0-9]*/thermal_throttle/core_throttle_count")]
    return sum(int(x) for x in v if x)


def quota():
    """This process's CPU quota, every ancestor's cgroup read: what it is, or `unlimited`."""
    path = next((x[3:] for x in (read("/proc/self/cgroup") or "").split("\n") if x.startswith("0::")), "/")
    got = []
    while True:
        v = read("/sys/fs/cgroup" + path.rstrip("/") + "/cpu.max")
        if v and not v.startswith("max"):
            got.append(v)
        if path in ("", "/"):
            return ",".join(got) or "unlimited"
        path = os.path.dirname(path)


def machine(cpus):
    f = f"{CPU}cpu{cpus[0]}/cpufreq/"
    turbo = read(CPU + "intel_pstate/no_turbo")
    return {
        "host": platform.node(), "kernel": platform.release(), "machine": platform.machine(), "cpus": cpus,
        "driver": read(f + "scaling_driver", "none"), "governor": read(f + "scaling_governor", "none"),
        "epp": read(f + "energy_performance_preference"), "turbo": turbo if turbo is None else turbo == "0",
        "quota": quota(), "thp": read("/sys/kernel/mm/transparent_hugepage/enabled"),
    }  # fmt: skip


class Prespin:
    """mibz2's pre-spin: every CPU spins for `ms` just before a process starts, so that none starts
    on an idle machine's clock. One sleeping process for each CPU, pinned to it, woken by a pipe."""

    def __init__(self, cpus):
        self.workers = []
        for c in cpus:
            (r, w), (dr, dw) = os.pipe(), os.pipe()
            pid = os.fork()
            if not pid:
                signal.signal(signal.SIGTERM, signal.SIG_DFL)
                try:
                    # (the pipes of the others too, so that each ends when the runner does)
                    for fd in [w, dr, *(x for y in self.workers for x in y[1:])]:
                        os.close(fd)
                    os.sched_setaffinity(0, [c])
                    while until := os.read(r, 32):
                        until = float(until)
                        while time.monotonic() < until:
                            pass
                        os.write(dw, b".")
                finally:
                    os._exit(0)
            os.close(r)
            os.close(dw)
            self.workers.append((pid, w, dr))

    def spin(self, ms):
        until = f"{time.monotonic() + ms / 1000:.6f}".ljust(32).encode()
        for _, w, _ in self.workers:
            os.write(w, until)
        for _, _, d in self.workers:
            if not os.read(d, 1):
                raise RuntimeError("a pre-spin process ended")

    def close(self):
        for pid, w, d in self.workers:
            os.close(w)
            os.close(d)
            os.waitpid(pid, 0)


class Busy(RuntimeError):
    """Other work held the machine for too long."""


class Runner:
    def __init__(self, a, plan):
        self.a, self.plan = a, plan
        self.deadline = time.monotonic() + a.seconds
        self.cpus = cpu_list(read(CPU + "online"))
        os.sched_setaffinity(0, self.cpus)  # threads are the scheduler's to place, on every CPU
        self.samples = open(os.path.join(a.out, "samples.jsonl"), "w")
        self.batches = open(os.path.join(a.out, "batches.jsonl"), "w")
        self.exe = {}
        self.copy()
        self.waited = 0.0
        self.spinner = Prespin(self.cpus)

    def copy(self):
        """One new file for each arm, at paths of one length. The kernel keeps a file's code in the
        pages it was first read into, so one copy kept for the whole run could make `same` differ
        from `cand` for all of it. New files for each batch draw those pages again."""
        for arm in panels.ARMS:
            self.exe[arm] = os.path.join(self.a.out, "bin", arm)
            if os.path.exists(self.exe[arm]):
                os.remove(self.exe[arm])
            shutil.copy2(os.path.join(self.a.bin, arm[-1]), self.exe[arm])

    def left(self):
        s = self.deadline - time.monotonic()
        if s <= 0:
            raise RuntimeError("the time budget ran out")
        return s

    def child(self, p, arm, env=None, how=None):
        """One process: its JSON line, and what the machine did while it ran."""
        c = self.plan["corpora"][p["corpus"]]
        cmd = [self.exe[arm], p["mode"], arm[:4], how or p["how"], str(p["threads"]), str(c["chunk_kib"])]
        cmd += [os.path.join(self.a.corpora, c["file"]), str(c["raw_bytes"])]
        limit = self.left()
        b0, t = busy()["cpu"], time.monotonic()
        q = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env={"LC_ALL": "C", **(env or {})})
        signal.signal(signal.SIGALRM, lambda *_: q.kill())
        signal.alarm(int(min(limit, 120)) + 1)
        with q.stdout, q.stderr:
            out, err = q.stdout.read(), q.stderr.read()
        _, status, ru = os.wait4(q.pid, 0)
        wall = time.monotonic() - t
        signal.alarm(0)
        q.returncode = os.waitstatus_to_exitcode(status)
        cpu = ru.ru_utime + ru.ru_stime
        rec = {
            "wall": wall, "cpu": cpu, "others_s": round(busy()["cpu"] - b0 - cpu, 3),
            "termination": "success" if q.returncode == 0 else f"exit {q.returncode}",
            "err": err.decode(errors="replace")[-400:],
        }  # fmt: skip
        if q.returncode == 0:
            rec.update(json.loads(out))
        return rec

    def exactness(self):
        """Every arm on every cell, one decode each, before any timing: the decoded SHA-256."""
        want, n = {k: c["raw_sha256"] for k, c in self.plan["corpora"].items()}, 0
        with open(os.path.join(self.a.out, "exactness.jsonl"), "w") as f:
            for p in self.plan["panels"]:
                for arm in panels.ARMS:
                    r = self.child(p, arm, {"PHYSICAL_SHA256": "1"}, "0/1" if p["mode"] == "stream" else None)
                    f.write(json.dumps({"panel": panels.name(p), "arm": arm, **r}) + "\n")
                    if r.get("sha256") != want[p["corpus"]] or r["hash"] != self.plan["corpora"][p["corpus"]]["hash"]:
                        raise RuntimeError(f"NOT EXACT: {arm} on {panels.name(p)}: {r}")
                    n += 1
        print(f"exactness: {n} decodes, every one the pinned SHA-256", flush=True)

    def gate(self):
        """Pause for 2 s, and go on pausing while other work holds the machine."""
        while True:
            b, t = busy(), time.monotonic()
            time.sleep(SAMPLE_S)
            s = time.monotonic() - t
            used = {k: (v - b.get(k, v)) / s for k, v in busy().items()}
            total = used.pop("cpu")
            if total <= MAX_BUSY and max(used.values()) <= MAX_ONE:
                return round(total, 3)
            self.waited += s
            if self.waited > self.plan["wait_seconds"]:
                raise Busy(f"the machine was busy for {self.waited:.0f} s in all")
            self.left()

    def settle(self, seconds=60, window=5):
        """mibz2's `ab settle`: the clock within 3% and the package within 2 C over five readings."""
        f, c, t = [], [], time.monotonic()
        while time.monotonic() - t < seconds:
            f.append(clock_mhz(self.cpus))
            c.append(package_c())
            w, x = f[-window:], c[-window:]
            if None in w and None in x:
                break
            ok = None in w or max(abs(v - sum(w) / len(w)) for v in w) <= 0.03 * sum(w) / len(w)
            if len(w) == window and ok and (None in x or max(x) - min(x) <= 2):
                break
            time.sleep(1)
        print(f"settled for {time.monotonic() - t:.0f} s", flush=True)

    def batch(self, p, index):
        t = time.monotonic()
        self.copy()
        before = self.gate()
        c = self.plan["corpora"][p["corpus"]]
        path = os.path.join(self.a.corpora, c["file"])
        if (got := digest(path)) != c["gz_sha256"]:
            raise RuntimeError(f"changed corpus {path}: {got}")
        mach = {**machine(self.cpus), "files": {c["file"]: got}, "executables": {a: digest(e) for a, e in self.exe.items()}}
        cells = panels.cells(self.plan, p, index)
        # a first round, run and thrown away: it pays for what the pause cooled
        for cell in [(-1, *x[1:]) for x in cells[: panels.CYCLE]] + cells:
            self.spinner.spin(self.plan["prespin_ms"])
            mhz = clock_mhz(self.cpus)
            r = self.child(p, cell[3])
            if cell[0] >= 0 or r["termination"] != "success":
                rec = dict(zip(("round", "file", "threads", "arm", "position"), cell, strict=True))
                rec.update(panel=panels.name(p), batch=index, mhz=[mhz, clock_mhz(self.cpus)], **r)
                self.samples.write(json.dumps(rec) + "\n")
            if r["termination"] != "success" or r["hash"] != c["hash"]:
                raise RuntimeError(f"a decode failed or was not exact: {cell[3]} on {panels.name(p)}: {r}")
        rec = {"panel": panels.name(p), "index": index, "machine": mach, "effort_seconds": time.monotonic() - t}
        rec.update(at=time.time(), others_before=before, package_c=package_c(), core_throttles=throttles())
        self.batches.write(json.dumps(rec) + "\n")
        self.samples.flush()
        self.batches.flush()

    def run(self):
        self.exactness()
        self.settle()
        order = panels.schedule(self.plan)
        for i, (p, index) in enumerate(order):
            if i % 10 == 0:
                print(f"batch {i} of {len(order)}, {self.left():.0f} s left", flush=True)
            self.batch(p, index)
        with open(os.path.join(self.a.out, "complete.txt"), "w") as f:
            f.write(f"{len(order)} batches, {self.waited:.0f} s waited for a quiet machine\n")


def branches(exe):
    """(branches, those that cross or end on a 32-byte boundary) in the decoders' own functions."""
    text = subprocess.run(["objdump", "-d", "-C", exe], check=True, capture_output=True, text=True).stdout
    ours, n, bad = False, 0, 0
    for line in text.split("\n"):
        if line.endswith(">:"):
            ours = "upigz_integration_candidate" in line
        elif ours and (m := re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(j\w+)\s", line)):
            at, size = int(m[1], 16), len(m[2].split())
            n += 1
            bad += at // 32 != (at + size) // 32
    return n, bad


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out")
    for x in ("plan", "bin", "corpora"):
        ap.add_argument("--" + x, required=True)
    ap.add_argument("--seconds", type=float, required=True)
    ap.add_argument("--dry", action="store_true", help="a few short cells, to check the machinery only")
    a = ap.parse_args()
    a.corpora = os.path.abspath(a.corpora)
    a.out = os.path.abspath(a.out)
    plan = panels.load(a.plan)
    if a.dry:
        plan = panels.dry(plan)
    os.makedirs(os.path.join(a.out, "bin"))
    with open(os.path.join(a.out, "plan.json"), "w") as f:
        json.dump(plan, f, indent=1)
    layout = {x: branches(os.path.join(a.bin, x)) for x in panels.LAYOUTS}
    with open(os.path.join(a.out, "layout.json"), "w") as f:
        json.dump(layout, f)
    print("branches, and those crossing 32 bytes:", layout, flush=True)
    (_, d), (_, j) = layout["D"], layout["J"]
    if not d or j > d / 20:
        sys.exit(f"the aligned build is not aligned: {layout}")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    r = Runner(a, plan)
    try:
        r.run()
    except Exception as e:
        kind = "ENVIRONMENT" if isinstance(e, Busy) else "MACHINERY"
        with open(os.path.join(a.out, "stopped.txt"), "w") as f:
            f.write(f"INVALID ({kind}): the run stopped: {' '.join(str(e).split())[:300]}\n")
        raise
    finally:
        r.samples.close()
        r.batches.close()
        r.spinner.close()


if __name__ == "__main__":
    main()
