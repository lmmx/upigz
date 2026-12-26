#!/usr/bin/env python3
"""Deterministic corpus preparation and frozen calibration/validation split manifest.

Reuses pinned W3/W5 archives fetched via `w5_corpus.py`, derives two small
deterministic slices (`cal_wd-2` and `heldout-tiny-64k`), verifies every
compressed and decoded byte length and SHA-256, and writes `corpus_split.json`.
"""
from __future__ import annotations

import gzip
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPORA_DIR = Path("/home/antigravity/upigz-perf-corpora")
W5_CORPUS = Path("/home/antigravity/wt/ref-w5/research/w5_candidate/scripts/w5_corpus.py")
SPLIT_OUT = ROOT / "corpus_split.json"


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def digest_gz_file(p: Path) -> dict:
    gz_bytes = p.read_bytes()
    raw_bytes = gzip.decompress(gz_bytes)
    return {
        "filename": p.name,
        "gz_bytes": len(gz_bytes),
        "gz_sha256": sha256_bytes(gz_bytes),
        "raw_bytes": len(raw_bytes),
        "raw_sha256": sha256_bytes(raw_bytes),
    }


def make_prefix_lines(src_gz: Path, limit_bytes: int, dst_gz: Path) -> dict:
    raw = gzip.decompress(src_gz.read_bytes())
    cut = raw.rfind(b"\n", 0, limit_bytes)
    if cut <= 0:
        cut = limit_bytes
    else:
        cut += 1
    piece = raw[:cut]
    comp = gzip.compress(piece, compresslevel=6, mtime=0)
    dst_gz.write_bytes(comp)
    return {
        "filename": dst_gz.name,
        "gz_bytes": len(comp),
        "gz_sha256": sha256_bytes(comp),
        "raw_bytes": len(piece),
        "raw_sha256": sha256_bytes(piece),
    }


def make_prefix_exact(src_gz: Path, length: int, dst_gz: Path) -> dict:
    raw = gzip.decompress(src_gz.read_bytes())
    piece = raw[:length]
    comp = gzip.compress(piece, compresslevel=6, mtime=0)
    dst_gz.write_bytes(comp)
    return {
        "filename": dst_gz.name,
        "gz_bytes": len(comp),
        "gz_sha256": sha256_bytes(comp),
        "raw_bytes": len(piece),
        "raw_sha256": sha256_bytes(piece),
    }


def main() -> int:
    # Ensure base pinned corpora are present and verified
    if "--fetch" in sys.argv:
        subprocess.run([sys.executable, str(W5_CORPUS), "fetch", str(CORPORA_DIR), "--all"], check=True)
        subprocess.run([sys.executable, str(W5_CORPUS), "fetch-w3", str(CORPORA_DIR)], check=True)
    subprocess.run([sys.executable, str(W5_CORPUS), "check", str(CORPORA_DIR), "--all"], check=True)

    # Create deterministic derived slices
    cal_wd2 = make_prefix_lines(CORPORA_DIR / "wd-256.json.gz", 2 * 1024 * 1024, CORPORA_DIR / "cal_wd-2.json.gz")
    tiny_64k = make_prefix_exact(CORPORA_DIR / "heldout-docs.tar.gz", 64 * 1024, CORPORA_DIR / "heldout-tiny-64k.tar.gz")

    calibration = {
        "cg_wd-16": ("cg_wd-16.json.gz", "wikidata JSON L6 first 16 MiB whole lines"),
        "cg_source-8": ("cg_source-8.tar.gz", "source tar L6 first 8 MiB"),
        "cg_binary-8": ("cg_binary-8.tar.gz", "binary tar L6 first 8 MiB"),
        "source-small": ("source-small.tar.gz", "upigz git archive src/docs/lean L6"),
        "cal_wd-2": ("cal_wd-2.json.gz", "wikidata JSON L6 first 2 MiB whole lines (Lackey/distillate cross-check)"),
    }
    validation = {
        "w3_source": ("source.tar.gz", "pinned W3 qualification archive (origin/bench-data @ 9a76bfde)"),
        "w3_binary": ("binary.tar.gz", "pinned W3 qualification archive (origin/bench-data @ 9a76bfde)"),
        "wd-64": ("wd-64.json.gz", "pinned W3 qualification archive (wikidata 64 MiB)"),
        "wd-256": ("wd-256.json.gz", "pinned W3 qualification archive (wikidata 256 MiB)"),
        "heldout-wd-tail": ("heldout-wd-tail.json.gz", "disjoint wikidata tail 64 MiB (Wikimedia 2026-11-16)"),
        "cg_heldout-docs-8": ("cg_heldout-docs-8.tar.gz", "held-out docs tar L6 8 MiB"),
        "cg_heldout-elf-l9-8": ("cg_heldout-elf-l9-8.tar.gz", "held-out ELF binaries L9 8 MiB"),
        "cg_heldout-logs-l1-8": ("cg_heldout-logs-l1-8.tar.gz", "held-out deterministic JSONL logs L1 8 MiB"),
        "heldout-small-1m": ("heldout-small-1m.tar.gz", "small stream 1 MiB"),
        "heldout-tiny-64k": ("heldout-tiny-64k.tar.gz", "ultra-small single-block stream 64 KiB"),
        "heldout-multimember": ("heldout-multimember.gz", "10-member concat incl. empty & 2-byte member"),
        "heldout-stored": ("heldout-stored.gz", "level 0 stored blocks 4 MiB"),
    }

    entries = {}
    for split, mapping in [("calibration", calibration), ("validation", validation)]:
        for key, (fname, desc) in mapping.items():
            p = CORPORA_DIR / fname
            if not p.exists():
                raise FileNotFoundError(f"missing corpus {key}: {p}")
            d = digest_gz_file(p)
            d["split"] = split
            d["description"] = desc
            d["comp_ratio"] = round(d["raw_bytes"] / max(1, d["gz_bytes"]), 4)
            entries[key] = d

    manifest = {
        "schema": "upigz-corpus-split-v1",
        "frozen_note": "Parameters may ONLY be fitted on split == 'calibration'. split == 'validation' is strictly held out.",
        "corpora_dir": str(CORPORA_DIR),
        "derived_cal_wd2": cal_wd2,
        "derived_tiny_64k": tiny_64k,
        "corpora": entries,
    }
    SPLIT_OUT.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"Wrote {SPLIT_OUT} ({len(entries)} corpora: {len(calibration)} calibration, {len(validation)} validation)")
    for k, v in entries.items():
        print(f"  [{v['split']:11s}] {k:22s} gz={v['gz_bytes']:>10,} raw={v['raw_bytes']:>11,} ratio={v['comp_ratio']:5.2f}x sha={v['gz_sha256'][:12]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
