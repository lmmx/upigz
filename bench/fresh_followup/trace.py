"""Log first wave issuance and retries in disposable copies. Never time these builds.

python3 -I bench/fresh_followup/trace.py LOCAL_DIR CORPUS_DIR
"""

import shutil
import subprocess
import sys
from collections import Counter
from pathlib import Path

dest, corpus = map(Path, sys.argv[1:])
crate = dest / "trace"
src = crate / "src"
if crate.exists():
    sys.exit("trace directory already exists")

shutil.copytree(dest / "m3a_repaired", crate, ignore=shutil.ignore_patterns("target"))
for module in ("fresh", "before"):
    path = src / (module + ".rs")
    code = path.read_text()
    # After workers joined. No output or synchronization in the hot loops.
    marker = "    // 2. Chain the chunks:"
    assert code.count(marker) == 1
    code = code.replace(
        marker,
        """
    let issued = results.iter().flatten().count();
    let mut retry = false;
    """
        + marker,
    ).replace("if results[k].is_none() {", "if results[k].is_none() { retry = true;")
    code = code.replace(
        "    drop(results);",
        """
    eprintln!("{issued} {retry}");
    drop(results);""",
    )
    path.write_text(code)
subprocess.run(
    ["cargo", "build", "--release", "--locked", "--manifest-path", crate / "Cargo.toml"], check=True
)
exe = crate / "target/release/upigz_m3a_repaired"
for key, k in [("binary", 256), ("heldout-docs", 1024)]:
    for t in (1, 4, 10, 20):
        counts = {"base": Counter(), "hint": Counter()}
        for i in range(1 if t == 1 else 20):
            for arm in counts:
                proc = subprocess.run(
                    [exe, arm, corpus / (key + ".tar.gz"), str(t), str(k)],
                    check=True,
                    capture_output=True,
                    text=True,
                )
                counts[arm][proc.stderr.strip()] += 1
        print(key, t, counts)
