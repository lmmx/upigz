"""Generate disjoint calibration and validation inputs. Pin both bytes and identities."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import random
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "evidence/v5"
MIB = 1 << 20
PIN = "15649f7fc58b0f9084284c0b9db5b4b7fe17ee64"
SPLIT_DIGEST = "a330004d518add44e573e951c9cb3ab60ffff181dc5d0b7ec13ab0754c9a9e36"
OVERLAP_DIGEST = "b215a16acf84b65746840781cc95c5fc2e121f312cb6acaf4a221a5fa3175874"
# Use only the source and binary calibration archives. The two historical Wikidata
# prefixes are useful for testing the wrapper, but share their initial bytes with W3.
CALIBRATION = ("cg_source-8", "cg_binary-8", "source-small")
# Entries are (kind, seed, raw MiB, compression level). The validation seeds are separate.
TRAIN = {
    "cal5-index": ("index", 1091, 12, 6),
    "cal5-fast": ("index", 1079, 6, 1),
    "cal5-prose": ("words", 1373, 5, 6),
    "cal5-packets": ("packets", 1031, 6, 6),
    "cal5-alphabet": ("letters", 2081, 3, 6),
    "cal5-long": ("repeated", 179, 12, 6),
    "cal5-stored": ("stored", 937, 3, 0),
    "cal5-interleaved": ("mixed", 4649, 9, 6),
}
VALIDATION = {
    "test5-dictionary": ("words", 5417, 12, 9),
    "test5-events": ("index", 9391, 24, 6),
    "test5-object": ("packets", 6121, 12, 4),
    "test5-interleave": ("mixed", 6577, 21, 6),
    "test5-noise": ("stored", 6143, 6, 0),
    "test5-repeats": ("repeated", 11003, 20, 6),
}


def read(path):
    return json.loads(path.read_text())


def write(path, obj):
    path.write_text(json.dumps(obj, indent=2, sort_keys=True, allow_nan=False) + "\n")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def describe(path: Path, split: str) -> dict:
    gz = path.read_bytes()
    raw = gzip.decompress(gz)
    return {"filename": path.name, "split": split, "gz_sha256": sha(gz), "raw_sha256": sha(raw),
            "gz_bytes": len(gz), "raw_bytes": len(raw)}


def check(path, meta):
    got = describe(path, meta["split"])
    if any(v != meta[k] for k, v in got.items()):
        raise ValueError(f"input identity mismatch {path.name}")
    return got


def generate(kind: str, seed: int, size_mib: int) -> bytes:
    r = random.Random(seed)
    size = size_mib * MIB
    if kind == "stored":
        return r.randbytes(size)
    if kind == "mixed":
        return b"".join(r.randbytes(MIB) + generate("index", seed + i, 2)
                        for i in range(size_mib // 3))
    if kind == "letters":
        return bytes(r.choices(b"acgtCGT ", k=size))
    words = ["".join(r.choices("abcdefghijklmnopqrstuvwxyz", k=r.randint(2, 14)))
             for _ in range(1500)]
    out = bytearray()
    records = [r.randbytes(r.randint(4, 160)) for _ in range(350)]
    n = 0
    while len(out) < size:
        if kind == "index":
            row = {"key": n, "title": r.choice(words), "links": [
                {"code": r.randrange(512), "value": r.choice(words), "rank": r.randrange(12)}
                for _ in range(r.randrange(1, 9))], "active": n % 4 != 0}
            out.extend(json.dumps(row, separators=(",", ":")).encode() + b"\n")
        elif kind == "words":
            out.extend((" ".join(r.choices(words, k=40)) + ".\n").encode())
        elif kind == "repeated":
            out.extend(r.choice(records[:80]) * r.randint(2, 32))
        elif kind == "packets":
            out.extend(n.to_bytes(4, "little") + r.choice(records) + r.randbytes(r.randrange(3, 35)))
        else:
            raise ValueError(kind)
        n += 1
    return bytes(out[:size])


def git_bytes(ref: str, name: str):
    return subprocess.check_output(["git", "show", f"{ref}:{name}"], cwd=ROOT)


def registered_grid():
    return json.loads(git_bytes(PIN, "bench/physical_w6/plan.json"))


def make(directory: Path):
    """Recreate the pinned inputs using local git objects only. Refuse to overwrite unknown files."""
    directory.mkdir(parents=True, exist_ok=True)
    old = read(ROOT / "corpus_split.json")["corpora"]

    def install(filename, data):
        dest = directory / filename
        if dest.exists():
            if dest.read_bytes() != data:
                raise ValueError(f"refusing to replace {dest}")
        else:
            dest.write_bytes(data)
        return dest

    def compress(raw, level=6):
        if level == 0:
            return gzip.compress(raw, compresslevel=0, mtime=0)
        return subprocess.check_output(["gzip", "-n", f"-{level}", "-c"], input=raw)

    for name in ("source.tar.gz", "binary.tar.gz", "wd-256.json.gz"):
        install(name, git_bytes("9a76bfdeeed84de68fa05a8dd64de30a084acd74", name))
    with gzip.open(directory / "wd-256.json.gz") as f:
        head = f.read(64 * MIB)
    install("wd-64.json.gz", compress(head[:head.rfind(b"\n") + 1]))
    head = head[:16 * MIB]
    install("cg_wd-16.json.gz", compress(head[:head.rfind(b"\n") + 1]))
    b = "e4875289d69f1dace3f9d8d820a028c2993c0756"
    install("heldout-docs.tar.gz", git_bytes(b, "heldout-docs.tar.gz"))
    for src in ("source", "binary"):
        install(f"cg_{src}-8.tar.gz", compress(gzip.decompress(git_bytes(b, f"{src}-32.tar.gz"))[:8*MIB]))
    raw = subprocess.check_output(["git", "archive", "7e092a6ea42377f0f127aa970f9f35c1b10dabfc",
                                   "src", "docs", "lean"], cwd=ROOT.parents[1])
    install("source-small.tar.gz", compress(raw))
    # Import only the byte generator, never the benchmark driver.
    import runpy
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        script = Path(td) / "w6_corpus.py"
        script.write_bytes(git_bytes(PIN, "bench/w6_corpus.py"))
        build = runpy.run_path(str(script))["build"]
        for name in ("stored-6", "mixed-6", "inter-96"):
            install(name + ".gz", build(name, str(directory))[0])
    inputs = {}
    for name in CALIBRATION:
        inputs[name] = check(directory / old[name]["filename"], old[name])
    for name, meta in registered_grid()["corpora"].items():
        record = describe(directory / meta["file"], "registration")
        for k in ("gz_sha256", "raw_sha256", "raw_bytes"):
            if record[k] != meta[k]:
                raise ValueError(f"wrong {name} {k}")
        inputs[name] = record
    for split, specs in (("calibration", TRAIN), ("validation_v5", VALIDATION)):
        for name, (kind, seed, size, level) in specs.items():
            data = generate(kind, seed, size)
            path = install(name + ".gz", compress(data, level))
            inputs[name] = describe(path, split)
            inputs[name]["generator"] = [kind, seed, size, level]
    return inputs


def guard(inputs: dict, directory: Path | None = None):
    """Allowlist by name and two hashes, deny historical holdouts even under aliases."""
    old = [read(ROOT / f"corpus_split{suffix}.json")["corpora"] for suffix in ("", "_v2", "_v3")]
    official = old[0]
    held = [(name, m) for split in old for name, m in split.items() if m["split"] != "calibration"]
    blocked = {s for name, m in held for s in (name, m["filename"], m["gz_sha256"], m["raw_sha256"])}
    seen = set()
    train = {}
    expected = set(CALIBRATION) | set(TRAIN)
    for name, m in inputs.items():
        ids = (name, m["filename"], m["gz_sha256"], m["raw_sha256"])
        if Path(m["filename"]).name != m["filename"] or seen.intersection(ids):
            raise ValueError(f"duplicate or untrusted identity {name}")
        seen.update(ids)
        if name in VALIDATION and m["split"] != "validation_v5":
            raise ValueError(f"mislabeled validation {name}")
        if m["split"] != "calibration":
            if name in VALIDATION and {name, m["filename"], m["gz_sha256"], m["raw_sha256"]} & blocked:
                raise ValueError(f"non-novel validation {name}")
            blocked.update((name, m["filename"], m["gz_sha256"], m["raw_sha256"]))
        else:
            train[name] = m
    if set(train) != expected or not set(VALIDATION).issubset(inputs):
        raise ValueError("unexpected split membership")
    for name, m in train.items():
        if {name, m["filename"], m["gz_sha256"], m["raw_sha256"]} & blocked:
            raise ValueError(f"training overlap {name}")
        if name in CALIBRATION and any(m[k] != official[name][k] for k in m):
            raise ValueError(f"wrong calibration metadata {name}")
        if directory:
            check(directory / m["filename"], m)
    if inputs != manifest():
        raise ValueError("input identities outside pinned manifest")
    return train


def manifest():
    path = ROOT / "corpus_split_v5.json"
    if sha(path.read_bytes()) != SPLIT_DIGEST:
        raise ValueError("split digest mismatch")
    return read(path)["corpora"]


def price_inputs():
    """Narrow the original collection allowlist after checking for shared subranges."""
    candidates = guard(manifest())
    path = EVIDENCE/"calibration/block_overlap.json"
    if sha(path.read_bytes()) != OVERLAP_DIGEST:
        raise ValueError("content overlap audit changed")
    audit = read(path)
    if audit["block_bytes"] != 4096 or audit["matches"].keys() != candidates.keys():
        raise ValueError("incomplete block comparison")
    accepted = {k: m for k, m in candidates.items() if not any(audit["matches"][k].values())}
    if set(candidates) - set(accepted) != {"source-small"}:
        raise ValueError("unexpected calibration exclusions")
    return accepted


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    data = make(args.directory)
    cal = guard(data, args.directory)
    print(f"{len(cal)} calibration, {len(VALIDATION)} new validation, {len(data)-len(cal)-len(VALIDATION)} registered")
