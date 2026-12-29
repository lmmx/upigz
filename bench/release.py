#!/usr/bin/env python3
"""The release's checks (docs/RELEASING.md; .github/workflows/release.yml runs them).

    python3 bench/release.py package --out DIR [--commit SHA]
    python3 bench/release.py verify --version X.Y.Z --commit SHA [--no-ci]
    python3 bench/release.py published --version X.Y.Z --commit SHA
    python3 bench/release.py notes --version X.Y.Z

- `package`: makes the commit's .crate from a clean export of it, checks that every file in it is
  the commit's own (or one cargo writes), then builds, tests and installs from the unpacked file,
  outside the repository, as a user would. Leaves the .crate and its SHA-256 in DIR.
- `verify`: refuses unless the commit may be released as that version. The commit is on master;
  Cargo.toml, Cargo.lock and CHANGELOG.md have the version; its release record
  (bench/releases/X.Y.Z.toml) says it is qualified, names the very src/,
  Cargo.toml and Cargo.lock of the commit, and
  every evidence bundle it names is on the evidence branch with the digest it gives; the version's
  tag, if there is one, is at this commit; and the Test workflow passed on the commit.
- `published`: whether crates.io has the version. Exit 0 if it does and the published file is this
  commit's package, byte for byte in every file; 3 if crates.io has the crate but not the version;
  4 if it has no such crate; 1 if the published file is anything else.
- `notes`: the version's section of CHANGELOG.md.

Nothing here publishes, tags or pushes.
"""

import argparse
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATE = "upigz"
# What cargo adds to a package, beside the commit's own files
CARGO_WRITES = {".cargo_vcs_info.json", "Cargo.toml", "Cargo.lock"}
AGENT = {"User-Agent": "cargo-package-check"}


class Refused(Exception):
    """The release may not go ahead, and why."""


def need(ok, why):
    if not ok:
        raise Refused(why)


def git(*args, root=ROOT, binary=False):
    p = subprocess.run(["git", "-C", str(root), *args], capture_output=True)
    need(p.returncode == 0, f"git {' '.join(args)}: {p.stderr.decode(errors='replace').strip()}")
    return p.stdout if binary else p.stdout.decode().strip()


def full(commit, root=ROOT):
    need(re.fullmatch(r"[0-9a-f]{40}", commit), f"give the commit's full SHA, not {commit!r}")
    git("cat-file", "-e", f"{commit}^{{commit}}", root=root)
    return commit


def notes(text, version):
    """The version's section of the changelog, without its heading."""
    m = re.search(rf"^## \[{re.escape(version)}\]([^\n]*)\n(.*?)(?=^## \[|\Z)", text, re.M | re.S)
    need(m, f"CHANGELOG.md has no section for {version}")
    need(m.group(2).strip(), f"CHANGELOG.md's section for {version} is empty")
    return m.group(2).strip()


def verify(version, commit, root=ROOT, ci=True, master="origin/master", evidence="origin/evidence"):
    need(re.fullmatch(r"\d+\.\d+\.\d+", version), f"{version!r} is not a version (X.Y.Z)")
    full(commit, root)

    def ancestor(a, b):
        cmd = ["git", "-C", str(root), "merge-base", "--is-ancestor", a, b]
        return subprocess.run(cmd, capture_output=True).returncode == 0

    def show(path):
        return git("show", f"{commit}:{path}", root=root, binary=True)

    need(ancestor(commit, master), f"{commit} is not on master")
    package = tomllib.loads(show("Cargo.toml").decode())["package"]
    need(package["name"] == CRATE, f"Cargo.toml's crate is {package['name']}")
    need(package["version"] == version, f"Cargo.toml has {package['version']}, not {version}")
    need(package.get("publish", True) is True, "Cargo.toml doesn't allow publication")
    lock = tomllib.loads(show("Cargo.lock").decode())["package"]
    locked = [p["version"] for p in lock if p["name"] == CRATE]
    need(locked == [version], f"Cargo.lock has {locked}, not {version}")
    notes(show("CHANGELOG.md").decode(), version)

    record = tomllib.loads(show(f"bench/releases/{version}.toml").decode())
    need(record["version"] == version, f"the release record is for {record['version']}")
    need(
        record.get("qualified") is True, f"not qualified: {record.get('waiting_for', 'no reason')}"
    )
    for path in ("src", "Cargo.toml", "Cargo.lock"):
        want, got = record["source"].get(path), git("rev-parse", f"{commit}:{path}", root=root)
        need(want == got, f"the record is of {path} {want}, not {got}")
    show(record["decision"])
    need(record.get("evidence"), "the release record names no evidence")
    for e in record["evidence"]:
        full(e["commit"], root)
        need(ancestor(e["commit"], evidence), f"{e['commit']} is not on the evidence branch")
        got = hashlib.sha256(git("show", f"{e['commit']}:{e['bundle']}", root=root, binary=True))
        need(got.hexdigest() == e["sha256"], f"{e['bundle']} is not the bundle recorded")
        print(f"evidence: {e['bundle']}: {e['verdict']}")

    tag = f"refs/tags/v{version}"
    if git("for-each-ref", tag, root=root):
        at = git("rev-parse", f"{tag}^{{commit}}", root=root)
        need(at == commit, f"v{version} is already a tag, at {at}")
    if ci:
        repo = os.environ.get("GITHUB_REPOSITORY", "lmmx/upigz")
        url = f"repos/{repo}/actions/workflows/test.yml/runs?head_sha={commit}&per_page=100"
        out = subprocess.run(["gh", "api", url], capture_output=True, text=True)
        need(out.returncode == 0, f"can't read the Test runs: {out.stderr.strip()}")
        runs = [r for r in json.loads(out.stdout)["workflow_runs"] if r["event"] == "push"]
        need(runs, f"the Test workflow has not run on master at {commit}")
        last = max(runs, key=lambda r: r["run_number"])
        need(last["conclusion"] == "success", f"Test is not green: {last['html_url']}")
    print(f"verified: {CRATE} {version} at {commit}")


