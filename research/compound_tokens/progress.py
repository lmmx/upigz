"""Stress fresh dispatch, including unwind with three blocked waiters in a private copy."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from exposure import change
from screen import need


def run(work, arm):
    """Build the checked library with a private test and fail on a hang or unexpected panic."""
    ids = (work / "bin" / (arm + ".id")).read_text().split()
    need(
        subprocess.check_output(["git", "rev-parse", ids[0] + ":src"], text=True).strip() == ids[1],
        "source",
    )
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        dest = Path(tmp)
        shutil.copytree(work / "artifacts" / arm, dest, dirs_exist_ok=True)
        parent = dest / "src/decode/fresh.rs"
        shutil.copy(Path(__file__).with_suffix(".rs"), parent.with_name("progress.rs"))
        with parent.open("a") as f:
            print('\n#[cfg(test)]\n#[path = "progress.rs"] mod stress;', file=f)
        mark = "st = cv.wait(st).unwrap();"
        change(parent, mark, "stress::park();" + mark + "stress::back();")
        for label, action in [
            ("Work::Start(start, stop, mut tok, phi_opt) => {", "stress::stall(start);"),
            ("Work::GoOn(mut c, stop) => {", "stress::continuing();"),
        ]:
            change(parent, label, label + action)
        env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
        prog = subprocess.run(
            [
                "cargo",
                "test",
                "--locked",
                "--offline",
                "--lib",
                "--profile",
                "checked",
                "fresh_wake_progress",
                "--",
                "--nocapture",
            ],
            cwd=dest,
            env=env,
            capture_output=True,
            text=True,
            timeout=150,
        )
        if prog.returncode != 0:
            print(prog.stderr[-3500:], prog.stdout[-1200:])
            prog.check_returncode()
        line = next(row for row in prog.stdout.splitlines() if row.startswith("progress "))
        need(
            prog.stderr.count("injected worker unwind") == 8 and "1 passed" in prog.stdout,
            prog.stderr,
        )
        print(arm, *ids, line, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    a = p.parse_args()
    for arm in a.arms:
        run(a.work.resolve(), arm)
