"""Reproduce static common-path comparisons on the D API builds. No PMU claims."""

import re
import argparse
from pathlib import Path
from screen import need
from direct_shape import cmd

# Offset from the entry instruction, inclusive. Take only these edges, else fall through.
# Replay: ordinary command, >=32 bytes away, 3..64 long, run <=32, enough remaining space.
# First pass: root length, root distance >=16, 3..64 long, no escapes or lane refill.
PATHS = {
    ("c3", "replay_runs"): (0x110, [0x1B8]),
    ("c4", "replay_runs"): (0x110, [0x20F]),
    ("c3", "batch"): (0x140, [0x1AC, 0x321, 0x3FD, 0x4C1, 0xD17]),
    ("c5", "batch"): (0x120, [0x18E, 0x2FA, 0x3D0, 0x4A6, 0xCB0]),
    ("c6r", "batch"): (0x140, [0x1AC, 0x321, 0x3FD, 0x4A3, 0xCE7]),
    ("c10", "batch"): (0x140, [0x1B6, 0x3C3, 0x4C6, 0x5BF, 0xE44]),
    ("c11", "batch::<false>"): (0xE0, [0x142, 0x2A5, 0x377, 0x448, 0xCDC]),
    ("c12", "batch"): (0x130, [0x237, 0x345, 0x466, 0x54F, 0xD0C]),
    ("c8", "batch"): (0xF0, [0x123, 0x182, 0x252, 0x354, 0x447, 0xC97]),
}


def count(binary, name, start, taken, detail):
    """Walk only the specified common route in the measured binary."""
    tag = "replay::" + name if name == "replay_runs" else "tokens::TokenDecoder>::" + name
    (row,) = [s for s in cmd("nm", "-CS", "--size-sort", binary).splitlines() if s.endswith(tag)]
    base, size = (int(t, 16) for t in row.split()[:2])
    listing = cmd(
        "objdump",
        "-Cd",
        "--no-show-raw-insn",
        "--start-address=" + hex(base),
        "--stop-address=" + hex(base + size),
        binary,
    )
    insns = {}
    for s in listing.splitlines():
        m = re.match(r"\s*([0-9a-f]+):\s+(.*)", s)
        if m:
            insns[int(m[1], 16) - base] = m[2].split(" <")[0]
    order = list(insns)
    pc = start
    seen = {}
    edges = []
    while pc not in seen:
        op = insns[pc]
        seen[pc] = op
        if detail:
            print(f"+{pc:x} {op}")
        if pc in taken:
            need(op[0] == "j", op)
            edges.append(pc)
            pc = int(op.split()[1], 16) - base
        else:
            need(not op.startswith(("call", "ret", "jmp")), op)
            pc = order[order.index(pc) + 1]
    need(pc == start and edges == taken, f"unexpected path ends at {pc:x}")
    used = list(seen.values())
    print(
        binary.name,
        name,
        "bytes",
        size,
        "instructions",
        len(used),
        "jumps",
        sum(op[0] == "j" for op in used),
        "stack",
        sum("(%rsp)" in op for op in used),
    )
    return [len(used), sum(op[0] == "j" for op in used), sum("(%rsp)" in op for op in used)]


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("--detail", action="store_true")
    p.add_argument("--arms", nargs="+", help="limit to these named builds")
    args = p.parse_args()
    for (arm, name), (start, taken) in PATHS.items():
        if args.arms and arm not in args.arms:
            continue
        count(args.work.resolve() / "bin" / ("api-" + arm + "-d"), name, start, taken, args.detail)
