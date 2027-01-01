"""Check exact fresh bytes and returned capacities on previous pressure counterexamples."""

import argparse
import gzip
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
from guards import compile_probe, compare, limit, ENV
from screen import CORPORA, digest, need


def concat(dest, parts):
    """Write a multi-member input with no intermediate in-memory concatenation."""
    with dest.open("wb") as out:
        for file in parts:
            with file.open("rb") as src:
                shutil.copyfileobj(src, out)
    return dest


def cases(tmp, corpus):
    """Reproduce the 64 KiB growth and 257 MiB capacity witnesses plus zero final ISIZE."""
    files = {}
    for f, spec in CORPORA.items():
        inp = corpus / (f + ".gz")
        raw = corpus / (f + ".raw")
        need(digest(inp) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], f)
        files[f] = (inp, [raw])
    prefix = tmp / "x-64"
    prefix.write_bytes(b"x" * (64 << 10))
    small = tmp / "x-64.gz"
    small.write_bytes(gzip.compress(prefix.read_bytes(), mtime=0))
    for name, (inp, raw) in files.items():
        yield name, inp, raw, 4, 840, 1
        large = concat(tmp / (name + "-added.gz"), [small, inp])
        yield name + "-prefix", large, [prefix] + raw, 4, 840, 3
    wd, si = files["wd-256"], files["silesia"]
    last = tmp / "last.gz"
    last.write_bytes(gzip.compress(b"", mtime=0))
    multi = concat(tmp / "multi.gz", [wd[0], si[0], last])
    part = tmp / "96"
    with wd[1][0].open("rb") as src:
        part.write_bytes(src.read(96 << 20))
    zeros = tmp / "65"
    with zeros.open("wb") as f:
        f.truncate(65 << 20)
    zipped = []
    for piece in (part, zeros):
        name = piece.with_suffix(".gz")
        with name.open("wb") as f:
            subprocess.run(["gzip", "-6", "-n", "-c", piece], stdout=f, check=True)
        zipped.append(name)
    triple = concat(tmp / "triple.gz", [zipped[0], *zipped])
    for t in (1, 4, 10, 16, 20):
        yield "triple", triple, [part, part, zeros], t, 3000, 1
        yield "multi", multi, wd[1] + si[1], t, 3000, 1


def run(work, arms):
    """Alternate builds, compare returned capacities and compare all bytes including the prefix."""
    need(arms[0] == "base", "first arm")
    print(
        json.dumps({a: (work / "bin" / (a + ".id")).read_text().split() for a in arms}), flush=True
    )
    with tempfile.TemporaryDirectory(dir=work) as directory:
        tmp = Path(directory)
        spectra = list(cases(tmp, work / "corpus"))
        dest = tmp / "out"
        for layout in "dj":
            programs = {a: compile_probe(work, a, layout, "capacity") for a in arms}
            for f, inp, raw, t, mib, n in spectra:
                size = sum(f.stat().st_size for f in raw)
                for i in range(n):
                    caps = set()
                    for arm in arms if i % 2 == 0 else arms[::-1]:
                        cmd = [programs[arm], inp, "capacity", str(t), str(size)]
                        with dest.open("wb") as out:
                            r = subprocess.run(
                                cmd,
                                stdout=out,
                                stderr=subprocess.PIPE,
                                env=ENV,
                                preexec_fn=limit(mib),
                                timeout=180,
                            )
                        e = r.stderr.decode().strip()
                        rec = [layout, f, t, mib, i, arm, r.returncode, dest.stat().st_size, e]
                        print(json.dumps(rec), flush=True)
                        need(r.returncode == 0 and e.startswith("capacity "), rec)
                        compare(raw, dest, False)
                        caps.add(int(e.split()[1]))
                    need(len(caps) == 1 and min(caps) >= size, ("capacity differs", caps))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    a = p.parse_args()
    run(a.work.resolve(), a.arms)
