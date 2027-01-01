"""Runs bench/qual_0_1_6/plan.py on the i9. `qual.py WORK --dry` builds, checks every output and times nothing.

The machine, quota and health readings are bench/qual_0_1_5/run.py's own; the one-thread rivals are the
comparison's own programs (bench/compete/i9-bins.tar.xz), by digest.
"""

import argparse
import gzip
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
sys.path[:0] = [str(HERE), str(HERE.parent / "qual_0_1_5")]
import run as q5  # noqa: E402
from plan import CORPORA, PIN, RECIPE, RIVAL_CLI, SMALL, need, schedule, score, show  # noqa: E402
from protocol import MACHINE, check_health, check_machine  # noqa: E402

FROZEN = "bench/i9-qual-0.1.6.frozen"
MEMBER = 65280


def git(*args):
    return q5.output("git", *args, cwd=ROOT)


def gate(head):
    """The commit is the tagged one, nothing holds it, and every frozen file is as reviewed."""
    tag, hold = f"refs/tags/ready/{RECIPE}", f"refs/tags/hold/{RECIPE}"
    refs = git("ls-remote", "--tags", "origin", tag, tag + "^{}", hold, hold + "^{}")
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(tags.get(tag + "^{}", tags.get(tag)) == head, "no ready signal at this commit")
    need(not any("/hold/" in k for k in tags), "held")
    need(not git("status", "--porcelain", "--untracked-files=all"), "dirty checkout")


def sources(scratch, cache):
    """Each source in a directory of its own: 0.1.5 from crates.io, the other two from their commits."""
    b = PIN["base"]
    crate = cache / "upigz-0.1.5.crate"
    if not (crate.exists() and q5.digest(crate) == b["sha256"]):
        with urllib.request.urlopen(b["url"], timeout=120) as r, crate.open("wb") as f:
            shutil.copyfileobj(r, f)
        need(q5.digest(crate) == b["sha256"], "0.1.5's crate is not the published file")
    with tarfile.open(crate) as tar:
        tar.extractall(scratch, filter="data")
    vcs = json.loads((scratch / "upigz-0.1.5/.cargo_vcs_info.json").read_text())
    need(vcs["git"]["sha1"] == b["commit"], "0.1.5's crate names another commit")
    out = {"base": scratch / "upigz-0.1.5"}
    for arm in ("direct", "cand"):
        commit, want = PIN[arm]["commit"], PIN[arm]["source"]
        for path, tree in want.items():
            need(git("rev-parse", f"{commit}:{path}") == tree, f"{arm}'s {path} is not the pin's")
        out[arm] = scratch / arm
        out[arm].mkdir()
        files = [*want, "README.md", "LICENSE"]
        archive = scratch / f"{arm}.tar"
        subprocess.run(["git", "archive", "-o", archive, commit, *files], check=True, cwd=ROOT)
        with tarfile.open(archive) as tar:
            tar.extractall(out[arm], filter="data")
    return out


def build(work, scratch, cache):
    bins = work / "bins"
    bins.mkdir()
    env = {
        k: os.environ[k] for k in ("PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME") if k in os.environ
    }
    env.update(LC_ALL="C", RUSTUP_TOOLCHAIN=MACHINE["rust"])
    need(q5.output("rustc", "-V", env=env).split()[1] == MACHINE["rust"], "another rustc")
    tools = (["gcc", "--version"], ["ld", "--version"], ["cargo", "-V"], ["rustc", "-vV"])
    (work / "build.txt").write_text("\n".join(q5.output(*c, env=env) for c in tools) + "\n")
    for arm, source in sources(scratch, cache).items():
        cmd = ["bash", str(HERE / "build.sh"), str(bins), arm, str(source)]
        subprocess.run(cmd, cwd=scratch, env=env, check=True)
    want = json.loads((ROOT / "bench/compete/i9.json").read_text())["bins"]
    rivals = scratch / "rivals"
    with tarfile.open(ROOT / "bench/compete/i9-bins.tar.xz") as tar:
        tar.extractall(rivals, filter="data")
    names = [c.split()[0] for c in RIVAL_CLI.values()] + [f"api-{r}" for r in RIVAL_CLI] + ["gzip"]
    for name in names:
        need(q5.digest(rivals / name) == want[name], f"{name} is not the comparison's")
    return bins, rivals


