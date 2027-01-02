"""Runs bench/qual_cli_p1/rule.py on the i9. `i9.py WORK --dry` builds, checks every output and
times nothing.

Supports pinned individual arms (`nop1` = PR 122 CLI, `nocli` = PR 123 p1-direct-tokens) and
SHA-256-verified source overlay composition (`cand` = `nop1` + `nocli`'s tokens.rs/tables.rs),
alongside `mincore`-verified cold eviction (`cold`), regular-file stdin (`stdin`), and first-byte
latency (`ttfb`).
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
from rule import (  # noqa: E402
    CHANGES,
    CORPORA,
    PIN,
    RECIPE,
    SHARED,
    SMALL,
    need,
    schedule,
    score,
    show,
)

q5, git = q6.q5, q6.git
FROZEN = "bench/i9-qual-cli-p1.frozen"
FILES = ("src", "Cargo.toml", "Cargo.lock")


def gate(head):
    """The commit is the tagged one, nothing holds it, and the checkout is clean."""
    tag, hold = f"refs/tags/ready/{RECIPE}", f"refs/tags/hold/{RECIPE}"
    refs = git("ls-remote", "--tags", "origin", tag, tag + "^{}", hold, hold + "^{}")
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(tags.get(tag + "^{}", tags.get(tag)) == head, "no ready signal at this commit")
    need(not any("/hold/" in k for k in tags), "held")
    need(not git("status", "--porcelain", "--untracked-files=all"), "dirty checkout")


def ensure_commit(commit, ref=None):
    """Ensure `commit` exists in the local object store, fetching `ref` from origin if needed."""
    have = subprocess.run(
        ["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=ROOT, stderr=subprocess.DEVNULL
    )
    if have.returncode == 0:
        return
    need(bool(ref), f"missing pinned commit {commit} and no ref to fetch")
    subprocess.run(["git", "fetch", "--no-tags", "origin", ref], cwd=ROOT, check=True)
    have2 = subprocess.run(["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=ROOT)
    need(have2.returncode == 0, f"fetched {ref} but commit {commit} is still absent")


def unpack(commit, dest):
    dest.mkdir()
    archive = dest.with_suffix(".tar")
    cmd = ["git", "archive", "-o", archive, commit, *FILES, "README.md", "LICENSE"]
    subprocess.run(cmd, check=True, cwd=ROOT)
    with tarfile.open(archive) as tar:
        tar.extractall(dest, filter="data")
    return dest


def unpack_pinned(spec, dest):
    commit = spec["commit"]
    ensure_commit(commit, spec.get("ref"))
    for path, tree in spec["source"].items():
        need(git("rev-parse", f"{commit}:{path}") == tree, f"{commit}'s {path} does not match pin")
    return unpack(commit, dest)


def unpack_overlay(spec, base_dir, dest):
    """Copy `base_dir` and overlay pinned files from `overlay_commit`, verifying SHA-256."""
    shutil.copytree(base_dir, dest)
    commit = spec["overlay_commit"]
    ensure_commit(commit, spec.get("overlay_ref"))
    for rel, want_sha in spec["overlay"].items():
        blob = subprocess.run(
            ["git", "show", f"{commit}:{rel}"], cwd=ROOT, stdout=subprocess.PIPE, check=True
        ).stdout
        target = dest / rel
        target.write_bytes(blob)
        need(q5.digest(target) == want_sha, f"overlay {rel} from {commit} does not match SHA-256")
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
    """Published 0.1.9 base, individual arms (`nop1`, `nocli`), and combined `cand`."""
    base = unpack(stand_in, scratch / "base") if stand_in else published(scratch, cache)
    out = {"base": base}
    for change in CHANGES:
        arm = f"no{change}"
        if arm in PIN and "commit" in PIN[arm]:
            out[arm] = unpack_pinned(PIN[arm], scratch / arm)
    cand_spec = PIN["cand"]
    if "overlay" in cand_spec:
        src_arm = cand_spec["from"]
        need(src_arm in out, f"cand overlay source arm {src_arm} not unpacked")
        out["cand"] = unpack_overlay(cand_spec, out[src_arm], scratch / "cand")
    else:
        out["cand"] = unpack_pinned(cand_spec, scratch / "cand")
    for change in CHANGES:
        arm = f"no{change}"
        need(arm in out, f"missing pinned ablation arm {arm}")
        same = subprocess.run(
            ["diff", "-rq", out["cand"] / "src", out[arm] / "src"], stdout=subprocess.DEVNULL
        )
        need(same.returncode == 1, f"{arm} changed nothing relative to cand")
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
    home = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    for config in (home / "config.toml", home / "config"):
        if config.exists():
            text = config.read_text()
            need("profile" not in text, f"{config} sets a Cargo profile")
            said.append(f"{config}:\n{text}")
    (work / "build.txt").write_text("\n".join(said) + "\n")
    for arm, source in sources(scratch, cache, stand_in).items():
        cmd = ["bash", str(HERE / "build.sh"), str(bins), arm, str(source)]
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
        subprocess.run(
            [sys.executable, "-I", ROOT / "bench/wikidata_corpus.py", "build", made], check=True
        )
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
    """Count resident page-cache pages for `path` via mincore(2)."""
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
    """Evict `path` from the page cache and confirm zero resident pages remain."""
    with path.open("rb") as f:
        os.fsync(f.fileno())
        for i in range(tries):
            os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
            if not cached_pages(path):
                return True
            time.sleep(0.01 * 2**i)
    return False


def command(bins, files, key, mode):
    file, contract, build, arm, t = key
    real_arm = "base" if arm == "dup" else arm
    if contract in ("cli", "cold", "ttfb"):
        return [str(bins / f"{real_arm}-{build}"), "-p", str(t), str(files[file])]
    if contract == "stdin":
        return [str(bins / f"{real_arm}-{build}"), "-p", str(t)]
    return [str(bins / f"api-{real_arm}-{build}"), str(files[file]), str(t), contract, mode]


def launch_cli(bins, mode, in_path, out_path, err_path, cmd):
    run = [str(bins / "launch_cli"), mode, str(in_path), str(out_path), str(err_path), *cmd]
    said = subprocess.run(
        run, stdout=subprocess.PIPE, text=True, check=True, timeout=120, env=q5.CHILD_ENV
    ).stdout
    return [int(x) for x in said.split()], err_path.read_text()


def exact(work, bins, files, scratch):
    """Verify every distinct (file, contract, build, arm, workers) emits exact SHA-256 bytes."""
    dest, err = scratch / "out", scratch / "err"
    arms = dict.fromkeys((f, c, y, a, t) for f, c, y, _, a, t in schedule() if a != "dup")
    checked = 0
    with (work / "checks.jsonl").open("x") as log:
        for key in arms:
            file, contract, _build, _arm, _t = key
            if contract == "cold":
                continue
            cmd = command(bins, files, key, "check")
            if contract == "stdin":
                (status, *_), said = launch_cli(bins, "io", files[file], dest, err, cmd)
            elif contract == "ttfb":
                (status, *_), said = launch_cli(bins, "ttfb", os.devnull, dest, err, cmd)
            else:
                (status, *_), said = q6.launch(bins, dest, err, cmd)
            want = CORPORA[SMALL.get(file, file)]["decoded_sha256"]
            ok = status == 0 and not said and q5.digest(dest) == want
            dest.unlink()
            print(json.dumps([*key, ok]), file=log, flush=True)
            need(ok, f"{cmd} is not exact: {status} {said[-300:]!r}")
            checked += 1
    return checked


def sample(bins, files, key, err):
    """Return [metric_ns, cpu_ns, peak_rss_kib], or None if a cold eviction failed."""
    file, contract, build, _round, arm, t = key
    if contract == "cold" and not drop(files[file]):
        return None
    cmd = command(bins, files, (file, contract, build, arm, t), "sample")
    size = CORPORA[SMALL.get(file, file)]["decoded_bytes"]
    if contract == "stdin":
        (status, wall, cpu_us, rss, _flt), said = launch_cli(
            bins, "io", files[file], os.devnull, err, cmd
        )
        need(status == 0 and not said, f"{cmd} failed: {status} {said[-300:]!r}")
        return [wall, cpu_us * 1000, rss]
    if contract == "ttfb":
        (status, ttfb, wall, cpu_us, rss, _flt, n_out), said = launch_cli(
            bins, "ttfb", os.devnull, os.devnull, err, cmd
        )
        need(status == 0 and not said, f"{cmd} failed: {status} {said[-300:]!r}")
        need(n_out == size and 0 < ttfb <= wall, f"{cmd}: bad ttfb {ttfb}/{wall} out={n_out}")
        return [ttfb, cpu_us * 1000, rss]
    (status, wall, cpu_us, rss, _flt), said = q6.launch(bins, os.devnull, err, cmd)
    need(status == 0, f"{cmd} exited {status}: {said[-300:]!r}")
    if contract in ("cli", "cold"):
        need(not said, f"{cmd} said {said[-300:]!r}")
        return [wall, cpu_us * 1000, rss]
    n, ns, _drop, cpu = (int(x) for x in said.split()[:4])
    need(n == size and 0 < ns <= wall, f"{cmd}: bad result {said!r}")
    return [ns, cpu, rss]


def measure(work, bins, files, err, cold):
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
                print(f"{key[0]} stayed in the cache: cold cells omitted", flush=True)
                continue
            rows.append([*key, *got])
            print(json.dumps(rows[-1]), file=log, flush=True)
            now = q5.health()
            print(json.dumps(now), file=stats, flush=True)
            q6.steady(now, first)
    return rows, cold


def summary(report):
    for name, c in report["controls"].items():
        print(f"A/A {name:28} {show(c['aa'])} {'ok' if c['ok'] else 'FAIL'}")
    for c in report["cells"]:
        print(f"\n{c['file']} {c['contract']} {c['workers']}T {c['build']}")
        for arm, ms in c["ms"].items():
            gbps = f"  {c['gbps'][arm][0]:6.3f} GB/s" if arm in c["gbps"] else ""
            ratio_s = f"  x{show(c['time'][arm])}" if arm in c["time"] else ""
            print(
                f"  {arm:6} {ms[0]:7.2f} ms{gbps}  CPUs {c['cpus'][arm]:5.2f}  "
                f"RSS {c['rss_mib'][arm]:5.1f} MiB{ratio_s}"
            )
    for g, why in report.get("own_gains", {}).items():
        print(f"own_gain[{g}]: {why or 'ok'}")
    for arm, gs in report.get("gates", {}).items():
        for g, why in gs.items():
            print(f"gate[{arm}].{g}: {why or 'ok'}")
    print(f"\n{report['verdict']}\nrelease: {report['release']}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--dry", action="store_true")
    parser.add_argument("--base", help="stand-in commit for --dry only")
    args = parser.parse_args()
    need(args.dry or not args.base, "--base is only for --dry")
    socket.setdefaulttimeout(60)
    work = args.work.resolve()
    head = git("rev-parse", "HEAD")
    machine = q5.machine(work, args.dry)
    identity = {"head": head, "pin": PIN, "machine": machine, "dry": args.dry}
    (work / "identity.json").write_text(json.dumps(identity, indent=1) + "\n")
    arms_txt = []
    for arm in ("base", "nop1", "nocli", "cand"):
        if arm in PIN:
            sha = PIN[arm].get("commit", f"overlay:{PIN[arm].get('overlay_commit', '')}")
            arms_txt.append(f"{arm} {sha}\n")
    (work / "commits.txt").write_text(f"head {head}\n" + "".join(arms_txt))
    if Path(ROOT / FROZEN).exists():
        subprocess.run(["sha256sum", "-c", "--quiet", FROZEN], check=True, cwd=ROOT)
    elif not args.dry:
        need(False, f"missing frozen manifest {FROZEN}")
    if not args.dry:
        q6.check_machine(machine)
        gate(head)
        q6.check_health([q5.health()], preflight=True)

    base = Path(os.environ.get("XDG_CACHE_HOME", ""))
    cache = (base if base.is_absolute() else Path.home() / ".cache") / "upigz/qual-0.1.5"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="build-", dir=cache) as tmp:
        scratch = Path(tmp)
        bins = build(work, scratch, cache, args.base)
        files = corpora(scratch, cache)
        digests = {name: q5.digest(p) for name, p in files.items()}
        (work / "inputs.txt").write_text("".join(f"{d}  {n}.gz\n" for n, d in digests.items()))
        n = exact(work, bins, files, scratch)
        if args.dry:
            print(f"DRY: all {n} outputs are exact; nothing was timed")
            return
        rows, cold = measure(work, bins, files, scratch / "err", cold=True)
        need({k: q5.digest(p) for k, p in files.items()} == digests, "an input changed")
    report = score(rows, cold=cold)
    (work / "report.json").write_text(json.dumps(report, indent=1) + "\n")
    summary(report)
    skip = ("console.log", "SHA256SUMS")
    names = sorted(p for p in work.rglob("*") if p.is_file() and p.name not in skip)
    sums = "".join(f"{q5.digest(p)}  {p.relative_to(work)}\n" for p in names)
    (work / "SHA256SUMS").write_text(sums)
    sys.exit(not report["valid"])


if __name__ == "__main__":
    main()
