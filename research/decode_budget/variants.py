"""Recreate the rejected and intermediate source variants in a disposable directory.

Arguments are the unpacked 0.1.4 crate, candidate source d529610 and a new directory.
All replacements below refer only to those snapshots. No edits to either input.
"""

from pathlib import Path
import re
import shutil
import subprocess
import sys

BASE, SHIP, S = (Path(arg).resolve() for arg in sys.argv[1:])


def create(name, switches):
    """Create a variable-index candidate with the indicated kernel switches."""
    root = S / name
    root.mkdir()
    for p in ("Cargo.lock", "Cargo.toml"):
        shutil.copy(BASE / ("Cargo.toml.orig" if p == "Cargo.toml" else p), root / p)
    shutil.copytree(BASE / "src", root / "src")
    tr = root / "src/decode/tokens.rs"
    rp = root / "src/decode/replay.rs"
    t, r = tr.read_text(), rp.read_text()
    if "a" in switches:
        st = r.index("        next[i] = if v < 256")
        en = r.index("    }\n    new_hist", st)
        r = (
            r[:st]
            + """        // A marker is 256 + its position in the previous window. Masking
        // keeps the speculative load in bounds for a literal as well.
        let byte = prev[v.wrapping_sub(256) as usize & (WINDOW - 1)];
        next[i] = if v < 256 { v as u8 } else { byte };
"""
            + r[en:]
        )
    if "b" in switches:
        st = t.index("#[inline(always)]\nfn copy_match_u16_w5")
        en = t.index("struct Bits", st)
        t = (
            t[:st]
            + """// Copy in forward groups. A group's source ends at or before its
// destination, even if the match as a whole overlaps. At most 288 slots
// are touched, in the same margin as the old fast loop.
#[inline(always)]
fn copy_symbols(buf: &mut [u16], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= 16 {
        let mut j = 0;
        loop {
            buf.copy_within(s+j..s+j+16, o+j);
            buf.copy_within(s+j+16..s+j+32, o+j+16);
            j += 32;
            if j >= len { break; }
        }
    } else if dist >= 4 {
        let mut j = 0;
        while j < len {
            buf.copy_within(s+j..s+j+4, o+j);
            j += 4;
        }
    } else if dist == 1 {
        let sym = buf[s];
        buf[o..o+len].fill(sym);
    } else {
        for j in 0..len {
            buf[o+j] = buf[s+j];
        }
    }
}

"""
            + t[en:]
        )
        st = t.index("                    let s = o - dst;")
        en = t.index("                    o += len;", st)
        t = (
            t[:st]
            + """                    copy_symbols(buf, o, len, dst);
"""
            + t[en:]
        )
        t = t.replace("        const COPY_WIN: usize = 288;\n", "")
    if "c" in switches:
        for buf, space in [("out", " " * 16), ("buf", " " * 20)]:
            st = r.index(space + "let s = o - dist;\n" + space + "let (hist, tail) = " + buf)
            en = r.index(space + "o += len;\n" + space[:-4] + "} else {", st)
            r = r[:st] + space + f"copy_wide({buf}, o, len, dist);\n" + r[en:]
        r = r.replace("    const COPY_WIN: usize = 288;\n", "")
        st = r.index("#[inline(always)]\nfn copy_match_u8")
        r = (
            r[:st]
            + """// One group may consume bytes written by its predecessor. No group
// overlaps itself. Its last store ends at most 288 bytes past o.
#[inline(always)]
fn copy_wide(buf: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= 32 {
        let mut j = 0;
        loop {
            buf.copy_within(s+j..s+j+32, o+j);
            j += 32;
            if j >= len { break; }
        }
    } else if dist >= 8 {
        let mut j = 0;
        while j < len {
            buf.copy_within(s+j..s+j+8, o+j);
            j += 8;
        }
    } else if dist == 1 {
        let byte = buf[s];
        buf[o..o+len].fill(byte);
    } else {
        for j in 0..len {
            buf[o+j] = buf[s+j];
        }
    }
}

"""
            + r[st:]
        )
    tr.write_text(t)
    rp.write_text(r)


