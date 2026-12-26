#!/usr/bin/env python3
"""Deterministic Wave 5 benchmark corpus fetcher, builder, and verifier.

Follows the repository's orphan-branch corpus convention (`bench/ci_corpus.py`,
`bench/qual_corpus.py`, `bench-data`), keeping `origin/bench-data` untouched.

  python3 w5_corpus.py fetch OUT_DIR [--all | KEY ...]
  python3 w5_corpus.py check DIR [--all | KEY ...]
  python3 w5_corpus.py manifest OUT_DIR
  python3 w5_corpus.py fetch-w3 OUT_DIR   # optional hook if W3 source/binary appear on bench-data

Every file is verified by exact compressed and decoded byte count and SHA-256.
No machine-specific paths or manual copying required.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import random
import subprocess
import sys
import urllib.request
import zlib
from pathlib import Path

WD_URL = "https://dumps.wikimedia.org/wikidatawiki/entities/20261116/wikidata-20261116-all.json.gz"
WD_RANGE = 62914560  # 60 MiB covers >320 MiB raw (wd-256 + disjoint heldout-wd-tail)
MASTER_SHA = "7e092a6ea42377f0f127aa970f9f35c1b10dabfc"
W5_DATA_BRANCH = "research/w5-bench-data"
BENCH_DATA_BRANCH = "bench-data"

# key -> (filename, split, level, gz_bytes, gz_sha256, raw_bytes, raw_sha256, source)
CORPORA = {
    "wd-256": (
        "wd-256.json.gz", "calibration", 6,
        40095641, "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13",
        268385295, "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
        "origin/bench-data:wd-256.json.gz (fallback: Wikimedia 2026-11-16 range)",
    ),
    "wd-64": (
        "wd-64.json.gz", "calibration", 6,
        10152896, "6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b",
        67098931, "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
        "derived from wd-256 first 64 MiB whole lines, gzip -6 -n",
    ),
    "source-small": (
        "source-small.tar.gz", "calibration", 6,
        238727, "66f437e5ce4bf7ecdf6c309970054972e8c38da160feabb9056b45736256327c",
        860160, "93e65f82222e080ce27a05da72eb1509c7b76ae624063b59f460f8e3f1ebcbd5",
        "git archive 7e092a6ea42377f0f127aa970f9f35c1b10dabfc src docs lean | gzip -6 -n",
    ),
    "source-32": (
        "source-32.tar.gz", "calibration", 6,
        6597558, "7838b55add7dc1931fc0db4da7c3a768a5a4b39b205fc372383fcf2d7d5f802e",
        35891200, "0cdb8cf36a022aa666b163f685eb68d482fcbee71125feb54bd57c5d4660a0df",
        "origin/research/w5-bench-data:source-32.tar.gz",
    ),
    "binary-32": (
        "binary-32.tar.gz", "calibration", 6,
        14674211, "debce28716e9eef04be7e36678bc585895ca7fe488e7b7af207a85dfa09d53b6",
        33730560, "39f344e8196dc3b4faf212f26831b1031c41efbfcabaa470145ab673aaf1f848",
        "origin/research/w5-bench-data:binary-32.tar.gz",
    ),
    "heldout-wd-tail": (
        "heldout-wd-tail.json.gz", "heldout", 6,
        10082923, "909eaae7a9e427687b168e1b79608f4d75b4286f4b1f439032f536a2100db19a",
        67088724, "46b2513374f03c779ed03598e46b04697d8a419b575a75728e2ca3c3799b2c67",
        "Wikimedia 2026-11-16 range bytes after wd-256 (64 MiB whole lines), gzip -6 -n",
    ),
    "heldout-docs": (
        "heldout-docs.tar.gz", "heldout", 6,
        16814485, "600d22edac6f4ac7a2a20e8dec12309a111fecb4ffe44b5247ff9758999bef01",
        33720320, "fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de",
        "origin/research/w5-bench-data:heldout-docs.tar.gz",
    ),
    "heldout-elf-l9": (
        "heldout-elf-l9.tar.gz", "heldout", 9,
        8625627, "b6e7527ada0ffec9c0b436fb45a444a83971334da3b2e604aaa04b5a80793ac5",
        25538560, "05ee8d520b8ab63549ccadd0761d7f4b80c97946d01f9ea817b952a3e763cc59",
        "origin/research/w5-bench-data:heldout-elf-l9.tar.gz",
    ),
    "heldout-logs-l1": (
        "heldout-logs-l1.tar.gz", "heldout", 1,
        8390491, "ae6118c9d1aaf1c3a04291f6125c361f456e506aab85ebb423ec6457f08a64f0",
        33554432, "1e958f678d6cdcd1ee780351bec3aaa9c89af962a994a4f02458b6270fbed885",
        "deterministic seed 0x5734_4C4F_4753_0001 JSONL logs, gzip -1 -n",
    ),
    "heldout-small-1m": (
        "heldout-small-1m.tar.gz", "heldout", 6,
        285980, "e33fa729ab1cf5759deac8a5f546a974881491471b3604c9ae2adf745a5f600a",
        1048576, "3d9ebfdafa184b17fc7c9070b45edf504e35926bc9e73c512869a5aa6285d51e",
        "derived from heldout-docs first 1 MiB, gzip -6 -n",
    ),
    "heldout-multimember": (
        "heldout-multimember.gz", "heldout", 6,
        782569, "ae9979fbf0c5636f94e11fd43698cf60cef7d04b76ddbb84cad34a718df3a52c",
        2097154, "c8e0ee0362b209efddc842e553434fc2d64ee51b77525e46d44f8461fb21b617",
        "concat empty + '[\\n' + 4*(docs_256k + bin_256k), gzip -6 -n",
    ),
    "heldout-stored": (
        "heldout-stored.gz", "heldout", 0,
        4194652, "506a305276532e8b453a630cf744afcdf72ffb9b1705ac11589847c975b47e71",
        4194304, "84905207df40dfdf63d542f62e51744c911193dc514574dc35b980d0b19c7e77",
        "deterministic seed 0x5354_4F52_4544_0001 PRNG 4 MiB, zlib level 0",
    ),
    "cg_wd-16": (
        "cg_wd-16.json.gz", "calibration", 6,
        2399093, "3c0fc820740a2eeb148491bbffc9b9cd28b4ebf6a95ce379827620bdc35279a0",
        16706190, "418617f20a8e9aa5b9dd42d770a5bcb8a0ddace4fcf7f9c8cf604ea37e8bc46e",
        "derived from wd-256 first 16 MiB whole lines, gzip -6 -n",
    ),
    "cg_source-8": (
        "cg_source-8.tar.gz", "calibration", 6,
        1333137, "472c0930bf423e694feb99787435b1f8b48d3f0ca3afa7b7389f168c1dcda638",
        8388608, "9ef29c425ebbeb0fe50944bf1689cb0ca13ab1282ae5a1be4a6e3c12795d359b",
        "derived from source-32 first 8 MiB, gzip -6 -n",
    ),
    "cg_binary-8": (
        "cg_binary-8.tar.gz", "calibration", 6,
        3500892, "998e8bcdfe3b89376117ea1102450b5c8116ff6bf61fb6e9d11fc73f81f5761f",
        8388608, "3b1f3ca975b9eebb57d900d8a46a4cdf89c9f600ac1234570e6a32108fc6c0f2",
        "derived from binary-32 first 8 MiB, gzip -6 -n",
    ),
    "cg_heldout-docs-8": (
        "cg_heldout-docs-8.tar.gz", "heldout", 6,
        3473493, "597f6fb908f678306872f71f22acbc8273631b3b7ad2bb2c97466bdd43e6ed31",
        8388608, "e90a411ff0daae21f1ee194afba7f9a45b6db3edf752c366111e40234996f3eb",
        "derived from heldout-docs first 8 MiB, gzip -6 -n",
    ),
    "cg_heldout-elf-l9-8": (
        "cg_heldout-elf-l9-8.tar.gz", "heldout", 9,
        2518955, "d22952786f55abd9d6b6577e80571f6aa4247e64ea54d7c7dc5f1faf94ada19c",
        8388608, "a6411dcad3f3a894bbae657b6fd49a85a8fa9aa3b5759e0a230416da7e454a28",
        "derived from heldout-elf-l9 first 8 MiB, gzip -9 -n",
    ),
    "cg_heldout-logs-l1-8": (
        "cg_heldout-logs-l1-8.tar.gz", "heldout", 1,
        2104800, "61ceb62f9dffe9b7607ae4d5180c1f6d4ce5c3a217e57b743793939862a82dae",
        8388608, "073e93d5ce1eb004e8679b123406c1f87b305365e2c935cba70b398f7ea96615",
        "derived from heldout-logs-l1 first 8 MiB, gzip -1 -n",
    ),
}

# Optional pins for W3 qualification source/binary (restored externally on origin/bench-data @ 9a76bfde).
W3_OPTIONAL = {
    "source": (
        "source.tar.gz",
        387871, "c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446",
        1423360, "273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d",
    ),
    "binary": (
        "binary.tar.gz",
        4914340, "5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96",
        17428480, "bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6",
    ),
}

CG_KEYS = [k for k in CORPORA if k.startswith("cg_")]
MAIN_KEYS = [k for k in CORPORA if not k.startswith("cg_")]


def find_repo_root() -> Path:
    p = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
    )
    if p.returncode == 0 and p.stdout.strip():
        return Path(p.stdout.strip())
    return Path.cwd()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def digest_stream(f) -> tuple[int, str]:
    n, h = 0, hashlib.sha256()
    for b in iter(lambda: f.read(1 << 20), b""):
        n += len(b)
        h.update(b)
    return n, h.hexdigest()


def gzip_bytes(data: bytes, level: int) -> bytes:
    return subprocess.run(
        ["gzip", f"-{level}", "-n", "-c"], input=data, stdout=subprocess.PIPE, check=True
    ).stdout


def check_file(path: Path, gz_bytes: int, gz_sha: str, raw_bytes: int, raw_sha: str) -> str | None:
    if not path.is_file():
        return "missing"
    with path.open("rb") as f:
        got_gz = digest_stream(f)
    if got_gz != (gz_bytes, gz_sha):
        return f"gz mismatch: got {got_gz}, pinned ({gz_bytes}, {gz_sha})"
    with gzip.open(path, "rb") as f:
        got_raw = digest_stream(f)
    if got_raw != (raw_bytes, raw_sha):
        return f"raw mismatch: got {got_raw}, pinned ({raw_bytes}, {raw_sha})"
    return None


def fetch_git_blob(repo: Path, branch: str, filename: str, dest: Path) -> bool:
    ref = f"refs/remotes/origin/{branch}"
    check = subprocess.run(
        ["git", "-C", str(repo), "cat-file", "-e", f"{ref}:{filename}"],
        stderr=subprocess.DEVNULL,
    )
    if check.returncode != 0:
        fr = subprocess.run(
            ["git", "-C", str(repo), "fetch", "-q", "origin", f"+refs/heads/{branch}:{ref}"],
            stderr=subprocess.DEVNULL,
        )
        if fr.returncode != 0:
            return False
        check = subprocess.run(
            ["git", "-C", str(repo), "cat-file", "-e", f"{ref}:{filename}"],
            stderr=subprocess.DEVNULL,
        )
        if check.returncode != 0:
            return False
    tmp = dest.with_suffix(dest.suffix + ".tmp")
    with tmp.open("wb") as f:
        subprocess.run(
            ["git", "-C", str(repo), "cat-file", "blob", f"{ref}:{filename}"],
            stdout=f, check=True,
        )
    tmp.replace(dest)
    return True


def _download_wd_slice(want_end: int) -> bytes:
    req = urllib.request.Request(
        WD_URL, headers={"Range": f"bytes=0-{WD_RANGE - 1}", "User-Agent": "upigz-bench"}
    )
    with urllib.request.urlopen(req, timeout=60) as r:
        if r.status != 206:
            sys.exit(f"w5_corpus: expected HTTP 206 from {WD_URL}, got {r.status}")
        head = r.read()
    d = zlib.decompressobj(31)
    d.decompress(head)
    if not d.eof:
        sys.exit("w5_corpus: dump head is not the expected 22-byte '[' member")
    d2 = zlib.decompressobj(31)
    chunks, n = [], 0
    rest = d.unused_data
    for i in range(0, len(rest), 1 << 20):
        c = d2.decompress(rest[i : i + (1 << 20)])
        chunks.append(c)
        n += len(c)
        if n >= want_end:
            break
    return b"".join(chunks)


def _cut_lines(buf: bytes, start: int, limit: int) -> tuple[bytes, int]:
    end = min(len(buf), start + limit)
    nl = buf.rfind(b"\n", start, end)
    assert nl > start
    return buf[start : nl + 1], nl + 1


def gen_logs(target_bytes: int) -> bytes:
    rng = random.Random(0x5734_4C4F_4753_0001)
    hosts = ["api-01.prod", "api-02.prod", "edge-eu-1", "edge-us-2", "worker-07", "cache-03"]
    paths = ["/v1/items", "/v1/search", "/v2/events", "/healthz", "/v1/users/profile", "/v2/export/batch", "/metrics"]
    methods = ["GET", "POST", "PUT", "DELETE"]
    agents = ["client/2.4.1", "curl/8.5.0", "sdk-rust/1.3.0", "bot-indexer/0.9"]
    buf = bytearray()
    seq = 0
    base_ts = 1735240000
    while len(buf) < target_bytes:
        ts = base_ts + (seq // 4)
        h = hosts[rng.randrange(len(hosts))]
        m = methods[rng.randrange(len(methods))]
        pa = paths[rng.randrange(len(paths))]
        ag = agents[rng.randrange(len(agents))]
        status = 200 if rng.random() < 0.88 else (404 if rng.random() < 0.5 else 503)
        lat = rng.randint(1, 2400)
        rid = (
            f"{rng.getrandbits(32):08x}-{rng.getrandbits(16):04x}-"
            f"4{rng.getrandbits(12):03x}-{rng.getrandbits(16):04x}-{rng.getrandbits(48):012x}"
        )
        line = (
            f'{{"ts":{ts},"seq":{seq},"host":"{h}","req_id":"{rid}",'
            f'"method":"{m}","path":"{pa}?page={rng.randint(1,50)}&q=item_{rng.randint(100,999)}",'
            f'"status":{status},"bytes":{rng.randint(64,65536)},"latency_ms":{lat},'
            f'"ua":"{ag}","ok":{"true" if status == 200 else "false"}}}\n'
        )
        buf.extend(line.encode("ascii"))
        seq += 1
    return bytes(buf[:target_bytes])


def ensure(out: Path, key: str, repo: Path, wd_cache: dict) -> str:
    fname, _split, level, gz_b, gz_sha, raw_b, raw_sha, _src = CORPORA[key]
    dest = out / fname
    if check_file(dest, gz_b, gz_sha, raw_b, raw_sha) is None:
        return "cached"

    if key == "wd-256":
        if not fetch_git_blob(repo, BENCH_DATA_BRANCH, fname, dest):
            wd_buf = wd_cache.get("buf") or _download_wd_slice(257 * 1024 * 1024)
            wd_cache["buf"] = wd_buf
            raw, _ = _cut_lines(wd_buf, 0, 256 * 1024 * 1024)
            dest.write_bytes(gzip_bytes(raw, 6))
    elif key == "wd-64":
        ensure(out, "wd-256", repo, wd_cache)
        with gzip.open(out / "wd-256.json.gz", "rb") as f:
            head = f.read(64 * 1024 * 1024)
        dest.write_bytes(gzip_bytes(head[: head.rfind(b"\n") + 1], 6))
    elif key == "cg_wd-16":
        ensure(out, "wd-256", repo, wd_cache)
        with gzip.open(out / "wd-256.json.gz", "rb") as f:
            head = f.read(16 * 1024 * 1024)
        dest.write_bytes(gzip_bytes(head[: head.rfind(b"\n") + 1], 6))
    elif key == "heldout-wd-tail":
        wd_buf = wd_cache.get("buf") or _download_wd_slice(321 * 1024 * 1024)
        wd_cache["buf"] = wd_buf
        _, wd256_end = _cut_lines(wd_buf, 0, 256 * 1024 * 1024)
        tail, _ = _cut_lines(wd_buf, wd256_end, 64 * 1024 * 1024)
        dest.write_bytes(gzip_bytes(tail, 6))
    elif key == "source-small":
        raw_tar = subprocess.run(
            ["git", "-C", str(repo), "archive", "--format=tar", MASTER_SHA, "src", "docs", "lean"],
            stdout=subprocess.PIPE, check=True,
        ).stdout
        dest.write_bytes(gzip_bytes(raw_tar, 6))
    elif key in ("source-32", "binary-32", "heldout-docs", "heldout-elf-l9"):
        if not fetch_git_blob(repo, W5_DATA_BRANCH, fname, dest):
            sys.exit(f"w5_corpus: {fname} not found on origin/{W5_DATA_BRANCH}")
    elif key == "heldout-logs-l1":
        dest.write_bytes(gzip_bytes(gen_logs(32 * 1024 * 1024), 1))
    elif key == "heldout-stored":
        rng = random.Random(0x5354_4F52_4544_0001)
        raw = rng.randbytes(4 * 1024 * 1024)
        cobj = zlib.compressobj(level=0, wbits=31)
        dest.write_bytes(cobj.compress(raw) + cobj.flush())
    elif key == "heldout-small-1m":
        ensure(out, "heldout-docs", repo, wd_cache)
        with gzip.open(out / "heldout-docs.tar.gz", "rb") as f:
            head = f.read(1024 * 1024)
        dest.write_bytes(gzip_bytes(head, 6))
    elif key == "heldout-multimember":
        ensure(out, "heldout-docs", repo, wd_cache)
        ensure(out, "binary-32", repo, wd_cache)
        with gzip.open(out / "heldout-docs.tar.gz", "rb") as f:
            docs = f.read(4 * 262144)
        with gzip.open(out / "binary-32.tar.gz", "rb") as f:
            bins = f.read(4 * 262144)
        parts = [b"", b"[\n"]
        for i in range(4):
            off = i * 262144
            parts.append(docs[off : off + 262144])
            parts.append(bins[off : off + 262144])
        dest.write_bytes(b"".join(gzip_bytes(p, 6) for p in parts))
    elif key == "cg_source-8":
        ensure(out, "source-32", repo, wd_cache)
        with gzip.open(out / "source-32.tar.gz", "rb") as f:
            dest.write_bytes(gzip_bytes(f.read(8 * 1024 * 1024), 6))
    elif key == "cg_binary-8":
        ensure(out, "binary-32", repo, wd_cache)
        with gzip.open(out / "binary-32.tar.gz", "rb") as f:
            dest.write_bytes(gzip_bytes(f.read(8 * 1024 * 1024), 6))
    elif key == "cg_heldout-docs-8":
        ensure(out, "heldout-docs", repo, wd_cache)
        with gzip.open(out / "heldout-docs.tar.gz", "rb") as f:
            dest.write_bytes(gzip_bytes(f.read(8 * 1024 * 1024), 6))
    elif key == "cg_heldout-elf-l9-8":
        ensure(out, "heldout-elf-l9", repo, wd_cache)
        with gzip.open(out / "heldout-elf-l9.tar.gz", "rb") as f:
            dest.write_bytes(gzip_bytes(f.read(8 * 1024 * 1024), 9))
    elif key == "cg_heldout-logs-l1-8":
        ensure(out, "heldout-logs-l1", repo, wd_cache)
        with gzip.open(out / "heldout-logs-l1.tar.gz", "rb") as f:
            dest.write_bytes(gzip_bytes(f.read(8 * 1024 * 1024), 1))
    else:
        sys.exit(f"w5_corpus: unknown key {key}")

    err = check_file(dest, gz_b, gz_sha, raw_b, raw_sha)
    if err is not None:
        sys.exit(f"w5_corpus: verification failed for {key} ({dest}): {err}")
    return "fetched"


def write_manifest(out: Path) -> None:
    manifest = {"corpora": {}, "cg_slices": {}, "w3_optional_status": "available_on_origin_bench_data_9a76bfde"}
    for key, (fname, split, level, gz_b, gz_sha, raw_b, raw_sha, src) in CORPORA.items():
        bucket = "cg_slices" if key.startswith("cg_") else "corpora"
        manifest[bucket][key] = {
            "file": fname,
            "split": split,
            "level": level,
            "gz_bytes": gz_b,
            "gz_sha256": gz_sha,
            "raw_bytes": raw_b,
            "raw_sha256": raw_sha,
            "ratio": round(raw_b / max(1, gz_b), 4),
            "source": src,
        }
    (out / "MANIFEST.json").write_text(json.dumps(manifest, indent=2) + "\n")


def main() -> None:
    ap = argparse.ArgumentParser(description="Wave 5 deterministic corpus tool")
    ap.add_argument("cmd", choices=["fetch", "check", "manifest", "fetch-w3"])
    ap.add_argument("dir", type=Path)
    ap.add_argument("keys", nargs="*")
    ap.add_argument("--all", action="store_true")
    args = ap.parse_args()

    out = args.dir
    repo = find_repo_root()
    if args.cmd == "manifest":
        out.mkdir(parents=True, exist_ok=True)
        write_manifest(out)
        print(f"wrote {out / 'MANIFEST.json'}")
        return
    if args.cmd == "fetch-w3":
        out.mkdir(parents=True, exist_ok=True)
        missing = []
        for k, (fname, gz_b, gz_sha, raw_b, raw_sha) in W3_OPTIONAL.items():
            dest = out / fname
            if check_file(dest, gz_b, gz_sha, raw_b, raw_sha) is None:
                print(f"  OK {k} (cached)")
                continue
            if fetch_git_blob(repo, BENCH_DATA_BRANCH, fname, dest):
                err = check_file(dest, gz_b, gz_sha, raw_b, raw_sha)
                if err:
                    sys.exit(f"w5_corpus: W3 {k} digest error: {err}")
                print(f"  OK {k} (fetched)")
            else:
                missing.append(fname)
        if missing:
            sys.exit(f"w5_corpus: W3 optional archives absent on origin/{BENCH_DATA_BRANCH}: {', '.join(missing)}")
        return

    keys = list(CORPORA.keys()) if (args.all or not args.keys) else args.keys
    for k in keys:
        if k not in CORPORA:
            sys.exit(f"w5_corpus: unknown key {k}")

    if args.cmd == "fetch":
        out.mkdir(parents=True, exist_ok=True)
        wd_cache: dict = {}
        for k in keys:
            status = ensure(out, k, repo, wd_cache)
            print(f"  {status:7s} {k:22s} ({CORPORA[k][0]})")
        write_manifest(out)
        print(f"FETCH_SUMMARY count={len(keys)} status=PASS")
    elif args.cmd == "check":
        bad = 0
        for k in keys:
            fname, _split, _lvl, gz_b, gz_sha, raw_b, raw_sha, _src = CORPORA[k]
            err = check_file(out / fname, gz_b, gz_sha, raw_b, raw_sha)
            if err is None:
                print(f"  OK      {k:22s}")
            else:
                print(f"  FAIL    {k:22s}: {err}")
                bad += 1
        if bad:
            sys.exit(1)
        print(f"CHECK_SUMMARY count={len(keys)} status=PASS")


if __name__ == "__main__":
    main()
