"""Near end-of-stripe differential tests for the token allocation and reuse thresholds."""

from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
from admission import make_block

TEST = r"""
use super::{baseline_tokens as old,tokens as new,replay::{TokenStream,WINDOW}};

#[test]
fn stripe_tails(){
    let mut a = old::TokenDecoder::new();
    let mut b = new::TokenDecoder::new();
    let (mut ra, mut rb) = (old::RingLinear::new(), new::RingLinear::new());
    let (mut pa, mut pb) = (Box::new([0u16; WINDOW]), Box::new([0u16; WINDOW]));
    let mut count=[0usize;5];
    for i in 0..6{
      let mut header=vec![0u8];
      header.extend((i as u16).to_le_bytes());
      header.extend((!(i as u16)).to_le_bytes());
      header.extend(vec![1u8;i]);
      for x in [-3i32,-2,-1,0,1,2,3,4,5,6,7,8]{
        for good in [false,true]{
          for scale in [1,2,4]{
            let n=(65214*scale+x-i as i32) as usize;
            let r=std::fs::read(format!("cases/{n}-{good}")).unwrap();
            let cases=if i==0 {vec![r]} else {vec![[header.clone(),r].concat()]};
            for mut inp in cases{
              inp.extend([0u8;64]);
              let mut ta=TokenStream::default();
              let mut tb=TokenStream::default();
              let r=a.start(&inp,0,u64::MAX,&mut ta,&mut ra,&mut pa);
              let q=b.start(&inp,0,u64::MAX,&mut tb,&mut rb,&mut pb);
              assert_eq!(r,q);
              assert_eq!(r.is_ok(),good);
              assert!(ta.lits==tb.lits&&ta.cmds==tb.cmds);
              if good{
                assert!(pa==pb&&ta.out_len==tb.out_len&&ta.end_bitpos==tb.end_bitpos);
              }
              count[0]+=1;
              let keep=|v:&TokenStream| v.capacity_bytes()<= (4<<20).max(4*(v.lits.len()+4*v.cmds.len()));
              count[1]+=usize::from(keep(&ta)!=keep(&tb));
              let (old,new)=(ta.capacity_bytes(),tb.capacity_bytes());
              if old!=new{
                count[2]+=usize::from(new<old);
                count[3]+=usize::from(new>old);
                count[4]+=usize::from(!good);
                println!("different pre={i} length={} good={good} base={old} variant={new}",i+n);
              }
            }
          }
        }
      }
    }
    println!("checked, keep changes, smaller, larger, refused with different capacity {count:?}");
}
"""


def test(work, name):
    """Check stored prefixes of zero to five bytes followed by pure 5-bit dynamic literals."""
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp)
        shutil.copytree(work / "artifacts" / name, root, dirs_exist_ok=True)
        dest = root / "src/decode"
        shutil.copy(work / "artifacts/base/src/decode/tokens.rs", dest / "baseline_tokens.rs")
        (dest / "stripe.rs").write_text(TEST)
        with (dest / "mod.rs").open("a") as out:
            print("\n#[cfg(test)] mod baseline_tokens;\n#[cfg(test)] mod stripe;", file=out)
        (root / "cases").mkdir()
        for scale in (1, 2, 4):
            for offset in range(-8, 9):
                n = 65214 * scale + offset
                for good in (False, True):
                    (root / "cases" / f"{n}-{str(good).lower()}").write_bytes(make_block(n, good))
        env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
        log = subprocess.check_output(
            [
                "cargo",
                "test",
                "--profile",
                "checked",
                "--offline",
                "--locked",
                "--lib",
                "stripe_tails",
                "--",
                "--nocapture",
            ],
            env=env,
            cwd=root,
            text=True,
        )
        print(name, (work / "bin" / (name + ".id")).read_text().strip())
        print(
            "\n".join(row for row in log.splitlines() if row.startswith(("different", "checked")))
        )


if __name__ == "__main__":
    test(Path(sys.argv[1]).resolve(), sys.argv[2])