def span(name):
    """Use one checked span for both copies."""
    root = S / name
    shutil.copytree(S / "abc", root)
    tr = root / "src/decode/tokens.rs"
    rp = root / "src/decode/replay.rs"
    t, r = tr.read_text(), rp.read_text()
    t = t[: t.index("// Copy in forward")] + t[t.index("struct Bits") :]
    t = t.replace(
        "copy_symbols(buf, o, len, dst);",
        "super::replay::copy_groups::<u16, 16>(buf, o, len, dst);",
    )
    r = (
        r[: r.index("// One group may")]
        + """/// At a fast-loop boundary, a complete 32 KiB history and room for
/// 288 more elements are available. Restrict indexing to that fixed span.
/// At distance >= W, each W-element group reads only earlier positions.
/// This holds even when the whole match overlaps. Only the last group
/// can extend beyond the match and that suffix is never consumed.
#[inline(always)]
pub(super) fn copy_groups<T: Copy, const W: usize>(
    buf: &mut [T], o: usize, len: usize, dist: usize,
) {
    const SPAN: usize = WINDOW + 288;
    let block: &mut [T; SPAN] = (&mut buf[o-WINDOW..o+288]).try_into().unwrap();
    let source = WINDOW.checked_sub(dist).unwrap();
    if dist >= W {
        for j in (0..=256).step_by(32) {
            block.copy_within(source+j..source+j+W, WINDOW+j);
            if W == 16 {
                block.copy_within(source+j+16..source+j+32, WINDOW+j+16);
            }
            if len <= j + 32 { break; }
        }
    } else if dist >= 8 {
        for j in (0..=256).step_by(8) {
            block.copy_within(source+j..source+j+8, WINDOW+j);
            if len <= j + 8 { break; }
        }
    } else if dist == 1 {
        let v = block[source];
        block[WINDOW..WINDOW+len].fill(v);
    } else {
        for j in 0..len {
            block[WINDOW+j] = block[source+j];
        }
    }
}

"""
        + r[r.index("#[inline(always)]\nfn copy_match_u8") :]
    )
    r = r.replace("copy_wide(", "copy_groups::<u8, 32>(")
    tr.write_text(t)
    rp.write_text(r)


def generate(name, source="span", cursor=True, wide=False, bulk=False):
    """Derive the cursor, literal and copy width variants."""
    root = S / name
    shutil.copytree(S / source, root)
    tr = root / "src/decode/tokens.rs"
    rp = root / "src/decode/replay.rs"
    t, r = tr.read_text(), rp.read_text()
    if cursor:
        t = t.replace(
            "let base_total = ring.total_out;\n        let mut written = 0usize;",
            """// Count once per rewind. The ring cursor already tracks output
        // within the current stripe, including the first partial one.
        let mut retired = ring.total_out - (o - WINDOW);""",
        )
        t = re.sub(r" *written \+= (1|len);\n", "", t)
        t = t.replace(
            "ring.total_out = base_total + written;", "ring.total_out = retired + (o - WINDOW);"
        )
        t = t.replace(
            "buf.copy_within(o - WINDOW..o, 0);",
            "retired += o - WINDOW;\n                buf.copy_within(o - WINDOW..o, 0);",
        )
        t = t.replace("if dst == 0 || dst > o {", "if dst == 0 || dst > WINDOW {")
        t = t.replace(
            "let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);",
            "let len = (e >> 16) as usize + extra_fast(saved, e);\n                    debug_assert!((3..=258).contains(&len));",
        )
    if wide:
        at = r.index("        for j in (0..=256).step_by(32)")
        end = r.index("    } else if dist >= 8", at)
        r = (
            r[:at]
            + """        for j in (0..=256).step_by(64) {
            block.copy_within(source + j..source + j + W, WINDOW + j);
            if W == 16 {
                block.copy_within(source + j + 16..source + j + 32, WINDOW + j + 16);
            }
            if j == 256 { break; }
            block.copy_within(source + j + 32..source + j + 32 + W, WINDOW + j + 32);
            if W == 16 {
                block.copy_within(source + j + 48..source + j + 64, WINDOW + j + 48);
            }
            if len <= j + 64 { break; }
        }
"""
            + r[end:]
        )
    if bulk:
        p = t.index("                    if e & LIT != 0 {", t.index("'fast: loop {"))
        q = t.index("                    if e & EXC != 0 {", p)
        t = (
            t[:p]
            + """                    if e & LIT != 0 {
                        let a = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            let b = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            saved = bb;
                            consume!(e);
                            if e & LIT != 0 {
                                let c = (e >> 16) as u8;
                                e = lit[(bb & LM) as usize];
                                refill!();
                                lits.extend_from_slice(&[a,b,c]);
                                buf[o..o+3].copy_from_slice(&[a as u16,b as u16,c as u16]);
                                o += 3;
                                lit_run += 3;
                                continue;
                            }
                            lits.extend_from_slice(&[a,b]);
                            buf[o..o+2].copy_from_slice(&[a as u16,b as u16]);
                            o += 2;
                            lit_run += 2;
                        } else {
                            lits.push(a);
                            buf[o]=a as u16;
                            o+=1;
                            lit_run+=1;
                        }
                    }
"""
            + t[q:]
        )
    tr.write_text(t)
    rp.write_text(r)


