"""Count actual C2 hot entries, contiguous bit coverage, replay commands and prefix cost.

A private instrumented build, separate from all screen binaries. Its extra counters invalidate
first-pass times. Only the baseline prefix timing and the frequency counts are used.
"""

import argparse
from pathlib import Path
import json
import os
import shutil
import subprocess
from statistics import median

ROOT = Path(__file__).resolve().parents[2]

COUNTERS = r"""
std::thread_local! {
    static COUNTS: std::cell::RefCell<[u64; 40]> = const { std::cell::RefCell::new([0; 40]) };
}
pub(super) fn report() {
    COUNTS.with_borrow(|c| eprintln!("coverage {c:?}"));
}
"""
DIST = r"""
            COUNTS.with_borrow_mut(|c| {
                c[0]+=1;
                if first_entry & EXC != 0 { c[1]+=1; return; }
                let lead=((first_entry>>8)&1) as usize;
                c[2+lead]+=1;
                if d & EXC != 0 { c[4+lead]+=1; return; }
                let bits=(first_entry&255)+((d>>8)&15);
                let take=(first_entry&255)+(d&255);
                let n=6+lead*12;
                for i in 0..6u32 {
                    c[n+i as usize]+=u64::from(bits<=8+i);
                    c[n+6+i as usize]+=u64::from(take<=8+i);
                }
                if bits<=11 && len<=130 { c[30+lead]+=1; }
                if bits<=11 && len<=10 { c[32+lead]+=1; }
                if bits<=11 && take<=21 { c[34+lead]+=1; }
                if bits<=11 && (first_entry&255)<=5 { c[36+lead]+=1; }
            });
"""
REPLAY = r"""
                let mut joint = [0usize; 24];
                let mut o=0;
                let mut lp=0;
                for &cmd in &tok.cmds {
                    if cmd >= replay::LIT_ONLY_TAG {
                        let n=(cmd&replay::MAX_LIT_ONLY) as usize;
                        lp+=n;
                        o+=n;
                        joint[0]+=1;
                        continue
                    }
                    let n=(cmd>>23) as usize;
                    let len=(((cmd>>15)&255)+3) as usize;
                    let d=((cmd&32767)+1) as usize;
                    joint[1]+=1;
                    if o<WINDOW {
                        joint[2]+=1;
                        joint[3]+=usize::from(d>o+n);
                    } else if o+322<=tok.out_len && lp+8<=tok.lits.len() {
                        joint[4]+=1;
                        let bucket=if n==0 {0} else if n<=8 {1} else if n<=16 {2} else if n<=32 {3} else {4};
                        joint[5+bucket]+=1;
                        for (idx,max_run) in [8,16,32].into_iter().enumerate() {
                            if n<=max_run && d>=32 && len<=64 {joint[10+idx]+=1;}
                            if n<=max_run && (d>=32 || len<=d) && len<=64 {joint[13+idx]+=1;}
                            if n<=max_run && (d>=16 || len<=d) && len<=32 {joint[16+idx]+=1;}
                        }
                        joint[19]+=usize::from(n>32 && d>=32);
                        joint[20]+=usize::from(len>64);
                        joint[21]+=usize::from(d<32);
                        joint[22]+=usize::from(d<len);
                    } else {joint[23]+=1;}
                    lp+=n;
                    o+=n+len;
                }
                assert_eq!((o,lp),(tok.out_len,tok.lits.len()));
                eprintln!("joint {joint:?}");
"""


def change(file, old, new):
    """Patch a unique marker in a disposable diagnostic build."""
    s = file.read_text()
    assert s.count(old) == 1, old
    file.write_text(s.replace(old, new))


def build(work, arm):
    """Instrument one exact archive and compile outside the checkout."""
    dest = work / ("exposure-" + arm)
    shutil.copytree(work / "artifacts" / arm, dest)
    src = dest / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
    ]:
        with path.open("a") as f:
            print("\n" + extra, file=f)
    (src / "main.rs").write_text("//! Private diagnostic.\nfn main(){upigz::stages()}\n")
    if arm == "c2":
        tok = dec / "tokens.rs"
        with tok.open("a") as f:
            f.write(COUNTERS)
        change(
            tok,
            "            let len = if e & EXC == 0 {",
            "            let first_entry=e; let len = if e & EXC == 0 {",
        )
        old = "            let mut d = dist[(bb & DM) as usize];\n            if d & EXC != 0 {"
        change(tok, old, old.splitlines()[0] + DIST + "if d & EXC != 0 {")
        change(
            stages,
            "        assert_eq!(pos, raw.len());",
            "        super::tokens::report();\n        assert_eq!(pos, raw.len());",
        )
        change(
            stages,
            "                for &cmd in &tok.cmds {",
            REPLAY + "                for &cmd in &tok.cmds {",
        )
    else:
        replay = dec / "replay.rs"
        for marker, insert in [
            ("// Phase 1: early chunk prefix", "let stamp=std::time::Instant::now();"),
            ("// Phase 2: a full window", "let prefix=stamp.elapsed().as_nanos();"),
            ("// Phase 3: exact tail loop", "let middle=stamp.elapsed().as_nanos();"),
            (
                "    Ok(h.finalize())\n}\n\n#[inline]\nfn flush_and_rewind",
                '    eprintln!("split {prefix} {middle} {}", stamp.elapsed().as_nanos());',
            ),
        ]:
            change(replay, marker, insert + "\n" + marker)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release"], env=env, cwd=dest, check=True
    )
    return dest / "target/release/upigz"


def collect(work):
    """Summarize hot compound entries and measured baseline replay phases."""
    result = {}
    for arm in ["c2", "base"]:
        prog = build(work, arm)
        for name in ["wd-256", "silesia"]:
            count = 0 if arm == "c2" else 6
            call = subprocess.run(
                [
                    prog,
                    work / "corpus" / (name + ".gz"),
                    work / "corpus" / (name + ".raw"),
                    str(count),
                ],
                text=True,
                capture_output=True,
                check=True,
            )
            lines = call.stderr.splitlines()
            entry = result.setdefault(name, {})
            if arm == "c2":
                coverage = [json.loads(l[9:]) for l in lines if l.startswith("coverage ")]
                assert len(coverage) == 1
                entry["hot"] = coverage[0]
                rows = [json.loads(l[6:]) for l in lines if l.startswith("joint ")]
                entry["joint"] = [sum(col) for col in zip(*rows, strict=True)]
                entry["chunks"] = len(rows)
            else:
                rows = [list(map(int, l.split()[1:])) for l in lines if l.startswith("split ")]
                n = entry["chunks"]
                assert len(rows) == (count + 1) * n
                times = []
                for i in range(1, count + 1):
                    a, b, c = [sum(col) for col in zip(*rows[n * i : n * (i + 1)], strict=True)]
                    times.append([a, b - a, c - b])
                entry["phase_ns"] = times
                entry["median_phase_ms"] = [
                    round(median(col) / 1e6, 4) for col in zip(*times, strict=True)
                ]
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    collect(p.parse_args().work.resolve())
