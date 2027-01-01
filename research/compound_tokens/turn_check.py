"""Compare every hot turn and token reserve with #100 at the measured cuts, outside timing."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from exposure import ROOT, change
from screen import CORPORA, digest, need
from stripe_check import LEDGER

TRACE = r"""
type Turn=(usize,u64,u32,usize,u32);
std::thread_local!{
    static TURNS:std::cell::RefCell<Vec<Turn>>=const{std::cell::RefCell::new(Vec::new())};
}
fn turn(pos: usize, bb:u64, bc:u32, o:usize, lit_run:u32) {
    TURNS.with_borrow_mut(|a|a.push((pos,bb,bc&255,o,lit_run)));
}
pub(super) fn take_turns()->Vec<Turn>{
    TURNS.with_borrow_mut(std::mem::take)
}
"""

INIT = r"""
    use super::{baseline as old, tokens as new};
    let mut dec = old::TokenDecoder::try_new().unwrap();
    let mut ring = old::RingLinear::try_new().unwrap();
    let mut oracle = TokenStream::default();
    let mut window = Box::new([0u16;WINDOW]);
    let mut counts=[0usize;6];
"""

COMPARE = r"""
            dec.start(&input,pair[0],pair[1], &mut oracle,&mut ring,&mut window).unwrap();
            let (a,b)=(old::take_turns(),new::take_turns());
            if a!=b {
                let j=a.iter().zip(&b).position(|(x,y)|x!=y).unwrap_or(a.len().min(b.len()));
                panic!("chunk {i} turn {j}: {:?} vs {:?}", a.get(j), b.get(j));
            }
            let requests=old::take_requests();
            assert_eq!(requests,new::take_requests(),"reserve in chunk {i}");
            assert!(window==phi && oracle.lits==tok.lits && oracle.cmds==tok.cmds);
            let summary=|t:&TokenStream| (t.out_len,t.end_bitpos,t.blocks,t.pending_lit_run,t.finished,
                                          t.lits.capacity(),t.cmds.capacity());
            assert_eq!(summary(&oracle),summary(&tok));
            counts[0]+=1;
            counts[1]+=tok.blocks;
            counts[2]+=a.len();
            counts[3]+=requests.len();
            counts[4]+=tok.lits.len();
            counts[5]+=tok.cmds.len();
            oracle.finalize_cmds().unwrap();
"""


def check(work, name, root):
    """Collect positional transcripts one chunk at a time and compare them in process."""
    shutil.copytree(work / "artifacts" / name, root, dirs_exist_ok=True)
    dec = root / "src/decode"
    stage = dec / "stages.rs"
    original = dec / "baseline.rs"
    variant = dec / "tokens.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stage)
    shutil.copy(work / "artifacts/base/src/decode/tokens.rs", original)
    with (root / "src/lib.rs").open("a") as out:
        print("\npub use decode::stages::stages;", file=out)
    with (dec / "mod.rs").open("a") as out:
        print("\nmod baseline;\npub mod stages;", file=out)
    (root / "src/main.rs").write_text("//! Private trace.\nfn main(){upigz::stages()}\n")
    for source in [original, variant]:
        with source.open("a") as out:
            print(LEDGER + TRACE, file=out)
        mark = "fn reserve_stripe(lits: &mut Vec<u8>, cmds: &mut Vec<u32>) -> Result<(), Err> {"
        change(
            source,
            mark,
            mark
            + " REQUESTS.with_borrow_mut(|v| v.push([lits.len(),lits.capacity(),cmds.len(),cmds.capacity()]));",
        )
    mark = "                    let mut saved = bb;\n                    consume!(e);"
    change(original, mark, "turn(pos,bb,bc,o,lit_run);" + mark)
    mark = "            let buf = &mut history[x..x + WINDOW + LIN_OUT_MARGIN];"
    change(variant, mark, "turn(b.inp.len()-inp.len(),bb,bc,x+WINDOW,lit_run);" + mark)
    for mark, extra in [
        ("    let mut tok = TokenStream::default();", INIT),
        ("            tok.finalize_cmds().unwrap();", COMPARE),
        ("        assert_eq!(pos, raw.len());", 'eprintln!("matched {counts:?}");'),
    ]:
        change(stage, mark, extra + mark)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--profile", "checked"],
        env=env,
        cwd=root,
        check=True,
    )
    for arm in ("base", name):
        print(arm, (work / "bin" / (arm + ".id")).read_text().strip())
    print(
        "file chunks blocks fast_turns stripe_reserves live_literals live_commands_before_finalization"
    )
    for file, spec in CORPORA.items():
        inp = work / "corpus" / (file + ".gz")
        raw = work / "corpus" / (file + ".raw")
        need(digest(inp) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], file)
        proc = subprocess.run(
            [root / "target/checked/upigz", inp, raw, "0"], capture_output=True, text=True
        )
        need(proc.returncode == 0, proc.stderr)
        status, oracle = proc.stderr.splitlines()
        need(
            oracle.startswith(f"exact {spec['decoded_bytes']} bytes,")
            and status.startswith("matched "),
            oracle,
        )
        print(file, status[8:])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    args = p.parse_args()
    for arm in args.arms:
        with tempfile.TemporaryDirectory(dir=args.work) as tmp:
            check(args.work.resolve(), arm, Path(tmp))
