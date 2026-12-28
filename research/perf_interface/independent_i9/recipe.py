"""Closed, decoder-free CP56 follow-up. Python 3.10+, Linux x86-64."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import resource
from statistics import median
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
CPU = Path("/sys/devices/system/cpu")
CONTROL = HERE.parent / "v5/checks/clock_effect.c"
FLAGS = ["-O2", "-std=gnu11", "-pthread", "-Wall", "-Wextra", "-Werror"]
MODES = ["signal", "broadcast", "outside", "inside", "allocate", "chase", "base", "huge"]
BLOCKS = 24
HOT = 4  # blocks that may see a new core throttle
MISSES = 2  # CPU accounting misses allowed in a phase's 24 observations
QUIET = 10  # readings to wait for a quiet host before a block
MASK = 1 << 64
MIB = 1 << 20
FIELDS = "wall mono cpu usage minor major voluntary involuntary".split()


def require(ok, why):
    if not ok:
        raise ValueError(why)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def canon(x):
    return json.dumps(x, allow_nan=False, sort_keys=True, separators=(",", ":"))


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def identity():
    require(
        sha(CONTROL) == "2bf7390c7cf2ce662a4f5c95be667aa1f8c5826aea846aef69903803fac9ec52",
        "CP50 changed",
    )
    frozen = (ROOT / "bench/i9-independent.frozen").read_text().strip()
    require(
        subprocess.check_output(
            ["bash", "bench/i9-independent-digest.sh"], cwd=ROOT, text=True
        ).strip()
        == frozen,
        "machinery changed",
    )
    require(
        git("rev-parse", "HEAD:research/perf_interface/v5")
        == "4acdfd9b41b0f965c87b3a86d795b3c6c4664d7f"
        and git("rev-parse", "HEAD:research/perf_interface/evidence/v5")
        == "d8fa3f5cccad8a979cc96e908eaaa9a37b452202",
        "v5 changed",
    )
    return dict(
        revision=git("rev-parse", "HEAD"),
        machinery=frozen,
        flags=FLAGS,
        control=sha(CONTROL),
        probe=sha(HERE / "probe.c"),
        blocks=BLOCKS,
    )


def cells():
    for n in (1, 4, 10, 20):
        for k in (4096, 65536):
            for mode in MODES[:5]:
                if n == 1 and mode == "broadcast":
                    continue
                yield (mode, k, n, "spread")
        for mode in ("base", "huge"):
            for stripe in range(1 + (n > 1)):
                yield (mode, stripe, n, "spread")
    for n in (1, 2, 4, 10, 20):
        for k in (128, 1024, 8192):
            yield ("chase", k, n, "spread")
            if n in (2, 10):
                yield ("chase", k, n, "packed")
    for n in (0, 1, 4):
        for k in (1 << 18, 1 << 22):
            for mode in ("plain", "exit"):
                yield (mode, k, n, "spread")


def order(block):
    def rank(cell):
        return hashlib.sha256(canon([5701, block // 2, cell]).encode()).digest()

    return sorted(cells(), key=rank, reverse=bool(block % 2))


def placement(pairs, cell):
    mode, k, n, layout = cell
    lanes = [x for pair in (pairs if layout == "packed" else zip(*pairs)) for x in pair]
    return lanes[: max(1, n)]


def text(path):
    return Path(path).read_text().strip()


def machine():
    cpus = sorted(os.sched_getaffinity(0))
    names = [
        line.split(": ")[1]
        for line in text("/proc/cpuinfo").splitlines()
        if line.startswith("model name")
    ]
    require(
        cpus == list(range(20)) and len(names) == 20 and all("i9-10900K " in s for s in names),
        "requires full i9-10900K",
    )
    pairs = []
    policies = set()
    for c in cpus:
        root = CPU / f"cpu{c}"
        pair = [int(i) for i in text(root / "topology/thread_siblings_list").split(",")]
        require(c in pair and len(pair) == 2, "SMT")
        if pair not in pairs:
            pairs.append(pair)
        policies.add(
            tuple(
                text(root / "cpufreq" / f)
                for f in ["scaling_driver", "scaling_governor", "energy_performance_preference"]
            )
        )
    require(len(policies) == 1, "mixed policies")
    cgroup = next(x[3:] for x in text("/proc/self/cgroup").splitlines() if x.startswith("0::/"))
    path = Path(cgroup)
    while path != Path("/"):
        # A level whose parent does not delegate the cpu controller has no file, and no limit.
        limit = Path("/sys/fs/cgroup") / path.relative_to("/") / "cpu.max"
        require(not limit.exists() or text(limit).startswith("max "), "quota")
        path = path.parent
    return dict(
        model=names[0],
        host=platform.node(),
        kernel=platform.release(),
        pairs=pairs,
        policy=list(policies.pop()),
        turbo=text(CPU / "intel_pstate/no_turbo"),
        thp=text("/sys/kernel/mm/transparent_hugepage/enabled"),
        page=os.sysconf("SC_PAGE_SIZE"),
    )


def validate_host(m):
    require(
        "i9-10900K " in m["model"]
        and m["host"]
        and m["kernel"]
        and m["turbo"] == "0"
        and m["page"] == 4096
        and m["thp"] == "always [madvise] never"
        and m["policy"] == ["intel_pstate", "powersave", "balance_performance"],
        "machine regime",
    )
    require(
        all(len(p) == 2 for p in m["pairs"]) and sorted(sum(m["pairs"], [])) == list(range(20)),
        "bad sibling map",
    )


def readings():
    package = next(
        p
        for p in Path("/sys/class/hwmon").glob("hwmon*/temp*_label")
        if text(p).startswith("Package")
    )
    return [
        int(text(str(package).replace("_label", "_input"))),
        sum(int(text(CPU / f"cpu{i}/thermal_throttle/core_throttle_count")) for i in range(20)),
    ]


def busy():
    def ticks(line):
        v = list(map(int, line.split()[1:9]))
        return sum(v) - v[3] - v[4]

    return [ticks(line) for line in text("/proc/stat").splitlines()[1:21]]


def quiet():
    a = busy()
    start = time.monotonic_ns()
    time.sleep(2)
    b = busy()
    elapsed = (time.monotonic_ns() - start) * os.sysconf("SC_CLK_TCK")
    return [(y - x) * 10**12 // elapsed for x, y in zip(a, b)]


def wait_quiet():
    """Wait for a quiet host before a block. No sample has been taken yet."""
    for tries in range(1, QUIET + 1):
        idle = quiet()
        if max(idle) <= 500 and sum(idle) <= 1500:
            break
    return idle, tries


def quality(idle, tries):
    require(
        type(tries) == int
        and 1 <= tries <= QUIET
        and all(type(v) == int for v in idle)
        and len(idle) == 20
        and min(idle) >= 0
        and max(idle) <= 500
        and sum(idle) <= 1500,
        "busy host",
    )


def parse(cell, raw):
    mode, k, n, _ = cell
    require(
        type(raw) == list and all(type(x) == int and 0 <= x < MASK for x in raw),
        "counter type/range",
    )
    if mode in ("plain", "exit"):
        w, u, c, loops, product = raw
        require(product == pow(3, 2 * k, MASK) and 0 < loops <= max(1, n) * w, "CP50 product/span")
        return {"clock": dict(wall=w, usage=u * 1000, cpu=c, loops=loops)}
    names = ["first", "rewrite", "unmap"] if mode in ("base", "huge") else ["run"]
    rows = {}
    for name in names:
        r = dict(zip(FIELDS, raw[:8], strict=True))
        raw = raw[8:]
        require(
            r["wall"] > 0
            and abs(r["mono"] - r["wall"]) <= 3000 + r["wall"] * 0.01
            and not r["major"],
            "wall clocks or major fault",
        )
        rows[name] = r
    if len(names) == 3:
        backing = 0 if mode == "base" else 81920
        require(raw == [backing, backing, 160 * MIB], "wrong mapping or byte count")
        f = rows["first"]["minor"]
        expected = 20480 if mode == "base" else 40
        require(
            expected <= f <= expected * (n if mode == "huge" and k else 1) + 2 * n + 4
            and rows["rewrite"]["minor"] <= 2 * n + 4
            and rows["unmap"]["minor"] <= 2,
            "fault counts",
        )
    elif mode == "chase":
        require(raw == [n * MIB], "chase work")
    else:
        jobs, bursts, wakes, checksum = raw
        require(
            jobs == 800
            and bursts == (800 if mode in ("signal", "broadcast") else 800 // n)
            and wakes >= bursts
            and checksum == 320400 * pow(3, k, MASK) % MASK,
            "job work",
        )
        rows["run"].update(wakes=wakes, bursts=bursts, jobs=jobs)
    return rows


def assess(data):
    """Every clock control must pass before releasing work. Keep separate wall status."""
    wall, cpu, summary = [], [], {}
    for cell in cells():
        mode, k, n, layout = cell
        label = "/".join(map(str, cell))
        rows = data[cell]
        require(len(rows) == BLOCKS, "incomplete blocks")
        for phase in rows[0]:
            name = label + "/" + phase
            obs = [row[phase] for row in rows]
            stats = {key: median(r[key] for r in obs) for key in obs[0]}
            summary[name] = stats
            for key, fail in [("wall", wall), ("cpu", cpu)]:
                v = [r[key] for r in obs]
                # Disjoint A/A halves by mirrored block pair, plus chronological drift.
                m = stats[key]
                if (
                    m < 1000
                    or median(abs(x - m) for x in v) > 0.15 * m
                    or abs(median(v[:12]) - median(v[12:])) > 0.20 * m
                    or abs(
                        median([x for i, x in enumerate(v) if i % 4 < 2])
                        - median([x for i, x in enumerate(v) if i % 4 >= 2])
                    )
                    > 0.20 * m
                ):
                    fail.append(name + " unstable " + key)
            # The kernel omits other running threads' pending time, so a rare pair can disagree.
            misses = sum(
                r["cpu"] > r["wall"] * (1 if phase == "unmap" else max(1, n)) * 1.1 + 50000
                or abs(r["cpu"] - r["usage"]) > 0.1 * r["cpu"] + 20000
                for r in obs
            )
            if misses > MISSES or any(min(r["cpu"], r["usage"]) <= 0 for r in obs):
                cpu.append(name + " accounting")
            if phase == "clock":
                if (
                    not 0.85
                    <= median(r["cpu"] / r["loops"] for r in obs)
                    <= (2 if k == 1 << 18 else 1.5)
                ):
                    cpu.append(name + " busy loop coverage")
                if mode == "plain":
                    other = data["exit", k, n, layout]
                    for key, fail in [("wall", wall), ("cpu", cpu)]:
                        ratio = median(
                            b["clock"][key] / max(1, a["clock"][key]) for a, b in zip(rows, other)
                        )
                        if not 0.85 <= ratio <= 1.15:
                            fail.append(name + " exit observer " + key)
    return dict(
        paired=contrasts(data) if not (wall or cpu) else {},
        wall_failures=wall,
        cpu_failures=cpu,
        valid=not (wall or cpu),
        calibration=summary if not (wall or cpu) else {},
    )


def contrasts(data):
    """Within-block changes in ns per job, lookup per lane, or byte. Never combine clocks."""
    result = {}
    for cell in cells():
        mode, k, n, layout = cell
        comparisons = []
        if mode in ("broadcast", "inside", "allocate"):
            ref = {"broadcast": "signal", "inside": "outside", "allocate": "inside"}[mode]
            comparisons.append((ref, (ref, k, n, layout), "run", "run", 800))
        if layout == "packed":
            comparisons.append(("spread", (mode, k, n, "spread"), "run", "run", MIB))
        if mode in ("base", "huge"):
            comparisons.append(("rewrite", cell, "first", "rewrite", 80 * MIB))
            if k:
                comparisons.append(("contiguous", (mode, 0, n, layout), "first", "first", 80 * MIB))
        for ref, control, phase, baseline, units in comparisons:
            for key in ("wall", "cpu"):
                values = [
                    (a[phase][key] - b[baseline][key]) / units
                    for a, b in zip(data[cell], data[control], strict=True)
                ]
                # Independent order draws are mirrored pairs. Give both directions equal weight.
                paired = sorted((a + b) / 2 for a, b in zip(values[::2], values[1::2], strict=True))
                result["/".join(map(str, (*cell, ref, key)))] = dict(
                    median=median(paired), low=paired[2], high=paired[-3]
                )
    return result


def command(out, cell, lanes):
    mode, k, n, _ = cell
    if mode in ("plain", "exit"):
        return [
            "taskset",
            "-c",
            ",".join(map(str, lanes)),
            str(out / "clock"),
            str(2 if mode == "exit" else 0),
            str(n),
            str(k),
        ]
    return [str(out / "probe"), str(MODES.index(mode)), str(k), *map(str, lanes)]


def build(out):
    for src, name in [(CONTROL, "clock"), (HERE / "probe.c", "probe")]:
        subprocess.run(["gcc", *FLAGS, src, "-o", out / name], check=True)
    return {name: sha(out / name) for name in ["clock", "probe"]}


def run_one(out, cell, lanes):
    raw = subprocess.check_output(command(out, cell, lanes), timeout=10, text=True)
    return list(map(int, raw.split()))


def check_heat(sample, before):
    """Telemetry must be present and the throttle counter must not go back. Return the count."""
    temp, count = sample
    require(
        all(type(v) == int for v in (temp, count, before))
        and 0 < temp < 120000
        and count >= before >= 0,
        "temperature or throttle telemetry",
    )
    return count


def check_clock(mhz):
    """A CPU idle for 20 ms reads as the policy minimum, so judge the block's median."""
    require(
        all(type(v) == int and v > 0 for v in mhz) and 3500 <= median(mhz) <= 5500,
        "pre-spin frequency",
    )


