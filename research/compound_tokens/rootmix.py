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


JOIN_NAMES = """
pair_12 pair_23_after_single leading_1 leading_2_after_single
third_needed third_standalone third_pair_boundary third_length_boundary
first_pure_second_seen second_pure_seen second_would_reach_three first_was_two
""".split()

# Inspect the original singleton table. No token, bit cursor or history mutation.
# Each of the first three ordinary literals needs at most 11 bits, so the last
# peek is available in the initial 56 or more valid bits.
JOINS = r"""
    {
        let width = |a:u32| a & 255;
        let is_lit = |a:u32| a & LIT != 0;
        let length = |a:u32| a & (LIT | EXC) == 0 && (a>>16)<=115;
        let mut root = [0u32;4];
        let mut v = bb;
        let mut phases = 0;
        for a in &mut root {
            *a = lit[(v & LM) as usize];
            if !is_lit(*a){break;}
            v >>= width(*a);
            phases += 1;
        }
        let [a,b,c,d] = root;
        let pair12=phases>=2 && width(a)+width(b)<=11;
        let pair23=phases>=3 && !pair12 && width(b)+width(c)<=11;
        let lead1=phases==1 && length(b) && width(a)+width(b)<=11;
        let lead2=phases==2 && !pair12 && length(c) && width(b)+width(c)<=11;
        let need3=phases>=3 && !pair23;
        record(24,pair12);
        record(25,pair23);
        record(26,lead1);
        record(27,lead2);
        record(28,need3);
        if need3 {
            let paired=width(c)+width(d)<=11 && is_lit(d);
            let joined=width(c)+width(d)<=11 && length(d);
            record(29,!paired && !joined);
            record(30,paired);
            record(31,joined);
        }
        let pure1=phases>0 && !lead1;
        record(32,pure1);
        if pure1 {
            let pure2=phases>=2 && !pair12 && !lead2;
            record(33,pure2);
            if pure2 {record(34,pair23);}
            record(35,pair12);
        }
    }
"""


def stages_with_counters(work, root, arm, names, instrument, verify, kib=256):
    """Add counters using unique markers in a private binary and check complete output and CRC."""
    shutil.copytree(work / "artifacts" / arm, root, dirs_exist_ok=True)
    src = root / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    tok = dec / "tokens.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    if kib != 256:
        change(stages, "256 << 10", f"{kib} << 10")
    log = LOG.replace(";24]", f";{len(names)}]")
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
        (tok, log),
    ]:
        with path.open("a") as out:
            print("\n" + extra, file=out)
    (src / "main.rs").write_text("//! Private diagnostic.\nfn main(){upigz::stages()}\n")
    instrument(tok)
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
            names[int(k)]: json.loads(v)
            for line in proc.stderr.splitlines()
            if not line.startswith("exact ")
            for k, v in [line.split(" ", 1)]
        }
        need("exact " in proc.stderr and len(data) == len(names), f)
        verify(f, data)
        result[f] = data
    print(json.dumps(result, indent=2))


def observe(work, root, arm, joins=False):
    """Count windows in the unmodified C8 turns."""
    names = NAMES + JOIN_NAMES if joins else NAMES

    def instrument(tok):
        for old, add in [
            (
                "            let mut saved = bb;\n            consume!(e);",
                "let first_width=e&255;record(0,e&LIT!=0);" + (JOINS if joins else ""),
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
            (
                "            let mut d = dist[(bb & DM) as usize];\n            if d & EXC != 0 {",
                None,
            ),
        ]:
            if add is None:
                change(tok, old, old.replace("];\n", "];\n" + MATCH))
            else:
                change(tok, old, add + old)

    def verify(f, data):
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
        if joins:
            need(data["pair_12"][1] == data["first_pair_fits"][1], "pair census")
            need(
                data["third_needed"][1] + data["pair_23_after_single"][1] == data["lit3"][1],
                "third",
            )
            need(sum(data[s][1] for s in JOIN_NAMES[5:8]) == data["third_needed"][1], "third split")
            need(
                data["second_would_reach_three"][1] == data["pair_23_after_single"][1],
                "second pair",
            )

    stages_with_counters(work, root, arm, names, instrument, verify)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm")
    p.add_argument("--joins", action="store_true")
    a = p.parse_args()
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        observe(a.work.resolve(), Path(tmp), a.arm, a.joins)
