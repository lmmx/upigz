"""Read the same replay source as compiled into the measured public callers. No timings."""

from hashlib import sha256
from pathlib import Path
import re
import sys

from direct_shape import cmd
from screen import digest, need

ARMS = ("r1", "c8", "c3", "c7")
SYMBOL = "upigz::decode::replay::replay_runs"


def inspect(binary):
    """Match an exact ELF symbol and keep branch offsets and identify static call sites and memmove references."""
    (row,) = [s for s in cmd("nm", "-CS", binary).splitlines() if s.endswith(" " + SYMBOL)]
    raw_address, size, _, name = row.split()
    need(name == SYMBOL, name)
    code = cmd("objdump", "-Cd", "--no-show-raw-insn", "--disassemble=" + name, binary)
    start = int(raw_address, 16)
    insns = []
    calls = []
    moves = []
    for line in code.splitlines():
        found = re.match(r"\s*([0-9a-f]+):\s+(.+)", line)
        if not found:
            continue
        address = int(found[1], 16)
        offset = address - start
        need(0 <= offset < int(size, 16), line)
        op = found[2].split("#", 1)[0].strip()
        op = re.sub(r"-?0x[0-9a-f]+\(%rip\)", "(%rip)", op)
        op = re.sub(r"\b[0-9a-f]+ <", "<", op)
        insns.append(op)
        if op.startswith("call "):
            calls.append(f"{offset:x}")
        if "<memmove@" in line:
            moves.append(f"{offset:x}")
    return [
        digest(binary),
        hex(start),
        str(int(size, 16)),
        str(len(insns)),
        sha256("\n".join(insns).encode()).hexdigest(),
        ",".join(calls),
        ",".join(moves) or "-",
    ]


def read(work):
    """Print a comparison of the 12 timed executables."""
    print(
        "binary executable_sha256 start bytes instructions normalized_sha256 call_offsets_hex memmove_references_hex"
    )
    for layout in "djg":
        for a in ARMS:
            binary = work / "bin" / f"api-{a}-{layout}"
            print(binary.name, *inspect(binary))


def check(ids, binaries, path):
    """Check the shared source, specialization per layout and unexpected G result using the archive."""
    sources = {cmd("git", "rev-parse", ids[a][0] + ":src/decode/replay.rs").strip() for a in ARMS}
    need(len(sources) == 1, "different replay source")
    need(
        cmd("git", "diff", "--name-only", ids["c3"][0], ids["c7"][0], "--", "src").splitlines()
        == ["src/decode/fresh.rs"],
        "C7 diff",
    )
    records = path.read_text().splitlines()[1:]
    wanted = [f"api-{a}-{layout}" for layout in "djg" for a in ARMS]
    groups = {}
    for binary, row in zip(wanted, records, strict=True):
        label, sha, start, size, instructions, code, calls, moves = row.split()
        need(label == binary and sha == binaries[label] and int(start, 16) > 0, label)
        need(len(bytes.fromhex(code)) == 32, label)
        layout = binary[-1]
        external = layout == "g" and binary != "api-c7-g"
        key = layout if not external else "g-memmove"
        expected = {"d": (983, 215), "j": (1020, 220), "g": (1203, 245), "g-memmove": (1536, 339)}
        need((int(size), int(instructions)) == expected[key], label)
        need(groups.setdefault(key, code) == code, "changed listings " + label)
        need((moves != "-") == external and len(calls.split(",")) == (11 if external else 1), label)
        for offset in (calls + ("," + moves if external else "")).split(","):
            need(0 < int(offset, 16) < int(size), "offset " + label)
    need(len(set(groups.values())) == 4, "distinct replay listings")
    print("One replay source, 12 timed callers and four distinct normalized listings")


if __name__ == "__main__":
    read(Path(sys.argv[1]).resolve())
