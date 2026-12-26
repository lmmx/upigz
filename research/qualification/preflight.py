#!/usr/bin/env python3
"""Pre-flight verification script for i9-10900K qualification runs.

Checks:
  1. Host CPU/RAM/kernel/THP/HugeTLB snapshot (does not mutate system state).
  2. Pinned corpus file presence, byte length, and SHA-256 digest.
  3. External CLI baseline availability (rustc, cargo, rapidgzip, igzip, libdeflate-gunzip, perf).
  4. Optional Cargo `isal` feature gate status in root build.rs/Cargo.toml (i9-race/20261122T160855Z check).
  5. Strict `--alloc-modes` validation (refuses unknown modes and unprovisioned `map_hugetlb` unless
     `--allow-skip-hugetlb` is explicitly passed — never silently downgrades to 4K).
  6. Pre-timing immutable digest pinning (`--pin-generated-out`) and drift verification (`--verify-manifest`).

Read-only with respect to repo files and system settings (writes only explicit `--json-out` / `--pin-generated-out`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
from datetime import datetime, timezone
from pathlib import Path

VALID_ALLOC_MODES = {"calloc_4k", "madv_hugepage", "map_hugetlb"}

# Pinned digests recorded in bench/wikidata_corpus.py, bench/zbmath_corpus.py,
# and /home/antigravity/upigz-corpora/MANIFEST.json.
PINNED_CORPORA = {
    "wikidata-raw": {
        "filename": "wd-race.json",
        "gz_filename": "wd-race.json.gz",
        "bytes": 1342125409,
        "sha256": "9b4322c6ae2a3614edb66fb94a1a99dcaa4344ac2cf5723199fb650fba8abb8a",
        "raw_bytes": 1342125409,
        "raw_sha256": "9b4322c6ae2a3614edb66fb94a1a99dcaa4344ac2cf5723199fb650fba8abb8a",
        "generated": True,
        "class": "primary",
        "note": "First 1280 MiB (whole lines) of Wikidata 2026-11-16 dump; compress as single member with `gzip -6 -n`.",
    },
    "zbmath-gz": {
        "filename": "zbmath-kg-ttl-2026.tar.gz",
        "bytes": 1621106686,
        "sha256": "c88225a0e9f742d3725bfe84a0755decf3ef37eb3c6d7e9824ab18875b962079",
        "raw_bytes": 10765271040,
        "raw_sha256": "6f0781f6675cccd3edf74276ad2998a453df1d2e41fcc8d69308774fc08f07be",
        "generated": False,
        "class": "secondary-large",
        "note": "Single-member zbMATH Open KG tar.gz (10.77 GB raw, Zenodo 21497976).",
    },
    "wd-256-gz": {
        "filename": "wd-256.json.gz",
        "bytes": 40095641,
        "sha256": "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13",
        "raw_bytes": 268385295,
        "raw_sha256": "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
        "generated": False,
        "class": "screen",
        "note": "Research-host/screen slice of Wikidata (268.4 MB raw, single member).",
    },
    "wd-64-gz": {
        "filename": "wd-64.json.gz",
        "bytes": 10152896,
        "sha256": "6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b",
        "raw_bytes": 67098931,
        "raw_sha256": "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
        "generated": False,
        "class": "screen",
        "note": "Research-host/screen slice of Wikidata (67.1 MB raw, single member).",
    },
    "source-gz": {
        "filename": "source.tar.gz",
        "bytes": 387871,
        "sha256": "c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446",
        "raw_bytes": 1423360,
        "raw_sha256": "273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d",
        "generated": False,
        "class": "secondary",
        "note": "Small shared source.tar.gz (1.42 MB raw); distinct from session-1 64 MiB source corpus.",
    },
    "binary-gz": {
        "filename": "binary.tar.gz",
        "bytes": 4914340,
        "sha256": "5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96",
        "raw_bytes": 17428480,
        "raw_sha256": "bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6",
        "generated": False,
        "class": "secondary",
        "note": "Shared binary.tar.gz (17.43 MB raw).",
    },
}

SHORT_TO_PINNED_KEY = {
    "wd-race": "wikidata-raw",
    "wikidata": "wikidata-raw",
    "zbmath": "zbmath-gz",
    "wd-256": "wd-256-gz",
    "wd-64": "wd-64-gz",
    "source": "source-gz",
    "binary": "binary-gz",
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
    unconditional = (
        ("isal_shim.c" in btxt)
        and ("CARGO_FEATURE_ISAL" not in btxt)
        and ('#[cfg(feature = "isal")]' not in btxt)
    )
    has_feature = "isal =" in ctxt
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


def parse_hugetlb_free_bytes(mm: dict) -> tuple[int, int]:
    meminfo = mm.get("meminfo", {})
    try:
        hp_free = int(str(meminfo.get("HugePages_Free", "0")).split()[0])
    except (ValueError, IndexError):
        hp_free = 0
    try:
        hp_kb = int(str(meminfo.get("Hugepagesize", "2048 kB")).split()[0])
    except (ValueError, IndexError):
        hp_kb = 2048
    return hp_free, hp_kb * 1024


def parse_corpus_chunks(spec: str | None) -> list[tuple[str, int]]:
    if not spec:
        return []
    out: list[tuple[str, int]] = []
    for part in spec.split(","):
        p = part.strip()
        if not p:
            continue
        if ":" not in p:
            raise ValueError(f"Invalid --corpus-chunks entry '{p}'; expected key:chunk_kib")
        k, v = p.split(":", 1)
        key = k.strip()
        if key not in SHORT_TO_PINNED_KEY:
            raise ValueError(f"Unknown corpus key '{key}' in --corpus-chunks")
        kib = int(v.strip())
        if kib <= 0:
            raise ValueError(f"chunk_kib must be > 0 in '{p}'")
        out.append((key, kib))
    return out


def verify_manifest(manifest_path: Path, corpora_dir: Path) -> dict:
    if not manifest_path.exists():
        return {"status": "MISSING_MANIFEST", "detail": f"{manifest_path} does not exist"}
    data = json.loads(manifest_path.read_text())
    entries = data.get("corpora", [])
    if not entries:
        return {"status": "EMPTY_MANIFEST", "detail": "manifest contains no corpora"}
    failures = []
    checked = 0
    for ent in entries:
        key = ent["key"]
        gz_path = corpora_dir / ent["filename"]
        if not gz_path.exists():
            failures.append(f"{key}: missing {gz_path}")
            continue
        sz = gz_path.stat().st_size
        if sz != ent["gz_bytes"]:
            failures.append(f"{key}: gz_bytes drift expected={ent['gz_bytes']} actual={sz}")
            continue
        got_sha = sha256_file(gz_path)
        if got_sha != ent["gz_sha256"]:
            failures.append(
                f"{key}: gz_sha256 drift expected={ent['gz_sha256']} actual={got_sha}"
            )
            continue
        checked += 1
    if failures:
        return {"status": "DRIFT_DETECTED", "checked": checked, "failures": failures}
    return {"status": "OK", "checked": checked, "failures": []}


def pin_generated_manifest(
    out_path: Path,
    corpora_dir: Path,
    corpus_chunks: list[tuple[str, int]],
    skip_hash: bool,
) -> dict:
    entries = []
    errors = []
    for short_key, chunk_kib in corpus_chunks:
        pkey = SHORT_TO_PINNED_KEY[short_key]
        spec = PINNED_CORPORA[pkey]
        is_gen = bool(spec.get("generated", False))
        gz_name = spec.get("gz_filename", spec["filename"])
        gz_path = corpora_dir / gz_name
        raw_path = corpora_dir / spec["filename"] if is_gen else None

        if is_gen:
            if raw_path is None or not raw_path.exists():
                errors.append(f"{short_key}: missing pinned raw file {raw_path}")
                continue
            if raw_path.stat().st_size != spec["raw_bytes"]:
                errors.append(
                    f"{short_key}: raw_bytes mismatch expected={spec['raw_bytes']} actual={raw_path.stat().st_size}"
                )
                continue
            if not skip_hash:
                got_raw_sha = sha256_file(raw_path)
                if got_raw_sha != spec["raw_sha256"]:
                    errors.append(
                        f"{short_key}: raw_sha256 mismatch expected={spec['raw_sha256']} actual={got_raw_sha}"
                    )
                    continue
            if not gz_path.exists():
                errors.append(f"{short_key}: missing generated gzip file {gz_path}")
                continue
            gz_bytes = gz_path.stat().st_size
            gz_sha = sha256_file(gz_path) if not skip_hash else ""
        else:
            if not gz_path.exists():
                errors.append(f"{short_key}: missing compressed corpus {gz_path}")
                continue
            gz_bytes = gz_path.stat().st_size
            if gz_bytes != spec["bytes"]:
                errors.append(
                    f"{short_key}: gz_bytes mismatch expected={spec['bytes']} actual={gz_bytes}"
                )
                continue
            if not skip_hash:
                gz_sha = sha256_file(gz_path)
                if gz_sha != spec["sha256"]:
                    errors.append(
                        f"{short_key}: gz_sha256 mismatch expected={spec['sha256']} actual={gz_sha}"
                    )
                    continue
            else:
                gz_sha = spec["sha256"]

        entries.append({
            "key": short_key,
            "filename": gz_name,
            "gz_bytes": gz_bytes,
            "gz_sha256": gz_sha,
            "raw_bytes": spec["raw_bytes"],
            "raw_sha256": spec["raw_sha256"],
            "chunk_kib": chunk_kib,
            "generated": is_gen,
        })

    if errors:
        return {"status": "ERROR", "errors": errors, "manifest_path": str(out_path)}
    manifest = {
        "schema": "upigz-qual-corpus-manifest-v1",
        "pinned_at_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "corpora": entries,
    }
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(manifest, indent=2) + "\n")
    return {
        "status": "OK",
        "manifest_path": str(out_path),
        "corpora_count": len(entries),
        "errors": [],
    }


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--corpora-dir", type=Path, required=True, help="Directory holding corpus files")
    ap.add_argument("--repo-root", type=Path, default=Path("."), help="Repository root for build.rs check")
    ap.add_argument(
        "--require-keys",
        default="wd-256-gz,wd-64-gz,source-gz,binary-gz",
        help="Comma-separated corpus keys that must exist and match SHA-256",
    )
    ap.add_argument(
        "--corpus-chunks",
        default=None,
        help="Optional corpus:chunk_kib map (e.g. wd-256:1024,wd-64:1024,binary:256,source:64)",
    )
    ap.add_argument(
        "--alloc-modes",
        default=None,
        help="Optional comma-separated alloc modes to validate (calloc_4k,madv_hugepage,map_hugetlb)",
    )
    ap.add_argument(
        "--allow-skip-hugetlb",
        action="store_true",
        help="Explicitly record SKIPPED_UNPROVISIONED for map_hugetlb when HugePages_Free is insufficient",
    )
    ap.add_argument("--skip-tools", action="store_true", help="Do not fail on missing external tools")
    ap.add_argument("--no-require-perf", action="store_true", help="Do not fail when perf is missing")
    ap.add_argument("--skip-hash", action="store_true", help="Skip SHA-256 hashing (size check only)")
    ap.add_argument("--pin-generated-out", type=Path, default=None, help="Write immutable corpus_manifest.json before timing")
    ap.add_argument("--verify-manifest", type=Path, default=None, help="Verify corpus files match an immutable corpus_manifest.json")
    ap.add_argument("--json-out", type=Path, default=None, help="Optional JSON report path")
    args = ap.parse_args(argv)

    required = {k.strip() for k in args.require_keys.split(",") if k.strip()}
    mm = collect_mm_info()
    hp_free, hp_size = parse_hugetlb_free_bytes(mm)
    errors: list[str] = []

    tools = {
        "rustc": get_tool_version("rustc", ["--version"]),
        "cargo": get_tool_version("cargo", ["--version"]),
        "rapidgzip": get_tool_version("rapidgzip", ["--version"]),
        "igzip": get_tool_version("igzip", ["--version"]),
        "libdeflate-gunzip": get_tool_version("libdeflate-gunzip", ["-V"]),
        "perf": get_tool_version("perf", ["--version"]),
    }
    isal_gate = check_build_rs_isal_gate(args.repo_root)

    report: dict = {
        "host": {
            "platform": platform.platform(),
            "cpu_count": os.cpu_count(),
            "machine": platform.machine(),
            "mm": mm,
        },
        "tools": tools,
        "tools_policy": {
            "skip_tools": args.skip_tools,
            "no_require_perf": args.no_require_perf,
        },
        "build_rs_isal_gate": isal_gate,
        "alloc_modes": {},
        "corpora": {},
        "errors": errors,
        "ok": True,
    }

    # 1. Strict build.rs optional ISA-L gate.
    if isal_gate["status"] != "OK":
        report["ok"] = False
        errors.append(f"build_rs_isal_gate failed: {isal_gate['status']}")

    # 2. Strict tool availability gate.
    if not args.skip_tools:
        for tname, info in tools.items():
            if tname == "perf" and args.no_require_perf:
                continue
            if not info["found"]:
                report["ok"] = False
                errors.append(f"required tool missing: {tname}")

    # 3. Verify pinned corpora.
    max_required_raw = 0
    for key, spec in PINNED_CORPORA.items():
        path = args.corpora_dir / spec["filename"]
        entry = {"path": str(path), "required": key in required, "expected_bytes": spec["bytes"]}
        if not path.exists():
            entry["status"] = "MISSING"
            if key in required:
                report["ok"] = False
                errors.append(f"required corpus missing: {key} ({path})")
        else:
            sz = path.stat().st_size
            entry["actual_bytes"] = sz
            if sz != spec["bytes"]:
                entry["status"] = "SIZE_MISMATCH"
                if key in required:
                    report["ok"] = False
                    errors.append(f"required corpus size mismatch: {key} ({sz} != {spec['bytes']})")
            elif args.skip_hash:
                entry["status"] = "SIZE_OK_HASH_SKIPPED"
                if key in required:
                    max_required_raw = max(max_required_raw, spec.get("raw_bytes", sz))
            else:
                got = sha256_file(path)
                entry["actual_sha256"] = got
                if got == spec["sha256"]:
                    entry["status"] = "OK"
                    if key in required:
                        max_required_raw = max(max_required_raw, spec.get("raw_bytes", sz))
                else:
                    entry["status"] = "SHA256_MISMATCH"
                    if key in required:
                        report["ok"] = False
                        errors.append(f"required corpus SHA-256 mismatch: {key}")
        report["corpora"][key] = entry

    # 4. Validate --corpus-chunks if provided.
    corpus_chunks: list[tuple[str, int]] = []
    if args.corpus_chunks:
        try:
            corpus_chunks = parse_corpus_chunks(args.corpus_chunks)
            report["corpus_chunks"] = [{"key": k, "chunk_kib": c} for k, c in corpus_chunks]
            for k, _ in corpus_chunks:
                pkey = SHORT_TO_PINNED_KEY[k]
                max_required_raw = max(max_required_raw, PINNED_CORPORA[pkey]["raw_bytes"])
        except ValueError as exc:
            report["ok"] = False
            errors.append(str(exc))

    # 5. Strict --alloc-modes validation (never silently downgrade map_hugetlb -> 4K).
    if args.alloc_modes is not None:
        requested_modes = [m.strip() for m in args.alloc_modes.split(",") if m.strip()]
        if not requested_modes:
            report["ok"] = False
            errors.append("--alloc-modes cannot be empty")
        needed_hp = (max_raw + hp_size - 1) // hp_size if (max_raw := max_required_raw) > 0 else 1
        for m in requested_modes:
            if m not in VALID_ALLOC_MODES:
                report["alloc_modes"][m] = "INVALID_MODE"
                report["ok"] = False
                errors.append(f"invalid alloc_mode '{m}'; allowed: {sorted(VALID_ALLOC_MODES)}")
            elif m == "map_hugetlb":
                if hp_free < needed_hp:
                    if args.allow_skip_hugetlb:
                        report["alloc_modes"][m] = "SKIPPED_UNPROVISIONED"
                    else:
                        report["alloc_modes"][m] = "UNPROVISIONED_REFUSED"
                        report["ok"] = False
                        errors.append(
                            f"map_hugetlb requested without --allow-skip-hugetlb, "
                            f"but HugePages_Free={hp_free} < needed={needed_hp} "
                            f"(Hugepagesize={hp_size} B)"
                        )
                else:
                    report["alloc_modes"][m] = "OK"
            else:
                report["alloc_modes"][m] = "OK"

    # 6. Verify existing manifest drift if requested.
    if args.verify_manifest is not None:
        vm = verify_manifest(args.verify_manifest, args.corpora_dir)
        report["verify_manifest"] = vm
        if vm["status"] != "OK":
            report["ok"] = False
            errors.append(f"manifest verification failed: {vm['status']}")

    # 7. Pin immutable generated manifest BEFORE timing if requested.
    if args.pin_generated_out is not None:
        if not corpus_chunks:
            # Default from --require-keys if --corpus-chunks wasn't passed.
            default_map = {"wd-256-gz": ("wd-256", 1024), "wd-64-gz": ("wd-64", 1024),
                           "binary-gz": ("binary", 256), "source-gz": ("source", 64),
                           "wikidata-raw": ("wd-race", 1024), "zbmath-gz": ("zbmath", 1024)}
            corpus_chunks = [default_map[k] for k in sorted(required) if k in default_map]
        pm = pin_generated_manifest(
            args.pin_generated_out, args.corpora_dir, corpus_chunks, args.skip_hash
        )
        report["pinned_manifest"] = pm
        if pm["status"] != "OK":
            report["ok"] = False
            errors.extend(pm["errors"])

    text = json.dumps(report, indent=2)
    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(text + "\n")
    print(text)
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
