"""Build isolated example at a specified source SHA. No writes to the checkout."""

import argparse
import shutil
import subprocess
from pathlib import Path

here = Path(__file__).resolve().parent
repo = Path("/workspace/upigz")
parser = argparse.ArgumentParser()
parser.add_argument("ref")
parser.add_argument("--debug", action="store_true")
parser.add_argument("--slot-limit", type=int, default=-1)
a = parser.parse_args()
sha = subprocess.check_output(
    ["git", "rev-parse", a.ref + "^{commit}"], text=True, cwd=repo
).strip()
assert sha == "5769a8e35cadcc5eee1715bab49f313480c7db84"
assert a.slot_limit in (-1, 1, 3)
for path, expected in [
    ("research/m3a_repaired", "2d2f0f8ebddd61e04f3c3731a92749fab7087809"),
    ("research/m3a_repaired/src", "3c491320c635de48344a5c9f92d43fd18ec8db01"),
]:
    assert (
        subprocess.check_output(
            ["git", "rev-parse", sha + ":" + path], text=True, cwd=repo
        ).strip()
        == expected
    )
build = (
    here.parent
    / "selected-build"
    / (sha[:10] + (f"-sim{a.slot_limit}" if a.slot_limit >= 0 else ""))
)
if not build.is_dir():
    build.mkdir(parents=True)
    blob = subprocess.check_output(
        [
            "git",
            "archive",
            sha,
            ".cargo",
            "rust-toolchain.toml",
            "research/m3a_repaired",
            "research/integration_candidate",
        ],
        cwd=repo,
    )
    subprocess.run(["tar", "-xf", "-", "-C", build], input=blob, check=True)
    if a.slot_limit >= 0:
        src = build / "research/m3a_repaired/src/lib.rs"
        orig = src.read_text()
        pat = "if std::thread::Builder::new().spawn_scoped(sc, &work).is_err() {"
        assert orig.count(pat) == 1
        src.write_text(orig.replace(pat, f"if i>={a.slot_limit} || " + pat[3:]))
        stream = src.with_name("stream.rs")
        orig = stream.read_text()
        pat = ".take_while(|_| std::thread::Builder::new().spawn_scoped(sc, worker).is_ok())"
        assert orig.count(pat) == 1
        stream.write_text(
            orig.replace(pat, pat.replace("|_|", f"|&i| i < {a.slot_limit} &&"))
        )
crate = build / "research/m3a_repaired"
for path in ("research/m3a_repaired/src", "research/integration_candidate/src"):
    paths = subprocess.check_output(
        ["git", "ls-tree", "-r", "--name-only", sha, path], text=True, cwd=repo
    ).splitlines()
    assert set(paths) == {
        p.relative_to(build).as_posix()
        for p in (build / path).rglob("*")
        if p.is_file()
    }
    for p in paths:
        actual = (build / p).read_bytes()
        expected = subprocess.check_output(["git", "show", sha + ":" + p], cwd=repo)
        if a.slot_limit >= 0 and p.endswith("m3a_repaired/src/lib.rs"):
            expected = expected.replace(
                b"if std::thread::Builder::new().spawn_scoped(sc, &work)",
                f"if i>={a.slot_limit} || std::thread::Builder::new().spawn_scoped(sc, &work)".encode(),
            )
        if a.slot_limit >= 0 and p.endswith("m3a_repaired/src/stream.rs"):
            expected = expected.replace(
                b".take_while(|_| std::thread::Builder",
                f".take_while(|&i| i < {a.slot_limit} && std::thread::Builder".encode(),
            )
        assert actual == expected, p
(crate / "examples").mkdir(exist_ok=True)
shutil.copy(here / "oracle.rs", crate / "examples/oracle.rs")
args = ["cargo", "build", "--offline", "--locked", "-j", "1", "--example", "oracle"]
if not a.debug:
    args += ["--release"]
subprocess.run(args, cwd=crate, check=True)
print(crate / "target" / ("debug" if a.debug else "release") / "examples/oracle")
