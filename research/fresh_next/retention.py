"""Command and literal retention opportunities on exactly verified cuts."""

import gzip
import json
import subprocess
import sys
import tempfile
from pathlib import Path

from screen import plan, root, sha

FORMATS = [(15, 5), (15, 6), (15, 7), (14, 6), (13, 6)]
JOBS = {
    "wd-64": [192, 160],
    "wd-256": [192, 160],
    "binary": [256],
    "heldout-docs": [256],
    "source": [64],
}


def collect(d):
    """Collect command frequencies on verified block boundaries."""
    d.mkdir()
    binary = Path("target/release/census")
    pin = sha(binary.read_bytes())
    with tempfile.TemporaryDirectory() as tmp:
        for k, cuts in JOBS.items():
            c = plan["corpora"][k]
            f = root / c["file"]
            assert sha(f.read_bytes()) == c["gz_sha256"]
            ref = Path(tmp) / "plain"
            raw = gzip.decompress(f.read_bytes())
            assert sha(raw) == c["raw_sha256"]
            ref.write_bytes(raw)
            del raw
            for cb in cuts:
                with (d / f"{k}-{cb}.jsonl").open("xb") as out:
                    subprocess.run([binary, f, str(cb), ref], stdout=out, check=True, timeout=120)
                assert pin == sha(binary.read_bytes())
    (d / "meta.json").write_text(
        json.dumps(dict(binary=pin, formats=FORMATS, cuts=JOBS), indent=2) + "\n"
    )


def report(d):
    """Report literal and distance distributions and projected packing savings."""
    print(
        "corpus KiB chunks commands literal_bytes one_lit% same_dist% fit%_per_format saving%_per_format zero_lit% omit_high_byte_max%"
    )
    for k, cuts in JOBS.items():
        for cb in cuts:
            rows = [json.loads(line) for line in (d / f"{k}-{cb}.jsonl").read_text().splitlines()]
            assert all(
                r["index"] == i and (i == 0 or rows[i - 1]["to_bit"] == r["from_bit"])
                for i, r in enumerate(rows)
            )
            assert sum(r["bytes"] for r in rows) == plan["corpora"][k]["raw_bytes"]
            commands = sum(r["commands"] for r in rows)
            literals = sum(r["literal_bytes"] for r in rows)
            total = 4 * commands + literals + 8 * len(rows)
            fit = [sum(r["fits"][i] for r in rows) for i in range(len(FORMATS))]
            zero = sum(r["lit_runs"][0] for r in rows)
            single = sum(r["lit_runs"][1] for r in rows)
            same = sum(r["same_distance"] for r in rows)
            # Three bytes per common command, three plus four per escape.
            saving = [100 * (4 * n - 3 * commands) / total for n in fit]
            print(
                k,
                cb,
                len(rows),
                commands,
                literals,
                *[round(100 * n / commands, 2) for n in [single, same, *fit]],
                *[round(v, 2) for v in saving],
                round(100 * zero / commands, 2),
                round(100 * zero / total, 2),
            )


if __name__ == "__main__":
    dest = Path(sys.argv[1])
    if not dest.exists():
        collect(dest)
    report(dest)
