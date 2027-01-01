"""Compare actual fused words and events to the independent C8 census at all production cuts."""

import json
from pathlib import Path
import argparse
import tempfile

from exposure import change
from rootmix import stages_with_counters
from screen import need

NAMES = [
    "selection",
    "lengths",
    "hits",
    "overlap",
    "max_width",
    "max_length",
    "max_distance",
    "two_leads",
    "min_distance",
]
CHECK = r"""
    fn check_word(dec:&TokenDecoder,joined:bool) {
        let snapshot=joined.then(||dec.joined_roots());
        record(0,joined);
        let mut slots=0u32;
        let mut eligible=0u32;
        for (key,&single) in dec.lit.iter().enumerate(){
            let got=snapshot.as_ref().map_or(single,|t|t[key]);
            if key>=1<<LB || single&(EXC|LIT)!=0 {
                assert_eq!(got,single);
                continue;
            }
            slots+=1;
            let a=single&63;
            let len=(single>>16)as usize+extra(key as u64,single);
            let tail=key>>a;
            let d=dec.dist[tail&255];
            let dw=(d>>8)&15;
            let total=a+(d&63);
            let fits=d&EXC==0 && a+dw<=11 && total<=23 && len<=64 && d>>16>=17;
            if joined{record(1,fits);}
            eligible+=u32::from(fits);
            if !fits || !joined{
                assert_eq!(got,single);
                continue;
            }
            assert_eq!(got & (JOIN|LIT),JOIN);
            assert_eq!(1+((got>>24)&63) as usize,len);
            assert_eq!(got&255,total);
            assert_eq!((got>>8)&15,a+dw);
            // Same root, low extras, high extras, two alternating suffixes,
            // and nonzero garbage beyond the consumed bits.
            for rest in [0u64,0xaaaa_aaaa_aaaa_a800,0x5555_5555_5555_5000,u64::MAX<<11]{
                let v=(key as u64)|rest;
                let original=dec.dist[((v>>a)&255)as usize];
                assert_eq!(original,d);
                let expected=(d>>16)as usize+extra(v>>a,d);
                let actual=17+((got>>9)&0x7ff8)as usize+extra_fast(v,got&0xfff);
                assert_eq!(actual,expected);
                assert!((17..=32768).contains(&actual));
            }
        }
        assert_eq!(joined,slots!=0 && eligible*5>=slots*4);
    }
"""
HIT = r"""
    record(2,true);
    record(3,len>dst);
    record(4,e&255==23);
    record(5,len==64);
    record(6,dst==32768);
    record(7,o==WINDOW+2);
    record(8,dst==17);
"""


def check(work, arm, root, kib=256):
    """Validate all primary and secondary words before each checked block is decoded."""
    prior = json.loads((Path(__file__).parent / "data/c8-joint-mix.json").read_text())

    def instrument(tok):
        with tok.open("a") as file:
            file.write(CHECK)
        mark = "let joined = self.tables_opt(&mut b, t)?;"
        change(tok, mark, mark + " check_word(self,joined);")
        mark = "debug_assert!((3..=64).contains(&len) && (17..=WINDOW).contains(&dst));"
        change(tok, mark, mark + HIT)

    def verify(f, actual):
        want = prior[f]
        for label, key in [("selection", "blocks"), ("lengths", "length_slots"), ("hits", "fast")]:
            ref = want["short_far23_80_" + key]
            if key == "fast":
                need(actual[label][0] == actual[label][1] == ref[1], f)
            else:
                need(actual[label][:2] == ref[:2], f)

    stages_with_counters(work, root, arm, NAMES, instrument, verify, kib)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("arm")
    parser.add_argument("--kib", type=int, choices=[256, 1024], default=256)
    args = parser.parse_args()
    work = args.work.resolve()
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        check(work, args.arm, Path(tmp), args.kib)
