"""Verify executable sections of the source offered for review against the timed source."""

import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys

from binaries import binaries, digest

sections = (".text", ".rodata", ".data.rel.ro")


def loaded(path):
    """Hash all PT_LOAD bytes except the file-only section table pointer and build ID."""
    blob = bytearray(path.read_bytes())
    assert blob[:6] == b"\x7fELF\x02\x01"
    assert struct.unpack_from("<H", blob, 18)[0] == 62  # x86-64
    (phoff,) = struct.unpack_from("<Q", blob, 32)
    entsize, count = struct.unpack_from("<HH", blob, 54)
    assert entsize == 56
    # The section header table follows variable length debugging data.
    blob[40:48] = bytes(8)
    note = bytes.fromhex("04000000 14000000 03000000 474e5500")
    assert blob.count(note) == 1
    offset = blob.index(note) + len(note)
    blob[offset : offset + 20] = bytes(20)
    chunks = []
    for i in range(count):
        kind, flags, at, addr, _, length, mem, align = struct.unpack_from(
            "<IIQQQQQQ", blob, phoff + i * entsize
        )
        if kind == 1:
            assert 0 < length <= mem and at + length <= len(blob)
            chunks.append(
                dict(
                    flags=flags,
                    address=hex(addr),
                    file_offset=at,
                    bytes=length,
                    memory=mem,
                    alignment=align,
                    sha256=hashlib.sha256(blob[at : at + length]).hexdigest(),
                )
            )
    assert len(chunks) == 4 and chunks[0]["file_offset"] == 0 and offset + 20 < chunks[0]["bytes"]
    return chunks


def inspect(path):
    """Read addresses and bytes directly from each executable using ELF offsets."""
    result = {}
    header = subprocess.check_output(["readelf", "-W", "-S", path], text=True)
    blob = path.read_bytes()
    for line in header.splitlines():
        parts = line.partition("]")[2].split()
        if not parts or parts[0] not in sections:
            continue
        name, kind, addr, off, length = parts[:5]
        address, start, size = [int(x, 16) for x in (addr, off, length)]
        assert kind == "PROGBITS" and size > 0 and start + size <= len(blob)
        result[name] = dict(
            address=hex(address),
            bytes=size,
            sha256=hashlib.sha256(blob[start : start + size]).hexdigest(),
        )
    assert set(result) == set(sections)
    return result


def compare(root, guard):
    """Hold the location of the API driver's source constant between builds."""
    records = {}
    for name in binaries():
        if name.startswith("bin/combo-"):
            path = root / name
            target = root / name.replace("combo-", "review-")
        elif "cand" in name:
            path = root / guard / Path(name).name
            target = root / "guard-review" / Path(name).name
        else:
            continue
        before, after = inspect(path), inspect(target)
        assert before == after, (name, before, after)
        mapped = loaded(path)
        assert mapped == loaded(target), name
        records[name] = dict(
            original=digest(path), review=digest(target), equal=before, loads=mapped
        )
    assert len(records) == 5
    return records


if __name__ == "__main__":
    assert __debug__
    reference = Path(__file__).resolve().parent / "data/identity.json"
    generation = sys.argv[2:] == ["original"]
    records = compare(
        Path(sys.argv[1]), "guard" if len(sys.argv) == 2 or generation else sys.argv[2]
    )
    pins = binaries()
    if generation:
        assert all(pins[k] == r["original"] for k, r in records.items())
        print(json.dumps(records, indent=2))
    else:
        previous = json.loads(reference.read_text())
        assert set(records) == set(previous)
        for key, row in previous.items():
            assert pins[key] == row["original"]
            assert records[key]["equal"] == row["equal"], key
            assert records[key]["loads"] == row["loads"], key
        print("All five layouts matched including the normalized load segments.")
