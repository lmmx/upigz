"""Disposable local builds. No changes to the qualified crate or physical child in the repository."""

import hashlib
import json
import os
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASE = "fb898e19659262cd5211a8b9c82a7a3371572540"
PLAN = json.loads((HERE.parent / "physical_m3a/plan.json").read_text())
GZ = ROOT / "target/i9-qual/corpus"
CAND = "research/m3a_repaired"
CTRL = "research/integration_candidate"
CHILD = "bench/physical_m3a/child"
D = "-C target-cpu=x86-64-v3"
FLAGS = {
    "D": D,
    "J": D
    + " -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp",
}
TARGETS = [("heldout-docs", 10), ("heldout-docs", 20), ("binary", 20)]
GUARD = [(p["corpus"], p["threads"]) for p in PLAN["panels"] if p["mode"] == "oneshot"]


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(out, rev, *paths):
    contents = subprocess.check_output(["git", "archive", rev, *paths], cwd=ROOT)
    subprocess.run(["tar", "-x", "-C", out], input=contents, check=True)


def replace(path, old, new):
    text = path.read_text()
    if text.count(old) != 1:
        raise ValueError(f"{path}: expected exactly one {old!r}")
    path.write_text(text.replace(old, new))


def sources(out, revision, controls):
    """Build the registered child with extra comparison arms only in the exploration binary."""
    rev = git("rev-parse", revision + "^{commit}")
    for name in [CTRL, CHILD, ".cargo", "rust-toolchain.toml"]:
        if git("rev-parse", rev + ":" + name) != git("rev-parse", BASE + ":" + name):
            raise ValueError(f"unexpected change in {name}")
    snapshot(out, rev, CAND, CTRL, CHILD, ".cargo", "rust-toolchain.toml")
    child = out / CHILD / "src/main.rs"
    manifest = out / CHILD / "Cargo.toml"
    meta = {"cand": rev, "same": rev, "ctrl": git("rev-parse", rev + ":" + CTRL)}
    if controls:
        # The extra arms use whole independent research crates, with the same
        # pinned integration_candidate dependency as the current decoder.
        aliases = []
        for arm, ref in controls.items():
            old = git("rev-parse", ref + "^{commit}")
            meta[arm] = old
            extra = out / "research" / arm
            extra.mkdir()
            snapshot(extra, old, CAND)
            crate = extra / CAND
            package = "local_" + arm
            replace(crate / "Cargo.toml", "upigz_m3a_repaired", package)
            replace(
                crate / "Cargo.toml",
                '"../integration_candidate"',
                '"../../../integration_candidate"',
            )
            replace(
                manifest,
                "[dependencies]",
                "[dependencies]\n"
                + package
                + ' = { path = "../../../research/'
                + arm
                + "/"
                + CAND
                + '" }',
            )
            aliases.append(
                f'"{arm}" => {{ let (out, s) = {package}::decode_fresh(&padded, len, d.threads, d.chunk, {package}::Repairs::default()).unwrap(); (out, Stats {{ members:s.members, stretches:s.stretches, chunks_found:s.chunks_found, chunks_kept:s.chunks_kept, fp_recoveries:s.fp_recoveries, out_bytes:s.out_bytes }}) }},'
            )
        names = " | ".join(f'"{a}"' for a in controls)
        replace(child, '"cand" | "same" => cand,', f'"cand" | "same" | {names} => cand,')
        replace(
            child,
            'd.fresh(&padded, len).expect("decode, one shot");',
            "match arm.as_str() {\n"
            + "\n".join(aliases)
            + "\n_ => d.fresh(&padded, len).unwrap(), };",
        )
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=manifest.parent, check=True)
        # No changes to the versions resolved from the registry.
        lock = (manifest.parent / "Cargo.lock").read_text()
        original = (ROOT / CHILD / "Cargo.lock").read_text()

        def packages(s):
            return {p.strip() for p in s.split("[[package]]") if 'source = "registry+' in p}

        if packages(lock) != packages(original):
            raise ValueError("dependency drift")
    return meta


def build(out, layout):
    target = out / ("target-" + layout)
    with (out / (layout + ".build")).open("w") as log:
        subprocess.run(
            ["cargo", "build", "-v", "--release", "--locked", "--offline", "--target-dir", target],
            cwd=out / CHILD,
            env={**os.environ, "RUSTFLAGS": FLAGS[layout]},
            check=True,
            stderr=log,
        )
    path = out / layout
    (target / "release/child").rename(path)
    return sha(path)


def verify_inputs(cells):
    for key in dict.fromkeys(x for x, _ in cells):
        pin = PLAN["corpora"][key]
        gz = GZ / pin["file"]
        if sha(gz) != pin["gz_sha256"]:
            raise ValueError(gz)
        data = subprocess.check_output(["gzip", "-dc", gz])
        if len(data) != pin["raw_bytes"] or hashlib.sha256(data).hexdigest() != pin["raw_sha256"]:
            raise ValueError(key)


def route_ok(key, row):
    if key == "small":
        return row["stretches"] == row["chunks_kept"] == 1027 and row["fp_recoveries"] == 0
    return row["stretches"] == 1 and row["chunks_kept"] >= 2


def call(exe, arm, cell, *, check=False):
    key, t = cell
    pin = PLAN["corpora"][key]
    matches = [
        p
        for p in PLAN["panels"]
        if p["mode"] == "oneshot" and p["threads"] == t and p["corpus"] == key
    ]
    if not matches and t == 4 and key in ("heldout-docs", "binary"):
        # Local comparison at the quota, with the same per-file chunks.
        size = {"heldout-docs": 1024, "binary": 256}[key]
        matches.append(
            dict(
                how="calloc_4k",
                cand=f"m3a_repaired:{t}:{size}",
                ctrl=f"w3_m3a_lin_composed:{t}:{size}",
            )
        )
    (panel,) = matches
    desc = ",".join(panel[x] for x in ("how", "cand", "ctrl"))
    args = [exe, "oneshot", arm, desc, str(t), "0", GZ / pin["file"], str(pin["raw_bytes"])]
    run = subprocess.run(
        args,
        capture_output=True,
        text=True,
        timeout=60,
        check=True,
        env={"LC_ALL": "C", **({"PHYSICAL_SHA256": "1"} if check else {})},
    )
    r = json.loads(run.stdout)
    if r["hash"] != pin["hash"] or r["out_bytes"] != pin["raw_bytes"]:
        raise ValueError((key, r))
    if check:
        expected = "w3_m3a_lin_composed" if arm == "ctrl" else "m3a_repaired"
        if r["sha256"] != pin["raw_sha256"] or r["path"] != expected:
            raise ValueError((key, r))
        if arm != "ctrl" and not route_ok(key, r):
            raise ValueError(("unexpected route", key, r))
    return r, run.stderr
