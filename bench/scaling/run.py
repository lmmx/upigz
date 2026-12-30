"""One registered attempt. The dry path stops after exactness checks."""

import argparse
import gzip
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from protocol import (
    MANIFEST,
    check_flags,
    HERE,
    arms,
    need,
    pin,
    plan,
    score,
    check_machine,
    check_health,
)  # noqa: E402

ROOT = HERE.parents[1]
CHILD_ENV = {"LC_ALL": "C"}
CPU = Path("/sys/devices/system/cpu")


def output(*cmd):
    return subprocess.check_output(cmd, text=True).strip()


def digest(path):
    with path.open("rb") as f:
        h = hashlib.sha256()
        for part in iter(lambda: f.read(1 << 20), b""):
            h.update(part)
        return h.hexdigest()


def prepare(work, scratch, p):
    version, lib = p["version"], p["libdeflate"]
    for url, sha in (
        (f"https://static.crates.io/crates/upigz/upigz-{version}.crate", p["crate_sha256"]),
        (
            f"https://codeload.github.com/ebiggers/libdeflate/tar.gz/refs/tags/v{lib}",
            p["lib_sha256"],
        ),
    ):
        archive = scratch / "download"
        with urllib.request.urlopen(url, timeout=120) as r, archive.open("wb") as f:
            shutil.copyfileobj(r, f)
        need(digest(archive) == sha, f"source digest mismatch: {url}")
        with tarfile.open(archive) as tar:
            tar.extractall(scratch, filter="data")
    vcs = json.loads((scratch / f"upigz-{version}/.cargo_vcs_info.json").read_text())
    need(vcs == {"git": {"sha1": p["source"]}, "path_in_vcs": ""}, "wrong crate revision")
    gz = scratch / "wd-256.json.gz"
    cached = ROOT / "target/i9-qual/corpus" / gz.name
    if cached.exists():
        shutil.copyfile(cached, gz)
    else:
        output("git", "fetch", "-q", "origin", "bench-data")
        with gz.open("wb") as f:
            subprocess.run(["git", "show", f"FETCH_HEAD:{gz.name}"], stdout=f, check=True)
    need(gz.stat().st_size == p["gzip_bytes"] and digest(gz) == p["gzip_sha256"], "wrong gzip")
    raw = scratch / "wd-256.json"
    with gzip.open(gz) as src, raw.open("wb") as dest:
        shutil.copyfileobj(src, dest)
    need(
        raw.stat().st_size == p["decoded_bytes"] and digest(raw) == p["decoded_sha256"],
        "wrong output",
    )
    (work / "inputs.txt").write_text(
        "".join(
            f"{p[k]}  {k}\n"
            for k in ("crate_sha256", "lib_sha256", "gzip_sha256", "decoded_sha256")
        )
    )
    env = {
        k: os.environ[k] for k in ("PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME") if k in os.environ
    }
    env.update(LC_ALL="C", RUSTUP_TOOLCHAIN=p["rust"])
    need(output("rustc", "--version").split()[1] == p["rust"], "unexpected toolchain")
    (work / "build.txt").write_text(
        "\n".join(
            output(*c)
            for c in (
                ["gcc", "-v", "-dumpfullversion"],
                ["cmake", "--version"],
                ["ld", "--version"],
                ["cargo", "-V"],
                ["rustc", "-vV"],
            )
        )
    )
    subprocess.run(
        ["bash", HERE / "build.sh", work, HERE, version, lib], cwd=scratch, env=env, check=True
    )
    check_flags(json.loads((work / "compile_commands.json").read_text()))
    need(output(work / "upigz", "-V") == f"upigz {version}", "wrong CLI")
    return gz, raw


def command(work, p, gz, key, checking):
    track, arm, t = key
    mode = "check" if checking else "sample"
    if arm == "libdeflate":
        need(t == 1 and track in ("cli", "fresh"), "no such libdeflate arm")
        if track == "cli":
            return [work / "libdeflate-gzip", "-dc", gz]
        return [work / "libdeflate-api", gz, str(p["decoded_bytes"]), mode]
    if track == "cli":
        return [work / "upigz", "-p", str(t), gz]
    return [work / "upigz-api", gz, str(t), track, mode]


def exact(work, p, gz, raw):
    # Compare complete bytes, not just counts. No warmup until every arm passes.
    dest = raw.parent / "actual"
    with (work / "checks.jsonl").open("x") as log:
        for key in arms():
            with dest.open("wb") as f:
                subprocess.run(
                    command(work, p, gz, key, True), check=True, stdout=f, timeout=60, env=CHILD_ENV
                )
            subprocess.run(["cmp", raw, dest], check=True)
            print(json.dumps([*key, digest(dest)]), file=log, flush=True)
    dest.unlink()


