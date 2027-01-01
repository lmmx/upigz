"""Count contiguous literal-root entries between actual nonliteral roots on the C3 archive."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from exposure import change, ROOT
from screen import need, CORPORA, digest

LOG = r"""
    #[derive(Default)]
    struct Groups {
        count:u64,
        seq:u64,
        n:u64,
        lc:u64,
        hist:[u64;16],
        rolls:[[u64;4];3],
        br:[[[u64;4];4];3]
    }
    std::thread_local! { static G:std::cell::RefCell<Groups> = std::cell::RefCell::new(Groups::default()); }
    fn more(w:u32){
        G.with_borrow_mut(|g|{g.count+=1;g.n+=1;g.lc+=u64::from((w>>8)&3);});
    }
    fn done() {
        G.with_borrow_mut(|g|{
            g.seq+=1;
            let n=g.n as usize;
            g.hist[n.min(15)]+=1;
            for k in 2..=4 {
                let i=k-2;
                // Count k-root turns and the next partial turn, even when there are zero more literals.
                g.rolls[i][0]+=(n/k+1) as u64;
                g.rolls[i][1]+=(n/k) as u64;
                g.rolls[i][2]+=u64::from(n%k>=2);
                g.rolls[i][3]+=u64::from(n%k>=3);
                for j in 0..=n {
                    let hit=j<n;
                    let b=&mut g.br[i][j%k];
                    b[0]+=1; b[1]+=u64::from(hit);
                    b[2]+=u64::from((b[3]>=2)!=hit);
                    b[3]=if hit {(b[3]+1).min(3)}else{b[3].saturating_sub(1)};
                }
            }
            g.n=0;
        });
    }
    pub(super) fn report_runs(){
        G.with_borrow(|g|{
            eprintln!("total {:?}",[g.count,g.seq,g.lc,g.n]);
            eprintln!("hist {:?}",g.hist);
            eprintln!("rolls {:?}",g.rolls);
            eprintln!("br {:?}",g.br);
        });
    }
"""


def collect(work):
    """Observe real compound actions. Do not time the instrumented code."""
    name = "c3"
    dest = work / "literal-run-count"
    shutil.copytree(work / "artifacts" / name, dest)
    src = dest / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    tok = dec / "tokens.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
        (tok, LOG),
    ]:
        with path.open("a") as out:
            print("\n" + extra, file=out)
    (src / "main.rs").write_text("//! Private diagnostic.\nfn main(){upigz::stages()}\n")
    change(tok, "let w = $word;", "let w = $word;more(w);")
    change(
        tok,
        "            let mut saved = bb;\n            consume!(e);",
        "done();let mut saved = bb;\n            consume!(e);",
    )
    old = "        assert_eq!(pos, raw.len());"
    change(stages, old, "        super::tokens::report_runs();\n" + old)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release"], env=env, cwd=dest, check=True
    )
    result = dict(
        ids=(work / "bin" / (name + ".id")).read_text().split(),
        widths=[2, 3, 4],
        rolls=["turns", "all_literal", "partial_with_two_or_more", "partial_with_three"],
        br=["events", "true", "two_bit_errors", "last_state"],
    )
    for f, spec in CORPORA.items():
        inp = work / "corpus" / (f + ".gz")
        raw = work / "corpus" / (f + ".raw")
        need(digest(inp) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], f)
        r = subprocess.run(
            [dest / "target/release/upigz", inp, raw, "0"],
            capture_output=True,
            text=True,
            check=True,
        )
        data = {
            k: json.loads(v)
            for line in r.stderr.splitlines()
            if not line.startswith("exact ")
            for k, v in [line.split(" ", 1)]
        }
        need("exact " in r.stderr and sum(data["hist"]) == data["total"][1], "sequence count")
        for i, br in enumerate(data["br"]):
            need(sum(b[1] for b in br) + data["total"][-1] == data["total"][0], "literal count")
            need(br[0][0] == data["rolls"][i][0], "groups")
        result[f] = data
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    collect(Path(sys.argv[1]).resolve())
