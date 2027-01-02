"""Runs bench/qual_0_1_10_both/rule.py on the i9. `i9.py WORK --dry` builds, checks every output and times nothing.

The launcher, the callers, the builds, and the machine and health checks are the earlier qualifications'
own, and most of this file is bench/qual_0_1_8/i9.py's.
"""

import argparse
import ctypes
import gzip
import hashlib
import json
import mmap
import os
import random
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(HERE.parent / "qual_0_1_6")]
import qual as q6  # noqa: E402
from rule import ALONE, CORPORA, MEMBERS, PIN, RECIPE, SHARED, need, schedule, score, show  # noqa: E402

q5, git = q6.q5, q6.git
FROZEN = "bench/i9-qual-0.1.10-both.frozen"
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


def sources(scratch, cache):
    """The base as crates.io has it, and each other source from its own commit."""
    out = {"base": published(scratch, cache)}
    for arm in ("cand", *ALONE.values()):
        pin = PIN[arm]
        for path, tree in pin["source"].items():
            need(git("rev-parse", f"{pin['commit']}:{path}") == tree, f"{arm}'s {path}")
        out[arm] = unpack(pin["commit"], scratch / arm)
    return out


def build(work, scratch, cache):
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
    for arm, source in sources(scratch, cache).items():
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


def long_runs(scratch, gzip_bin):
    """Records of 33 to 40 random bytes and one of 200 nine-byte words, as `gzip -6 -n` writes them: a
    match for almost every word, with that many literals before it. (bench/qual_0_1_9's own file)"""
    rng = random.Random(40)
    words = [rng.randbytes(9) for _ in range(200)]
    raw = bytearray()
    for _ in range(2_000_000):
        b = rng.randbytes(42)
        raw += b[: 33 + b[40] % 8] + words[b[41] % 200]
    need(hashlib.sha256(raw).hexdigest() == CORPORA["long-runs"]["decoded_sha256"], "long-runs")
    dest = scratch / "long-runs.gz"
    with dest.open("wb") as out:
        subprocess.run([gzip_bin, "-6", "-n", "-c"], input=raw, stdout=out, check=True)
    return dest


def members(source, dest, gzip_bin, size):
    """`source`'s bytes as separate gzip members of `size` bytes, each `gzip -6 -n`'s own output."""
    with gzip.open(source) as f, dest.open("wb") as out:
        while block := f.read(size):
            subprocess.run([gzip_bin, "-6", "-n", "-c"], input=block, stdout=out, check=True)
    return dest


def isal(source, scratch, igzip):
    """`source`'s bytes as one member, by ISA-L's default level. Its bytes depend on the processor, so it
    is checked by what it decodes to, and inputs.txt records its digest."""
    raw, dest = scratch / "isal.raw", scratch / "wd-256-isal.gz"
    with gzip.open(source) as f, raw.open("wb") as out:
        shutil.copyfileobj(f, out)
    with dest.open("wb") as out:
        subprocess.run([igzip, "-2", "-n", "-c", raw], stdout=out, check=True)
    raw.unlink()
    got = hashlib.sha256()
    with dest.open("rb") as f:
        one = zlib.decompressobj(31)
        while block := f.read(1 << 20):
            got.update(one.decompress(block))
    need(one.eof and not one.unused_data, "ISA-L's file is not one whole member")
    need(got.hexdigest() == CORPORA["wd-256-isal"]["decoded_sha256"], "ISA-L's file")
    return dest


def corpora(scratch, cache):
    files = {name: q5.fetch_corpus(name, cache) for name in SHARED}
    files["wd-race"] = race(cache)
    rivals = scratch / "rivals"
    with tarfile.open(ROOT / "bench/compete/i9-bins.tar.xz") as tar:
        tar.extractall(rivals, filter="data")
    want = json.loads((ROOT / "bench/compete/i9.json").read_text())["bins"]
    for name in ("gzip", "igzip"):
        need(q5.digest(rivals / name) == want[name], f"{name} is not the comparison's")
    files["long-runs"] = long_runs(scratch, rivals / "gzip")
    for name, (whole, size) in MEMBERS.items():
        files[name] = members(files[whole], scratch / f"{name}.gz", rivals / "gzip", size)
    for name in ("long-runs", *MEMBERS):
        need(right(files[name], name), f"{name} is not the registered file")
    files["wd-256-isal"] = isal(files["wd-256"], scratch, rivals / "igzip")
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
            want = CORPORA[key[0]]["decoded_sha256"]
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
    size = CORPORA[file]["decoded_bytes"]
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
                tail = f"time/0.1.9 {show(c['time'][arm])}  RSS x{c['rss_ratio'][arm]:.3f}"
            print(
                f"  {arm:8} {g[0]:7.3f} GB/s {c['cpus'][arm]:5.2f} CPUs {c['rss_mib'][arm]:6.1f} MiB  {tail}"
            )
        for change, (r, rss) in c["own"].items():
            print(f"  {change}'s own effect: time {show(r)}  RSS {show(rss)}")
    for arm in report.get("gains", {}):
        for what in ("gains", "gates"):
            for g, why in report[what][arm].items():
                print(f"{arm} {g}{' shows its gain' if what == 'gains' else ''}: {why or 'ok'}")
    print(f"\n{report['verdict']}\nrelease: {report['release']}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--dry", action="store_true")
    args = parser.parse_args()
    socket.setdefaulttimeout(60)
    work = args.work.resolve()
    head = git("rev-parse", "HEAD")
    machine = q5.machine(work, args.dry)
    identity = {"head": head, "pin": PIN, "machine": machine, "dry": args.dry}
    (work / "identity.json").write_text(json.dumps(identity, indent=1) + "\n")
    commits = "".join(f"{arm} {PIN[arm]['commit']}\n" for arm in ("base", "cand", *ALONE.values()))
    (work / "commits.txt").write_text(f"head {head}\n{commits}")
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
        bins = build(work, scratch, cache)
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
