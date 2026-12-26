#!/usr/bin/env python3
"""Pre-flight verification script for i9-10900K qualification runs.

Checks:
  1. Host CPU/RAM/kernel/THP/HugeTLB snapshot (does not mutate system state).
  2. Pinned corpus file presence, byte length, and SHA-256 digest.
  3. External CLI baseline availability (rapidgzip, igzip, libdeflate-gunzip, perf).
  4. Optional Cargo `isal` feature gate status in root build.rs/Cargo.toml (i9-race/20261122T160855Z check).

Read-only: never dispatches jobs, never modifies system settings, never edits repo files.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

# Pinned digests recorded in bench/wikidata_corpus.py, bench/zbmath_corpus.py,
# and /home/antigravity/upigz-corpora/MANIFEST.json.
PINNED_CORPORA = {
    "wikidata-raw": {
        "filename": "wd-race.json",
        "bytes": 1342125409,
        "sha256": "9b4322c6ae2a3614edb66fb94a1a99dcaa4344ac2cf5723199fb650fba8abb8a",
        "class": "primary",
        "note": "First 1280 MiB (whole lines) of Wikidata 2026-11-16 dump; compress as single member with `gzip -6 -n`.",
    },
    "zbmath-gz": {
        "filename": "zbmath-kg-ttl-2026.tar.gz",
        "bytes": 1621106686,
        "sha256": "c88225a0e9f742d3725bfe84a0755decf3ef37eb3c6d7e9824ab18875b962079",
        "raw_bytes": 10765271040,
        "raw_sha256": "6f0781f6675cccd3edf74276ad2998a453df1d2e41fcc8d69308774fc08f07be",
        "class": "secondary-large",
        "note": "Single-member zbMATH Open KG tar.gz (10.77 GB raw, Zenodo 21497976).",
    },
    "wd-256-gz": {
        "filename": "wd-256.json.gz",
        "bytes": 40095641,
        "sha256": "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13",
        "raw_bytes": 268385295,
        "raw_sha256": "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
        "class": "screen",
        "note": "Research-host/screen slice of Wikidata (268.4 MB raw, single member).",
    },
    "wd-64-gz": {
        "filename": "wd-64.json.gz",
        "bytes": 10152896,
        "sha256": "6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b",
        "raw_bytes": 67098931,
        "raw_sha256": "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
        "class": "screen",
        "note": "Research-host/screen slice of Wikidata (67.1 MB raw, single member).",
    },
    "source-gz": {
        "filename": "source.tar.gz",
        "bytes": 387871,
        "sha256": "c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446",
        "raw_bytes": 1423360,
        "raw_sha256": "273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d",
        "class": "secondary",
        "note": "Small shared source.tar.gz (1.42 MB raw); distinct from session-1 64 MiB source corpus.",
    },
    "binary-gz": {
        "filename": "binary.tar.gz",
        "bytes": 4914340,
        "sha256": "5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96",
        "raw_bytes": 17428480,
        "raw_sha256": "bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6",
        "class": "secondary",
        "note": "Shared binary.tar.gz (17.43 MB raw).",
    },
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 22), b""):
            h.update(chunk)
    return h.hexdigest()


def read_text_or_none(path: str) -> str | None:
    try:
        return Path(path).read_text().strip()
    except OSError:
        return None


def check_build_rs_isal_gate(repo_root: Path) -> dict:
    build_rs = repo_root / "build.rs"
    cargo_toml = repo_root / "Cargo.toml"
    if not build_rs.exists() or not cargo_toml.exists():
        return {"status": "missing", "detail": "build.rs or Cargo.toml not found"}
    btxt = build_rs.read_text()
    ctxt = cargo_toml.read_text()
    unconditional = ('isal_shim.c' in btxt) and ('CARGO_FEATURE_ISAL' not in btxt) and ('#[cfg(feature = "isal")]' not in btxt)
    has_feature = 'isal =' in ctxt
    if unconditional or not has_feature:
        return {
            "status": "FAIL_UNCONDITIONAL_ISAL",
            "detail": (
                "Root build.rs still unconditionally compiles csrc/isal_shim.c and links -lisal "
                "(cause of INVALID i9-race/20261122T160855Z). Gate behind optional `isal` feature "
                "(off by default) before dispatching master-control build on a host without libisal-dev."
            ),
        }
    return {"status": "OK", "detail": "optional `isal` feature present and gated in build.rs"}


def get_tool_version(name: str, args: list[str]) -> dict:
    exe = shutil.which(name)
    if not exe:
        return {"found": False, "path": None, "version": None}
    try:
        proc = subprocess.run([exe, *args], capture_output=True, text=True, timeout=5)
        out = (proc.stdout or proc.stderr).strip().splitlines()
        ver = out[0] if out else ""
        return {"found": True, "path": exe, "version": ver}
    except Exception as exc:  # pragma: no cover
        return {"found": True, "path": exe, "version": f"error: {exc}"}


def collect_mm_info() -> dict:
    meminfo = {}
    raw = read_text_or_none("/proc/meminfo") or ""
    for line in raw.splitlines():
        if ":" in line:
            k, v = line.split(":", 1)
            if k in {"MemTotal", "MemAvailable", "HugePages_Total", "HugePages_Free", "Hugepagesize"}:
                meminfo[k] = v.strip()
    return {
        "thp_enabled": read_text_or_none("/sys/kernel/mm/transparent_hugepage/enabled"),
        "thp_defrag": read_text_or_none("/sys/kernel/mm/transparent_hugepage/defrag"),
        "meminfo": meminfo,
        "perf_event_paranoid": read_text_or_none("/proc/sys/kernel/perf_event_paranoid"),
    }


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--corpora-dir", type=Path, required=True, help="Directory holding corpus files")
    ap.add_argument("--repo-root", type=Path, default=Path("."), help="Repository root for build.rs check")
    ap.add_argument("--require-keys", default="wd-256-gz,wd-64-gz,source-gz,binary-gz",
                    help="Comma-separated corpus keys that must exist and match SHA-256")
    ap.add_argument("--skip-hash", action="store_true", help="Skip SHA-256 hashing (size check only)")
    ap.add_argument("--json-out", type=Path, default=None, help="Optional JSON report path")
    args = ap.parse_args(argv)

    required = {k.strip() for k in args.require_keys.split(",") if k.strip()}
    report = {
        "host": {
            "platform": platform.platform(),
            "cpu_count": os.cpu_count(),
            "machine": platform.machine(),
            "mm": collect_mm_info(),
        },
        "tools": {
            "rustc": get_tool_version("rustc", ["--version"]),
            "cargo": get_tool_version("cargo", ["--version"]),
            "rapidgzip": get_tool_version("rapidgzip", ["--version"]),
            "igzip": get_tool_version("igzip", ["--version"]),
            "libdeflate-gunzip": get_tool_version("libdeflate-gunzip", ["-V"]),
            "perf": get_tool_version("perf", ["--version"]),
        },
        "build_rs_isal_gate": check_build_rs_isal_gate(args.repo_root),
        "corpora": {},
        "ok": True,
    }

    for key, spec in PINNED_CORPORA.items():
        path = args.corpora_dir / spec["filename"]
        entry = {"path": str(path), "required": key in required, "expected_bytes": spec["bytes"]}
        if not path.exists():
            entry["status"] = "MISSING"
            if key in required:
                report["ok"] = False
        else:
            sz = path.stat().st_size
            entry["actual_bytes"] = sz
            if sz != spec["bytes"]:
                entry["status"] = "SIZE_MISMATCH"
                if key in required:
                    report["ok"] = False
            elif args.skip_hash:
                entry["status"] = "SIZE_OK_HASH_SKIPPED"
            else:
                got = sha256_file(path)
                entry["actual_sha256"] = got
                if got == spec["sha256"]:
                    entry["status"] = "OK"
                else:
                    entry["status"] = "SHA256_MISMATCH"
                    if key in required:
                        report["ok"] = False
        report["corpora"][key] = entry

    text = json.dumps(report, indent=2)
    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(text + "\n")
    print(text)
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
