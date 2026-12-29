"""Compare the retained confirmation build directory to an extracted dry receipt.

From the held code checkout, supply the local validation directory and the
extracted dry timestamp directory. This only reads the files with binutils.
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path("bench/physical_m3a").resolve()))
import m3a


def digest(data):
    return hashlib.sha256(data).hexdigest()


def audit(path):
    data = path.read_bytes()
    sections = subprocess.check_output(["readelf", "-W", "-S", path], text=True)
    fields = next(s.split() for s in sections.splitlines() if ".text" in s.split())
    n = fields.index(".text")
    addr, off, size = [int(x, 16) for x in fields[n + 2:n + 5]]
    text = data[off:off+size]
    dis = subprocess.check_output(["objdump", "-d", "-C", "-w", "-j", ".text", path], text=True)
    keep = False
    inst = []
    functions = []
    for line in dis.splitlines():
        if line.endswith(">:"):
            keep = any(c in line for c in m3a.CRATES)
            if keep:
                functions.append(int(line.split()[0], 16) - addr)
        elif keep:
            item = re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(\S+)", line)
            if item:
                inst.append((int(item[1], 16) - addr, len(item[2].split()), item[3]))
            elif line.strip():
                raise ValueError(line)
    assert inst and functions and len(text) == size
    return {
        "file_sha256": digest(data),
        "text_sha256": digest(text),
        "text_length": size,
        "text_base": hex(addr),
        "base_mod_32": addr % 32,
        "decoder_functions": len(functions),
        "function_offsets_sha256": digest(json.dumps(functions).encode()),
        "decoder_instructions": len(inst),
        "offset_length_mnemonic_sha256": digest(json.dumps(inst).encode()),
        "registered_branches_and_crossings": m3a.branches(path),
    }


if __name__ == "__main__":
    validation, dry = map(Path, sys.argv[1:])
    ids = json.loads((validation / "inputs.json").read_text())["builds"]
    report = {}
    for name in "DJ":
        a = audit(validation / name)
        b = audit(dry / "build" / name)
        assert a["file_sha256"] == ids[name]
        diff = [key for key in a if a[key] != b[key]]
        report[name] = {"confirmation": a, "dry": b, "differ": diff}
    print(json.dumps(report, indent=2))
