#!/usr/bin/env python3
"""Reproducible source census and hygiene scanner for lean/Upigz and lean/Zip."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

THM_RE = re.compile(
    r"^\s*(?:@\[[^\]]*\]\s*)*(?:(private|protected)\s+)?(theorem|lemma)\s+([^\s:({]+)"
)
DEF_RE = re.compile(
    r"^\s*(?:@\[[^\]]*\]\s*)*(?:(private|protected)\s+)?(noncomputable\s+)?(def|abbrev|structure|inductive|class|instance)\b"
)
IMPORT_RE = re.compile(r"^\s*(?:public\s+)?import\s+([A-Za-z0-9_.]+)")
FORBIDDEN_RE = {
    "sorry": re.compile(r"\bsorry\b"),
    "admit": re.compile(r"\badmit\b"),
    "native_decide": re.compile(r"\bnative_decide\b"),
    "bv_decide": re.compile(r"\bbv_decide\b"),
    "axiom_decl": re.compile(r"^\s*(?:private\s+|protected\s+)?axiom\b"),
    "maxHeartbeats": re.compile(r"\bset_option\s+maxHeartbeats\b"),
    "unsafe_decl": re.compile(r"^\s*(?:private\s+|protected\s+)?(?:unsafe|partial)\b"),
    "opaque_decl": re.compile(r"^\s*(?:private\s+|protected\s+)?opaque\b"),
}


def strip_comments(text: str) -> list[str]:
    """Return non-blank, non-comment code lines (handling nested /- ... -/ blocks)."""
    out: list[str] = []
    block_depth = 0
    for raw in text.splitlines():
        i = 0
        n = len(raw)
        buf: list[str] = []
        in_str = False
        while i < n:
            if block_depth > 0:
                if raw[i : i + 2] == "/-":
                    block_depth += 1
                    i += 2
                elif raw[i : i + 2] == "-/":
                    block_depth -= 1
                    i += 2
                else:
                    i += 1
                continue
            if in_str:
                buf.append(raw[i])
                if raw[i] == "\\" and i + 1 < n:
                    buf.append(raw[i + 1])
                    i += 2
                    continue
                if raw[i] == '"':
                    in_str = False
                i += 1
                continue
            if raw[i] == '"':
                in_str = True
                buf.append(raw[i])
                i += 1
            elif raw[i : i + 2] == "--":
                break
            elif raw[i : i + 2] == "/-":
                block_depth += 1
                i += 2
            else:
                buf.append(raw[i])
                i += 1
        line = "".join(buf)
        if line.strip():
            out.append(line)
    return out


def scan_file(path: Path, rel_root: Path) -> dict:
    text = path.read_text(encoding="utf-8")
    all_lines = text.splitlines()
    code_lines = strip_comments(text)
    simple_code_lines = [
        l for l in all_lines if l.strip() and not l.strip().startswith("--")
    ]

    theorems_pub = 0
    theorems_priv = 0
    defs_like = 0
    imports: list[str] = []
    flags: dict[str, list[int]] = {k: [] for k in FORBIDDEN_RE}

    # Track line numbers against comment-stripped view for forbidden tokens
    # so prose mentions in docstrings are not false positives.
    block_depth = 0
    for lineno, raw in enumerate(all_lines, 1):
        i = 0
        n = len(raw)
        buf: list[str] = []
        in_str = False
        while i < n:
            if block_depth > 0:
                if raw[i : i + 2] == "/-":
                    block_depth += 1
                    i += 2
                elif raw[i : i + 2] == "-/":
                    block_depth -= 1
                    i += 2
                else:
                    i += 1
                continue
            if in_str:
                buf.append(raw[i])
                if raw[i] == "\\" and i + 1 < n:
                    buf.append(raw[i + 1])
                    i += 2
                    continue
                if raw[i] == '"':
                    in_str = False
                i += 1
                continue
            if raw[i] == '"':
                in_str = True
                buf.append(raw[i])
                i += 1
            elif raw[i : i + 2] == "--":
                break
            elif raw[i : i + 2] == "/-":
                block_depth += 1
                i += 2
            else:
                buf.append(raw[i])
                i += 1
        code = "".join(buf)
        if not code.strip():
            continue

        m_imp = IMPORT_RE.match(code)
        if m_imp:
            imports.append(m_imp.group(1))

        m_thm = THM_RE.match(code)
        if m_thm:
            vis = m_thm.group(1)
            if vis == "private":
                theorems_priv += 1
            else:
                theorems_pub += 1
        elif DEF_RE.match(code):
            defs_like += 1

        for key, pat in FORBIDDEN_RE.items():
            if pat.search(code):
                flags[key].append(lineno)

    return {
        "path": str(path.relative_to(rel_root)).replace("\\", "/"),
        "total_lines": len(all_lines),
        "code_lines": len(code_lines),
        "non_blank_non_linecomment": len(simple_code_lines),
        "theorems_public": theorems_pub,
        "theorems_private": theorems_priv,
        "theorems_total": theorems_pub + theorems_priv,
        "def_like": defs_like,
        "imports": imports,
        "mathlib_imports": [m for m in imports if m.startswith("Mathlib")],
        "flags": {k: v for k, v in flags.items() if v},
    }


def summarize(items: list[dict]) -> dict:
    mathlib_set = sorted({m for it in items for m in it["mathlib_imports"]})
    all_flags: dict[str, list[str]] = {}
    for it in items:
        for k, lines in it["flags"].items():
            all_flags.setdefault(k, []).extend(f"{it['path']}:{ln}" for ln in lines)
    return {
        "modules": len(items),
        "total_lines": sum(it["total_lines"] for it in items),
        "code_lines": sum(it["code_lines"] for it in items),
        "non_blank_non_linecomment": sum(it["non_blank_non_linecomment"] for it in items),
        "theorems_public": sum(it["theorems_public"] for it in items),
        "theorems_private": sum(it["theorems_private"] for it in items),
        "theorems_total": sum(it["theorems_total"] for it in items),
        "def_like": sum(it["def_like"] for it in items),
        "distinct_mathlib_imports": mathlib_set,
        "distinct_mathlib_import_count": len(mathlib_set),
        "flags": all_flags,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo-root", type=Path, default=Path("."))
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()

    root = args.repo_root.resolve()
    upigz_files = sorted((root / "lean" / "Upigz").glob("*.lean"))
    zip_files = sorted((root / "lean" / "Zip" / "Spec").glob("*.lean"))

    upigz = [scan_file(p, root) for p in upigz_files]
    vendored = [scan_file(p, root) for p in zip_files]

    report = {
        "upigz": {"summary": summarize(upigz), "files": upigz},
        "vendored_zip": {"summary": summarize(vendored), "files": vendored},
    }

    text = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text, encoding="utf-8")
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
