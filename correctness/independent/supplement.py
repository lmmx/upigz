"""Verify and check the test-only successor to the selected implementation."""

from pathlib import Path
import argparse
import shutil
import subprocess

here = Path(__file__).resolve().parent
repo = Path("/workspace/upigz")
old = "5769a8e35cadcc5eee1715bab49f313480c7db84"
sha = "d7a5afcce620a784a946c14179aed18adc0e7c2d"
repair = "research/m3a_repaired"
source = repair + "/src"
dep = "research/integration_candidate"
roots = [".cargo", "rust-toolchain.toml", repair, dep]
parser = argparse.ArgumentParser()
parser.add_argument("what", choices=["unit", "example"])
a = parser.parse_args()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=repo)


assert (
    git("rev-parse", sha + ":" + repair).strip()
    == b"6eb2fae867d988a789d8b24e1c513c0de40215a6"
)
assert (
    git("rev-parse", sha + ":" + source).strip()
    == b"c600d131c4ad12ec85a5d9c7c858bc4aa054c2e0"
)
assert git("diff", "--name-only", old, sha, "--", *roots).decode().splitlines() == [
    source + "/fresh.rs"
]
before, after = [git("show", v + ":" + source + "/fresh.rs") for v in (old, sha)]
split = b"#[cfg(test)]\nmod tests {"
assert before.count(split) == after.count(split) == 1
assert before.partition(split)[0] == after.partition(split)[0]
assert (
    before.replace(
        b".chunks_exact(192)",
        b".as_chunks::<192>()\n                    .0\n                    .iter()",
    )
    == after
)
root = here.parent / "selected-build"
build = root / (sha[:10] + "-" + a.what)
if not build.exists():
    build.mkdir(parents=True)
    blob = git("archive", sha, *roots)
    subprocess.run(["tar", "-xf", "-", "-C", build], input=blob, check=True)
    # Share only previously built unchanged dependencies, if available.
    cache = root / old[:10] / repair / "target"
    if cache.exists():
        shutil.copytree(
            cache,
            build / repair / "target",
            ignore=shutil.ignore_patterns(
                "*upigz_m3a_repaired*", "*oracle*", "examples"
            ),
        )

for p in git("ls-tree", "-r", "--name-only", sha, *roots).decode().splitlines():
    assert (build / p).read_bytes() == git("show", sha + ":" + p), p
crate = build / repair
if a.what == "unit":
    subprocess.run(
        [
            "cargo",
            "test",
            "--release",
            "--offline",
            "--locked",
            "-j",
            "1",
            "--lib",
            "--",
            "--test-threads=1",
        ],
        cwd=crate,
        check=True,
    )
else:
    (crate / "examples").mkdir(exist_ok=True)
    shutil.copy(here / "oracle.rs", crate / "examples/oracle.rs")
    subprocess.run(
        [
            "cargo",
            "build",
            "--release",
            "--offline",
            "--locked",
            "-j",
            "1",
            "--example",
            "oracle",
        ],
        cwd=crate,
        check=True,
    )
    print(crate / "target/release/examples/oracle")
