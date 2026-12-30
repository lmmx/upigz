"""Prospective i9-10900K qualification runner: 0.1.2 candidate vs exact released upigz 0.1.1.

`run.py WORK --dry` builds both binaries, verifies exact SHA-256 outputs on all 56
(file, contract, arm, threads) combinations plus exact sync-500k write counts, and exits
without timing.
"""

import argparse
import hashlib
import json
import os
import platform
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gen_sync_500k  # noqa: E402
from protocol import (  # noqa: E402
    BASELINE,
    CORPORA,
    MACHINE,
    MANIFEST,
    RECIPE,
    STEPS,
    check_health,
    check_machine,
    load_pin,
    need,
    score,
    step_plan,
)

ROOT = HERE.parents[1]
CHILD_ENV = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}
CPU = Path("/sys/devices/system/cpu")
SILESIA_URL = "https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip"


def output(*cmd, cwd=None, env=None):
    return subprocess.check_output(cmd, text=True, cwd=cwd, env=env).strip()


def digest(path):
    with open(path, "rb") as f:
        h = hashlib.sha256()
        for part in iter(lambda: f.read(1 << 20), b""):
            h.update(part)
        return h.hexdigest()


def cpu_quota():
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


def gate(head, pin):
    tag = f"refs/tags/ready/{RECIPE}"
    refs = output(
        "git",
        "ls-remote",
        "--tags",
        "origin",
        tag,
        tag + "^{}",
        f"refs/tags/hold/{RECIPE}",
        cwd=ROOT,
    )
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(
        tags.get(tag + "^{}", tags.get(tag)) == head and not any("/hold/" in k for k in tags),
        "no ready signal at this commit, or held",
    )
    need(
        not output("git", "status", "--porcelain", "--untracked-files=all", cwd=ROOT),
        "dirty checkout",
    )
    subprocess.run(
        ["sha256sum", "-c", "--quiet", "bench/i9-qual-0.1.2.frozen"], check=True, cwd=ROOT
    )
    for path, want in pin["candidate_source"].items():
        got = output("git", "rev-parse", f"{head}:{path}", cwd=ROOT)
        need(got == want, f"candidate {path} is {got}, expected {want}")


def fetch_corpus(name, cache):
    spec = CORPORA[name]
    dest = cache / f"{name}.gz"
    candidates = [
        dest,
        cache.parent / "qual-0.1.1" / f"{name}.gz",
        cache.parent / "compete" / f"{name}.gz",
    ]
    if name == "wd-256":
        candidates.append(ROOT / "target/i9-qual/corpus/wd-256.json.gz")
        candidates.append(ROOT / "target/i9-receipt/wd-256.gz")
    for p in candidates:
        if (
            p.exists()
            and p.stat().st_size == spec["gzip_bytes"]
            and digest(p) == spec["gzip_sha256"]
        ):
            if p != dest:
                shutil.copyfile(p, dest)
            return dest
    dest.unlink(missing_ok=True)
    if name == "wd-256":
        output("git", "fetch", "-q", "origin", "bench-data", cwd=ROOT)
        with dest.open("wb") as f:
            subprocess.run(
                ["git", "show", "FETCH_HEAD:wd-256.json.gz"], stdout=f, check=True, cwd=ROOT
            )
    elif name == "silesia":
        with tempfile.TemporaryDirectory(prefix="silesia-", dir=cache) as tmp:
            subprocess.run(
                ["bash", str(HERE / "silesia.sh"), SILESIA_URL, tmp, str(dest)], check=True
            )
    elif name == "sync-500k":
        gen_sync_500k.generate(dest)
    else:
        raise ValueError(f"unknown corpus {name}")
    need(
        dest.exists()
        and dest.stat().st_size == spec["gzip_bytes"]
        and digest(dest) == spec["gzip_sha256"],
        f"{name} digest or size mismatch",
    )
    return dest