def effort():
    sys_ticks = list(map(int, text("/proc/stat").splitlines()[0].split()[1:9]))
    busy_ns = (sum(sys_ticks) - sys_ticks[3] - sys_ticks[4]) * 10**9 // os.sysconf("SC_CLK_TCK")
    own = 0
    for who in (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN):
        ru = resource.getrusage(who)
        own += int((ru.ru_utime + ru.ru_stime) * 10**9)
    return [time.monotonic_ns(), busy_ns, own]


def check_effort(before, after):
    require(all(type(v) == int and v >= 0 for v in before + after), "effort type")
    elapsed, total, own = [b - a for a, b in zip(before, after, strict=True)]
    require(
        elapsed > 0
        and 0 < own <= 21 * elapsed
        and total > 0
        and -0.5 * elapsed <= total - own <= 1.5 * elapsed,
        "outside load or missing accounting",
    )


def replay(out):
    def read(file):
        raw = (out / file).read_text()
        obj = json.loads(raw)
        require(raw == canon(obj) + "\n", "noncanonical " + file)
        return obj

    manifest = read("manifest.json")
    require(text(out / "commit.txt") == manifest["identity"]["revision"], "commit mismatch")
    require(manifest["identity"] == identity(), "pin")
    require(
        manifest["compiler"].startswith("gcc ")
        and manifest["bins"] == {x: sha(out / x) for x in ("clock", "probe")},
        "build",
    )
    m = manifest["machine"]
    validate_host(m)
    end = read("complete.json")
    require(end == {x: sha(out / x) for x in ("manifest.json", "raw.jsonl")}, "receipt hash")
    data = {c: [] for c in cells()}
    hot, hottest, count = [], 0, manifest["throttle"]
    with (out / "raw.jsonl").open() as f:

        def take():
            raw = f.readline()
            row = json.loads(raw)
            require(canon(row) + "\n" == raw, "raw encoding")
            return row

        for b in range(BLOCKS):
            index, host, idle, tries, start = take()
            require(type(index) == int and index == b and host == m, "machine drift or order")
            quality(idle, tries)
            before, clock = count, []
            for cell in order(b):
                block, key, lanes, heat, mhz, raw = take()
                require(
                    canon([block, key, lanes]) == canon([b, cell, placement(m["pairs"], cell)]),
                    "order/placement",
                )
                count = check_heat(heat, count)
                hottest = max(hottest, heat[0])
                clock.append(mhz)
                data[cell].append(parse(cell, raw))
            index, heat, stop = take()
            require(index == b, "end of block")
            count = check_heat(heat, count)
            hottest = max(hottest, heat[0])
            check_clock(clock)
            check_effort(start, stop)
            if count > before:
                hot.append(b)
        require(not f.read(), "additional records")
    require(len(hot) <= HOT, "throttled in blocks " + canon(hot))
    return dict(assess(data), throttled_blocks=hot, hottest=hottest)


