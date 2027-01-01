"""Measure match granularity, branch mix and issue counts on the confirmed C3 token pass."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from exposure import change, ROOT
from screen import need, digest, CORPORA

EXTRA = r"""
    #[derive(Default,Copy,Clone)]
    struct Branch {
        count: u64,
        taken: u64,
        changed: u64,
        miss: u64,
        last: bool,
        state: u8,
    }
    impl Branch {
        fn push(&mut self,hit:bool) {
            self.taken+=u64::from(hit);
            self.changed+=u64::from(self.count>0 && self.last!=hit);
            self.last=hit;
            self.count+=1;
            self.miss+=u64::from((self.state>=2)!=hit);
            self.state=if hit {(self.state+1).min(3)} else {self.state.saturating_sub(1)};
        }
    }
    #[derive(Default)]
    struct Mix {
        branches:[Branch; 24],
        groups:[u64; 5],
        crossing:[u64; 5],
        checks:[[Branch; 4]; 5],
        live:u64,
        stream:[u64; 16],
        matches:[u64; 4],
    }
    std::thread_local! { static COUNTS:std::cell::RefCell<Mix> = std::cell::RefCell::new(Mix::default()); }
    fn turn(index:usize,hit:bool){
        COUNTS.with_borrow_mut(|m|m.branches[index].push(hit));
    }
    fn report_match(len:usize,dist:usize,run:u32,x:usize){
        COUNTS.with_borrow_mut(|m|{
            let cls=usize::from(dist>=8)+usize::from(dist>=16)+usize::from(dist>=32);
            m.matches[cls]+=1;
            m.branches[3].push(dist<16);
            m.branches[4].push(run==0);
            m.branches[5].push(len<=dist);
            m.branches[6].push(len<=16 && dist>=16);
            m.branches[7].push(len<=32 && dist>=16);
            for (i,k) in [16,32,48,64].into_iter().enumerate(){
                m.branches[8+i].push(len<=k || dist<16);
                m.branches[12+i].push(len>k && dist<16);
            }
            if dist>=16 {
                m.live+=len as u64;
                let offset=2*(x%32);
                let source=2*((x+WINDOW-dist)%32);
                for (i,k) in [16,32,48,64,128].into_iter().enumerate(){
                    m.branches[16+i].push(len>k);
                    let n=(k+len.saturating_sub(k).div_ceil(64)*64).min(288);
                    for j in 0..4 {
                        let done=k+j*64;
                        if done>=258 {break;}
                        m.checks[i][j].push(len>done);
                        if len<=done {break;}
                    }
                    m.groups[i]+=n as u64;
                    m.crossing[i]+=((offset+2*n).div_ceil(64)+(source+2*n).div_ceil(64)) as u64;
                }
                if len>32 {m.branches[21].push(len>96);}
                if len>64 {m.branches[22].push(len>128);}
            }
            m.stream[(len.saturating_sub(1)/16).min(15)]+=1;
        });
    }
    pub(super) fn report() {
        COUNTS.with_borrow(|m|{
            for (i,br) in m.branches.iter().enumerate(){
                eprintln!("branch{} {:?}",i,[br.count,br.taken,br.changed,br.miss]);
            }
            for (i,b) in m.checks.iter().enumerate() {
                eprintln!("loop{} {:?}", i,b.map(|v| [v.count,v.taken,v.changed,v.miss]));
            }
            eprintln!("symbols {:?}",m.groups);
            eprintln!("line_extents {:?}",m.crossing);
            eprintln!("live {}",m.live);
            eprintln!("lengths {:?}",m.stream);
            eprintln!("distances {:?}",m.matches);
        });
    }
"""


def collect(work):
    """Collect static costs for future choices with all checked cuts of C3."""
    dest = work / "turn-mix"
    shutil.copytree(work / "artifacts/c3", dest)
    src = dest / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    tok = dec / "tokens.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
        (tok, EXTRA),
    ]:
        with path.open("a") as out:
            print("\n" + extra, file=out)
    (src / "main.rs").write_text("//! Private diagnostic.\nfn main(){upigz::stages()}\n")
    for marker, code in [
        (
            "if e & LIT != 0 {\n                let first = e;",
            "turn(0,e&LIT!=0);turn(23,e&LIT!=0 && lit[(bb.wrapping_shr(e)&LM) as usize]&LIT!=0);",
        ),
        ("if e & LIT != 0 {\n                    let second = e;", "turn(1,e&LIT!=0);"),
        ("let len = if e & EXC == 0 {", "turn(2,e&EXC!=0);"),
        ("while lit_run > MAX_LIT_RUN {", "report_match(len,dst,lit_run,x+o-WINDOW);"),
    ]:
        change(tok, marker, code + marker)
    old = "        assert_eq!(pos, raw.len());"
    change(stages, old, "        super::tokens::report();\n" + old)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release"], env=env, cwd=dest, check=True
    )
    result = dict(
        ids=(work / "bin/c3.id").read_text().split(),
        widths=[16, 32, 48, 64, 128],
        columns=["events", "true", "transition", "two_bit_miss"],
    )
    for name, spec in CORPORA.items():
        inp = work / "corpus" / (name + ".gz")
        raw = work / "corpus" / (name + ".raw")
        need(digest(inp) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], name)
        r = subprocess.run(
            [dest / "target/release/upigz", inp, raw, "0"],
            capture_output=True,
            text=True,
            check=True,
        )
        values = {
            k: json.loads(v)
            for line in r.stderr.splitlines()
            if not line.startswith("exact ")
            for k, v in [line.split(" ", 1)]
        }
        need(
            "exact " in r.stderr
            and sum(values["distances"]) == sum(values["lengths"]) == values["branch3"][0],
            "match totals",
        )
        need(sum(values["distances"][2:]) == values["branch16"][0], "eligible")
        result[name] = values
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    collect(Path(sys.argv[1]).resolve())