def prepare_binaries(work, scratch, cache, head, pin):
    # 1. Exact published 0.1.1 from crates.io (cached by SHA-256 under cache)
    archive = cache / f"upigz-{BASELINE['version']}.crate"
    if not (archive.exists() and digest(archive) == BASELINE["crate_sha256"]):
        tmp_dl = scratch / f"upigz-{BASELINE['version']}.crate"
        with urllib.request.urlopen(BASELINE["url"], timeout=120) as r, tmp_dl.open("wb") as f:
            shutil.copyfileobj(r, f)
        need(digest(tmp_dl) == BASELINE["crate_sha256"], "0.1.1 crate digest mismatch")
        shutil.copyfile(tmp_dl, archive)
    with tarfile.open(archive) as tar:
        tar.extractall(scratch, filter="data")
    base_dir = scratch / f"upigz-{BASELINE['version']}"
    vcs = json.loads((base_dir / ".cargo_vcs_info.json").read_text())
    need(vcs == {"git": {"sha1": BASELINE["source"]}, "path_in_vcs": ""}, "wrong 0.1.1 VCS pin")

    # 2. Candidate exported cleanly outside the checkout tree (no workspace inheritance)
    cand_dir = scratch / "upigz-cand"
    cand_dir.mkdir()
    archive_tar = scratch / "cand.tar"
    with archive_tar.open("wb") as f:
        subprocess.run(
            [
                "git",
                "archive",
                "--format=tar",
                head,
                "Cargo.toml",
                "Cargo.lock",
                "src",
                "README.md",
                "LICENSE",
            ],
            stdout=f,
            check=True,
            cwd=ROOT,
        )
    with tarfile.open(archive_tar) as tar:
        tar.extractall(cand_dir, filter="data")
    for path, want in pin["candidate_source"].items():
        got = output("git", "rev-parse", f"{head}:{path}", cwd=ROOT)
        need(got == want, f"candidate {path} drifted: {got} != {want}")

    env = {
        k: os.environ[k] for k in ("PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME") if k in os.environ
    }
    env.update(LC_ALL="C", RUSTUP_TOOLCHAIN=MACHINE["rust"])
    need(
        output("rustc", "--version", cwd=ROOT, env=env).split()[1] == MACHINE["rust"],
        "unexpected rustc toolchain",
    )
    (work / "build.txt").write_text(
        "\n".join(
            output(*c, cwd=ROOT, env=env)
            for c in (
                ["gcc", "-v", "-dumpfullversion"],
                ["ld", "--version"],
                ["cargo", "-V"],
                ["rustc", "-vV"],
            )
        )
        + "\n"
    )
    subprocess.run(
        ["bash", str(HERE / "build.sh"), str(work), str(HERE), str(base_dir), str(cand_dir)],
        cwd=scratch,
        env=env,
        check=True,
    )


def command(work, gz, contract, arm, threads, mode):
    tag = "base" if arm in ("base", "dup") else "cand"
    if contract in ("cli", "pipe"):
        return [str(work / f"upigz-{tag}"), "-p", str(threads), str(gz)]
    return [str(work / f"upigz-api-{tag}"), str(gz), str(threads), contract, mode]


