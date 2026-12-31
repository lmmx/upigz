"""Count potential root fusions in an isolated, verified stage build."""

import sys
from pathlib import Path
import subprocess
import shutil

src, tools, dest = map(Path, sys.argv[1:])
dest.mkdir()
shutil.copytree(src / "src", dest / "src")
for name in ("Cargo.toml", "Cargo.lock"):
    shutil.copy(src / name, dest / name)
path = dest / "src/decode/tokens.rs"
s = path.read_text()
s = s.replace("let ended = if", "let mut stats = [0u32; 24]; let ended = if")
s = s.replace(
    "let mut e = lit[(bb & LM) as usize];",
    """let mut e = lit[(bb & LM) as usize];
            let mut skip = false;""",
    1,
)
s = s.replace(
    "let mut saved = bb;",
    """stats[0] += 1;
                    let mut saved = bb;""",
)
a = s.index("let mut saved = bb;")
b = s.index("if e & EXC", a)
s = (
    s[:a]
    + s[a:b].replace(
        "let l = (e >> 16) as u8;",
        """let l = (e >> 16) as u8;
                        let ne = lit[(bb & LM) as usize];
                        let bits = (e & 255) + ((ne >> 8) & 15);
                        stats[1] += 1;
                        if !skip && ne & LIT != 0 && bits <= LB {
                            stats[2] += 1;
                            skip = true;
                        } else { skip = false; }
                        if ne & LIT == 0 && ne & EXC == 0 && bits <= LB {
                            stats[3] += 1;
                        }
                        stats[4] += (ne & LIT != 0) as u32;
                        stats[5] += (ne & LIT != 0 && bits <= LB) as u32;""",
    )
    + s[b:]
)
s = s.replace(
    "let mut d = dist[(bb & DM) as usize];",
    """let mut d = dist[(bb & DM) as usize];
                    skip = false;
                    stats[6] += 1;
                    stats[7] += ((e & 255) + ((d >> 8) & 15) <= LB && d & EXC == 0) as u32;
                    stats[8 + lit_run.min(15) as usize] += 1;""",
    1,
)
s = s.replace("bc &= 0xff;", 'eprintln!("stats {stats:?}"); bc &= 0xff;', 1)
path.write_text(s)
subprocess.run(["bash", tools / "stages.sh", dest, dest / "stage", dest / "probe"], check=True)