def small_members(source, dest, gzip_bin):
    """`source`'s bytes as separate gzip members of MEMBER bytes, each `gzip -6 -n`'s own output."""
    with gzip.open(source) as f, dest.open("wb") as out:
        while block := f.read(MEMBER):
            subprocess.run([gzip_bin, "-6", "-n", "-c"], input=block, stdout=out, check=True)


def corpora(scratch, cache, rivals):
    files = {name: q5.fetch_corpus(name, cache) for name in CORPORA}
    for name, whole in SMALL.items():
        files[name] = scratch / f"{name}.gz"
        small_members(files[whole], files[name], rivals / "gzip")
        need(q5.digest(files[name]) == PIN["small"][name], f"{name} is not the registered file")
    return files


def command(bins, rivals, gz, contract, layout, arm, threads, mode):
    arm = "base" if arm == "dup" else arm
    if contract == "cli":
        if arm in RIVAL_CLI:
            prog, *rest = RIVAL_CLI[arm].split()
            return [str(rivals / prog), *rest, str(gz)]
        return [str(bins / f"{arm}-{layout}"), "-p", str(threads), str(gz)]
    if arm in RIVAL_CLI:
        mode = "check" if mode == "check" else "time"
        return [str(rivals / f"api-{arm}"), str(gz), "1", contract, mode]
    return [str(bins / f"api-{arm}-{layout}"), str(gz), str(threads), contract, mode]


def launch(bins, out, err, cmd):
    run = [str(bins / "launch"), str(out), str(err), *cmd]
    said = subprocess.run(
        run, stdout=subprocess.PIPE, text=True, check=True, timeout=120, env=q5.CHILD_ENV
    ).stdout
    return [int(x) for x in said.split()], err.read_text()


def exact(work, bins, rivals, files, scratch):
    """Every distinct program, file, contract and worker count that will be timed writes the exact bytes."""
    dest, err, n = scratch / "out", scratch / "err", 0
    arms = dict.fromkeys((f, c, y, a, t) for f, c, y, _, a, t in schedule() if a != "dup")
    with (work / "checks.jsonl").open("x") as log:
        for file, contract, layout, arm, t in arms:
            cmd = command(bins, rivals, files[file], contract, layout, arm, t, "check")
            (status, *_), said = launch(bins, dest, err, cmd)
            want = CORPORA[SMALL.get(file, file)]["decoded_sha256"]
            ok = status == 0 and not said and q5.digest(dest) == want
            dest.unlink()
            print(json.dumps([file, contract, layout, arm, t, ok]), file=log, flush=True)
            need(ok, f"{cmd} is not exact: {status} {said[-300:]!r}")
            n += 1
    return n


def sample(bins, rivals, files, key, err):
    """[ns, CPU ns, peak RSS KiB]. A caller times its own call; a command is timed from launch to exit."""
    file, contract, layout, _round, arm, t = key
    cmd = command(bins, rivals, files[file], contract, layout, arm, t, "sample")
    (status, wall, cpu_us, rss, _flt), said = launch(bins, os.devnull, err, cmd)
    need(status == 0, f"{cmd} exited {status}: {said[-300:]!r}")
    if contract == "cli":
        need(not said, f"{cmd} said {said[-300:]!r}")
        return [wall, cpu_us * 1000, rss]
    got = [int(x) for x in said.split()]
    # A rival reports bytes, wall and CPU; upigz's caller has the drop's wall between those last two
    n, ns, cpu = got if len(got) == 3 else (got[0], got[1], got[3])
    size = CORPORA[SMALL.get(file, file)]["decoded_bytes"]
    need(n == size and 0 < ns <= wall, f"{cmd}: bad result {said!r}")
    return [ns, cpu, rss]


