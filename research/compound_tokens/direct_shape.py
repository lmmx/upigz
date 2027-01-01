"""Guard the one-worker repair in source. Compare normalized non-inlined direct instructions."""

import argparse
from pathlib import Path
import re
import subprocess
from hashlib import sha256

from screen import ROOT, digest, need

BASE = "8e0b991e24758fcd5c908270e6d4a004c84fb09d"


def cmd(*args):
    """Capture binutils or git output."""
    return subprocess.check_output(args, cwd=ROOT, text=True)


def source(work, arm):
    """Check the archive, pins and source points shared with the compound builder."""
    rev, tree = (work / "bin" / (arm + ".id")).read_text().split()
    need(cmd("git", "rev-parse", rev + ":src").strip() == tree, "wrong tree")
    if arm == "base":
        need(rev == BASE, "wrong baseline")
    root = work / "artifacts" / arm
    file = "src/decode/direct.rs"
    want = cmd("git", "show", f"{BASE}:{file}")
    actual = (root / file).read_text()
    need(actual == cmd("git", "show", f"{rev}:{file}"), "wrong exported direct.rs")
    if arm != "base" and actual != want:
        for s in ("const DEXTRA: ", "fn build_direct_lit("):
            want = want.replace("\n" + s, "\npub(super) " + s)
    need(want == actual, "direct repair has drifted")
    print(arm, rev, tree, digest(root / file))


def functions(binary):
    """Hash instructions per symbol, keeping internal branch offsets, ignoring locations."""
    result = {}
    for row in cmd("nm", "-CS", "--size-sort", binary).splitlines():
        if "upigz::decode::direct::" not in row:
            continue
        start, size, typ, name = row.split(maxsplit=3)
        if typ not in "Tt":
            continue
        end = int(start, 16) + int(size, 16)
        lines = cmd(
            "objdump",
            "-Cd",
            "--no-show-raw-insn",
            "--start-address=0x" + start,
            f"--stop-address={end}",
            binary,
        )
        instructions = []
        for line in lines.splitlines():
            match = re.match(r"\s*[0-9a-f]+:\s+(.+)", line)
            if match:
                insn = match[1].split("#")[0].strip()
                insn = re.sub(r"-?0x[0-9a-f]+\(%rip\)", "(%rip)", insn)
                insn = re.sub(r"\b[0-9a-f]+ <", "<", insn)
                instructions.append(insn)
        need(instructions and name not in result, name)
        result[name] = (
            int(size, 16),
            len(instructions),
            sha256("\n".join(instructions).encode()).hexdigest(),
        )
    need(
        all(
            any(k.endswith(s) for k in result)
            for s in ("body_fast", "body_warm", "build_direct_lit")
        ),
        "direct symbols missing",
    )
    return result


def compare(work, arm):
    """Check both layouts. Distinguish shape drift from logic drift."""
    for a in ("base", arm):
        source(work, a)
    for layout in "dj":
        for kind in ("api-", ""):
            binaries = [work / "bin" / (kind + a + "-" + layout) for a in ("base", arm)]
            base, new = map(functions, binaries)
            print(layout, kind or "cli", *map(digest, binaries))
            for name in sorted(base.keys() | new.keys()):
                equal = base.get(name) == new.get(name)
                print(name, "same" if equal else "changed", *(base.get(name) or ("missing",)))
                if not equal:
                    print("  candidate", new.get(name))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm")
    args = p.parse_args()
    compare(args.work.resolve(), args.arm)
