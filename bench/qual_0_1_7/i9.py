"""Runs bench/qual_0_1_7/rule.py on the i9. `i9.py WORK --dry` builds, checks every output and times nothing.

The launcher, the callers, and the machine and health checks are the earlier qualifications' own.
"""

import argparse
import json
import os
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
from rule import CORPORA, PIN, RECIPE, need, schedule, score, show  # noqa: E402

q5, git = q6.q5, q6.git
FROZEN = "bench/i9-qual-0.1.7.frozen"


def gate(head):
    """The commit is the tagged one, nothing holds it, and the checkout is clean."""
    tag, hold = f"refs/tags/ready/{RECIPE}", f"refs/tags/hold/{RECIPE}"
    refs = git("ls-remote", "--tags", "origin", tag, tag + "^{}", hold, hold + "^{}")
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(tags.get(tag + "^{}", tags.get(tag)) == head, "no ready signal at this commit")
    need(not any("/hold/" in k for k in tags), "held")
    need(not git("status", "--porcelain", "--untracked-files=all"), "dirty checkout")


def sources(scratch, cache):
    """0.1.6 as crates.io has it, and the candidate from its commit."""
    b, c = PIN["base"], PIN["cand"]
    crate = cache / "upigz-0.1.6.crate"
    if not (crate.exists() and q5.digest(crate) == b["sha256"]):
        with urllib.request.urlopen(b["url"], timeout=120) as r, crate.open("wb") as f:
            shutil.copyfileobj(r, f)
        need(q5.digest(crate) == b["sha256"], "0.1.6's crate is not the published file")
    with tarfile.open(crate) as tar:
        tar.extractall(scratch, filter="data")
    vcs = json.loads((scratch / "upigz-0.1.6/.cargo_vcs_info.json").read_text())
    need(vcs["git"]["sha1"] == b["commit"], "0.1.6's crate names another commit")
    for path, tree in c["source"].items():
        need(git("rev-parse", f"{c['commit']}:{path}") == tree, f"the candidate's {path}")
    archive, cand = scratch / "cand.tar", scratch / "cand"
    files = [*c["source"], "README.md", "LICENSE"]
    subprocess.run(["git", "archive", "-o", archive, c["commit"], *files], check=True, cwd=ROOT)
    cand.mkdir()
    with tarfile.open(archive) as tar:
        tar.extractall(cand, filter="data")
    return {"base": scratch / "upigz-0.1.6", "cand": cand}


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
        cmd = ["bash", str(HERE / "build.sh"), str(bins), arm, str(source)]
        subprocess.run(cmd, cwd=scratch, env=env, check=True)
    return bins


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


def summary(report):
    for name, c in report["controls"].items():
        print(f"A/A {name:24} {show(c['aa'])} {'ok' if c['ok'] else 'FAIL'}")
    for c in report["cells"]:
        b, n = c["base"], c["cand"]
        print(
            f"{c['file']:8} {c['contract']:6} {c['build']} {c['workers']:2}T  "
            f"{b['gbps'][0]:6.3f} -> {n['gbps'][0]:6.3f} GB/s  time/0.1.6 {show(c['time'])}  "
            f"CPUs {b['cpus']:5.2f} -> {n['cpus']:5.2f}  RSS {b['rss_mib']:5.1f} x{c['rss_ratio']:.3f}"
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
    commits = "".join(f"{arm} {PIN[arm]['commit']}\n" for arm in ("base", "cand"))
    (work / "commits.txt").write_text(f"head {head}\n{commits}")
    subprocess.run(["sha256sum", "-c", "--quiet", FROZEN], check=True, cwd=ROOT)
    if not args.dry:
        q6.check_machine(machine)
        gate(head)
        q6.check_health([q5.health()], preflight=True)

    base = Path(os.environ.get("XDG_CACHE_HOME", ""))
    # 0.1.5's cache: it has both files, and each is checked by digest
    cache = (base if base.is_absolute() else Path.home() / ".cache") / "upigz/qual-0.1.5"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="build-", dir=cache) as tmp:
        scratch = Path(tmp)
        bins = build(work, scratch, cache)
        files = {name: q5.fetch_corpus(name, cache) for name in CORPORA}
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
                rows.append([*key, *q6.sample(bins, None, files, key, scratch / "err")])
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