def steady(record, first):
    check_health([record], preflight=True)
    same = all(record[k] == first[k] for k in ("throttles", "governors"))
    need(same, "throttled, or another governor")


def summary(report):
    for name, c in report["controls"].items():
        print(f"A/A {name:28} {show(c['aa'])} {'ok' if c['ok'] else 'FAIL'}")
    for c in report["cells"]:
        print(f"\n{c['file']} {c['contract']} {c['workers']}T, layout {c['layout']}")
        for arm, g in c["gbps"].items():
            r = c["over_base"].get(arm)
            tail = f"time/0.1.5 {show(r)}  RSS x{c['rss_over_base'][arm]:.3f}" if r else ""
            if arm in c["over_rival"]:
                tail = f"cand's speed over it {show(c['over_rival'][arm])}"
            print(
                f"  {arm:10} {g[0]:7.3f} GB/s {c['cpus'][arm]:5.2f} CPUs {c['rss_mib'][arm]:6.1f} MiB  {tail}"
            )
        if "cand_over_direct" in c:
            print(f"  thread-start repair's own effect: {show(c['cand_over_direct'])}")
    for arm, gs in report.get("gates", {}).items():
        for g, why in gs.items():
            print(f"{arm} {g}: {'ok' if not why else why}")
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
    commits = "".join(f"{arm} {PIN[arm]['commit']}\n" for arm in ("base", "direct", "cand"))
    (work / "commits.txt").write_text(f"head {head}\n{commits}")
    subprocess.run(["sha256sum", "-c", "--quiet", FROZEN], check=True, cwd=ROOT)
    if not args.dry:
        check_machine(machine)
        gate(head)
        check_health([q5.health()], preflight=True)

    base = Path(os.environ.get("XDG_CACHE_HOME", ""))
    # 0.1.5's cache: it has both files and, like every other place they're looked for, is checked by digest
    cache = (base if base.is_absolute() else Path.home() / ".cache") / "upigz/qual-0.1.5"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="build-", dir=cache) as tmp:
        scratch = Path(tmp)
        bins, rivals = build(work, scratch, cache)
        files = corpora(scratch, cache, rivals)
        digests = {name: q5.digest(p) for name, p in files.items()}
        (work / "inputs.txt").write_text(
            f"{PIN['base']['sha256']}  upigz-0.1.5.crate\n"
            + "".join(f"{d}  {name}.gz\n" for name, d in digests.items())
        )
        n = exact(work, bins, rivals, files, scratch)
        if args.dry:
            print(f"DRY: all {n} outputs are exact; nothing was timed")
            return
        rows = []
        with (work / "samples.jsonl").open("x") as log, (work / "health.jsonl").open("x") as stats:
            first = q5.health()
            print(json.dumps(first), file=stats, flush=True)
            for key in schedule():
                rows.append([*key, *sample(bins, rivals, files, key, scratch / "err")])
                print(json.dumps(rows[-1]), file=log, flush=True)
                now = q5.health()
                print(json.dumps(now), file=stats, flush=True)
                steady(now, first)
        need({k: q5.digest(p) for k, p in files.items()} == digests, "an input changed")
    report = score(rows)
    (work / "report.json").write_text(json.dumps(report, indent=1) + "\n")
    summary(report)
    names = sorted(
        p for p in work.rglob("*") if p.is_file() and p.name not in ("console.log", "SHA256SUMS")
    )
    sums = "".join(f"{q5.digest(p)}  {p.relative_to(work)}\n" for p in names)
    (work / "SHA256SUMS").write_text(sums)
    sys.exit(not report["valid"])


if __name__ == "__main__":
    main()
