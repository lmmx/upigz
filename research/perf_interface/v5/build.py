"""Build component probes in disposable source trees. No timed workload or host dispatch."""
from __future__ import annotations

import argparse
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from i9_calibration.build_child import FLAGS, JCC, MASTER, REF, materialize
from .inputs import PIN, ROOT, guard, manifest, sha, write


def assemble(root: Path, source="kernels"):
    assert REF == PIN
    child = materialize(root, ROOT / f"v5/{source}.rs")
    # The exact M0 functions are private. Import their text and supplies into the
    # separate instrumentation crate. None of the benchmark crates are edited.
    code = (root / "research/integration_candidate/src/m0_e2e.rs").read_text()
    part = code[code.index("fn seed_markers("):code.index("fn pass1_member(")]
    (child / "src/m0_parts.rs").write_text(part)
    # Belt and braces: even the timing binary itself only accepts allowlisted bytes.
    stamps = [m["gz_sha256"] for m in guard(manifest()).values()]
    (child / "src/train.rs").write_text(repr(sorted(stamps)).replace("'", '"'))
    return child


def build(out: Path, layouts=("default", "jcc32"), source="kernels"):
    out.mkdir(exist_ok=True, parents=True)
    with TemporaryDirectory() as temp:
        root = Path(temp)
        child = assemble(root, source)
        meta = {"ref": PIN, "master": MASTER, "rustc": subprocess.check_output(
            ["rustc", "-V"], text=True, cwd=ROOT).strip(), "binaries": {}}
        for layout in layouts:
            flags = FLAGS + (JCC if layout == "jcc32" else "")
            env = dict(os.environ, RUSTFLAGS=flags)
            env.pop("CARGO_ENCODED_RUSTFLAGS", None)
            subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir",
                            str(root / "target")], cwd=child, env=env, check=True)
            dest = out / (source + "_" + layout)
            shutil.copy2(root / "target/release/child", dest)
            meta["binaries"][layout] = {"flags": flags, "sha256": sha(dest.read_bytes())}
        if source != "kernels":
            write(out / f"{source}_build.json", meta)
            return
        subprocess.run(["gcc", "-O3", "-Wall", "-Wextra", "-Werror",
                        str(ROOT / "v5/blocks.c"), "-lz", "-o", str(out / "blocks")], check=True)
        meta["blocks_sha256"] = sha((out / "blocks").read_bytes())
        write(out / "probe_build.json", meta)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--default-only", action="store_true")
    parser.add_argument("--source", choices=("kernels", "aux", "search", "detail", "sweep", "discard"), default="kernels")
    args = parser.parse_args()
    build(args.out.resolve(), ("default",) if args.default_only else ("default", "jcc32"),
          args.source)
