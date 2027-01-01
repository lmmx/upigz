"""Make the allocation difference observable through public calls using deterministic refusal."""

import argparse
import gzip
import hashlib
import os
import random
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zlib
from admission import make_block
from exposure import change
from screen import need

# Observe only. With the second setting, simulate failure of this additional fallible growth.
MARKER = r"""
    if lits.len()==65214 && lits.starts_with(&[1,1]) && cmds.is_empty() {
        eprintln!("reserve {} {} {} {}",lits.len(),lits.capacity(),cmds.len(),cmds.capacity());
        if std::env::var_os("UPIGZ_TEST_DECLINE").is_some() {return Err(OOM);}
    }
"""


def fixture(mixed=False):
    """Two stored bytes and a 5-bit dynamic block followed by repeated or ordinary data."""
    n = 65212
    block = int.from_bytes(make_block(n, True), "little")
    bits = 306 + 5 * n + 5
    # Only the last dynamic block is final. Prepend a non-final stored block with bytes 1,1.
    body = sum((block - int(i != 4)) << (bits * i) for i in range(5))
    packed = bytes([0, 2, 0, 253, 255, 1, 1]) + body.to_bytes((bits * 5 + 7) // 8, "little")
    raw = bytes([1, 1]) + bytes(5 * n)
    if mixed:
        # End the first dynamic block, then an empty stored block
        # so the ordinary zlib suffix starts on a byte boundary.
        aligned = (block - 1).to_bytes((bits + 3 + 7) // 8, "little") + bytes([0, 0, 255, 255])
        tail = bytes(x & 15 for x in random.Random(41608).randbytes(4 * n))
        stream = zlib.compressobj(6, zlib.DEFLATED, -15)
        suffix = stream.compress(tail) + stream.flush()
        need((suffix[0] >> 1) & 3 == 2, "dynamic suffix")
        packed = bytes([0, 2, 0, 253, 255, 1, 1]) + aligned + suffix
        raw = bytes([1, 1]) + bytes(n) + tail
    member = (
        bytes.fromhex("1f8b0800000000000003")
        + packed
        + struct.pack("<II", zlib.crc32(raw), len(raw))
    )
    need(gzip.decompress(member) == raw, "oracle")
    return member


def test(work, name, mixed):
    """Use a scratch export only, leaving the timed library untouched."""
    ids = (work / "bin" / (name + ".id")).read_text().split()
    member = fixture(mixed)
    print(name, *ids, "input", len(member), hashlib.sha256(member).hexdigest(), flush=True)
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp)
        shutil.copytree(work / "artifacts" / name, root, dirs_exist_ok=True)
        hook = root / "src/decode/tokens.rs"
        mark = "fn reserve_stripe(lits: &mut Vec<u8>, cmds: &mut Vec<u32>) -> Result<(), Err> {"
        change(hook, mark, mark + MARKER)
        shutil.copy(Path(__file__).with_suffix(".rs"), root / "src/main.rs")
        (root / "test.gz").write_bytes(member)
        (root / "test.raw").write_bytes(gzip.decompress(member))
        env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
        env.pop("UPIGZ_TEST_DECLINE", None)
        subprocess.run(
            ["cargo", "build", "--locked", "--offline", "--profile", "checked"],
            cwd=root,
            env=env,
            check=True,
        )
        for reject in (False, True):
            if reject:
                env["UPIGZ_TEST_DECLINE"] = "yes"
            r = subprocess.run(
                [root / "target/checked/upigz", root / "test.gz"],
                cwd=root,
                env=env,
                text=True,
                check=True,
                capture_output=True,
                timeout=45,
            )
            print(
                "inject_refusal",
                reject,
                "requests",
                len(r.stderr.splitlines()),
                sorted(set(r.stderr.splitlines())),
            )
            print("T stream fresh")
            print(r.stdout.strip())
            need(all(row.startswith("reserve ") for row in r.stderr.splitlines()), "stderr")
            if mixed and name == "c3":
                need(
                    r.stderr.splitlines() == ["reserve 65214 66050 0 22528"] * 10,
                    "did not expose the extra growth",
                )
                if reject:
                    need(r.stdout.count("oom oom") == 5, "failure did not propagate")
            if (
                not reject
                or not mixed
                or name in ("base", "r1", "c8", "s1", "c10", "s10", "c11", "s11", "c12", "s12")
            ):
                need(r.stdout.count("ok(326062)") == 10, "wrong success")
                if name in ("base", "r1", "c8", "s1", "c10", "s10", "c11", "s11", "c12", "s12"):
                    need(not r.stderr, "unexpected reserve")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    p.add_argument("--mixed", action="store_true")
    args = p.parse_args()
    for arm in args.arms:
        test(args.work.resolve(), arm, args.mixed)
