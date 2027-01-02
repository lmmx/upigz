"""Runs bench/qual_0_1_10/rule.py on the i9. `i9.py WORK --dry` builds, checks every output and times nothing.

The launcher, the callers, and the machine and health checks are the earlier qualifications' own.
"""

import argparse
import hashlib
import json
import os
import random
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(HERE.parent / "qual_0_1_6")]
import qual as q6  # noqa: E402
from rule import CORPORA, PIN, RECIPE, SHARED, need, schedule, score, show  # noqa: E402

q5, git = q6.q5, q6.git
FROZEN = "bench/i9-qual-0.1.10.frozen"


def gate(head):
    """The commit is the tagged one, nothing holds it, and the checkout is clean."""
    tag, hold = f"refs/tags/ready/{RECIPE}", f"refs/tags/hold/{RECIPE}"
    refs = git("ls-remote", "--tags", "origin", tag, tag + "^{}", hold, hold + "^{}")
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(tags.get(tag + "^{}", tags.get(tag)) == head, "no ready signal at this commit")
    need(not any("/hold/" in k for k in tags), "held")
    need(not git("status", "--porcelain", "--untracked-files=all"), "dirty checkout")


def fetch_crate(pin, version, scratch, cache):
    """Download (or reuse) a published crates.io archive, verify digest and VCS commit, and extract."""
    crate = cache / f"upigz-{version}.crate"
    if not (crate.exists() and q5.digest(crate) == pin["sha256"]):
        with urllib.request.urlopen(pin["url"], timeout=120) as r, crate.open("wb") as f:
            shutil.copyfileobj(r, f)
        need(q5.digest(crate) == pin["sha256"], f"{version}'s crate is not the published file")
    with tarfile.open(crate) as tar:
        tar.extractall(scratch, filter="data")
    extracted = scratch / f"upigz-{version}"
    vcs = json.loads((extracted / ".cargo_vcs_info.json").read_text())
    need(vcs["git"]["sha1"] == pin["commit"], f"{version}'s crate names another commit")
    return extracted


def sources(scratch, cache):
    """Published 0.1.9, candidate from its commit, published 0.1.8, and 0.1.8 + Pass-1 overlay."""
    base = fetch_crate(PIN["base"], "0.1.9", scratch, cache)
    base018 = fetch_crate(PIN["base018"], "0.1.8", scratch, cache)

    c = PIN["cand"]
    for path, tree in c["source"].items():
        need(git("rev-parse", f"{c['commit']}:{path}") == tree, f"the candidate's {path}")
    archive, cand = scratch / "cand.tar", scratch / "cand"
    files = [*c["source"], "README.md", "LICENSE"]
    subprocess.run(["git", "archive", "-o", archive, c["commit"], *files], check=True, cwd=ROOT)
    cand.mkdir()
    with tarfile.open(archive) as tar:
        tar.extractall(cand, filter="data")

    cand018 = scratch / "cand018"
    shutil.copytree(base018, cand018)
    for rel, want in PIN["cand018"]["overlay"].items():
        src, dst = cand / rel, cand018 / rel
        need(q5.digest(src) == want, f"overlay source {rel} does not match pinned digest")
        shutil.copyfile(src, dst)
        need(q5.digest(dst) == want, f"overlay target {rel} does not match pinned digest")

    return {"base": base, "cand": cand, "base018": base018, "cand018": cand018}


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
    """Whether `path` is the registered file."""
    pin = CORPORA[name]
    size = path.exists() and path.stat().st_size
    return size == pin["gzip_bytes"] and q5.digest(path) == pin["gzip_sha256"]


def race(cache):
    """wd-race: a copy that an earlier run left, or a rebuild from the dated dump."""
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


def long_runs(scratch):
    """Records of 33 to 40 random bytes and one of 200 nine-byte words, as `gzip -6 -n` writes them: a
    match for almost every word, with that many literals before it."""
    rng = random.Random(40)
    words = [rng.randbytes(9) for _ in range(200)]
    raw = bytearray()
    for _ in range(2_000_000):
        b = rng.randbytes(42)
        raw += b[: 33 + b[40] % 8] + words[b[41] % 200]
    need(hashlib.sha256(raw).hexdigest() == CORPORA["long-runs"]["decoded_sha256"], "long-runs")
    with tarfile.open(ROOT / "bench/compete/i9-bins.tar.xz") as tar:
        tar.extract("gzip", scratch, filter="data")
    want = json.loads((ROOT / "bench/compete/i9.json").read_text())["bins"]["gzip"]
    need(q5.digest(scratch / "gzip") == want, "gzip is not the comparison's")
    dest = scratch / "long-runs.gz"
    with dest.open("wb") as out:
        subprocess.run([scratch / "gzip", "-6", "-n", "-c"], input=raw, stdout=out, check=True)
    need(right(dest, "long-runs"), "long-runs is not the registered file")
    return dest


def corpora(scratch, cache):
    files = {name: q5.fetch_corpus(name, cache) for name in SHARED}
    return {**files, "wd-race": race(cache), "long-runs": long_runs(scratch)}


