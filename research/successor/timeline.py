"""Stamp the live dependency chain in a disposable build. No scheduler changes."""

from pathlib import Path
import shutil, subprocess, sys, os

src, dest = map(Path, sys.argv[1:3])
dest.mkdir()
shutil.copytree(src / "src", dest / "src")
for f in ("Cargo.toml", "Cargo.lock", "README.md"):
    shutil.copy(src / f, dest / f)
p = dest / "src/decode/stream.rs"
s = p.read_text()
s += """
use std::sync::{OnceLock,atomic::{AtomicU64, Ordering}};
use std::time::Instant;
static START: OnceLock<Instant> = OnceLock::new();
#[repr(align(128))]
struct Row([AtomicU64;9]);
static TRACE:[Row;512]=[const {Row([const {AtomicU64::new(0)};9])};512];
fn mark(k:u64,step:usize){
    let t=START.get().unwrap().elapsed().as_nanos() as u64;
    TRACE[k as usize].0[step].store(t,Ordering::Relaxed);
}
"""


def sub(old, new, n=1):
    """Require the expected number of instrumentation sites."""
    global s
    assert s.count(old) == n, old
    s = s.replace(old, new)


sub(
    "let mut used_pipeline = false;",
    "START.set(Instant::now()).unwrap(); let mut used_pipeline = false;",
)
sub(
    "let mut st = shared.into_inner().unwrap();",
    """let mut st = shared.into_inner().unwrap();
    assert_eq!(st.recoveries,0);
    for row in &TRACE[..st.kept] {
        eprintln!("{:?}",row.0.each_ref().map(|x|x.load(Ordering::Relaxed)));
    }""",
)
sub(
    "Work::Start(start, stop, mut tok, phi_opt) => {",
    """Work::Start(start, stop, mut tok, phi_opt) => {
        let idx=s.binary_search(&start).unwrap() as u64;
        mark(idx,0);""",
)
sub(
    "let mut st = shared.lock().unwrap();\n                    // (it is no longer",
    "mark(idx,1); let mut st = shared.lock().unwrap();\n                    // (it is no longer",
)
sub(
    "if let Err(e) = chunk.tok.finalize_cmds()",
    "mark(self.seq,2); if let Err(e) = chunk.tok.finalize_cmds()",
)
sub("self.seq += 1;", "mark(self.seq,3); self.seq += 1;")
sub("Work::Replay(r, mut out) => {", "Work::Replay(r, mut out) => {mark(r.seq,4);")
sub(
    "let mut st = shared.lock().unwrap();\n                    return_tok(&mut st.toks, r.tok",
    "mark(r.seq,5); let mut st = shared.lock().unwrap();\n                    return_tok(&mut st.toks, r.tok",
    2,
)
sub("let wrote = sink.write_all", "mark(job.seq,6); let wrote = sink.write_all")
sub(
    "CallerTask::HeadReplay(r) => {", "CallerTask::HeadReplay(r) => { mark(r.seq,8); mark(r.seq,4);"
)
sub("st.written += 1;", "mark(st.written,7); st.written += 1;", 2)
p.write_text(s)
(dest / "src/main.rs").write_text("""//! Single-call timeline diagnostic.
fn main(){
    let a:Vec<_>=std::env::args().collect();
    let input=upigz::Input::open(&a[1]).unwrap();
    upigz::Decoder::new().threads(a[2].parse().unwrap()).decode_to(&input,std::io::stdout().lock()).unwrap();
}""")
subprocess.run(
    ["cargo", "build", "--locked", "--release", "--offline"],
    cwd=dest,
    env={**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"},
    check=True,
)
