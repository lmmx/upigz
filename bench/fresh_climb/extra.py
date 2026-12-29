"""Local out-of-selection inputs. Never modify the physical plan or corpus directory."""

import gzip
import hashlib
import json
import struct
import subprocess
import sys
from pathlib import Path

import lab

SIZES = {"heldout-elf-l9": 256, "heldout-logs-l1": 1024, "heldout-stored": 256, "small": 1024}
EXTRA = [
    ("heldout-elf-l9", 20),
    ("heldout-logs-l1", 10),
    ("heldout-logs-l1", 20),
    ("heldout-stored", 20),
]
SMALL = [("small", 4), ("small", 20)]


def output_hash(raw):
    """Compute the child hash independently on gzip's output before any decoder is timed."""
    if len(raw) % 32:
        raise ValueError("the three extra W5 inputs are multiples of 32")
    mask = (1 << 64) - 1
    h = [1, 2, 3, 4]
    for row in struct.iter_unpack("<QQQQ", raw):
        for i, v in enumerate(row):
            z = ((h[i] ^ v) * 0x9E3779B97F4A7C15) & mask
            h[i] = ((z << 31) | (z >> 33)) & mask
    x = len(raw)
    for i, v in enumerate(h):
        x = ((x ^ ((v << (16 * i)) | (v >> (64 - 16 * i)))) * 0xFF51AFD7ED558CCD) & mask
    return f"{x:016x}"


def prepare(out):
    sys.path.insert(0, str(lab.ROOT / "research/w5_candidate/scripts"))
    import w5_corpus as w5

    out.mkdir()
    pins = {}
    for key in SIZES:
        if key == "small":
            ref = lab.PLAN["corpora"]["wd-64"]
            src = lab.GZ / ref["file"]
            if lab.sha(src) != ref["gz_sha256"]:
                raise ValueError(src)
            raw = subprocess.check_output(["gzip", "-dc", src])
            part = (len(raw) + 1026) // 1027
            dst = out / "small.gz"
            dst.write_bytes(
                b"".join(
                    gzip.compress(raw[i : i + part], 6, mtime=0) for i in range(0, len(raw), part)
                )
            )
            pins[key] = {
                **ref,
                "file": dst.name,
                "gz_sha256": lab.sha(dst),
                "gz_bytes": dst.stat().st_size,
            }
        else:
            name, _, _, gz_bytes, gz_sha, n, digest, _ = w5.CORPORA[key]
            dst = out / name
            if key == "heldout-elf-l9":
                dst.write_bytes(
                    subprocess.check_output(
                        ["git", "show", "origin/research/w5-bench-data:" + name], cwd=lab.ROOT
                    )
                )
            else:
                w5.ensure(out, key, lab.ROOT, {})
            if dst.stat().st_size != gz_bytes or lab.sha(dst) != gz_sha:
                raise ValueError(dst)
            raw = subprocess.check_output(["gzip", "-dc", dst])
            if len(raw) != n or hashlib.sha256(raw).hexdigest() != digest:
                raise ValueError(key)
            pins[key] = dict(
                file=name,
                gz_sha256=gz_sha,
                gz_bytes=gz_bytes,
                raw_bytes=n,
                raw_sha256=digest,
                hash=output_hash(raw),
            )
        print(key, pins[key]["hash"], flush=True)
    (out / "extra.json").write_text(json.dumps(pins, indent=1) + "\n")


def include(pins):
    lab.PLAN["corpora"].update(pins)
    for k, t in EXTRA + SMALL:
        size = SIZES[k]
        lab.PLAN["panels"].append(
            dict(
                corpus=k,
                threads=t,
                mode="oneshot",
                how="calloc_4k",
                cand=f"m3a_repaired:{t}:{size}",
                ctrl=f"w3_m3a_lin_composed:{t}:{size}",
            )
        )


if __name__ == "__main__":
    prepare(Path(sys.argv[1]).resolve())
