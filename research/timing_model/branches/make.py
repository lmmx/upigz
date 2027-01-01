#!/usr/bin/env python3
"""Private copies of 0.1.7 that say which branch of pass 1 the processor guesses wrong, and time a loop without it.

    make.py count|probe REPOSITORY OUT_DIR      then, in OUT_DIR:
    cargo build --release --example count       count FILE.gz        outcomes and misses by branch, as JSON
    cargo build --release --example time        time FILE.gz check|pair|now|even ROUNDS

Each change is an exact piece of the source. One that isn't found once stops the build.
"""

import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
AT = "90a6b95e"  # 0.1.7. Its tokens.rs is 0.1.6's


def change(path, pairs):
    s = path.read_text()
    for old, new in pairs:
        if s.count(old) != 1:
            sys.exit(f"{path}: {s.count(old)} of {old[:60]!r}")
        s = s.replace(old, new)
    path.write_text(s)


def count(src):
    change(src / "mod.rs", [("mod direct;", "pub mod sim;\nmod direct;")])
    p = src / "tokens.rs"
    s = p.read_text()
    i, j = s.index("'fast: loop {"), s.index("        bc &= 0xff;\n        if ended")
    head, loop, tail = s[:i], s[i:j], s[j:]
    turn = """{
                        let (mut q, mut x, mut n) = (bb, e, 0);
                        while n < 3 && x & LIT != 0 { n += 1; q = q.wrapping_shr(x); x = lit[(q & LM) as usize]; }
                        super::sim::turn(n);
                    }
                    """
    copy = "super::replay::copy_groups::<u16, 16>(buf, o, len, dst);"
    walk = """if br(8, dst >= 16) { let mut j = 0; while br(9, len > j + 64) { j += 64; } }
                    else if br(10, dst >= 8) { let mut j = 0; while br(11, len > j + 8) { j += 8; } }
                    else if !br(12, dst == 1) { let mut j = 1; while br(13, j < len) { j += 1; } }
                    """
    # In the order the loop has them
    tests = [("if o >= rewind_at {", "if br(15, o >= rewind_at) {"), ("let mut saved = bb;", turn + "let mut saved = bb;"),
             *(("if e & LIT != 0 {", f"if lt({k}, e & LIT != 0) {{") for k in range(3)),
             ("if e & EXC != 0 {", "if br(3, e & EXC != 0) {"), ("if e & LIT != 0 {", "if br(4, e & LIT != 0) {"),
             ("if d & EXC != 0 {", "if br(5, d & EXC != 0) {"), ("if (bc & 0xff) < 28 + 11 {", "if br(7, (bc & 0xff) < 28 + 11) {"),
             ("} else if (bc & 0xff) < 28 + 11 {", "} else if br(6, (bc & 0xff) < 28 + 11) {"), (copy, walk + copy),
             ("if lit_run > MAX_LIT_RUN {", "if br(14, lit_run > MAX_LIT_RUN) {")]
    at = 0
    for old, new in tests:
        k = loop.index(old, at)
        loop = loop[:k] + new + loop[k + len(old):]
        at = k + len(new)
    p.write_text(head + loop + tail)
    change(p, [("if sym < 16 {", "if br(16, sym < 16) {"), ("} else if sym == 16 {", "} else if br(17, sym == 16) {"),
               ("} else if sym == 17 {", "} else if br(18, sym == 17) {"),
               ("use super::{try_alloc", "use super::sim::{br, lit as lt};\nuse super::{try_alloc")])
    (src / "sim.rs").write_text((HERE / "sim.rs").read_text())


def probe(src):
    change(src / "replay.rs", [("pub(super) fn copy_groups", "pub fn copy_groups")])
    body = "lit_run = self.body(&mut b, tok, ring, lit_run)?;"
    table = "            dist: try_alloc_box_u32::<DIST_ENOUGH>(INVALID)?,\n"
    change(src / "tokens.rs", [
        ("    dist: Box<[u32; DIST_ENOUGH]>,\n}", "    dist: Box<[u32; DIST_ENOUGH]>,\n    both: Box<[u32; 8192]>,\n    pub even: bool,\n}"),
        (table, table + "            both: try_alloc_box_u32::<8192>(INVALID)?,\n            even: false,\n"),
        (body, "lit_run = if self.even { self.join(); self.body_even(&mut b, tok, ring, lit_run)? } "
               "else { self.body(&mut b, tok, ring, lit_run)? };")])
    with (src / "tokens.rs").open("a") as f:
        f.write("\n".join((HERE / "no_test.rs").read_text().split("\n")[1:]))


def main():
    what, repository, out = sys.argv[1], sys.argv[2], Path(sys.argv[3])
    out.mkdir()
    tar = subprocess.run(["git", "-C", repository, "archive", AT], check=True, capture_output=True).stdout
    subprocess.run(["tar", "x", "-C", str(out)], input=tar, check=True)
    change(out / "src/lib.rs", [("mod decode;", "pub mod decode;")])
    change(out / "src/decode/mod.rs", [("mod tokens;", "pub mod tokens;"), ("mod replay;", "pub mod replay;")])
    {"count": count, "probe": probe}[what](out / "src/decode")
    (out / "examples").mkdir(exist_ok=True)
    name = {"count": "count.rs", "probe": "time.rs"}[what]
    (out / "examples" / name).write_text((HERE / name).read_text())


if __name__ == "__main__":
    main()
