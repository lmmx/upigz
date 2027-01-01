"""Count surplus, rewind and live bytes at actual copy sites. Never use these builds for timing."""

from pathlib import Path
import sys
import json
import shutil
import subprocess


def patch(src, dest, tools, paired):
    """Instrument one sequential, checked pass of the prior stage probe."""
    dest.mkdir()
    shutil.copytree(src / "src", dest / "src")
    for f in ("Cargo.toml", "Cargo.lock"):
        shutil.copy(src / f, dest / f)
    dec = dest / "src/decode"
    p = dec / "tokens.rs"
    t = p.read_text()
    assert t.count("buf.copy_within(o - WINDOW..o, 0);") == 2
    t = t.replace(
        "buf.copy_within(o - WINDOW..o, 0);",
        "super::stages::charge(2,4*WINDOW); buf.copy_within(o - WINDOW..o, 0);",
    )
    t = t.replace(
        "self.buf.copy_within(self.o - WINDOW..self.o, 0);",
        "super::stages::charge(2,4*WINDOW); self.buf.copy_within(self.o - WINDOW..self.o, 0);",
    )
    if paired:
        assert t.count("lits.truncate(end);") == 1
        t = t.replace(
            "lits.truncate(end);",
            "lits.truncate(end); super::stages::charge(1,3*(2-n));",
        )
    p.write_text(t)
    p = dec / "replay.rs"
    r = p.read_text()
    if paired:
        first = "let source = at - dist;"
        assert r.count(first) == 2
        fast = "len <= dist || dist >= 64"
        assert r.count("cursor += run;") == 1
        r = r.replace(
            "cursor += run;",
            "super::stages::charge(1,2*(16-run)); super::stages::charge(3,1); cursor += run;",
        )
    else:
        first = "let source = WINDOW.checked_sub(dist).unwrap();"
        assert r.count(first) == 1
        fast = "dist >= W"
    r = r.replace(
        first,
        first
        + """
        let copied=if """
        + fast
        + """ {len.next_multiple_of(64).min(288)}
            else if dist>=8 {len.next_multiple_of(8)} else {len};
        super::stages::charge(0,2*(copied-len)*std::mem::size_of::<T>());
        super::stages::charge(4,1);
        if dist==1 {super::stages::charge(5,(len-1)*std::mem::size_of::<T>());}
        """,
        1,
    )
    assert r.count("*dw = *lw;") == 2
    r = r.replace("*dw = *lw;", "*dw = *lw; super::stages::charge(1,2*(8-lit_run));")
    r = r.replace(
        "buf.copy_within(cur - WINDOW..cur, 0);",
        "super::stages::charge(2,2*WINDOW); buf.copy_within(cur - WINDOW..cur, 0);",
    )
    p.write_text(r)
    h = dest / "research/decode_budget"
    h.mkdir(parents=True)
    shutil.copy(tools / "stages.sh", h)
    stage = (
        (tools / "stages.rs")
        .read_text()
        .replace(
            "/// Checks every",
            """use std::sync::atomic::{AtomicU64, Ordering};
static COUNTS:[AtomicU64;6]=[const{AtomicU64::new(0)};6];
pub(super) fn charge(i:usize,bytes:usize){COUNTS[i].fetch_add(bytes as u64, Ordering::Relaxed);}
fn take(row:&mut [u64;6]){
    for (x,y) in row.iter_mut().zip(&COUNTS){*x+=y.swap(0,Ordering::Relaxed);}
}
/// Checks every""",
        )
    )
    stage = stage.replace("let mut bins =", "let mut costs=[[0u64;6];3];let mut bins =")
    for n, start in enumerate(["let pa =", "let rp =", "let hd ="]):
        stage = stage.replace(start, f"take(&mut costs[{n}]); {start}")
    stage = stage.rstrip().removesuffix("}") + 'println!("{costs:?}");\n}\n'
    (h / "stages.rs").write_text(stage)
    subprocess.run(["bash", h / "stages.sh", dest, dest / "tmp", dest / "probe"], check=True)


def run(work, tools):
    """Collect entire corpora for both releases under both alternative replay schemes."""
    keys = [
        "match_surplus_rw",
        "literal_surplus_rw",
        "rewind_rw",
        "grouped_commands",
        "fast_matches",
        "fill_saved_reads",
    ]
    data = {}
    for arm, path in [("base", "upigz-0.1.5"), ("combo", "combo")]:
        dest = work / ("cost-" + arm)
        patch(work / path, dest, tools, arm == "combo")
        for file in ("wd-256", "silesia"):
            cmd = [dest / "probe", *(work / "corpus" / f"{file}.{x}" for x in ("gz", "raw")), "0"]
            rows = json.loads(subprocess.check_output(cmd, text=True).splitlines()[-1])
            data.setdefault(file, {})[arm] = {
                key: dict(zip(keys, row, strict=True))
                for key, row in zip(("p1", "worker", "striped"), rows, strict=True)
            }
    print(json.dumps(data, indent=2))


if __name__ == "__main__":
    assert __debug__
    run(*map(Path, sys.argv[1:]))
