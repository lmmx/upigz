"""Check the executable images of rebuilt research programs against the timed files."""

import hashlib
import json
from pathlib import Path
import struct
import sys


def hashes(data):
    """Collect the exact program hashes saved at full byte comparison time."""
    result = {}
    for tag in ("ablation", "confirm", "disabled", "breadth", "history", "cause", "split"):
        for row in map(json.loads, (data / (tag + ".jsonl")).read_text().splitlines()):
            if len(row) != 4 or row[1] not in (-1, "check"):
                continue
            k, _, arm, (sha, _) = row
            if tag == "split":
                arm, driver = ("hint" if arm == "hint" else "base"), "split"
            elif tag == "cause":
                arm, driver = "hint", k[2]
            else:
                driver = "cli" if k[2] == "cli" else ("history" if tag == "history" else "api")
            name = f"{arm}-{k[-1]}-{driver}"
            assert result.setdefault(name, sha) == sha
    assert len(result) == 18
    return result


def image(path):
    """Hash every ELF load range, including mapping parameters and permissions."""
    b = bytearray(path.read_bytes())
    digest = hashlib.sha256(b).hexdigest()
    assert b[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<H", b, 18)[0] == 62
    offset = struct.unpack_from("<Q", b, 32)[0]
    width, num = struct.unpack_from("<HH", b, 54)
    assert width == 56
    ranges = []
    build_ids = []
    for i in range(num):
        kind, flags, start, addr, _, length, memory, alignment = struct.unpack_from(
            "<IIQQQQQQ", b, offset + i * width
        )
        if kind == 1:
            assert 0 < length <= memory and start + length <= len(b)
            ranges.append((start, addr, length, memory, alignment, flags))
        if kind == 4:
            j = start
            while j < start + length:
                namesz, descsz, key = struct.unpack_from("<III", b, j)
                j += 12
                name = b[j : j + namesz]
                j += (namesz + 3) & ~3
                if key == 3 and name == b"GNU\0":
                    assert descsz == 20
                    build_ids.append(j)
                j += (descsz + 3) & ~3
            assert j == start + length
    assert len(build_ids) == 1 and ranges[0][0] == 0 and build_ids[0] + 20 < ranges[0][2]
    # Only the offline section-table offset and GNU build ID can differ inside PT_LOAD.
    b[40:48] = bytes(8)
    b[build_ids[0] : build_ids[0] + 20] = bytes(20)
    segments = [[*v, hashlib.sha256(b[v[0] : v[0] + v[2]]).hexdigest()] for v in ranges]
    return {"file": digest, "segments": segments}


def verify(archive, actual):
    """Report all differences in normalized load segments."""
    assert set(archive) == set(actual)
    changed = []
    for name in sorted(archive):
        a, b = archive[name], actual[name]
        if a["segments"] != b["segments"]:
            changed.append(name)
    print(
        len(archive) - len(changed),
        "of",
        len(archive),
        "programs have identical normalized LOAD segments",
    )
    if changed:
        print("differing programs", *changed)
    return changed


def main():
    """Create a rebuild manifest or compare it to the timed manifest."""
    data = Path(__file__).parent / "data"
    original = hashes(data)
    if sys.argv[1] == "archive":
        lab = Path(sys.argv[2])
        result = {name: image(lab / name) for name in sorted(original)}
        print(json.dumps(result, indent=2))
        return
    timed = json.loads((data / "images.json").read_text())
    assert {n: i["file"] for n, i in timed.items()} == original
    if sys.argv[1] == "recheck":
        current = json.loads((data / "rebuild.json").read_text())
    else:
        current = {n: image(Path(sys.argv[1]) / n) for n in original}
    assert not verify(timed, current)


if __name__ == "__main__":
    main()
