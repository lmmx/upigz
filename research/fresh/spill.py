"""Trace fallible growth when EOF ISIZE excludes a valid leading member."""

from collections import Counter, defaultdict
import gzip
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import resource
import subprocess as sp
import sys

sys.path.insert(0, "bench/qual_0_1_5")
from protocol import CORPORA

arms = ("base", "hint", "share")
limits = (680, 760, 840, 920, 1000, 1152, 1400)
prefix = b"x" * 65536
path = Path("research/fresh/data/spill.jsonl")


def schedule():
    """Probe D at seven limits. At 840 also check J and two controls."""
    for name in CORPORA:
        for layout, mode in [
            ("D", "concat"),
            ("D", "single"),
            ("D", "disabled"),
            ("J", "concat"),
            ("J", "single"),
        ]:
            for mib in limits if (layout, mode) == ("D", "concat") else (840,):
                for i in range(3):
                    for arm in arms if i % 2 == 0 else arms[::-1]:
                        yield name, layout, mode, mib, i, arm


def compile_driver(lab, layout, arm):
    """Link to the measured library and mirror its branch alignment."""
    lib = lab / f"{arm}-{layout}" / "release"
    flags = ["-C", "target-cpu=x86-64-v3"]
    if layout == "J":
        flags += [
            "-C",
            "llvm-args=-x86-align-branch-boundary=32",
            "-C",
            "llvm-args=-x86-align-branch=jcc+fused+jmp",
        ]
    binary = lab / f"{arm}-{layout}-spill"
    sp.run(
        [
            "rustc",
            "--edition=2021",
            "-O",
            *flags,
            "-L",
            "dependency=" + str(lib / "deps"),
            "--extern",
            "upigz=" + str(lib / "libupigz.rlib"),
            "research/fresh/spill.rs",
            "-o",
            binary,
        ],
        check=True,
    )
    return binary, hashlib.sha256(binary.read_bytes()).hexdigest()


def events(trace):
    """Keep only main-thread hugepage hints and mappings over 100 MB."""
    for line in trace.read_text().splitlines():
        m = re.match(r"m(?:re)?map\([^,]+, (\d+),", line)
        if "MADV_HUGEPAGE" in line or (m and int(m[1]) > 100_000_000):
            yield re.sub(r"0x[\da-f]+", "PTR", line)


def run():
    """Test one fresh call in each child. Compare every byte of every success."""
    from screen import lab, root, digest

    os.sched_setaffinity(0, range(4))
    builds = {k: compile_driver(lab, *k) for k in itertools.product("DJ", arms)}
    for name, pins in CORPORA.items():
        gz = root / (name + ".gz")
        raw = root / (name + ".raw")
        assert digest(gz) == pins["gzip_sha256"] and digest(raw) == pins["decoded_sha256"]
        (lab / (name + "-spill.gz")).write_bytes(gzip.compress(prefix, mtime=0) + gz.read_bytes())
        (lab / (name + "-spill.raw")).write_bytes(prefix + raw.read_bytes())
    with path.open("x") as log:
        for key in schedule():
            name, layout, mode, mib, i, arm = key

            def limit(mib=mib):
                resource.setrlimit(resource.RLIMIT_AS, (mib << 20,) * 2)
                resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

            base = root / name if mode == "single" else lab / (name + "-spill")
            binary, sha = builds[layout, arm]
            cmd = [binary, base.with_suffix(".gz")]
            if mode == "disabled":
                cmd = [lab / "disable", *cmd]
            trace = lab / "spill.trace"
            traced = mib == 840 and i == 0
            if traced:
                cmd = ["strace", "-o", trace, "-e", "trace=mremap,mmap,madvise", *cmd]
            out = lab / "spill.out"
            with out.open("wb") as f:
                p = sp.run(cmd, stdout=f, stderr=sp.PIPE, preexec_fn=limit, timeout=120)
            if p.returncode == 0:
                sp.run(["cmp", out, base.with_suffix(".raw")], check=True)
                result = "exact"
            else:
                assert out.stat().st_size == 0
                result = {2: "oom", 3: "other", 4: "open", 5: "write"}.get(p.returncode, "abort")
            record = [
                key,
                result,
                p.returncode,
                out.stat().st_size,
                p.stderr.decode(errors="replace"),
                list(events(trace)) if traced else [],
                sha,
            ]
            print(json.dumps(record, separators=(",", ":")), file=log, flush=True)


def score():
    """Audit the schedule and report outcomes by arm. No timing claims."""
    outcomes = defaultdict(lambda: defaultdict(Counter))
    builds = {}
    trace_counts = Counter()
    for key, row in itertools.zip_longest(
        schedule(), map(json.loads, path.read_text().splitlines())
    ):
        k, result, code, length, err, trace, sha = row
        assert k == list(key)
        name, layout, mode, mib, i, arm = key
        assert len(bytes.fromhex(sha)) == 32 and builds.setdefault((layout, arm), sha) == sha
        if result == "exact":
            assert code == 0 and not err
            assert length == CORPORA[name]["decoded_bytes"] + (
                0 if mode == "single" else len(prefix)
            )
        else:
            assert code != 0 and length == 0
            if result == "oom":
                assert code == 2 and err == "decode: OutOfMemory\n"
        if mib == 840 and i == 0:
            assert trace
            trace_counts[
                (
                    arm,
                    mode,
                    sum("EFAULT" in line for line in trace),
                    sum("ENOMEM" in line for line in trace),
                )
            ] += 1
        else:
            assert not trace
        outcomes[key[:4]][arm][result] += 1
    print("corpus layout mode MiB base(exact/oom/other) hint share")
    for key, group in outcomes.items():

        def summary(a):
            c = group[a]
            assert c.total() == 3
            return f"{c['exact']}/{c['oom']}/{3 - c['exact'] - c['oom']}"

        print(*key, *(summary(a) for a in arms))
    print("840 MiB traces by arm, mode, mremap EFAULT, mmap ENOMEM, count")
    for k, count in sorted(trace_counts.items()):
        print(*k, count)


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3) or sys.argv[1] not in ("run", "score"):
        raise SystemExit("usage: spill.py run|score [jsonl]")
    if len(sys.argv) == 3:
        path = Path(sys.argv[2])
    if sys.argv[1] == "run":
        run()
    else:
        score()
