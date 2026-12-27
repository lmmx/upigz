"""Build the isolated CFAR wrapper from locally available frozen Git objects. No dispatch."""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REF = "15649f7fc58b0f9084284c0b9db5b4b7fe17ee64"
MASTER = "7e092a6ea42377f0f127aa970f9f35c1b10dabfc"
FLAGS = "-C target-cpu=x86-64-v3"
JCC = " -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"


def materialize(root: Path, main: Path) -> Path:
    """Assemble a locked local scratch crate without invoking Cargo or any runner."""
    archive = root / "source.tar"
    subprocess.run(["git", "archive", "-o", str(archive), REF, "research/integration_candidate",
                    "research/w5_candidate", "research/w6_retained", "bench/physical_w6/child"],
                   cwd=HERE.parents[2], check=True)
    with tarfile.open(archive) as tar:
        tar.extractall(root, filter="data")
    shutil.copyfile(HERE.parents[2] / "rust-toolchain.toml", root / "rust-toolchain.toml")
    child = root / "bench/physical_w6/child"
    src = child / "src"
    for name in ("sha256.rs", "sys.rs"):
        shutil.copyfile(root / "research/integration_candidate/src/bin/upigz_qual" / name, src / name)
    (src / "fast.rs").write_bytes(subprocess.check_output(["git", "show", f"{MASTER}:src/fast.rs"], cwd=HERE))
    shutil.copyfile(main, src / "main.rs")
    deps = ["upigz_integration_candidate", "upigz_w5_candidate"]
    manifest = child / "Cargo.toml"
    new_deps = "".join(f'{d} = {{ path = "../../../research/{d[6:]}" }}\n' for d in deps)
    manifest.write_text(manifest.read_text().replace("[dependencies]\n",
                        '[dependencies]\ncrc32fast = "1"\n' + new_deps)
                        + '\n[lints.rust]\nunexpected_cfgs = { level="warn", check-cfg=['
                          '\'cfg(feature, values("unchecked", "census"))\'] }\n')
    lock = child / "Cargo.lock"
    # Pin every registry package to the exact versions and checksums in the reference.
    lock.write_text(lock.read_text().replace(' "upigz_w6_retained",',
        ' "crc32fast",\n "upigz_integration_candidate",\n "upigz_w5_candidate",\n "upigz_w6_retained",'))
    return child


def build(out: Path):
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        child = materialize(root, HERE / "child.rs")
        data = {"reference": REF, "master": MASTER, "rustc": subprocess.check_output(
            ["rustc", "-V"], text=True, cwd=HERE).strip(), "binaries": {}}
        for layout, flags in (("default", FLAGS), ("jcc32", FLAGS + JCC)):
            target = root / "target" / layout
            env = dict(os.environ, RUSTFLAGS=flags)
            env.pop("CARGO_ENCODED_RUSTFLAGS", None)
            subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir", str(target)],
                           cwd=child, env=env, check=True)
            dest = out / ("child_" + layout)
            shutil.copy2(target / "release/child", dest)
            data["binaries"][layout] = {"flags": flags, "sha256": hashlib.sha256(dest.read_bytes()).hexdigest()}
        (out / "build.json").write_text(json.dumps(data, indent=2) + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: build_child.py BIN_DIR")
    build(Path(sys.argv[1]).resolve())
