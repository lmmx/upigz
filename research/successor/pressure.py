"""Attribute the two failed address-space limits. No clocks or performance retests."""

from collections import Counter
from pathlib import Path
import csv, json, sys, resource, subprocess, gzip
from limits import CORPORA, digest, inspect, here

cases = (("wd-256", 16, 51), ("silesia", 20, 78))
env = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}


def order(i):
    """Alternate the first executable of every pair."""
    arms = ("base", "review")
    return arms if i % 2 == 0 else arms[::-1]


def capture(root, save):
    """Keep the untraced order and then four separate traced launches."""
    save.mkdir()
    programs = {"base": root / "guard/upigz-base", "review": root / "guard-review/upigz-cand"}
    before = {a: digest(x) for a, x in programs.items()}
    pins = json.loads((here / "data/binaries.json").read_text())
    reference = json.loads((here / "data/identity.json").read_text())["guard/upigz-cand"]
    assert inspect(programs["base"])[".text"]["sha256"] == pins["guard/upigz-base"]["text_sha256"]
    assert inspect(programs["review"]) == reference["equal"]
    with (save / "calls.jsonl").open("x") as log:
        print(json.dumps(before), file=log)
        for tracing in [False, True]:
            for corpus, t, limit in cases:
                path = root / "corpus" / (corpus + ".gz")
                assert digest(path) == CORPORA[corpus]["gzip_sha256"]
                n = limit << 20

                def restrict(n=n):
                    resource.setrlimit(resource.RLIMIT_AS, (n, n))

                for i in range(1 if tracing else 20):
                    for arm in order(i):
                        cmd = [programs[arm], "-t", "-p", str(t), path.name]
                        trace = save / f"{corpus}-{arm}.strace"
                        if tracing:
                            cmd = [
                                "strace",
                                "-qq",
                                "-f",
                                "-o",
                                trace,
                                "-e",
                                "trace=clone,clone3,mmap,mprotect,munmap,brk,sigaltstack",
                                "prlimit",
                                f"--as={n}:{n}",
                                "--",
                                *cmd,
                            ]
                        res = subprocess.run(
                            cmd,
                            cwd=path.parent,
                            env=env,
                            preexec_fn=None if tracing else restrict,
                            timeout=30,
                            capture_output=True,
                            text=True,
                        )
                        print(
                            json.dumps(
                                [
                                    tracing,
                                    corpus,
                                    t,
                                    limit,
                                    i,
                                    arm,
                                    res.returncode,
                                    res.stdout,
                                    res.stderr,
                                ]
                            ),
                            file=log,
                            flush=True,
                        )
                        if tracing and trace.exists():
                            trace.with_suffix(".strace.gz").write_bytes(
                                gzip.compress(trace.read_bytes(), mtime=0)
                            )
                            trace.unlink()
    assert before == {a: digest(x) for a, x in programs.items()}


def classify(corpus, rc, err):
    """Give priority to an explicit alternate-stack or TLS error over secondary diagnostics."""
    if "failed to allocate an alternative stack" in err and "stack_overflow.rs:230" in err:
        return "altstack"
    if "failed to register TLS destructor" in err:
        return "tls"
    if "memory allocation of 41 bytes failed" in err:
        return "41-byte"
    if rc == 1 and err.strip() == f"upigz: {corpus}.gz: out of memory":
        return "oom"
    if not rc and not err:
        return "ok"
    return "other"


def first():
    """Preserve the first 80 launches as a separate record."""
    with (here / "data/limits.csv").open() as f:
        rows = iter(csv.reader(f))
        assert next(rows) == ["corpus", "threads", "address_mib", "arm", "exit", "stderr"]
        counts = Counter()
        for corpus, spec in CORPORA.items():
            for workers in (1, 4, 10, 16, 20):
                for extra in (3, 12, 28, 64):
                    limit = ((spec["gzip_bytes"] + (1 << 20) - 1) >> 20) + extra
                    for arm in ("base", "review"):
                        f, t, n, a, rc, err = next(rows)
                        assert (f, int(t), int(n), a) == (corpus, workers, limit, arm)
                        counts[arm, int(rc), classify(corpus, int(rc), err)] += 1
        assert next(rows, None) is None
        print("first", counts)


def summarize(save):
    """Check sequence, all failures, and the exact identities of the original two files."""
    it = iter(map(json.loads, (save / "calls.jsonl").read_text().splitlines()))
    record = next(it)
    print(record)
    if save.resolve() == (here / "data/pressure").resolve():
        assert (
            record["base"]
            == json.loads((here / "data/binaries.json").read_text())["guard/upigz-base"]["sha256"]
        )
        assert (
            record["review"]
            == json.loads((here / "data/identity.json").read_text())["guard/upigz-cand"]["review"]
        )
    for tracing in [False, True]:
        for corpus, t, limit in cases:
            result = Counter()
            for i in range(1 if tracing else 20):
                for arm in order(i):
                    *key, rc, out, err = next(it)
                    assert key == [tracing, corpus, t, limit, i, arm] and not out
                    result[arm, rc, classify(corpus, rc, err)] += 1
                    if tracing:
                        lines = gzip.decompress(
                            (save / f"{corpus}-{arm}.strace.gz").read_bytes()
                        ).splitlines()
                        print(
                            corpus,
                            arm,
                            "trace lines",
                            len(lines),
                            "ENOMEM",
                            sum(b"ENOMEM" in l for l in lines),
                        )
            print("traced" if tracing else "ordinary", corpus, t, limit, result)
    assert next(it, None) is None


if __name__ == "__main__":
    assert __debug__
    dest = Path(sys.argv[1]).resolve()
    if len(sys.argv) == 3:
        capture(Path(sys.argv[2]).resolve(), dest)
    first()
    summarize(dest)
