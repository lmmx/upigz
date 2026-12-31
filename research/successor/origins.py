"""Poison dead stores, and compare unbound origins in each outgoing window."""

import shutil, sys, subprocess
from pathlib import Path

src, tools, dest = map(Path, sys.argv[1:])
dest.mkdir()
shutil.copytree(src / "src", dest / "src")
for name in ("Cargo.toml", "Cargo.lock"):
    shutil.copy(src / name, dest / name)
dec = dest / "src/decode"
p = dec / "tokens.rs"
s = p.read_text().replace(
    "lits.truncate(end);",
    """lits.truncate(end);
                if n==2 {super::stages::PAIRS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);}""",
)
s = s.replace("o += n;", "if n==1 {buf[o+1]^=0xffff;} o += n;")
p.write_text(s)
p = dec / "replay.rs"
s = p.read_text().replace(
    "cursor += run;",
    """block[cursor+run..cursor+16].fill(0xee);
            super::stages::GROUPED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            cursor += run;""",
)
s = s.replace("fn snapshot<T: Copy>", "fn snapshot<T: Copy+Eq+std::ops::Not<Output=T>>").replace(
    "fn copy_groups<T: Copy,", "fn copy_groups<T: Copy+Eq+std::ops::Not<Output=T>,"
)
s = s.replace(
    "    }\n}\n\n#[inline(never)]\nfn overlap",
    """    }
    let touched=if len<=dist || dist>=64 {len.next_multiple_of(64).min(288)}
        else if dist>=8 {len.next_multiple_of(8)} else {len};
    for j in 0..len {
        assert!(block[at+j]==block[source+j%dist]);
    }
    for x in &mut block[at+len..at+touched] { *x=!*x; }
    let bytes=std::mem::size_of::<T>()*(touched-len)*2;
    super::stages::SURPLUS.fetch_add(bytes,std::sync::atomic::Ordering::Relaxed);
}

#[inline(never)]
fn overlap""",
)
assert "let touched=" in s
p.write_text(s)
stage = (
    (tools / "stages.rs")
    .read_text()
    .replace(
        "/// Checks every",
        """use std::sync::atomic::{AtomicUsize,Ordering};
pub(super) static PAIRS: AtomicUsize=AtomicUsize::new(0);
pub(super) static GROUPED: AtomicUsize=AtomicUsize::new(0);
pub(super) static SURPLUS: AtomicUsize=AtomicUsize::new(0);
/// Checks every""",
    )
)
stage = stage.replace(
    "let (win, hist) =",
    """let mut symbols:Vec<u16>=(0..WINDOW).map(|i|256+i as u16).collect();
            let mut lp=0;
            for &x in &tok.cmds {
                let run=if x>=replay::LIT_ONLY_TAG {x&0x7fffff} else {x>>23} as usize;
                symbols.extend(tok.lits[lp..lp+run].iter().map(|&v|v as u16));
                lp+=run;
                if x<replay::LIT_ONLY_TAG {
                    let dist=(x&32767) as usize+1;
                    for _ in 0..((x>>15)&255)+3 { symbols.push(symbols[symbols.len()-dist]); }
                }
            }
            assert_eq!(lp,tok.lits.len());
            assert_eq!(symbols.len(),WINDOW+tok.out_len);
            assert_eq!(&phi[..],&symbols[tok.out_len..]);
            let (win, hist) =""",
)
stage = stage.replace("let mut bins =", "let mut waste=[0usize;3];let mut bins =")
for i, mark in enumerate(["let pa =", "let rp =", "let hd ="]):
    stage = stage.replace(mark, f"waste[{i}]+=SURPLUS.swap(0,Ordering::Relaxed); {mark}")
stage = (
    stage.rstrip().removesuffix("}")
    + """println!("pairs {} grouped commands across two replays {} surplus R+W bytes {:?}",PAIRS.load(Ordering::Relaxed),GROUPED.load(Ordering::Relaxed),waste);
}"""
)
folder = dest / "research/decode_budget"
folder.mkdir(parents=True)
(folder / "stages.rs").write_text(stage)
shutil.copy(tools / "stages.sh", folder)
subprocess.run(["bash", folder / "stages.sh", dest, dest / "stage", dest / "probe"], check=True)
for c in ["wd-256", "silesia"]:
    cmd = [dest / "probe", *(dest.parent / "corpus" / f"{c}.{x}" for x in ["gz", "raw"]), "0"]
    subprocess.run(cmd, check=True, stderr=subprocess.STDOUT)
