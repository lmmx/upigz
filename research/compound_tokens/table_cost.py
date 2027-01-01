"""Time both existing litlen constructors on the same dynamic headers in a disposable copy of #100."""

from pathlib import Path
import os
import shutil
import subprocess
import sys

source, work, corpus = map(Path, sys.argv[1:])
work.mkdir()
for f in "Cargo.toml Cargo.lock README.md".split():
    shutil.copy(source / f, work)
shutil.copytree(source / "src", work / "src")
dec = work / "src/decode"
shutil.copy(source / "research/decode_budget/stages.rs", dec)
for file, extra in [
    ("lib.rs", "pub use decode::stages::stages;"),
    ("decode/mod.rs", "pub mod stages;"),
]:
    with (work / "src" / file).open("a") as out:
        print("\n" + extra, file=out)
(work / "src/main.rs").write_text("//! Diagnostic.\nfn main() {upigz::stages()}\n")
direct = dec / "direct.rs"
direct.write_text(
    direct.read_text().replace("fn build_direct_lit(", "pub(super) fn build_direct_lit(")
)
tok = dec / "tokens.rs"
old = "build_opt(&mut self.lit[..], &l[..hlit], LB, lit_entry, Allow::OneBit)?;"
assert tok.read_text().count(old) == 1
tok.write_text(
    tok.read_text().replace(
        old,
        """
        use std::{hint::black_box, time::Instant};
        let mut ns = [0_u128; 2];
        for arm in [0, 1, 1, 0] {
            let start = Instant::now();
            if arm == 1 {
                super::direct::build_direct_lit(&mut self.lit[..], &l[..hlit], Allow::OneBit)?;
            } else {
                """
        + old
        + """
            }
            black_box(&self.lit);
            ns[arm] += start.elapsed().as_nanos();
        }
        println!("cost,{},{}",ns[0],ns[1]);""",
    )
)
subprocess.run(
    ["cargo", "build", "--offline", "--release", "--locked"],
    cwd=work,
    check=True,
    env=dict(os.environ, RUSTFLAGS="-C target-cpu=x86-64-v3"),
)
for name in ("wd-256", "silesia"):
    proc = subprocess.run(
        [work / "target/release/upigz", corpus / (name + ".gz"), corpus / (name + ".raw"), "0"],
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    )
    rows = [
        list(map(int, l.split(",")[1:])) for l in proc.stdout.splitlines() if l.startswith("cost,")
    ]
    print(
        name,
        "dynamic blocks",
        len(rows),
        "base / compound, ns (mean of both orders)",
        *(sum(x) // 2 for x in zip(*rows)),
    )