def exact_checks(work, corpora, scratch):
    """Verify byte-exact SHA-256 on all 56 (file, contract, arm, threads) cells and sync-500k writes."""
    dest = scratch / "decoded.out"
    err_path = scratch / "check.err"
    write_counts = {}
    with (work / "checks.jsonl").open("x") as log:
        for file_name, contract, threads, _aa_t, _pairs, _batch in STEPS:
            gz = corpora[file_name]
            spec = CORPORA[file_name]
            for arm in ("base", "cand"):
                for t in threads:
                    count_writes = file_name == "sync-500k" and contract == "stream" and t == 1
                    mode = "check-writes" if count_writes else "check"
                    cmd = command(work, gz, contract, arm, t, mode)
                    res = subprocess.run(
                        [str(work / "launch"), str(dest), str(err_path), *cmd],
                        stdout=subprocess.PIPE,
                        text=True,
                        check=True,
                        timeout=120,
                        env=CHILD_ENV,
                    )
                    status = int(res.stdout.split()[0])
                    said = err_path.read_text().strip()
                    got_len = dest.stat().st_size
                    got_sha = digest(dest)
                    dest.unlink()
                    err_path.unlink(missing_ok=True)
                    writes = None
                    err_ok = not said
                    if count_writes:
                        parts = said.split()
                        try:
                            err_ok = len(parts) == 2 and int(parts[0]) == spec["decoded_bytes"]
                            if err_ok:
                                writes = int(parts[1])
                                write_counts[arm] = writes
                        except ValueError:
                            err_ok = False
                    ok = (
                        status == 0
                        and err_ok
                        and got_len == spec["decoded_bytes"]
                        and got_sha == spec["decoded_sha256"]
                    )
                    print(
                        json.dumps([file_name, contract, arm, t, ok, got_len, got_sha, writes]),
                        file=log,
                        flush=True,
                    )
                    need(
                        ok,
                        f"exact check failed for {file_name} {contract} {arm} t={t}: status={status} err={said!r}",
                    )
                    if contract == "pipe":
                        pres = subprocess.run(
                            [str(work / "launch"), "@pipe", str(err_path), *cmd],
                            stdout=subprocess.PIPE,
                            text=True,
                            check=True,
                            timeout=120,
                            env=CHILD_ENV,
                        )
                        pstatus, _, _, _, pbytes = map(int, pres.stdout.split())
                        psaid = err_path.read_text()
                        err_path.unlink(missing_ok=True)
                        need(
                            pstatus == 0 and not psaid and pbytes == spec["decoded_bytes"],
                            f"pipe drain check failed for {file_name} {arm} t={t}: status={pstatus} bytes={pbytes} err={psaid!r}",
                        )
    need(
        write_counts.get("base") == 500_000 and write_counts.get("cand") == 161,
        f"unexpected sync-500k 1T write counts: {write_counts!r}",
    )
    return write_counts


def sample(work, gz, size, contract, arm, threads, err_path):
    cmd = command(work, gz, contract, arm, threads, "sample")
    out_target = "@pipe" if contract == "pipe" else os.devnull
    res = subprocess.run(
        [str(work / "launch"), out_target, str(err_path), *cmd],
        stdout=subprocess.PIPE,
        text=True,
        check=True,
        timeout=120,
        env=CHILD_ENV,
    )
    status, wall_ns, cpu_us, rss_kib, pipe_bytes = map(int, res.stdout.split())
    said = err_path.read_text()
    need(status == 0, f"{cmd} exited {status}: {said[-300:]!r}")
    if contract in ("cli", "pipe"):
        need(not said, f"{contract} stderr: {said[-300:]!r}")
        if contract == "pipe":
            need(pipe_bytes == size, f"pipe short drain: {pipe_bytes} != {size}")
        return wall_ns, cpu_us * 1000, rss_kib
    n, api_ns = map(int, said.split())
    need(n == size and 0 < api_ns <= wall_ns, f"bad driver result: {said!r} (wall={wall_ns})")
    return api_ns, cpu_us * 1000, rss_kib


