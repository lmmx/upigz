"""Generate the isolated side exit from the published parallel kernel only."""

import sys
from pathlib import Path

p = Path(sys.argv[1])
s = (p / "tokens.rs").read_text()
i = s.index("                    let mut saved = bb;")
j = s.index("                    if e & EXC != 0 {", i)
s = (
    s[:i]
    + """                    let before = bb;
                    consume!(e);
                    // At least 56 bits entering, first root consumes <=16.
                    // If e is not literal the second lookup is ignored.
                    let second = lit[(bb & LM) as usize];
                    let l = (e >> 16) as u8;
                    let mark = lits.len();
                    lits.push(l);
                    buf[o] = l as u16;
                    if e & second & LIT != 0 {
                        let l = (second >> 16) as u8;
                        consume!(second);
                        e = lit[(bb & LM) as usize];
                        lits.push(l);
                        buf[o + 1] = l as u16;
                        o += 2;
                        lit_run += 2;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            consume!(e);
                            e = lit[(bb & LM) as usize];
                            refill!();
                            lits.push(l);
                            buf[o] = l as u16;
                            o += 1;
                            lit_run += 1;
                            continue;
                        }
                        let saved_two = bb;
                        consume!(e);
                        // Dispatch the same exception/length path as below.
                        saved = saved_two;
                    } else {
                        let keep = e >> 31;
                        let mask = 0u32.wrapping_sub(keep);
                        lits.truncate(mark + keep as usize);
                        o += keep as usize;
                        lit_run += keep;
                        saved = if keep == 1 { bb } else { before };
                        e = (second & mask) | (e & !mask);
                        consume!(second & mask);
                    }
""".replace("let before = bb;", "let mut saved;\n                    let before = bb;")
    + s[j:]
)
(p / "folded.rs").write_text(s)
with (p / "mod.rs").open("a") as out:
    out.write("\nmod folded;\nmod comparison;\npub use comparison::compare;\n")
with (p.parent / "lib.rs").open("a") as out:
    out.write("\n#[doc(hidden)] pub use decode::compare;\n")
