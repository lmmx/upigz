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
build = here / (sha[:10] + (f"-sim{a.slot_limit}" if a.slot_limit >= 0 else ""))
if not build.is_dir():
    build.mkdir()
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
crate = build / "research/m3a_repaired"
(crate / "examples").mkdir(exist_ok=True)
shutil.copy(here / "oracle.rs", crate / "examples/oracle.rs")
args = ["cargo", "build", "--offline", "--locked", "-j", "1", "--example", "oracle"]
if not a.debug:
    args += ["--release"]
subprocess.run(args, cwd=crate, check=True)
print(crate / "target" / ("debug" if a.debug else "release") / "examples/oracle")