def collect(out):
    m = machine()
    validate_host(m)
    manifest = dict(
        identity=identity(),
        machine=m,
        bins=build(out),
        compiler=subprocess.check_output(["gcc", "--version"], text=True),
        throttle=readings()[1],
    )
    (out / "manifest.json").write_text(canon(manifest) + "\n")
    count = manifest["throttle"]
    with (out / "raw.jsonl").open("x") as f:

        def emit(*args):
            print(canon(args), file=f, flush=True)

        for b in range(BLOCKS):
            print("block", b, flush=True)
            host = machine()
            idle, tries = wait_quiet()
            start = effort()
            emit(b, host, idle, tries, start)
            require(host == m, "host drift")
            quality(idle, tries)
            clock = []
            for cell in order(b):
                lanes = placement(m["pairs"], cell)
                # No timeout here: Python would poll for the exit and leave the lanes idle.
                subprocess.run([out / "probe", "-1", "0", *map(str, range(20))], check=True)
                mhz = (
                    sum(int(text(CPU / f"cpu{i}/cpufreq/scaling_cur_freq")) for i in range(20))
                    // 20000
                )
                clock.append(mhz)
                heat = readings()
                count = check_heat(heat, count)
                raw = run_one(out, cell, lanes)
                emit(b, cell, lanes, heat, mhz, raw)
                parse(cell, raw)
            stop = effort()
            heat = readings()
            emit(b, heat, stop)
            count = check_heat(heat, count)
            check_clock(clock)
            check_effort(start, stop)
    (out / "complete.json").write_text(
        canon({x: sha(out / x) for x in ("manifest.json", "raw.jsonl")}) + "\n"
    )


def main():
    p = argparse.ArgumentParser()
    p.add_argument("action", choices=["collect", "check", "dry"])
    p.add_argument("out", type=Path)
    a = p.parse_args()
    out = a.out.resolve()
    if a.action == "dry":
        identity()
        build(out)
        print("DRY, no measurements", len(list(cells())), "cells", BLOCKS, "blocks")
        return
    if a.action == "collect":
        require(os.environ.get("I9_ATTEMPT") == git("rev-parse", "HEAD"), "use registered launcher")
        collect(out)
    result = replay(out)
    encoded = canon(result) + "\n"
    if a.action == "collect":
        with (out / "review.json").open("x") as f:
            f.write(encoded)
    else:
        require((out / "review.json").read_text() == encoded, "review changed")
    print(result["wall_failures"], result["cpu_failures"])
    require(result["valid"], "quality failure, no calibration")


if __name__ == "__main__":
    main()
