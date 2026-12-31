"""Counterfactual only. Replace the symbolic pass with a perfect prior-window oracle."""

from pathlib import Path
import sys, subprocess, shutil

src, tools, dest = map(Path, sys.argv[1:])
dest.mkdir()
shutil.copytree(src / "src", dest / "src")
for name in ("Cargo.toml", "Cargo.lock"):
    shutil.copy(src / name, dest / name)
p = dest / "src/decode/tokens.rs"
s = p.read_text()
for line in [
    "super::replay::copy_groups::<u16, 16>(buf, o, len, dst);",
    "buf[o] = l as u16;",
    "buf.copy_within(o - WINDOW..o, 0);",
    "ring.finish(phi);",
]:
    assert line in s
    s = s.replace(line, "")
p.write_text(s)
folder = dest / "research/decode_budget"
folder.mkdir(parents=True)
stage = (
    (tools / "stages.rs")
    .read_text()
    .replace(
        "let hand = start.elapsed()",
        """let end_pos = pos + tok.out_len;
            carry.window.copy_from_slice(&raw[end_pos-WINDOW..end_pos]);
            let hand = start.elapsed()""",
    )
)
(folder / "stages.rs").write_text(stage)
shutil.copy(tools / "stages.sh", folder)
subprocess.run(["bash", folder / "stages.sh", dest, dest / "stage", dest / "probe"], check=True)
