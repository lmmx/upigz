"""Count symbol, refill and prefix choices on C8's actual release turns, outside timing."""

import argparse
import json
from pathlib import Path
import os
import shutil
import subprocess
import tempfile

from exposure import change, ROOT
from screen import need, CORPORA, digest
from turns import EXTRA

# Keep only the two-bit proxy, no PMU inference.
BRANCH = EXTRA[: EXTRA.index("    #[derive(Default)]\n    struct Mix")]
NAMES = """
lit1 lit2 lit3 sub_or_eob_or_invalid
dist_sub refill_39 refill_ordinary_39 refill_ordinary_32 refill_precise
unconditional_except_bare_root unconditional_after_any_literal
length_root length_and_extra_in_root dist_root_and_extra
one_literal_before_length two_literals_before_length
refill_when_bare refill_when_one refill_when_two
extra_in_length extra_in_distance
first_pair_fits second_pair_fits first_literal_and_length
""".split()
LOG = (
    BRANCH
    + r"""
    thread_local! {
        static MIX:std::cell::RefCell<[Branch;24]> = std::cell::RefCell::new([Branch::default();24]);
    }
    fn record(i:usize,hit:bool){MIX.with_borrow_mut(|m|m[i].push(hit));}
    pub(super) fn print_mix(){
        MIX.with_borrow(|m|for (i,b) in m.iter().enumerate(){
            eprintln!("{} {:?}",i,[b.count,b.taken,b.changed,b.miss]);
        });
    }
"""
)
MATCH = r"""
    let count=bc&255;
    let n=o-WINDOW;
    let secondary=d&EXC!=0;
    let total=if secondary{28}else{d&255};
    record(4,secondary);
    record(5,count<39);
    if !secondary{record(6,count<39);record(7,count<32);}
    record(8,count<total+11);
    record(9,n!=0||!root);
    record(10,n!=0);
    record(11,root);
    record(12,root && e&255<=11);
    record(13,!secondary && total<=8);
    record(14,n==1);
    record(15,n==2);
    assert!(n<3);
    record(16+n,count<39);
    record(19,(e&255)>((e>>8)&15));
    if !secondary{record(20,(d&255)>((d>>8)&15));}
    if n==1 { record(23,root && (e&255)+first_width<=11); }
"""


def observe(work, root, arm):
    """Add counters using unique markers in a private binary and check complete output and CRC."""
    shutil.copytree(work / "artifacts" / arm, root, dirs_exist_ok=True)
    src = root / "src"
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
    for old, add in [
        (
            "            let mut saved = bb;\n            consume!(e);",
            "let first_width=e&255;record(0,e&LIT!=0);",
        ),
        (
            "                if e & LIT != 0 {\n                    let l = (e >> 16) as u8;\n                    e = lit[(bb & LM) as usize];\n                    saved = bb;",
            "let second_width=e&255;record(1,e&LIT!=0);if e&LIT!=0 {record(21,first_width+second_width<=11);}",
        ),
        (
            "                    if e & LIT != 0 {\n                        let l = (e >> 16) as u8;",
            "record(2,e&LIT!=0);if e&LIT!=0 {record(22,second_width+(e&255)<=11);}",
        ),
        (
            "            if e & EXC != 0 {\n                if e & SUB == 0 {",
            "let root=e&EXC==0; record(3,!root);",
        ),
        ("            let mut d = dist[(bb & DM) as usize];\n            if d & EXC != 0 {", None),
    ]:
        if add is None:
            change(tok, old, old.replace("];\n", "];\n" + MATCH))
        else:
            change(tok, old, add + old)
    old = "        assert_eq!(pos, raw.len());"
    change(stages, old, "        super::tokens::print_mix();\n" + old)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release"], env=env, cwd=root, check=True
    )
    result = dict(
        ids=(work / "bin" / (arm + ".id")).read_text().split(),
        columns=["calls", "true", "transitions", "two_bit_misses"],
    )
    for f, spec in CORPORA.items():
        inp = work / "corpus" / (f + ".gz")
        raw = work / "corpus" / (f + ".raw")
        need(digest(inp) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], f)
        proc = subprocess.run(
            [root / "target/release/upigz", inp, raw, "0"],
            capture_output=True,
            text=True,
            check=True,
        )
        data = {
            NAMES[int(k)]: json.loads(v)
            for line in proc.stderr.splitlines()
            if not line.startswith("exact ")
            for k, v in [line.split(" ", 1)]
        }
        need("exact " in proc.stderr and len(data) == 24, f)
        need(data["lit1"][1] == data["lit2"][0] and data["lit2"][1] == data["lit3"][0], "chain")
        need(
            data["refill_39"][0]
            == sum(data["refill_when_" + s][0] for s in ("bare", "one", "two")),
            "coverage",
        )
        need(
            data["refill_precise"][1]
            <= data["refill_39"][1]
            <= data["unconditional_except_bare_root"][1],
            "refill",
        )
        result[f] = data
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm")
    a = p.parse_args()
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        observe(a.work.resolve(), Path(tmp), a.arm)
