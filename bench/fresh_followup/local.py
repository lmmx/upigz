"""Local fresh calls only. From the repository root: python3 -I bench/fresh_followup/local.py NEW_DIR CORPUS_DIR"""

import csv
import gzip
import hashlib
import json
import random
import shutil
import subprocess
import sys
import zlib
from pathlib import Path

here = Path(__file__).resolve().parent
dest, corpus = map(Path, sys.argv[1:])
dest.mkdir()
base = "d669270d4873a3ba7db249c6c55794c9358200c3"
crate = dest / "m3a_repaired"
shutil.copytree("research/m3a_repaired", crate, ignore=shutil.ignore_patterns("target"))
(dest / "integration_candidate").symlink_to(Path("research/integration_candidate").resolve())
src = crate / "src"
(src / "before.rs").write_bytes(
    subprocess.check_output(["git", "show", base + ":research/m3a_repaired/src/fresh.rs"])
)
with (src / "lib.rs").open("a") as f:
    f.write("\nmod before;\npub use before::decode_fresh as before;\npub use fresh::census;\n")
with (src / "fresh.rs").open("a") as f:
    f.write("\n" + (here / "census.rs").read_text())
shutil.copy(here / "local.rs", src / "main.rs")
subprocess.run(
    ["cargo", "build", "--locked", "--release", "--manifest-path", crate / "Cargo.toml"], check=True
)
exe = crate / "target/release/upigz_m3a_repaired"
pins = json.loads((here.parent / "physical_m3a/plan.json").read_text())["corpora"]
files = {}
for key in ["wd-64", "wd-256", "heldout-docs", "binary", "source", "small"]:
    pin = pins[key if key != "small" else "wd-64"]
    path = corpus / pin["file"]
    data = path.read_bytes()
    assert hashlib.sha256(data).hexdigest() == pin["gz_sha256"]
    raw = subprocess.check_output(["gzip", "-dc", path])
    assert hashlib.sha256(raw).hexdigest() == pin["raw_sha256"]
    if key == "small":
        path = dest / "small.gz"
        size = (len(raw) + 1026) // 1027
        path.write_bytes(
            b"".join(gzip.compress(raw[i : i + size], 6, mtime=0) for i in range(0, len(raw), size))
        )
        assert subprocess.check_output(["gzip", "-dc", path]) == raw
    (dest / key).write_bytes(raw)
    files[key] = path, zlib.crc32(raw)
    print(key, path.stat().st_size, hashlib.sha256(path.read_bytes()).hexdigest(), flush=True)

# Fixed four-core affinity recommended on the quota-limited VM. Each call runs in a new process.
rng = random.Random(341)
rounds = []
for key, ts, pairs in [
    ("heldout-docs", [4, 10, 20], 24),
    ("binary", [10, 20], 21),
    ("source", [10, 20], 21),
    ("wd-64", [4, 10, 20], 12),
    ("wd-256", [4, 10, 20], 12),
    ("small", [4], 10),
]:
    for t in ts:
        k = {"binary": 256, "source": 64}.get(key, 1024)
        arms = ["base", "hint"]
        if key != "small":
            arms.append("m3a_")
        if key == "binary":
            arms.extend(["none", "code", "span", "find"])
        path, crc = files[key]
        for arm in arms:
            subprocess.run(
                [exe, arm, path, str(t), str(k), dest / key], check=True, stdout=subprocess.DEVNULL
            )
        for i in range(pairs):
            if i % len(arms) == 0:
                rng.shuffle(arms)
            arms = arms[1:] + arms[:1]
            rounds.append((key, t, k, i, arms.copy()))
rng.shuffle(rounds)
with (dest / "samples.csv").open("x") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow("file threads kib pair reverse arm api_ms drop_ms cpu_ms faults rss_kib crc".split())
    for key, t, k, i, order in rounds:
        path, crc = files[key]
        for reverse in [0, 1]:
            for arm in order[::-1] if reverse else order:
                row = (
                    subprocess.check_output([exe, arm, path, str(t), str(k)], text=True)
                    .strip()
                    .split(",")
                )
                assert int(row[-1]) == crc
                w.writerow([key, t, k, i, reverse, arm, *row])
        f.flush()
