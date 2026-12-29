"""Offline readbacks and regression suites, never a benchmark dispatch."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import protocol


def run(folder, *args, expected=None):
    proc = subprocess.run([sys.executable, *args], cwd=HERE / folder, capture_output=True)
    if proc.returncode:
        sys.stderr.buffer.write(proc.stdout + proc.stderr)
        raise SystemExit(proc.returncode)
    if expected and proc.stdout != (HERE / expected).read_bytes():
        raise ValueError(f"{expected} differs")
    status = [s for s in proc.stderr.decode().splitlines() if s.startswith("Ran ")]
    print(folder, *args, *status, "OK", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--tests", action="store_true", help="include builds and tiny synthetic cases"
    )
    args = parser.parse_args()
    if json.loads((HERE / "design.json").read_text()) != protocol.plan():
        raise ValueError("protocol drift")
    run(".", "-I", "audit39.py", expected="diagnosis.json")
    run("cache", "-I", "study.py", "check", "vm")
    run("cache", "-I", "stress.py", "check", "stress-vm")
    run("signal", "check.py")
    run("signal", "length.py")
    run("cpu", "score.py")
    run("cpu", "score.py", "--trains")
    run("cpu", "cross_score.py")
    run("cpu", "-I", "review.py")
    run("signal", "-I", "protocol_review.py")
    run("return_path", "-I", "study.py", "check")
    run(".", "-I", "read_panel.py", expected="panel-vm/ledger.txt")
    if args.tests:
        run("../independent_i9", "-I", "test_recipe.py")
        run(".", "-I", "test_audit39.py")
        run(".", "-I", "test_protocol.py")
        run(".", "-I", "test_followup.py")
        run("cache", "-I", "test_cache.py")
        run("signal", "-m", "unittest", "test_signal")
        run("cpu", "-m", "unittest", "test_cpu")
    print("Matching replay includes failures. HOLD. No calibration.")


if __name__ == "__main__":
    main()
