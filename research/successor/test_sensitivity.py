"""Challenge the scope of the private decoder assertions in disposable source copies."""

from pathlib import Path
import json
import os
import subprocess
import tempfile

revision = "7e6f5214d44bc61c26e9f1a74f3c7d019be71d46"
root = "decode::tokens::tests::every_index_against_two_independent_codes"
tail = "decode::tokens::tests::every_second_byte_near_slow_tail_and_rewind"
runs = "decode::replay::tests::all_run_tuples_and_live_dependencies"
refuse = "decode::replay::tests::refusal_is_atomic"
copies = "decode::tests::every_match_geometry_in_the_fixed_span"
edits = [
    ("tokens", "join_rows::<64>(root, &prefix);", "", root),
    ("tokens", "second & 255 <= LB - d", "second & 255 < LB - d", root),
    ("tokens", ").to_be_bytes();", ").to_le_bytes();", tail),
    ("tokens", "e & LIT == 0 && e & SUB != 0", "e & SUB != 0", tail),
    ("replay", "words[3]) >> 27", "words[3]) >> 28", refuse),
    ("replay", "emit!(words[2]);", "emit!(words[1]);", runs),
    ("replay", "if len <= dist ||", "if len <= dist + 1 ||", copies),
    ("replay", "|| dist >= 64 {", "|| dist >= 63 {", copies),
]


def run(directory, test=None):
    """Count an edit as detected only if the named test compiled, ran and failed."""
    args = ["cargo", "test", "--offline", "--locked", "--lib"]
    if test:
        args.extend([test, "--", "--exact"])
    result = subprocess.run(
        args,
        cwd=directory,
        env={
            **os.environ,
            "CARGO_TARGET_DIR": str(directory / "target"),
            "CARGO_TERM_COLOR": "never",
        },
        timeout=180,
        capture_output=True,
        text=True,
    )
    text = result.stdout
    if test:
        assert "running 1 test" in text and f"test {test} ... FAILED" in text, (
            test,
            text[:400],
            result.stderr[-400:],
        )
        assert "test result: FAILED. 0 passed; 1 failed" in text
        assert result.returncode == 101
        return "detected"
    assert result.returncode == 0 and "test result: ok. 32 passed; 0 failed" in text, result.stderr[
        -400:
    ]
    return "32 passed"


def measure(directory):
    """Apply each independent edit to the pinned source, then restore the exact bytes."""
    files = ["src", "Cargo.toml", "Cargo.lock", "README.md", ".cargo"]
    archive = subprocess.check_output(["git", "archive", revision, *files])
    subprocess.run(["tar", "xf", "-"], cwd=directory, input=archive, check=True)
    record = {"source": revision, "original": run(directory), "edits": []}
    for module, old, new, test in edits:
        path = directory / "src/decode" / (module + ".rs")
        source = path.read_text()
        assert source.count(old) == 1, old
        path.write_text(source.replace(old, new))
        try:
            verdict = run(directory, test)
        finally:
            path.write_text(source)
        record["edits"].append(dict(module=module, old=old, new=new, test=test, verdict=verdict))
    record["restored"] = run(directory)
    return record


if __name__ == "__main__":
    assert __debug__
    with tempfile.TemporaryDirectory() as name:
        print(json.dumps(measure(Path(name)), indent=2))
