"""Inspect final output growth in private copies. No timing data from instrumented runs."""

import argparse
from collections import defaultdict
import gzip
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from exposure import change
from growth import concat
from guards import limit, ENV, compare
from prefix import CORPUS, REFUSED, SUCCESS, T
from screen import need, order, digest, CORPORA
from verify_guards import identity, BASE

STATUS = r"""
        fn vm() -> usize {
            use std::io::Read;
            let mut bytes = [0_u8; 4096];
            let n = std::fs::File::open("/proc/self/status").unwrap().read(&mut bytes).unwrap();
            let lines = std::str::from_utf8(&bytes[..n]).unwrap();
            lines.lines().find_map(|s| s.strip_prefix("VmSize:"))
                .unwrap().split_whitespace().next().unwrap().parse().unwrap()
        }
        let before = vm();
        let cap = out.capacity();
        let r = out.try_reserve(spill_total);
        let after = vm();
        let tok:usize = scratch.toks.iter().map(|tok|tok.capacity_bytes()).sum();
        eprintln!("growth {:?}",[before,after,out.len(),cap,out.capacity(),spill_total,tok,usize::from(r.is_err())]);
        if r.is_err() {
"""
CAPS = [840, 800, 768]


def build(work, root, a):
    """Keep full original behavior outside observation at final growth."""
    dest = root / a
    shutil.copytree(work / "artifacts" / a, dest)
    change(
        dest / "src/decode/fresh.rs", "        if out.try_reserve(spill_total).is_err() {", STATUS
    )
    shutil.copy(Path(__file__).with_name("memory.rs"), dest / "src/main.rs")
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--offline"],
        cwd=dest,
        env={**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"},
        check=True,
    )
    return dest / "target/release/upigz"


def trial(work, arms, seed, pairs):
    """Retain every result, checking all produced bytes."""
    pins = {a: (work / "bin" / (a + ".id")).read_text().split() for a in arms}
    need(pins["base"][0] == BASE, "release")
    gz = work / "corpus" / (CORPUS + ".gz")
    raw = work / "corpus" / (CORPUS + ".raw")
    need(
        digest(gz) == CORPORA[CORPUS]["gzip_sha256"]
        and digest(raw) == CORPORA[CORPUS]["decoded_sha256"],
        "source",
    )
    with tempfile.TemporaryDirectory(dir=work) as d:
        temp = Path(d)
        prog = {a: build(work, temp, a) for a in arms}
        p = temp / "x-64"
        p.write_bytes(b"x" * (64 << 10))
        first = temp / "x-64.gz"
        first.write_bytes(gzip.compress(p.read_bytes(), mtime=0))
        inp = concat(temp / "wd-256-added.gz", [first, gz])
        print(
            json.dumps(
                dict(
                    pins=pins,
                    input=digest(inp),
                    seed=seed,
                    pairs=pairs,
                    bins={a: digest(b) for a, b in prog.items()},
                    fields="before_kib after_kib live pre_capacity post_capacity spill token_bytes failed".split(),
                )
            ),
            flush=True,
        )
        dest = temp / "out"
        for cap in CAPS:
            for i in range(pairs):
                for a in order(seed, cap, arms, i):
                    with dest.open("wb") as out:
                        proc = subprocess.run(
                            [prog[a], inp, "capacity", str(T), str(SUCCESS[1])],
                            stdout=out,
                            stderr=subprocess.PIPE,
                            env=ENV,
                            preexec_fn=limit(cap),
                            timeout=180,
                            text=True,
                        )
                    messages = proc.stderr.strip().splitlines()
                    growth = [json.loads(x[7:]) for x in messages if x.startswith("growth ")]
                    result = [
                        proc.returncode,
                        dest.stat().st_size,
                        " ".join(x for x in messages if not x.startswith("growth ")),
                    ]
                    if result == SUCCESS:
                        compare([p, raw], dest, False)
                    print(json.dumps([cap, i, a, growth, result]), flush=True)
                    need(result in (SUCCESS, REFUSED), "unexpected result " + str(result))


def audit(path):
    """Report min to max VmSize before the request and quantify headroom."""
    with path.open() as f:
        h = json.loads(next(f))
        arms = list(h["pins"])
        need(h["pins"]["base"][0] == BASE and set(arms) == set(h["bins"]), "pins")
        for x in h["pins"].values():
            identity(*x)
        print("cap source trials no_growth failed before_MiB token_MiB spare_after_growing_MiB")
        for cap in CAPS:
            data = defaultdict(list)
            for i in range(h["pairs"]):
                for arm in order(h["seed"], cap, arms, i):
                    c, j, a, observed, result = json.loads(next(f))
                    need((c, j, a) == (cap, i, arm) and result in (SUCCESS, REFUSED), "bad probe")
                    if observed:
                        need(len(observed) == 1, "multiple growth sites")
                        before, after, live, old, new, spill, tok, failed = observed[0]
                        need(
                            old == 268385618
                            and live + spill == SUCCESS[1]
                            and bool(failed) == (result == REFUSED)
                            and new == (old if failed else 2 * old),
                            "bad growth",
                        )
                        need(
                            max(before, after) <= cap * 1024 and min(before, after) > 0,
                            "address space",
                        )
                    data[a].append(observed[0] if observed else None)
            for a in arms:
                rows = [x for x in data[a] if x]

                def span(xs):
                    return "..".join(f"{f(xs):.3f}" for f in (min, max)) if xs else "-"

                print(
                    cap,
                    a,
                    len(data[a]),
                    data[a].count(None),
                    sum(x[-1] for x in rows),
                    span([x[0] / 1024 for x in rows]),
                    span([x[6] / 2**20 for x in rows]),
                    span([cap - x[0] / 1024 - x[3] / 2**20 for x in rows]),
                )
        need(not f.read(), "extra row")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("arms", nargs="*")
    p.add_argument("--seed", type=int, default=61608)
    p.add_argument("--pairs", type=int, default=4)
    a = p.parse_args()
    if a.arms:
        trial(a.path.resolve(), a.arms, a.seed, a.pairs)
    else:
        audit(a.path)