def exact(work, bins, files, scratch):
    """Every distinct program, file, contract and worker count that will be timed writes the exact bytes."""
    dest, err = scratch / "out", scratch / "err"
    arms = dict.fromkeys((f, c, y, a, t) for f, c, y, _, a, t in schedule() if a != "dup")
    with (work / "checks.jsonl").open("x") as log:
        for file, contract, layout, arm, t in arms:
            cmd = q6.command(bins, None, files[file], contract, layout, arm, t, "check")
            (status, *_), said = q6.launch(bins, dest, err, cmd)
            ok = status == 0 and not said and q5.digest(dest) == CORPORA[file]["decoded_sha256"]
            dest.unlink()
            print(json.dumps([file, contract, layout, arm, t, ok]), file=log, flush=True)
            need(ok, f"{cmd} is not exact: {status} {said[-300:]!r}")
    return len(arms)


def sample(bins, files, key, err):
    """[ns, CPU ns, peak RSS KiB]. A caller times its own call; a command is timed from launch to exit."""
    file, contract, build, _round, arm, t = key
    cmd = q6.command(bins, None, files[file], contract, build, arm, t, "sample")
    (status, wall, cpu_us, rss, _flt), said = q6.launch(bins, os.devnull, err, cmd)
    need(status == 0, f"{cmd} exited {status}: {said[-300:]!r}")
    if contract == "cli":
        need(not said, f"{cmd} said {said[-300:]!r}")
        return [wall, cpu_us * 1000, rss]
    n, ns, _drop, cpu = (int(x) for x in said.split()[:4])
    need(n == CORPORA[file]["decoded_bytes"] and 0 < ns <= wall, f"{cmd}: bad result {said!r}")
    return [ns, cpu, rss]


def summary(report):
    for name, c in report["controls"].items():
        print(f"A/A {name:24} {show(c['aa'])} {'ok' if c['ok'] else 'FAIL'}")
    for c in report["cells"]:
        b, n = c["base"], c["cand"]
        print(
            f"{c['file']:9} {c['contract']:6} {c['build']} {c['workers']:2}T  "
            f"{b['gbps'][0]:6.3f} -> {n['gbps'][0]:6.3f} GB/s  time/0.1.9 {show(c['time'])}  "
            f"CPUs {b['cpus']:5.2f} -> {n['cpus']:5.2f}  RSS {b['rss_mib']:5.1f} x{c['rss_ratio']:.3f}"
        )
    if report.get("composability"):
        print("\nReplay composability (vs 0.1.8):")
        for e in report["composability"]:
            print(
                f"  {e['file']} {e['contract']:6} {e['build']} {e['workers']:2}T  "
                f"replay {e['replay_only'][0]:.4f}  p1 {e['pass1_only'][0]:.4f}  "
                f"both {show(e['combined'])}  pred {e['predicted']:.4f}  int {e['interaction']:.4f}"
            )
    t = report["target"]
    print(
        f"\nTarget ({t['file']} {t['contract']} {t['build']} {t['workers']}T): "
        f"{t['base_gbps'][0]:.3f} -> {t['cand_gbps'][0]:.3f} GB/s "
        f"(goal >= {t['goal_gbps']:.1f} GB/s: {'MET' if t['met'] else 'NOT MET'})"
    )
    for g, why in report.get("gates", {}).items():
        print(f"{g}: {why or 'ok'}")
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
    commits = (
        f"head {head}\n"
        f"base {PIN['base']['commit']}\n"
        f"cand {PIN['cand']['commit']}\n"
        f"base018 {PIN['base018']['commit']}\n"
        f"cand018 {PIN['base018']['commit']}+{PIN['cand018']['overlay_commit']}\n"
    )
    (work / "commits.txt").write_text(commits)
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
        if args.dry:
            print(f"DRY: all {n} outputs are exact; nothing was timed")
            return
        rows = []
        with (work / "samples.jsonl").open("x") as log, (work / "health.jsonl").open("x") as stats:
            first = q5.health()
            print(json.dumps(first), file=stats, flush=True)
            for key in schedule():
                rows.append([*key, *sample(bins, files, key, scratch / "err")])
                print(json.dumps(rows[-1]), file=log, flush=True)
                now = q5.health()
                print(json.dumps(now), file=stats, flush=True)
                q6.steady(now, first)
        need({k: q5.digest(p) for k, p in files.items()} == digests, "an input changed")
    report = score(rows)
    (work / "report.json").write_text(json.dumps(report, indent=1) + "\n")
    summary(report)
    skip = ("console.log", "SHA256SUMS")
    names = sorted(p for p in work.rglob("*") if p.is_file() and p.name not in skip)
    sums = "".join(f"{q5.digest(p)}  {p.relative_to(work)}\n" for p in names)
    (work / "SHA256SUMS").write_text(sums)
    sys.exit(not report["valid"])


if __name__ == "__main__":
    main()
