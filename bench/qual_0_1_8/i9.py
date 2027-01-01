"""Runs bench/qual_0_1_8/rule.py on the i9. `i9.py WORK --dry` builds, checks every output and times nothing.

The launcher, the callers, the builds, and the machine and health checks are the earlier qualifications'
own. Until pin.json names the published base, `--dry --base COMMIT` stands in for it with a commit.
"""

import argparse
import ctypes
import json
import mmap
import os
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(HERE.parent / "qual_0_1_6")]
import qual as q6  # noqa: E402
from rule import CHANGES, CORPORA, OURS, PIN, RECIPE, SHARED, SMALL, need, schedule  # noqa: E402
from rule import score, show  # noqa: E402

q5, git = q6.q5, q6.git
FROZEN = "bench/i9-qual-0.1.8.frozen"
FILES = ("src", "Cargo.toml", "Cargo.lock")


def gate(head):
    """The commit is the tagged one, nothing holds it, and the checkout is clean."""
    tag, hold = f"refs/tags/ready/{RECIPE}", f"refs/tags/hold/{RECIPE}"
    refs = git("ls-remote", "--tags", "origin", tag, tag + "^{}", hold, hold + "^{}")
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(tags.get(tag + "^{}", tags.get(tag)) == head, "no ready signal at this commit")
    need(not any("/hold/" in k for k in tags), "held")
    need(not git("status", "--porcelain", "--untracked-files=all"), "dirty checkout")


def unpack(commit, dest):
    dest.mkdir()
    archive = dest.with_suffix(".tar")
    cmd = ["git", "archive", "-o", archive, commit, *FILES, "README.md", "LICENSE"]
    subprocess.run(cmd, check=True, cwd=ROOT)
    with tarfile.open(archive) as tar:
        tar.extractall(dest, filter="data")
    return dest


def published(scratch, cache):
    b = PIN["base"]
    name = f"upigz-{b['version']}"
    crate = cache / f"{name}.crate"
    if not (crate.exists() and q5.digest(crate) == b["sha256"]):
        with urllib.request.urlopen(b["url"], timeout=120) as r, crate.open("wb") as f:
            shutil.copyfileobj(r, f)
        need(q5.digest(crate) == b["sha256"], f"{crate.name} is not the published file")
    with tarfile.open(crate) as tar:
        tar.extractall(scratch, filter="data")
    vcs = json.loads((scratch / name / ".cargo_vcs_info.json").read_text())
    need(vcs["git"]["sha1"] == b["commit"], f"{crate.name} names another commit")
    return scratch / name


def sources(scratch, cache, stand_in):
    """The base as crates.io has it, the candidate from its commit, and it again without each change."""
    commit = PIN["cand"]["commit"]
    for path, tree in PIN["cand"]["source"].items():
        need(git("rev-parse", f"{commit}:{path}") == tree, f"the candidate's {path}")
    base = unpack(stand_in, scratch / "base") if stand_in else published(scratch, cache)
    out = {"base": base, "cand": unpack(commit, scratch / "cand")}
    for change in CHANGES:
        arm = f"no{change}"
        out[arm] = unpack(commit, scratch / arm)
        patch = HERE / f"without-{change}.patch"
        # (a checkout above it would make git skip every file; its tests aren't built here)
        env = {**os.environ, "GIT_CEILING_DIRECTORIES": str(scratch)}
        cmd = ["git", "apply", "--include=src/*", str(patch)]
        subprocess.run(cmd, check=True, cwd=out[arm], env=env)
        same = subprocess.run(
            ["diff", "-rq", out["cand"] / "src", out[arm] / "src"], stdout=subprocess.DEVNULL
        )
        need(same.returncode == 1, f"{patch.name} changed nothing")
    return out


def build(work, scratch, cache, stand_in):
    bins = work / "bins"
    bins.mkdir()
    keep = ("PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME")
    env = {k: os.environ[k] for k in keep if k in os.environ}
    rust = q6.MACHINE["rust"]
    env.update(LC_ALL="C", RUSTUP_TOOLCHAIN=rust)
    need(q5.output("rustc", "-V", env=env).split()[1] == rust, "another rustc")
    tools = (["gcc", "--version"], ["ld", "--version"], ["cargo", "-V"], ["rustc", "-vV"])
    said = [q5.output(*c, env=env) for c in tools]
    # A profile set for the whole machine would reach the ordinary build, and then it isn't one
    home = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    for config in (home / "config.toml", home / "config"):
        if config.exists():
            text = config.read_text()
            need("profile" not in text, f"{config} sets a Cargo profile")
            said.append(f"{config}:\n{text}")
    (work / "build.txt").write_text("\n".join(said) + "\n")
    for arm, source in sources(scratch, cache, stand_in).items():
        cmd = ["bash", str(HERE.parent / "qual_0_1_7/build.sh"), str(bins), arm, str(source)]
        subprocess.run(cmd, cwd=scratch, env=env, check=True)
    return bins


