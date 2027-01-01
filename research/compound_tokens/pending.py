"""Run checked continuation tests with an independent reservation ledger in each source."""

from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile

from exposure import change
from screen import need
from stripe_check import LEDGER


def check(work, name):
    """Include a test-only ledger in untouched copies of both measured decoders."""
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp)
        shutil.copytree(work / "artifacts" / name, root, dirs_exist_ok=True)
        dec = root / "src/decode"
        old = dec / "baseline_tokens.rs"
        shutil.copy(work / "artifacts/base/src/decode/tokens.rs", old)
        shutil.copy(Path(__file__).with_suffix(".rs"), dec / "pending.rs")
        with (dec / "mod.rs").open("a") as out:
            print("\n#[cfg(test)] mod baseline_tokens;\n#[cfg(test)] mod pending;", file=out)
        for source in [old, dec / "tokens.rs"]:
            with source.open("a") as out:
                print(LEDGER, file=out)
            mark = "fn reserve_stripe(lits: &mut Vec<u8>, cmds: &mut Vec<u32>) -> Result<(), Err> {"
            change(
                source,
                mark,
                mark
                + " REQUESTS.with_borrow_mut(|v| v.push([lits.len(),lits.capacity(),cmds.len(),cmds.capacity()]));",
            )
        for arm in ["base", name]:
            print(arm, (work / "bin" / (arm + ".id")).read_text().strip())
        cmd = "cargo test --profile checked --offline --locked --lib pending_stripe -- --nocapture".split()
        env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
        result = subprocess.check_output(cmd, cwd=root, env=env, text=True)
        need("test result: ok. 1 passed" in result, result)
        (counts,) = [line for line in result.splitlines() if line.startswith("pending cases")]
        print(counts)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(), sys.argv[2])