def sample(work, p, gz, key):
    cmd = command(work, p, gz, key, False)
    with open(os.devnull, "wb") as sink:
        start = time.monotonic_ns()
        child = subprocess.Popen(cmd, env=CHILD_ENV, stdout=sink, stderr=subprocess.PIPE)
        try:
            _, err = child.communicate(timeout=60)
        except BaseException:
            child.kill()
            child.wait()
            raise
        wall = time.monotonic_ns() - start
    need(child.returncode == 0, f"{cmd} failed: {err!r}")
    if key[0] == "cli":
        need(not err, f"CLI warning: {err!r}")
        return wall
    n, ns = map(int, err.split())
    need(n == p["decoded_bytes"] and 0 < ns <= wall, "bad driver result")
    return ns


def cpu_quota():
    # Check every ancestor of the unified cgroup, including user.slice.
    path = next(
        line[3:]
        for line in Path("/proc/self/cgroup").read_text().splitlines()
        if line.startswith("0::")
    )
    root = Path("/sys/fs/cgroup")
    group = root / path.lstrip("/")
    need(group.is_dir() and (root / "cgroup.controllers").exists(), "unknown CPU quota")
    limits = []
    while group != root:
        quota = group / "cpu.max"
        if quota.exists() and quota.read_text().split()[0] != "max":
            limits.append(quota.read_text().strip())
        group = group.parent
    return limits


def machine(work, dry):
    info = output("lscpu")
    (work / "lscpu.txt").write_text(info + "\n")
    fields = dict(line.split(":", 1) for line in info.splitlines() if ":" in line)
    return {
        "host": platform.node(),
        "cpu": fields["Model name"].strip(),
        "cores": int(fields["Core(s) per socket"]),
        "sockets": int(fields["Socket(s)"]),
        "logical": int(fields["CPU(s)"]),
        "affinity": sorted(os.sched_getaffinity(0)),
        "virtual": "hypervisor" in Path("/proc/cpuinfo").read_text(),
        "kernel": platform.release(),
        "quota": cpu_quota() if not dry else None,
        "thp": Path("/sys/kernel/mm/transparent_hugepage/enabled").read_text().strip(),
    }


def health():
    temps = [
        int(f.read_text())
        for f in Path("/sys/class/hwmon").glob("hwmon*/temp*_input")
        if (f.parent / "name").read_text().strip() == "coretemp"
    ]
    counters = sorted(CPU.glob("cpu[0-9]*/thermal_throttle/core_throttle_count"))
    return {
        "temp_mc": max(temps),
        "throttles": [int(f.read_text()) for f in counters],
        "governors": sorted(
            {f.read_text().strip() for f in CPU.glob("cpu*/cpufreq/scaling_governor")}
        ),
        "load": os.getloadavg()[0],
        "khz": [int(f.read_text()) for f in sorted(CPU.glob("cpu*/cpufreq/scaling_cur_freq"))],
        "quota": cpu_quota(),
    }


def gate(version, head):
    recipe = "bench-i9-release-" + version.replace(".", "-")
    tag = "refs/tags/ready/" + recipe
    refs = output(
        "git", "ls-remote", "--tags", "origin", tag, tag + "^{}", "refs/tags/hold/" + recipe
    )
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(
        tags.get(tag + "^{}", tags.get(tag)) == head and not any("/hold/" in k for k in tags),
        "no ready signal at this commit, or held",
    )
    need(not output("git", "status", "--porcelain", "--untracked-files=all"), "dirty checkout")
    subprocess.run(["sha256sum", "-c", f"bench/i9-release-{version}.frozen"], check=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("version")
    parser.add_argument("--dry", action="store_true")
    args = parser.parse_args()
    work = args.work.resolve()
    p = pin(args.version)
    head = output("git", "rev-parse", "HEAD")
    (work / "commits.txt").write_text(f"head {head}\ncrate {p['source']}\n")
    m = machine(work, args.dry)
    (work / "identity.json").write_text(
        json.dumps(dict(head=head, pin=p, machine=m, dry=args.dry), indent=2)
    )
    if not args.dry:
        check_machine(m, p)
        gate(args.version, head)
        check_health([health()], preflight=True)
    # A package below the checkout inherits its enclosing Cargo workspace on
    # release-era master. Keep the archive intact and build outside that tree.
    cache = Path(os.environ.get("XDG_CACHE_HOME", ""))
    if not cache.is_absolute():
        cache = Path.home() / ".cache"
    cache = cache / "upigz"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="release-", dir=cache) as tmp:
        gz, raw = prepare(work, Path(tmp), p)
        exact(work, p, gz, raw)
        if args.dry:
            print("DRY: all byte checks passed, no timed rounds")
            return
        rows = []
        with (work / "samples.jsonl").open("x") as log, (work / "health.jsonl").open("x") as stats:
            print(json.dumps(health()), file=stats, flush=True)
            for r, *key in plan():
                row = [r, *key, sample(work, p, gz, key)]
                print(json.dumps(row), file=log, flush=True)
                print(json.dumps(health()), file=stats, flush=True)
                rows.append(row)
        need(digest(gz) == p["gzip_sha256"], "input changed")
        check_health([json.loads(s) for s in (work / "health.jsonl").read_text().splitlines()])
        (work / "report.json").write_text(json.dumps(score(rows), indent=2))
        (work / "SHA256SUMS").write_text(
            "".join(f"{digest(work / name)}  {name}\n" for name in MANIFEST)
        )


if __name__ == "__main__":
    main()
