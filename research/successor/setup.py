"""Time the join separately inside the disposable all-chunk diagnostic."""

from pathlib import Path
import shutil, subprocess, sys

src, tools, dest = map(Path, sys.argv[1:])
dest.mkdir()
shutil.copytree(src / "src", dest / "src")
for name in ("Cargo.toml", "Cargo.lock"):
    shutil.copy(src / name, dest / name)
path = dest / "src/decode/tokens.rs"
s = path.read_text()
s = s.replace(
    "let mut root = [0; ROOT];", "let start = std::time::Instant::now(); let mut root = [0; ROOT];"
)
s = s.replace(
    "compose(lit, &mut root);",
    """compose(lit, &mut root);
            let ns = start.elapsed().as_nanos() as u64;
            super::stages::SETUP.fetch_add(ns, std::sync::atomic::Ordering::Relaxed);""",
)
path.write_text(s)
stage = (
    (tools / "stages.rs")
    .read_text()
    .replace(
        "pub fn stages()",
        """pub static SETUP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Measure isolated service.
pub fn stages()""",
    )
    .replace(
        "let mut carry =", "SETUP.store(0,std::sync::atomic::Ordering::Relaxed); let mut carry ="
    )
    .replace(
        "if round == 0 {\n            eprintln!",
        """eprintln!("setup {}", SETUP.load(std::sync::atomic::Ordering::Relaxed));
        if round == 0 {
            eprintln!""",
    )
)
folder = dest / "research/decode_budget"
folder.mkdir(parents=True)
(folder / "stages.rs").write_text(stage)
shutil.copy(tools / "stages.sh", folder)
subprocess.run(["bash", folder / "stages.sh", dest, dest / "stage", dest / "probe"], check=True)