def ablate(name, handoff=True, p1=True, rp=True, cursor=True):
    """Turn off selected changes in the production-form diagnostic."""
    path = S / name
    path.mkdir()
    shutil.copytree(SHIP / "src", path / "src")
    for file in ("Cargo.toml", "Cargo.lock"):
        shutil.copy(BASE / ("Cargo.toml.orig" if file == "Cargo.toml" else file), path / file)
    src = path / "src/decode"
    rf = src / "replay.rs"
    tf = src / "tokens.rs"
    r = rf.read_text()
    # The attribution screen preceded the compile-time assertion and new tests.
    r = (
        r[: r.index("/// Copy a match with a full window")]
        + """/// Copy a match with a full window of history. The fast loops reserve
/// 322 elements and consume at most 8 of them for literals before a match.
/// One span check therefore covers even a 258-element match rounded to 288.
"""
        + r[r.index("///\n/// A group of W elements") :]
    )
    r = (
        r[: r.index("    const {\n        assert!(W ==")]
        + "    const { assert!(W == 16 || W == 32) };\n"
        + r[r.index("    debug_assert!((3..=258)") :]
    )
    shutil.copy(BASE / "src/decode/tests.rs", src)
    r0 = (BASE / "src/decode/replay.rs").read_text()
    if not handoff:
        r = (
            r0[: r0.index("#[inline(always)]\nfn copy_match_u8")]
            + r[r.index("/// Copy a match with a full window") :]
        )
    if not p1:
        tf.write_text((BASE / "src/decode/tokens.rs").read_text())
    if not rp:
        r = (
            r[: r.index("#[inline(always)]\nfn copy_match_u8")]
            + r0[r0.index("#[inline(always)]\nfn copy_match_u8") :]
        )
    if not cursor and p1:
        t = (S / "span/src/decode/tokens.rs").read_text()
        tf.write_text(t)
    rf.write_text(r)


if __name__ == "__main__":
    S.mkdir()
    for name in ("a", "b", "c", "bc", "abc"):
        create(name, name)
    span("span")
    generate("cursor")
    generate("bulk", bulk=True)
    generate("wide", wide=True)
    ablate("copyp1", handoff=False, rp=False, cursor=False)
    ablate("copyrp", handoff=False, p1=False)
    ablate("nohandoff", handoff=False)
    ablate("nocursor", cursor=False)
    ablate("early")
    for root in S.iterdir():
        subprocess.run(
            [
                "rustfmt",
                "--edition=2021",
                root / "src/decode/replay.rs",
                root / "src/decode/tokens.rs",
            ],
            check=True,
        )
