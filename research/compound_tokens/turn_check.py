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


REFILL = r"""
            assert_eq!(a.len(),b.len(),"slide count {i}");
            for (j, (&reference,&observed)) in a.iter().zip(&b).enumerate() {
                if reference!=observed {
                    let (pos,bb,bc,o,pending)=observed;
                    assert!(bc<56 && input.len()-pos>=15);
                    let word=u64::from_le_bytes(input[pos..pos+8].try_into().unwrap());
                    let after=(pos+7-((bc>>3)&7)as usize,bb|(word<<bc),bc|56,o,pending);
                    assert_eq!(after,reference,"any difference besides one refill, {i} {j}");
                    counts[6]+=1;
                }
            }
"""


def check(work, name, root, rewinds=False, refills=False, kib=256):
    """Collect positional transcripts one chunk at a time and compare them in process."""
    shutil.copytree(work / "artifacts" / name, root, dirs_exist_ok=True)
    dec = root / "src/decode"
    stage = dec / "stages.rs"
    original = dec / "baseline.rs"
    variant = dec / "tokens.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stage)
    if kib != 256:
        change(stage, "256 << 10", f"{kib} << 10")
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
    if rewinds:
        # Compare every actual history slide including the physical tail, even
        # if a pool is already large enough to avoid a new allocation.
        for path, expected in [(original, 2), (variant, 1)]:
            code = path.read_text()
            mark = "retired += o - WINDOW;"
            need(code.count(mark) == expected, "rewind marker")
            path.write_text(code.replace(mark, "turn(pos,bb,bc,o,lit_run);" + mark))
        mark = "retired += ring.o - WINDOW;"
        change(variant, mark, "turn(b.pos,b.bb,b.bc,ring.o,lit_run);" + mark)
    else:
        mark = "                    let mut saved = bb;\n                    consume!(e);"
        change(original, mark, "turn(pos,bb,bc,o,lit_run);" + mark)
        mark = "            let buf = &mut history[x..x + WINDOW + LIN_OUT_MARGIN];"
        change(variant, mark, "turn(b.inp.len()-inp.len(),bb,bc,x+WINDOW,lit_run);" + mark)
    init, compare = INIT, COMPARE
    if refills:
        need(rewinds, "refill comparison requires --rewinds")
        init = INIT.replace("0usize;6", "0usize;7")
        compare = (
            COMPARE[: COMPARE.index("            if a!=b")]
            + REFILL
            + COMPARE[COMPARE.index("            let requests=") :]
        )
    for mark, extra in [
        ("    let mut tok = TokenStream::default();", init),
        ("            tok.finalize_cmds().unwrap();", compare),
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
        "file chunks blocks",
        "rewinds" if rewinds else "fast_turns",
        "stripe_reserves live_literals live_commands_before_finalization"
        + (" single_refill_changes" if refills else ""),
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
    p.add_argument(
        "--rewinds",
        action="store_true",
        help="compare every history rewind instead of every fast turn",
    )
    p.add_argument(
        "--refills",
        action="store_true",
        help="verify and count a single release refill at a rewind",
    )
    p.add_argument("--kib", type=int, choices=[256, 1024], default=256)
    args = p.parse_args()
    for arm in args.arms:
        with tempfile.TemporaryDirectory(dir=args.work) as tmp:
            check(args.work.resolve(), arm, Path(tmp), args.rewinds, args.refills, args.kib)
