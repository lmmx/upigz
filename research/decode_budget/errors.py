"""Compare the exact public errors with the released crate, retaining the independent oracle."""

from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


def checked(src, scratch, seed, cases):
    """Record errors in a copy of the existing checked parity test."""
    scratch.mkdir()
    for f in ("Cargo.toml", "Cargo.lock", "README.md"):
        shutil.copy(src / f, scratch)
    for d in ("src", "tests"):
        shutil.copytree(src / d, scratch / d)
    path = scratch / "tests/parity.rs"
    test = path.read_text()
    old = 'assert!(e != "PANIC", "{at}: a panic, not an error")'
    assert test.count(old) == 1
    new = "{ " + old + '; println!("INVALID\\t{at}\\t{e}"); }'
    path.write_text(test.replace(old, new))
    env = {
        **os.environ,
        "UPIGZ_SEED": str(seed),
        "UPIGZ_CASES": str(cases),
        "RUSTFLAGS": "-C target-cpu=x86-64-v3",
    }
    cmd = [
        "cargo",
        "test",
        "--locked",
        "--offline",
        "--profile",
        "checked",
        "--test",
        "parity",
        "random_input",
        "--",
        "--exact",
        "--nocapture",
    ]
    log = subprocess.check_output(cmd, cwd=scratch, env=env, text=True)
    (scratch / "test.log").write_text(log)
    assert "test result: ok. 1 passed" in log
    n = next(line for line in log.splitlines() if line.endswith(" refused"))
    transcript = [line for line in log.splitlines() if line.startswith("INVALID\t")]
    assert len(transcript) == int(n.split()[-2]) * 12
    return n, transcript


def main(base, ship, work):
    """Compare every oracle result and rejection between the two crates."""
    work.mkdir()
    assert (base / "tests/parity.rs").read_bytes() == (ship / "tests/parity.rs").read_bytes()
    seed, cases = 8129, 3000
    with ThreadPoolExecutor(max_workers=2) as pool:
        a, b = [
            pool.submit(checked, src, work / name, seed, cases)
            for name, src in (("base", base), ("ship", ship))
        ]
        summary, released = a.result()
        other, candidate = b.result()
    assert summary == other and len(released) == len(candidate)
    diff = [[x, y] for x, y in zip(released, candidate) if x != y]
    print(
        json.dumps(
            dict(
                seed=seed,
                generated=cases,
                oracle=summary,
                invalid_calls=len(candidate),
                histogram=Counter(x.split("\t")[-1] for x in candidate),
                transcript_sha256=hashlib.sha256(
                    ("\n".join(candidate) + "\n").encode()
                ).hexdigest(),
                differences=diff,
            ),
            indent=2,
        )
    )
    if diff:
        raise SystemExit("different errors, see transcripts")


if __name__ == "__main__":
    main(*(Path(p).resolve() for p in sys.argv[1:]))