def print_summary(report):
    print(f"\n=== QUALIFICATION VERDICT: {report['verdict']} ===")
    if report.get("write_counts"):
        wc = report["write_counts"]
        print(f"  sync-500k 1T writes: base={wc['base']} -> cand={wc['cand']}")
    for k, v in report["aa"].items():
        print(
            f"  A/A {k:18s} (t={v['threads']:2d}): {v['aa'][0]:.4f} [{v['aa'][1]:.4f}, {v['aa'][2]:.4f}] {'OK' if v['ok'] else 'FAIL'}"
        )
    for key, rows in report["cells"].items():
        print(f"\n  {key}:")
        for c in rows:
            print(
                f"    t={c['threads']:2d}  base={c['base_gbps'][0]:6.3f} GB/s  cand={c['cand_gbps'][0]:6.3f} GB/s  "
                f"ratio={c['ratio'][0]:.4f} [{c['ratio'][1]:.4f}, {c['ratio'][2]:.4f}] ({c['speedup'][0]:.2f}x)  "
                f"rss={c['base_rss_med_mib']:5.1f}->{c['cand_rss_med_mib']:5.1f} MiB ({c['rss_ratio']:.3f}x)"
            )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--dry", action="store_true")
    args = parser.parse_args()
    socket.setdefaulttimeout(60)
    work = args.work.resolve()
    pin = load_pin()
    head = output("git", "rev-parse", "HEAD", cwd=ROOT)
    (work / "commits.txt").write_text(f"head {head}\nbase {BASELINE['source']}\n")
    m = machine(work, args.dry)
    (work / "identity.json").write_text(
        json.dumps(
            {"head": head, "baseline": BASELINE, "pin": pin, "machine": m, "dry": args.dry},
            indent=2,
        )
        + "\n"
    )
    if not args.dry:
        check_machine(m)
        gate(head, pin)
        check_health([health()], preflight=True)

    cache_base = Path(os.environ.get("XDG_CACHE_HOME", ""))
    if not cache_base.is_absolute():
        cache_base = Path.home() / ".cache"
    cache = cache_base / "upigz/qual-0.1.2"
    cache.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="build-", dir=cache) as tmp:
        scratch = Path(tmp)
        corpora = {name: fetch_corpus(name, cache) for name in ("wd-256", "silesia", "sync-500k")}
        (work / "inputs.txt").write_text(
            f"{BASELINE['crate_sha256']}  upigz-{BASELINE['version']}.crate\n"
            + "".join(
                f"{CORPORA[n]['gzip_sha256']}  {n}.gz\n" for n in ("wd-256", "silesia", "sync-500k")
            )
            + "".join(
                f"{CORPORA[n]['decoded_sha256']}  {n}.decoded\n"
                for n in ("wd-256", "silesia", "sync-500k")
            )
        )
        prepare_binaries(work, scratch, cache, head, pin)
        write_counts = exact_checks(work, corpora, scratch)
        if args.dry:
            print(
                f"DRY: all 56 byte-exact checks passed (sync-500k 1T writes {write_counts['base']} -> {write_counts['cand']}); no timed rounds"
            )
            return

        rows = []
        health_records = []
        err_path = scratch / "sample.err"
        with (work / "samples.jsonl").open("x") as slog, (work / "health.jsonl").open("x") as hlog:
            h0 = health()
            check_health([h0], preflight=True)
            health_records.append(h0)
            print(json.dumps(h0), file=hlog, flush=True)
            for file_name, contract, threads, aa_thread, pairs, _batch in STEPS:
                gz = corpora[file_name]
                size = CORPORA[file_name]["decoded_bytes"]
                for rnd, arm, t in step_plan(file_name, contract, threads, aa_thread, pairs):
                    ns, cpu_ns, rss_kib = sample(work, gz, size, contract, arm, t, err_path)
                    row = [file_name, contract, rnd, arm, t, ns, cpu_ns, rss_kib]
                    print(json.dumps(row), file=slog, flush=True)
                    rows.append(row)
                    hr = health()
                    health_records.append(hr)
                    print(json.dumps(hr), file=hlog, flush=True)
                    need(
                        0 < hr["temp_mc"] < 90000
                        and hr["throttles"] == h0["throttles"]
                        and hr["quota"] == []
                        and len(hr["khz"]) == 20
                        and min(hr["khz"]) > 0
                        and hr["governors"] == h0["governors"],
                        "mid-run thermal, throttle, quota or governor gate",
                    )

        for name, gz in corpora.items():
            need(digest(gz) == CORPORA[name]["gzip_sha256"], f"{name} changed during run")
        check_health(health_records, preflight=False)
        report = score(rows, write_counts=write_counts)
        (work / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print_summary(report)
        (work / "SHA256SUMS").write_text(
            "".join(f"{digest(work / name)}  {name}\n" for name in MANIFEST)
        )
        if not report["valid"]:
            sys.exit(1)


if __name__ == "__main__":
    main()