def right(path, name):
    pin = CORPORA[name]
    return (
        path.exists()
        and path.stat().st_size == pin["gzip_bytes"]
        and q5.digest(path) == pin["gzip_sha256"]
    )


def race(cache):
    """wd-race: the competitor comparison's copy, the race's, or a rebuild from the dated dump."""
    dest = cache / "wd-race.gz"
    places = (
        cache.parent / "compete/wd-race.gz",
        ROOT / "target/i9-race/corpus/wd-race.json.gz",
        cache.parent / "compete/wikidata/wd-race.json.gz",
    )
    if right(dest, "wd-race"):
        return dest
    found = next((p for p in places if right(p, "wd-race")), None)
    if not found:
        made = cache / "wikidata"
        cmd = [sys.executable, "-I", ROOT / "bench/wikidata_corpus.py", "build", made]
        subprocess.run(cmd, check=True)
        found = made / "wd-race.json.gz"
    shutil.copyfile(found, dest)
    need(right(dest, "wd-race"), "wd-race is not the registered file")
    return dest


def corpora(scratch, cache):
    files = {name: q5.fetch_corpus(name, cache) for name in SHARED}
    files["wd-race"] = race(cache)
    rivals = scratch / "rivals"
    with tarfile.open(ROOT / "bench/compete/i9-bins.tar.xz") as tar:
        tar.extractall(rivals, filter="data")
    want = json.loads((ROOT / "bench/compete/i9.json").read_text())["bins"]["gzip"]
    need(q5.digest(rivals / "gzip") == want, "gzip is not the comparison's")
    for name, whole in SMALL.items():
        files[name] = scratch / f"{name}.gz"
        q6.small_members(files[whole], files[name], rivals / "gzip")
        need(q5.digest(files[name]) == PIN["small"][name], f"{name} is not the registered file")
    return files


