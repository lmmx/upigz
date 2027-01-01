"""Build pristine and observed binaries outside the project workspace."""

import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

from overlay import instrument

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "bench/scaling"))
import run as scaling
from protocol import SERIES, need

PIN = {k: v for k, v in SERIES.items() if k != "releases"}
PIN.update(
    version="0.1.5",
    source="82faf6d60cc887c1d3dec695ffca30dd523f5ca1",
    crate_sha256="31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197",
)
FLAGS = "-C target-cpu=x86-64-v3"


def build(archive, dest):
    need(scaling.digest(archive) == PIN["crate_sha256"], "wrong published archive")
    env = {
        k: os.environ[k] for k in ("PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME") if k in os.environ
    }
    env.update(RUSTFLAGS=FLAGS, RUSTUP_TOOLCHAIN=PIN["rust"], LC_ALL="C")
    tool = subprocess.check_output(["rustc", "-vV"], env=env, text=True)
    need(tool.split()[1] == PIN["rust"], "wrong toolchain")
    with tempfile.TemporaryDirectory(prefix="stage-") as tmp:
        base = Path(tmp)
        with tarfile.open(archive) as t:
            t.extractall(base, filter="data")
        crate = base / ("upigz-" + PIN["version"])
        vcs = json.loads((crate / ".cargo_vcs_info.json").read_text())
        need(vcs == {"git": {"sha1": PIN["source"]}, "path_in_vcs": ""}, "wrong VCS pin")
        need(
            (crate / "Cargo.lock").read_bytes() == (ROOT / "Cargo.lock").read_bytes(), "lock drift"
        )

        def compile_at(manifest, target, flags=FLAGS):
            subprocess.run(
                [
                    "cargo",
                    "build",
                    "--release",
                    "--locked",
                    "--offline",
                    "--manifest-path",
                    manifest,
                    "--target-dir",
                    target,
                ],
                cwd=base,
                env=dict(env, RUSTFLAGS=flags),
                check=True,
            )
            return target / "release"

        probe = compile_at(HERE / "Cargo.toml", base / "recorder")
        extra = [
            "-L",
            f"dependency={probe}/deps",
            "--extern",
            f"stage_probe={probe}/libstage_probe.rlib",
        ]
        for label in ("stock", "observed"):
            flags = FLAGS
            if label == "observed":
                instrument(crate / "src")
                flags += " " + " ".join(extra)
            release = compile_at(crate / "Cargo.toml", base / label, flags)
            shutil.copy2(release / "upigz", dest / (label + "-cli"))
            subprocess.run(
                [
                    "rustc",
                    "--edition=2021",
                    "-O",
                    *FLAGS.split(),
                    "-C",
                    "lto=fat",
                    "-C",
                    "codegen-units=1",
                    "-L",
                    f"dependency={release}/deps",
                    "--extern",
                    f"upigz={release}/libupigz.rlib",
                    *extra,
                    HERE / "driver.rs",
                    "-o",
                    dest / (label + "-api"),
                ],
                cwd=base,
                env=env,
                check=True,
            )
        return dict(rust=tool, flags=FLAGS, probe_lock=scaling.digest(HERE / "Cargo.lock"))
