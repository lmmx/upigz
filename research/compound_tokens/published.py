"""Reconcile the published .crate, annotated tag, #100 and the exact i9 combined src."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile
import tomllib

from screen import ROOT, need

BASE = "8e0b991e24758fcd5c908270e6d4a004c84fb09d"
QUALIFIED = "601eda37c5e5b2a3731bd735bcf4d4c9b1b90e58"
TREE = "297929210319aeb2d6a4fe4e47e8048b3249a6d7"
ARCHIVE = "df442cc0bda43ff5fde38fe1604db75a95425232caf95863a9c192aae2febacb"


def git(*args):
    """Use the local release refs in a non-shallow checkout."""
    return subprocess.check_output(["git", *args], cwd=ROOT)


def check(file):
    """Require exact contents including the original manifest and lock, without unpacking."""
    need(hashlib.sha256(file.read_bytes()).hexdigest() == ARCHIVE, "crate checksum")
    need(git("rev-parse", "v0.1.6^{commit}").decode().strip() == BASE, "tag")
    for who in (BASE, QUALIFIED):
        need(git("rev-parse", who + ":src").decode().strip() == TREE, "combined src")
    extra = {"README.md", "CHANGELOG.md", "LICENSE", "Cargo.toml", "Cargo.lock"}
    paths = git("ls-tree", "-r", "--name-only", BASE, "--", "src", "tests").decode().splitlines()
    with tarfile.open(file, "r:gz") as archive:
        data = {}
        for member in archive:
            prefix = "upigz-0.1.6/"
            name = member.name.removeprefix(prefix)
            need(member.isfile() and name != member.name and name not in data, name)
            data[name] = archive.extractfile(member).read()
    need(
        json.loads(data.pop(".cargo_vcs_info.json")) == {"git": {"sha1": BASE}, "path_in_vcs": ""},
        "crate metadata",
    )
    normalized = tomllib.loads(data.pop("Cargo.toml").decode())
    need(
        normalized["package"]["name"] == "upigz" and normalized["package"]["version"] == "0.1.6",
        "version",
    )
    data["Cargo.toml"] = data.pop("Cargo.toml.orig")
    need(set(data) == set(paths) | extra, "crate contents")
    hashes = {}
    for name, body in data.items():
        need(body == git("show", BASE + ":" + name), name)
        hashes[name] = hashlib.sha256(body).hexdigest()
    print(
        json.dumps(
            {
                "checksum": ARCHIVE,
                "tag": "v0.1.6",
                "head": BASE,
                "qualification": QUALIFIED,
                "tree": TREE,
                "sha256": hashes,
            },
            indent=2,
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("crate", type=Path)
    check(p.parse_args().crate)
