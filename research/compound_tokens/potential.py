"""Count feasible combined distance prefixes in C2 without changing its decoding algorithm."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from exposure import change, ROOT

SCAN = r"""
    #[derive(Default)]
    struct Tally {
        slots: u64,
        accessible: u64,
        fits: u64,
        hits: u64,
        overlap_free: u64,
        changed: u64,
        errors: u64,
        state: u8,
        last: bool,
        last_seen: bool,
    }
    #[derive(Default)]
    struct Counters {
        distances: [u64;16],
        all: u64,
        blocks: u64,
        rows: [Tally; 12],
    }
    std::thread_local! { static STATS: std::cell::RefCell<Counters> = std::cell::RefCell::new(Counters::default()); }
    fn eligible(i:usize,bits:u32,len:usize,prefix:u32,base:u32) -> bool {
        let budget=[4,5,6,7][i/3];
        bits<=budget && prefix<=LB && match i%3 {
           0=>len<=10, 1=>len<=10 && base>=33, _=>base>=33
        }
    }
    fn opportunities(lit:&[u32],dist:&[u32]) {
        STATS.with_borrow_mut(|stats|{
            stats.blocks+=1;
            for (slot,&e) in lit[..1usize<<LB].iter().enumerate() {
                if e & (LIT|EXC|256) != 0 {continue;}
                let len=3+((e>>16)&255) as usize;
                let bits=e&255;
                let d=dist[(slot>>bits)&((1usize<<DB)-1)];
                // Scan every root word. Count the distinct leading length codes
                // separately from all of their repetitions and all feasible hits.
                for (i,row) in stats.rows.iter_mut().enumerate() {
                    if bits<=[4,5,6,7][i/3] && (i%3==2 || len<=10) {
                        row.slots+=1;
                        row.accessible+=u64::from(slot>>bits==0);
                    }
                    if d&EXC==0 && eligible(i,bits,len,bits+((d>>8)&15),d>>16) {
                        row.fits+=1;
                    }
                }
            }
        });
    }
    fn classify(len:usize, dist:usize) {
        STATS.with_borrow_mut(|stats|{
            let i = usize::from(dist>=8)+usize::from(dist>=16)+usize::from(dist>=32);
            let j=usize::from(len>dist)+2*usize::from(len>64);
            stats.distances[4*i+j]+=1;
        });
    }
    fn observe(start:u32,d:u32,len:usize) {
        STATS.with_borrow_mut(|stats| {
            stats.all+=1;
            let simple=start&(EXC|256)==0 && d&EXC==0;
            let bits=start&255;
            let prefix=bits+((d>>8)&15);
            for (i,row) in stats.rows.iter_mut().enumerate() {
                let hit=simple && eligible(i,bits,len,prefix,d>>16);
                row.hits+=u64::from(hit);
                row.overlap_free+=u64::from(hit && len<=32 && d>>16>=33);
                row.changed+=u64::from(row.last_seen && row.last!=hit);
                row.last_seen=true;
                row.last=hit;
                // A single two-bit saturating counter for sensitivity only.
                // It neither models a particular CPU nor updates the price fit.
                row.errors+=u64::from((row.state>=2)!=hit);
                row.state=if hit {(row.state+1).min(3)} else {row.state.saturating_sub(1)};
            }
        });
    }
    pub(super) fn readback() {
        STATS.with_borrow(|stats|{
            eprintln!("dist {:?}",stats.distances);
            for (i,r) in stats.rows.iter().enumerate() {
                eprintln!("scan {} {} {} {} {} {} {} {} {} {}",i,stats.blocks,stats.all,r.accessible,r.slots,r.fits,r.hits,r.overlap_free,r.changed,r.errors);
            }
        })
    }
"""


def collect(work):
    """Parse exact C2 archive data with a side counter and no change to either output lane."""
    dest = work / "prefix-count"
    shutil.copytree(work / "artifacts/c2", dest)
    src = dest / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
        (dec / "tokens.rs", SCAN),
    ]:
        with path.open("a") as f:
            print("\n" + extra, file=f)
    (src / "main.rs").write_text("//! Private diagnostic.\nfn main(){upigz::stages()}\n")
    tok = dec / "tokens.rs"
    old = "let n = self.tables_opt(&mut b, t, &mut widths)?;"
    change(tok, old, old + "opportunities(&self.lit[..],&self.dist[..]);")
    old = "let len = if e & EXC == 0 {"
    change(tok, old, "let start_entry=e;" + old)
    old = "let mut d = dist[(bb & DM) as usize];\n            if d & EXC != 0 {"
    change(tok, old, old.splitlines()[0] + "observe(start_entry,d,len);if d & EXC != 0 {")
    old = "        assert_eq!(pos, raw.len());"
    text = "let dst = (d >> 16) as usize + extra_fast(saved, d);"
    change(tok, text, text + "classify(len,dst);")
    change(stages, old, "        super::tokens::readback();\n" + old)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release"], env=env, cwd=dest, check=True
    )
    result = {
        "columns": "max_bits class blocks matches seed_count slots eligible hits independent changed two_bit_errors".split(),
        "classes": ["length<=10", "length<=10 and base>=33", "base>=33"],
    }
    for name in ("wd-256", "silesia"):
        call = subprocess.run(
            [
                dest / "target/release/upigz",
                work / "corpus" / (name + ".gz"),
                work / "corpus" / (name + ".raw"),
                "0",
            ],
            text=True,
            capture_output=True,
            check=True,
        )
        rows = []
        for line in call.stderr.splitlines():
            if line.startswith("dist "):
                result[name + "-distance"] = json.loads(line[5:])
            if line.startswith("scan "):
                i, *vals = map(int, line.split()[1:])
                rows.append([4 + i // 3, i % 3, *vals])
        assert len(rows) == 12 and "exact " in call.stderr
        result[name] = rows
        assert sum(result[name + "-distance"]) == rows[0][3]
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    collect(Path(sys.argv[1]).resolve())