def cached_pages(path):
    """How many of a file's pages the system holds in memory (Python has no mincore of its own)."""
    size = path.stat().st_size
    libc = ctypes.CDLL(None, use_errno=True)
    libc.mmap.restype = ctypes.c_void_p
    libc.mmap.argtypes = [ctypes.c_void_p, ctypes.c_size_t, *[ctypes.c_int] * 3, ctypes.c_long]
    libc.mincore.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_char_p]
    libc.munmap.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    with path.open("rb") as f:
        at = libc.mmap(None, size, mmap.PROT_READ, mmap.MAP_SHARED, f.fileno(), 0)
    need(at != ctypes.c_void_p(-1).value, f"{path} can't be mapped")
    held = ctypes.create_string_buffer(-(-size // mmap.PAGESIZE))
    failed = libc.mincore(at, size, held)
    libc.munmap(at, size)
    need(not failed, f"{path}: mincore failed, error {ctypes.get_errno()}")
    return sum(b & 1 for b in held.raw)


def drop(path, tries=5):
    """Drop a file from the system's cache. Whether that worked: no page of it is still there."""
    with path.open("rb") as f:
        os.fsync(f.fileno())
        for i in range(tries):
            os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
            if not cached_pages(path):
                return True
            time.sleep(0.01 * 2**i)  # (something else had a page of it in use)
    return False


def command(bins, files, key, mode):
    file, contract, build, arm, t = key
    contract = "cli" if contract == "cold" else contract
    return q6.command(bins, None, files[file], contract, build, arm, t, mode)


def exact(work, bins, files, scratch):
    """Every distinct program, file, contract and worker count that will be timed writes the exact bytes."""
    dest, err = scratch / "out", scratch / "err"
    arms = dict.fromkeys((f, c, y, a, t) for f, c, y, _, a, t in schedule() if a != "dup")
    with (work / "checks.jsonl").open("x") as log:
        for key in arms:
            if key[1] == "cold":
                continue
            cmd = command(bins, files, key, "check")
            (status, *_), said = q6.launch(bins, dest, err, cmd)
            want = CORPORA[SMALL.get(key[0], key[0])]["decoded_sha256"]
            ok = status == 0 and not said and q5.digest(dest) == want
            dest.unlink()
            print(json.dumps([*key, ok]), file=log, flush=True)
            need(ok, f"{cmd} is not exact: {status} {said[-300:]!r}")
    return sum(k[1] != "cold" for k in arms)


def sample(bins, files, key, err):
    """[ns, CPU ns, peak RSS KiB]. A caller times its own call; a command is timed from launch to exit.
    None if the file had to leave the cache and didn't."""
    file, contract, build, _round, arm, t = key
    if contract == "cold" and not drop(files[file]):
        return None
    cmd = command(bins, files, (file, contract, build, arm, t), "sample")
    (status, wall, cpu_us, rss, _flt), said = q6.launch(bins, os.devnull, err, cmd)
    need(status == 0, f"{cmd} exited {status}: {said[-300:]!r}")
    if contract in ("cli", "cold"):
        need(not said, f"{cmd} said {said[-300:]!r}")
        return [wall, cpu_us * 1000, rss]
    n, ns, _drop, cpu = (int(x) for x in said.split()[:4])
    size = CORPORA[SMALL.get(file, file)]["decoded_bytes"]
    need(n == size and 0 < ns <= wall, f"{cmd}: bad result {said!r}")
    return [ns, cpu, rss]


def measure(work, bins, files, err, cold):
    """Times the schedule. (rows, whether the cold cells were measured): without them if a file ever stays
    in the cache, though those already timed stay in samples.jsonl."""
    rows = []
    with (work / "samples.jsonl").open("x") as log, (work / "health.jsonl").open("x") as stats:
        first = q5.health()
        print(json.dumps(first), file=stats, flush=True)
        for key in schedule():
            if key[1] == "cold" and not cold:
                continue
            got = sample(bins, files, key, err)
            if got is None:
                cold, rows = False, [r for r in rows if r[1] != "cold"]
                print(f"{key[0]} stayed in the cache: the cold cells are not measured", flush=True)
                continue
            rows.append([*key, *got])
            print(json.dumps(rows[-1]), file=log, flush=True)
            now = q5.health()
            print(json.dumps(now), file=stats, flush=True)
            q6.steady(now, first)
    return rows, cold


def summary(report):
    for name, c in report["controls"].items():
        print(f"A/A {name:26} {show(c['aa'])} {'ok' if c['ok'] else 'FAIL'}")
    for c in report["cells"]:
        print(f"\n{c['file']} {c['contract']} {c['workers']}T {c['build']}")
        for arm, g in c["gbps"].items():
            tail = ""
            if arm != "base":
                tail = f"time/base {show(c['time'][arm])}  RSS x{c['rss_ratio'][arm]:.3f}"
            print(
                f"  {arm:6} {g[0]:7.3f} GB/s {c['cpus'][arm]:5.2f} CPUs {c['rss_mib'][arm]:6.1f} MiB  {tail}"
            )
        for change, r in c["own"].items():
            print(f"  {change}'s own effect: {show(r)}")
    for change, why in report.get("own_gains", {}).items():
        print(f"{change} shows its gain: {why or 'ok'}")
    for arm, gs in report.get("gates", {}).items():
        for g, why in gs.items():
            print(f"{arm} {g}: {why or 'ok'}")
    print(f"\n{report['verdict']}\nrelease: {report['release']}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--dry", action="store_true")
    parser.add_argument("--base", help="a commit in place of the published base, only with --dry")
    args = parser.parse_args()
    need(args.dry or not args.base, "--base is only for --dry")
    socket.setdefaulttimeout(60)
    work = args.work.resolve()
    head = git("rev-parse", "HEAD")
    machine = q5.machine(work, args.dry)
    identity = {"head": head, "pin": PIN, "machine": machine, "dry": args.dry}
    (work / "identity.json").write_text(json.dumps(identity, indent=1) + "\n")
    commits = "".join(f"{arm} {PIN[arm]['commit']}\n" for arm in ("base", "cand"))
    (work / "commits.txt").write_text(f"head {head}\n{commits}")
    if not args.base:
        subprocess.run(["sha256sum", "-c", "--quiet", FROZEN], check=True, cwd=ROOT)
    if not args.dry:
        q6.check_machine(machine)
        gate(head)
        q6.check_health([q5.health()], preflight=True)

    base = Path(os.environ.get("XDG_CACHE_HOME", ""))
    # 0.1.5's cache: it has two of the files, and each is checked by digest
    cache = (base if base.is_absolute() else Path.home() / ".cache") / "upigz/qual-0.1.5"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="build-", dir=cache) as tmp:
        scratch = Path(tmp)
        bins = build(work, scratch, cache, args.base)
        files = corpora(scratch, cache)
        digests = {name: q5.digest(p) for name, p in files.items()}
        (work / "inputs.txt").write_text("".join(f"{d}  {n}.gz\n" for n, d in digests.items()))
        n = exact(work, bins, files, scratch)
        cold = all(drop(files[name]) for name in SHARED)
        print(f"files can be dropped from the cache: {cold}", flush=True)
        if args.dry:
            print(f"DRY: all {n} outputs are exact; nothing was timed")
            return
        rows, cold = measure(work, bins, files, scratch / "err", cold)
        need({k: q5.digest(p) for k, p in files.items()} == digests, "an input changed")
    report = score(rows, cold)
    (work / "report.json").write_text(json.dumps(report, indent=1) + "\n")
    summary(report)
    skip = ("console.log", "SHA256SUMS")
    names = sorted(p for p in work.rglob("*") if p.is_file() and p.name not in skip)
    sums = "".join(f"{q5.digest(p)}  {p.relative_to(work)}\n" for p in names)
    (work / "SHA256SUMS").write_text(sums)
    sys.exit(not report["valid"])


if __name__ == "__main__":
    main()
