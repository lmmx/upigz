"""Offline readbacks and regression suites, never a benchmark dispatch."""

import argparse
import json
import hashlib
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


def evidence():
    """Verify durable inputs before recomputing the studies."""
    root = HERE.parents[2]
    for ref, paths in [
        (
            "67b99e1dec8ab6e9dba6bfc708b9c0c1ef1ed2c3",
            ["research/perf_interface/v5", "research/perf_interface/evidence/v5"],
        ),
        (
            "a736602b9e44f22a28463681bbc039075b9be169",
            [
                "research/perf_interface/independent_i9",
                "bench/i9-independent.frozen",
                "bench/i9-independent-digest.sh",
                ".just/i9-independent.just",
            ],
        ),
    ]:
        subprocess.run(["git", "diff", "--exit-code", ref, "--", *paths], cwd=root, check=True)
    actual = subprocess.check_output(
        ["bash", "bench/i9-independent-digest.sh"], cwd=root, text=True
    )
    if actual.strip() != "cffa30d23ca16cbeed9dd87645f51b88cbc5c3930f70c97b0ea77b45a265acea":
        raise ValueError("frozen machinery changed")
    for name, digest in json.loads((HERE / "receipts.json").read_text()).items():
        if hashlib.sha256((HERE / name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"changed receipt {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--tests", action="store_true", help="include builds and tiny synthetic cases"
    )
    args = parser.parse_args()
    evidence()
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
    run(".", "-I", "precision.py", expected="precision.svg")
    run("rotation", "-I", "rotate.py", "check")
    if args.tests:
        run("../independent_i9", "-I", "test_recipe.py")
        run(".", "-I", "test_audit39.py")
        run(".", "-I", "test_protocol.py")
        run(".", "-I", "test_followup.py")
        run("cache", "-I", "test_cache.py")
        run("signal", "-m", "unittest", "test_signal")
        run("cpu", "-m", "unittest", "test_cpu")
        run("rotation", "-I", "test_rotation.py")
    print("Matching replay includes failures. HOLD. No calibration.")


if __name__ == "__main__":
    main()
