"""Describe the flagged command over both registered attempts without changing either decision."""

import io
import json
import math
import struct
import sys
import tarfile
from pathlib import Path

from recount import agree, blob, ci, h


def compare_programs(first, again):
    """Verify that the actual machine code is unchanged including addresses and layout."""

    def read_files(receipt):
        data = blob(receipt["ref"], receipt["archive"])
        assert h(data) == receipt["sha256"]
        with tarfile.open(mode="r:gz", fileobj=io.BytesIO(data)) as tf:
            prefix = Path(receipt["archive"]).name.removesuffix(".tar.gz") + "/"
            return {
                name: tf.extractfile(prefix + name).read()
                for name in [
                    *receipt["programs"],
                    "checks.jsonl",
                    "inputs.txt",
                    "build.txt",
                    "toolchain.txt",
                ]
            }

    def sections(image):
        # ELF64, little-endian x86-64. Require identical section tables in the other build.
        header = struct.unpack_from("<16sHHIQQQIHHHHHH", image)
        assert header[0][:6] == b"\x7fELF\x02\x01" and header[2] == 62
        start, stride, count, names = header[6], header[-3], header[-2], header[-1]
        assert stride == 64
        rows = [struct.unpack_from("<IIQQQQIIQQ", image, start + stride * i) for i in range(count)]
        p, n = rows[names][4:6]
        table = image[p : p + n]
        return {table[row[0] :].split(b"\0")[0].decode(): row for row in rows}

    a, b = read_files(first), read_files(again)
    result = {}
    for name, data in a.items():
        other = b[name]
        if name not in first["programs"]:
            assert data == other
            continue
        assert h(data) == first["programs"][name] and h(other) == again["programs"][name]
        table = sections(data)
        assert len(data) == len(other) and table == sections(other)
        changes = {}
        check = bytearray(other)
        for key in (".debug_str", ".debug_info", ".note.gnu.build-id"):
            if key in table:
                row = table[key]
                if key.startswith(".debug"):
                    assert row[2] & 2 == 0
                off, length = row[4:6]
                part = slice(off, off + length)
                delta = sum(a != b for a, b in zip(data[part], other[part], strict=True))
                if delta:
                    changes[key] = delta
                    check[part] = data[part]
        assert data == check, name
        start, size = table[".text"][4:6]
        code = data[start : start + size]
        assert code == other[start : start + size] and len(code) == size
        result[name] = dict(text_bytes=size, text_sha256=h(code), changed_bytes=changes)
    return result


def cli_samples(receipt):
    """Read the unfiltered 64 paired Wikidata 1T CLI calls after the planned warmup."""
    data = blob(receipt["ref"], receipt["archive"])
    assert h(data) == receipt["sha256"]
    with tarfile.open(mode="r:gz", fileobj=io.BytesIO(data)) as tf:
        name = Path(receipt["archive"]).name.removesuffix(".tar.gz") + "/samples.jsonl"
        rows = [json.loads(r) for r in tf.extractfile(name)]
    assert len(rows) == 4300
    out = []
    for arm in ("cand", "base"):
        times = [
            (r[2], r[5]) for r in rows if r[:2] == ["wd-256", "cli"] and r[3:5] == [arm, 1] and r[2]
        ]
        assert [r for r, _ in times] == list(range(1, 65))
        out.append([t for _, t in times])
    ratios = [a / b for a, b in zip(*out, strict=True)]
    (cell,) = [
        x for x in receipt["cells"] if (x["corpus"], x["contract"], x["t"]) == ("wd-256", "cli", 1)
    ]
    agree(ci(ratios), cell["wall"])
    return ratios


def combined(first, again):
    """Give descriptive pair and adjacent-batch intervals, retaining run boundaries."""
    assert first["ref"] != again["ref"] and first["archive"] < again["archive"]
    assert first["pinned"] == again["pinned"]
    assert first["machine"] == again["machine"]
    a, b = cli_samples(first), cli_samples(again)
    vals = [math.log(v) for v in a + b]
    mean = math.fsum(vals) / 128
    assert len(vals) == 128
    widths = []
    for n, critical in ((64, 1.9983405425), (32, 2.0395134464)):
        step = 128 // n
        obs = [math.fsum(vals[p : p + step]) / step for p in range(0, 128, step)]
        widths.append(critical * math.sqrt(math.fsum((v - mean) ** 2 for v in obs) / (n * (n - 1))))
    pooled = [math.exp(mean + x * max(widths)) for x in (0, -1, 1)]
    agree(math.sqrt(ci(a)[0] * ci(b)[0]), pooled[0])
    return dict(
        purpose="Descriptive 1T Wikidata command summary. Both official verdicts stand.",
        receipts=[x["ref"] for x in (first, again)],
        verdicts=[x["verdict"] for x in (first, again)],
        files=compare_programs(first, again),
        readings=[ci(a), ci(b)],
        pairs=64,
        batches=32,
        together=pooled,
    )


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable assertions to check the two receipts")
    records = [json.loads(Path(p).read_text()) for p in sys.argv[1:]]
    print(json.dumps(combined(*records), indent=2))