def members(crate):
    """A .crate's files: their contents by path within its one directory."""
    out = {}
    with tarfile.open(fileobj=io.BytesIO(crate), mode="r:gz") as t:
        for m in t.getmembers():
            need(m.isfile(), f"the package has something other than a file: {m.name}")
            top, _, path = m.name.partition("/")
            need(top.startswith(f"{CRATE}-") and path and ".." not in path, f"odd path: {m.name}")
            out[path] = t.extractfile(m).read()
    return out


def package(commit, root=ROOT):
    """The commit's .crate, made in a clean clone of it and compared with the commit."""
    full(commit, root)
    with tempfile.TemporaryDirectory() as d:
        clone = Path(d) / "clone"
        subprocess.run(["git", "clone", "-q", "--no-checkout", str(root), str(clone)], check=True)
        git("checkout", "-q", "--detach", commit, root=clone)
        target = Path(d) / "target"
        cmd = ["cargo", "package", "--locked", "--no-verify", "-q", "--target-dir", str(target)]
        subprocess.run(cmd, cwd=clone, check=True)
        (made,) = (target / "package").glob("*.crate")
        name, crate = made.name, made.read_bytes()
    files = members(crate)
    for path, data in files.items():
        if path == "Cargo.toml.orig":
            path = "Cargo.toml"
        elif path in CARGO_WRITES:
            continue
        same = data == git("show", f"{commit}:{path}", root=root, binary=True)
        need(same, f"the package's {path} is not the commit's")
    vcs = json.loads(files[".cargo_vcs_info.json"])["git"]
    need(vcs == {"sha1": commit}, f"the package says it was made from {vcs}")
    return name, crate, files


def try_out(name, crate):
    """Build, test and install the unpacked .crate, away from the repository's own settings."""
    env = {k: v for k, v in os.environ.items() if not k.endswith("RUSTFLAGS")}
    pin = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    env["RUSTUP_TOOLCHAIN"] = pin
    with tempfile.TemporaryDirectory() as d:
        with tarfile.open(fileobj=io.BytesIO(crate), mode="r:gz") as t:
            t.extractall(d, filter="data")
        src = Path(d) / name.removesuffix(".crate")
        env["CARGO_TARGET_DIR"] = str(Path(d) / "target")
        subprocess.run(["cargo", "test", "--locked", "-q"], cwd=src, env=env, check=True)
        install = ["cargo", "install", "--locked", "-q", "--path", str(src), "--root", f"{d}/root"]
        subprocess.run(install, cwd=d, env=env, check=True)
        (binary,) = (Path(d) / "root" / "bin").iterdir()
        said = subprocess.run([str(binary), "--version"], capture_output=True, text=True).stdout
        need(said.split() == name.removesuffix(".crate").rsplit("-", 1), f"--version says {said!r}")


def fetch(url):
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers=AGENT), timeout=60) as r:
            return r.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        raise


def published(version, commit, get=fetch, root=ROOT):
    """0: published from this commit. 3: the version isn't there. 4: the crate isn't."""
    known = get(f"https://crates.io/api/v1/crates/{CRATE}")
    if known is None:
        print(f"crates.io has no {CRATE}")
        return 4
    if version not in [v["num"] for v in json.loads(known)["versions"]]:
        print(f"crates.io has {CRATE}, but not {version}")
        return 3
    theirs = get(f"https://static.crates.io/crates/{CRATE}/{CRATE}-{version}.crate")
    need(theirs is not None, f"crates.io lists {version} but doesn't serve it")
    theirs, ours = members(theirs), package(commit, root)[2]
    differ = sorted(p for p in theirs.keys() | ours.keys() if theirs.get(p) != ours.get(p))
    need(not differ, f"the published {version} is not {commit}'s package: {', '.join(differ)}")
    print(f"crates.io's {CRATE} {version} is {commit}'s package, file for file")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="do", required=True)
    p = sub.add_parser("package")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--commit")
    for name in ("verify", "published", "notes"):
        p = sub.add_parser(name)
        p.add_argument("--version", required=True)
        if name != "notes":
            p.add_argument("--commit", required=True)
        if name == "verify":
            p.add_argument("--no-ci", action="store_true", help="don't look at the Test run")
    a = ap.parse_args()
    try:
        if a.do == "package":
            commit = a.commit or git("rev-parse", "HEAD")
            name, crate, files = package(commit)
            try_out(name, crate)
            a.out.mkdir(parents=True, exist_ok=True)
            (a.out / name).write_bytes(crate)
            print(f"{hashlib.sha256(crate).hexdigest()}  {name}")
            print(f"{len(files)} files, {len(crate):,} bytes, from {commit}: tested, installed")
        elif a.do == "verify":
            verify(a.version, a.commit, ci=not a.no_ci)
        elif a.do == "published":
            return published(a.version, a.commit)
        else:
            print(notes((ROOT / "CHANGELOG.md").read_text(), a.version))
    except Refused as e:
        print(f"refused: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
