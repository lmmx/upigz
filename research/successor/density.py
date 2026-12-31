"""Estimate single-gate four-command replay coverage and short literal densities."""

from pathlib import Path
import sys, shutil, subprocess

src, tools, dest = map(Path, sys.argv[1:])
dest.mkdir()
shutil.copytree(src / "src", dest / "src")
for name in ("Cargo.toml", "Cargo.lock"):
    shutil.copy(src / name, dest / name)
p = dest / "src/decode/tokens.rs"
s = p.read_text()
s = s.replace("let ended = if", "let mut counts=[0u32;12]; let mut skip=[false;12]; let ended = if")
a = s.index("let mut saved = bb;")
b = s.index("if e & EXC", a)
s = (
    s[:a]
    + s[a:b].replace(
        "let l = (e >> 16) as u8;",
        """let l = (e >> 16) as u8;
                    let ne = lit[(bb & LM) as usize];
                    let bits = (e & 255) + (ne & 255);
                    for k in 0..12 {
                        skip[k] = !skip[k] && ne & LIT != 0 && bits <= k as u32;
                        counts[k] += skip[k] as u32;
                    }""",
    )
    + s[b:]
)
s = s.replace(
    "let mut d = dist[(bb & DM) as usize];",
    "skip.fill(false); let mut d = dist[(bb & DM) as usize];",
    1,
)
s = s.replace("bc &= 0xff;", 'eprintln!("pairs {counts:?}"); bc &= 0xff;', 1)
p.write_text(s)
folder = dest / "research/decode_budget"
folder.mkdir(parents=True)
stage = (
    (tools / "stages.rs")
    .read_text()
    .replace(
        "for &cmd in &tok.cmds {",
        """let mut groups=[0u64; 8];
                let mut j=0;
                let mut off=0;
                while j<tok.cmds.len() {
                    let mut n=1;
                    if off >= WINDOW && off+4*288 < len && j+4 <= tok.cmds.len() {
                        let g=&tok.cmds[j..j+4];
                        if g.iter().all(|x| x>>23<16) {
                            groups[0]+=4;
                            groups[1]+=4*(g.iter().all(|x| x&32767>=31) as u64);
                            groups[2]+=4*(g.iter().all(|x| x&32767>=31 && ((x>>15)&255)<=61) as u64);
                            n=4;
                        }
                    }
                    for &x in &tok.cmds[j..j+n] {
                        if x>=replay::LIT_ONLY_TAG {off+=(x&0x7fffff) as usize}
                        else {off+=((x>>23)+((x>>15)&255)+3) as usize}
                    }
                    j+=n;
                }
                assert_eq!(off,len);
                groups[3]=j as u64;
                eprintln!("packet {groups:?}");
                for &cmd in &tok.cmds {""",
    )
)
(folder / "stages.rs").write_text(stage)
shutil.copy(tools / "stages.sh", folder)
subprocess.run(["bash", folder / "stages.sh", dest, dest / "stage", dest / "probe"], check=True)
import json

for c in ["wd-256", "silesia"]:
    cmd = [dest / "probe", *(dest.parent / "corpus" / f"{c}.{x}" for x in ["gz", "raw"]), "0"]
    raw = subprocess.run(cmd, check=True, capture_output=True, text=True).stderr.splitlines()
    assert raw[-1].startswith("exact")
    print(c, raw[-1])
    for k in ["pairs", "packet"]:
        rows = [json.loads(s.split(" ", 1)[1]) for s in raw if s.startswith(k)]
        print(k, len(rows), list(map(sum, zip(*rows))))
