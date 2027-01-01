"""Account for all changed file-backed PT_LOAD bytes of the v3 CLI on this host."""

import struct
import subprocess
from pathlib import Path


def table(flag, path):
    return subprocess.check_output(["readelf", flag, path], text=True).splitlines()


def loads(path):
    return [s.split() for s in table("-lW", path) if s.strip().startswith("LOAD ")]


base = Path("v").read_bytes()
fix = Path("fix-v").read_bytes()
assert loads("v") == loads("fix-v")
diff = set()
for seg in loads("v"):
    offset, size = int(seg[1], 16), int(seg[4], 16)
    changes = {i for i in range(offset, offset + size) if base[i] != fix[i]}
    print(" ".join(seg), len(changes), "changed bytes")
    diff.update(changes)

# e_shoff is a file offset to the section table. Skip the build ID payload.
assert base[:6] == b"\x7fELF\x02\x01"
diff.difference_update(range(40, 48))
for line in table("-SW", "v"):
    if ".note.gnu.build-id " in line:
        section = line.split("]", 1)[1].split()
        start, size = int(section[3], 16), int(section[4], 16)
        diff.difference_update(range(start + 16, start + size))

name = b"src/decode/replay.rs"
for path, data in [("v", base), ("fix-v", fix)]:
    pointers = {
        int(r[0], 16): int(r[-1], 16)
        for r in map(str.split, table("-rW", path))
        if "R_X86_64_RELATIVE" in r
    }
    for i in sorted(diff):
        seg, = [s for s in loads(path) if int(s[1], 16) <= i < int(s[1], 16) + int(s[4], 16)]
        addr = i - int(seg[1], 16) + int(seg[2], 16)
        ptr = pointers[addr - 16]
        length, line, column = struct.unpack_from("<QII", data, i - 8)
        assert data[ptr : ptr + length] == name
        old = struct.unpack_from("<I", base, i)[0]
        assert line == old + (9 if path == "fix-v" else 0)
        if path == "fix-v":
            print(hex(i), name.decode(), old, "->", line, "column", column)
print("All remaining differences verified as source line changes.")
