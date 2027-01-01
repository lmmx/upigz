"""Estimate prefix dispatch opportunities on C8, preserving every decoder operation."""

import json
from pathlib import Path
import sys
import tempfile

from exposure import change
from rootmix import stages_with_counters
from screen import need

# Observe the original branch stream and alternatives on the same matches.
SHAPES = ["complete", "short_far", "short_far23", "short_far23_seed7"]
GATES = [0, 50, 67, 75, 80, 88]
FALLBACK = ["secondary", "refill", "near", "long"]
EVENTS = ["blocks", "length_slots", "fast", *FALLBACK, "hit_near", "hit_long"]
NAMES = FALLBACK + [f"{s}_{g}_{e}" for s in SHAPES for g in GATES for e in EVENTS]

RUST = r"""
    // Prefix sizes only. No joined entries, table changes or consumption.
    const TESTS:usize=24;
    const BY:usize=9;
    thread_local!{
        static ACTIVE:std::cell::Cell<u32>=const {std::cell::Cell::new(0)};
    }
    fn scope(bits:u32, d:u32,len:usize,main:bool)->[bool;4]{
        let prefix=bits+((d>>8)&15);
        let full=main && d&EXC==0 && prefix<=LB;
        let short=full && len<=64 && (d>>16)>=17;
        let early=short && bits+(d&255)<=23;
        [full,short,early,early && bits<=7]
    }
    fn population(lit:&[u32;LIT_ENOUGH], dist:&[u32;DIST_ENOUGH]){
        let mut lengths=0;
        let mut counts=[0;4];
        for (key,&e) in lit[..1<<LB].iter().enumerate(){
            if e&(LIT|EXC)!=0{continue;}
            lengths+=1;
            let bits=e&255;
            let len=(e>>16) as usize + extra_fast(key as u64,e);
            let d=dist[(key>>bits)&((1<<DB)-1)];
            let fits=scope(bits,d,len,true);
            for i in 0..4 {counts[i]+=usize::from(fits[i]);}
        }
        let mut mask=0;
        MIX.with_borrow_mut(|m|{
            for (j,&count) in counts.iter().enumerate(){
                for (k,cut) in [0,50,67,75,80,88].into_iter().enumerate(){
                    let choice=6*j+k;
                    let start=4+BY*choice;
                    let take=cut==0 || lengths>0 && count*100>=lengths*cut;
                    m[start].push(take);
                    if !take{continue;}
                    mask|=1<<choice;
                    // Count slots, not a predictor estimate for the table builder.
                    m[start+1].count+=lengths as u64;
                    m[start+1].taken+=count as u64;
                }
            }
        });
        ACTIVE.set(mask);
    }
    fn observe_prefix(e:u32, d:u32,len:usize,main:bool,before:u32,dist:usize){
        let fits=scope(e&255,d,len,main);
        let secondary=d&EXC!=0;
        let far=dist>=16;
        let fallback=|s:&mut[Branch]|{
            s[0].push(secondary);
            s[1].push(before<39);
            s[2].push(!far);
            if far{s[3].push(len>64);}
        };
        MIX.with_borrow_mut(|m|{
            fallback(&mut m[..4]);
            let mask=ACTIVE.get();
            for choice in 0..TESTS{
                let j=choice/6;
                let start=4+BY*choice;
                let s=&mut m[start..start+BY];
                if mask>>choice & 1 == 0 {
                    fallback(&mut s[3..7]);
                    continue;
                }
                s[2].push(fits[j]);
                if !fits[j]{
                    fallback(&mut s[3..7]);
                }else if j==0{
                    s[7].push(!far);
                    if far{s[8].push(len>64);}
                }else{
                    assert!(far && len<=64);
                }
            }
        });
    }
"""


def observe(work, root):
    """Compute the predicted hit and branch streams for eligibility by root frequency."""

    def instrument(tok):
        with tok.open("a") as out:
            out.write(RUST)
        for old, new in [
            (
                "                self.tables_opt(&mut b, t)?;",
                "                self.tables_opt(&mut b, t)?;\n                population(&self.lit,&self.dist);",
            ),
            (
                "            if e & EXC != 0 {\n                if e & SUB == 0 {",
                "            let primary_len=e&EXC==0;\n            if e & EXC != 0 {\n                if e & SUB == 0 {",
            ),
            (
                "            if d & EXC != 0 {\n                if d & SUB == 0 {",
                "            let first_d=d;let before_d=bc&255;let length_entry=e;\n            if d & EXC != 0 {\n                if d & SUB == 0 {",
            ),
            (
                "            super::replay::copy_groups::<u16, 16>(buf, o, len, dst);",
                "            observe_prefix(length_entry,first_d,len,primary_len,before_d,dst);\n            super::replay::copy_groups::<u16, 16>(buf, o, len, dst);",
            ),
        ]:
            change(tok, old, new)

    def verify(f, d):
        data = Path(__file__).parent / "data"
        prior = json.loads((data / "c8-mix.json").read_text())[f]
        peek = json.loads((data / "c8-prefix-mix.json").read_text())[f]
        need(d["secondary"] == prior["dist_sub"] and d["refill"] == prior["refill_39"], f)
        need(d["complete_0_fast"] == peek["length_dist_11"], f)
        for s in SHAPES:
            for g in GATES:
                t = {k: d[f"{s}_{g}_{k}"] for k in EVENTS}
                need(t["fast"][1] + t["secondary"][0] == d["secondary"][0], (s, g))
                need(t["secondary"][1] == d["secondary"][1], (s, g))
                need(t["near"][1] + t["hit_near"][1] == d["near"][1], s)
                need(t["long"][1] + t["hit_long"][1] == d["long"][1], s)

    stages_with_counters(work, root, "c8", NAMES, instrument, verify)


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        observe(work, Path(tmp))
