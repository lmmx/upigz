"""Checked decoder transcripts and exact capacity decisions in a temporary tree."""

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from admission import PROBE, make_block


def check(work, name, cases, seed):
    """Compare every checked rejection and recovered buffer to the release."""
    src = work / "artifacts" / name
    rev, tree = (work / "bin" / (name + ".id")).read_text().split()
    assert subprocess.check_output(["git", "rev-parse", rev + ":src"], text=True).strip() == tree
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp)
        shutil.copytree(src, root, dirs_exist_ok=True)
        test = root / "tests/parity.rs"
        s = test.read_text()
        orig = "[usize; 6] = [1, 2, 3, 4, 10, 20]"
        reject = 'assert!(e != "PANIC", "{at}: a panic, not an error")'
        assert s.count(orig) == s.count(reject) == 1
        s = s.replace(orig, "[usize; 7] = [1, 2, 3, 4, 10, 16, 20]")
        test.write_text(s.replace(reject, "{ " + reject + '; println!("INVALID\\t{at}\\t{e}"); }'))
        (root / "warm").write_bytes(make_block(4500000, True))
        (root / "recover").write_bytes(make_block(19, True))
        for d in (-4097, -1, 0, 1):
            (root / str(d)).write_bytes(make_block(8544256 // 4 + d, False))
        with (root / "src/decode/stream.rs").open("a") as f:
            f.write("\n#[cfg(test)]\n" + PROBE)
        env = {
            **os.environ,
            "RUSTFLAGS": "-C target-cpu=x86-64-v3",
            "UPIGZ_SEED": str(seed),
            "UPIGZ_CASES": str(cases),
            "CARGO_TARGET_DIR": str(work / ("tests-" + name)),
        }

        def run(*args):
            cmd = [
                "cargo",
                "test",
                "--locked",
                "--offline",
                "--profile",
                "checked",
                *args,
                "--",
                "--nocapture",
            ]
            log = subprocess.check_output(cmd, cwd=root, env=env, text=True)
            assert "test result: ok. 1 passed" in log
            return log.splitlines()

        lines = run("--lib", "checked_admission")
        admission = [
            list(map(int, r.split()[1].split(","))) for r in lines if r.startswith("admission ")
        ]
        assert len(admission) == 32
        for i, (d, off, n, used, cap, keep) in enumerate(admission):
            assert (d, off, n, cap) == ((-4097, -1, 0, 1)[i // 8], i % 8, 2136064 + d, 8544256)
            assert n == used and keep == int(4 * n >= cap)
        lines = run("--test", "parity", "random_input")
        summary = next(r for r in lines if r.endswith(" refused"))
        errors = [r for r in lines if r.startswith("INVALID\t")]
        assert len(errors) == 14 * int(summary.split()[-2])
        transcript = ("\n".join(errors) + "\n").encode()
        (work / "results" / (name + "-errors.tsv")).write_bytes(transcript)
        if name != "base":
            assert transcript == (work / "results/base-errors.tsv").read_bytes()
        print(
            json.dumps(
                dict(
                    rev=rev,
                    tree=tree,
                    seed=seed,
                    cases=cases,
                    summary=summary,
                    invalid_calls=len(errors),
                    histogram=Counter(r.split("\t")[-1] for r in errors),
                    sha256=hashlib.sha256(transcript).hexdigest(),
                    admission=admission,
                )
            )
        )


if __name__ == "__main__":
    assert __debug__
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("names", nargs="+")
    p.add_argument("--cases", type=int, default=3000)
    p.add_argument("--seed", type=int, default=8129)
    a = p.parse_args()
    for n in a.names:
        check(a.work.resolve(), n, a.cases, a.seed)
