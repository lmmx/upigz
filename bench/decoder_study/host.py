"""Host receipt. Physical profiles require all ten physical cores and both SMT siblings."""

import os
import platform
import subprocess
from pathlib import Path

from inputs import HERE, require, sha
from plan import BUDGETS


def read(path):
    path = Path(path)
    return path.read_text().strip() if path.exists() else None


def output(*args):
    return subprocess.check_output(args, cwd=HERE, text=True, stderr=subprocess.STDOUT).strip()


def order(topology):
    groups = {}
    for cpu, pair in sorted(topology.items()):
        groups.setdefault(tuple(pair), []).append(cpu)
    return [
        group[i]
        for i in range(max(map(len, groups.values())))
        for group in groups.values()
        if i < len(group)
    ]


def quota_limits():
    root = Path("/sys/fs/cgroup")
    rel = next(
        (
            line[3:]
            for line in Path("/proc/self/cgroup").read_text().splitlines()
            if line.startswith("0::")
        ),
        None,
    )
    if rel is None:
        return {}
    base = (root / rel.lstrip("/")).resolve()
    require(base == root or root in base.parents, "unknown cgroup")
    levels = {}
    while True:
        value = read(base / "cpu.max")
        if value is not None:
            levels[str(base.relative_to(root))] = value
        if base == root:
            break
        base = base.parent
    return levels


def check_i9(model, topology, limits, hypervisor):
    require("i9-10900K " in model + " " and hypervisor is False, "wrong host")
    require(
        len(topology) == 20
        and len({tuple(v) for v in topology.values()}) == 10
        and all(list(topology.values()).count(v) == 2 for v in topology.values()),
        "need 10 cores with SMT",
    )
    require(isinstance(limits, dict), "quota")
    for limit in limits.values():
        quota, period = limit.split()
        require(int(period) > 0 and (quota == "max" or int(quota) >= 20 * int(period)), "CPU quota")


def host(profile):
    topology = {}
    for cpu in sorted(os.sched_getaffinity(0)):
        base = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology")
        topology[cpu] = [int(read(base / key)) for key in ("physical_package_id", "core_id")]
    cpus = order(topology)
    require(len(cpus) >= max(BUDGETS[profile]), "insufficient CPU set")
    model = next(
        line.split(":", 1)[1].strip()
        for line in Path("/proc/cpuinfo").read_text().splitlines()
        if line.startswith("model name")
    )
    limits = quota_limits()
    hypervisor = "hypervisor" in Path("/proc/cpuinfo").read_text()
    if profile == "i9":
        check_i9(model, topology, limits, hypervisor)
    return dict(
        profile=profile,
        topology=topology,
        cpus=cpus,
        model=model,
        quota=limits,
        hypervisor=hypervisor,
        kernel=platform.release(),
        python=platform.python_version(),
        lscpu=output("lscpu"),
        memory=read("/sys/fs/cgroup/memory.max"),
        thp=read("/sys/kernel/mm/transparent_hugepage/enabled"),
        governor=read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
    )


def sensors(profile):
    if profile == "local":
        return {}
    temps = [
        int(read(p))
        for p in Path("/sys/class/hwmon").glob("hwmon*/temp*_input")
        if read(p.parent / "name") == "coretemp"
    ]
    root = Path("/sys/devices/system/cpu")
    clocks = [int(read(p)) for p in root.glob("cpu[0-9]*/cpufreq/scaling_cur_freq")]
    throttle = [int(read(p)) for p in root.glob("cpu[0-9]*/thermal_throttle/core_throttle_count")]
    require(
        temps and max(temps) < 90000 and len(clocks) == 20 and len(throttle) == 20,
        "thermal or telemetry gate",
    )
    return dict(max_mc=max(temps), max_khz=max(clocks), throttle=sum(throttle))


def busy():
    ticks = list(map(int, Path("/proc/stat").read_text().splitlines()[0].split()[1:9]))
    return (sum(ticks) - ticks[3] - ticks[4]) / os.sysconf("SC_CLK_TCK")


def build_names():
    names = [
        "build.sh",
        "compile.sh",
        "child.rs",
        "child.toml",
        "child.lock",
        "native.cpp",
        "sources.lock",
        "rapid_isal.py",
    ]
    names += sorted(
        "target/bin/" + n
        for n in [
            "gzip",
            "igzip",
            "libdeflate-gunzip",
            "libdeflate-gzip",
            "parallel",
            "pigz",
            "rapidgzip",
            "serial",
            "upigz-study",
        ]
    )
    return names


def receipt():
    names = build_names()
    result = {n: sha(HERE / n) for n in names}
    require(
        read(HERE / "target/build.sha256") == "\n".join(f"{v}  {k}" for k, v in result.items()),
        "missing or changed build",
    )
    return result
