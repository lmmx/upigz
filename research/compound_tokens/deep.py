"""Force secondary literal, length and distance cases next to a batch end and a rewind."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zlib
from exposure import change
from screen import need
from stripe_check import LEDGER


def fixture(n, phase, kind):
    """Independent complete trees with codes of every length from 1 to 15."""
    lit = [0, 257, 1, 265, 256, 2, 3, 4, 5, 6, 255, 254, 253, 252, 251, 284]
    dist = [*range(15), 29]
    used = 0
    packed = 0
    raw = bytearray()

    def put(x, w, canonical=False):
        nonlocal used, packed
        need(0 <= x < 1 << w, (x, w))
        if canonical:
            x = int(f"{x:0{w}b}"[::-1], 2)
        packed |= x << used
        used += w

    def emit(table, sym):
        i = table.index(sym)
        w = min(i + 1, 15)
        put((1 << w) - 2 + int(i == 15), w, True)
        if table is lit and sym < 256:
            raw.append(sym)

    def zeros(end):
        nonlocal used
        amount = end - len(raw)
        need(amount >= 0, amount)
        used += amount
        raw.extend(bytes(amount))

    # Complete four-bit precode for symbols 0..15. For the bad-distance and
    # ordinary short match, leave the second one-bit distance code unassigned.
    deep = kind == 0
    put(4 + int(kind != 3), 3)
    put(284 - 256, 5)
    put(29 if deep else 0, 5)
    put(15, 4)
    for sym in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]:
        put(4 if sym < 16 else 0, 3)
    for table, count in [(lit, 285), (dist, 30 if deep else 1)]:
        for sym in range(count):
            put(min(table.index(sym) + 1, 15) if sym in table else 0, 4, True)
    zeros(1023)
    emit(lit, 251)
    emit(lit, 0)
    emit(lit, 257)
    put(0, 1)
    raw.extend(bytes(3))
    zeros(n - 1025)
    emit(lit, 254)
    zeros(n - phase - 3)
    emit(lit, 251)
    zeros(n - 2)
    emit(lit, 255 if deep else 1)
    emit(lit, 255 if deep else 0)
    need(len(raw) == n, "offset")
    if deep:
        # Longest ordinary leading roots (11+11), length (15+5) and distance (15+13).
        emit(lit, 284)
        put(30, 5)
        emit(dist, 29)
        put(8191, 13)
        raw.extend(raw[-32768:][:257])
    elif kind != 3:
        emit(lit, 265)
        put(1, 1)
        put(int(kind == 2), 1)
        raw.extend(bytes(12))
    emit(lit, 256)
    if kind == 3:
        # End immediately after the final pair. A second block consumes a stored header.
        put(1, 3)
        used = (used + 7) & ~7
        put(3, 16)
        put(65532, 16)
        put(0xFE0102, 24)
        raw.extend([2, 1, 254])
    result = packed.to_bytes((used + 7) // 8, "little")
    if kind == 2:
        try:
            zlib.decompress(result + b"\0" * 8, -15)
        except zlib.error as e:
            need("invalid distance code" in str(e), str(e))
        else:
            raise AssertionError("bad distance accepted")
    else:
        need(zlib.decompress(result, -15) == raw, "bad fixture")
    return result


TRACE = r"""
std::thread_local! {
    static SLIDES:std::cell::RefCell<Vec<(usize,usize,u32,usize,usize)>>=const{std::cell::RefCell::new(Vec::new())};
}
fn slide(pos:usize,bc:u32,o:usize,run:u32,l:usize,c:usize){
    SLIDES.with_borrow_mut(|v|v.push((pos*8-(bc&255) as usize,o,run,l,c)));
}
pub(super) fn slides()->Vec<(usize,usize,u32,usize,usize)> {
    SLIDES.with_borrow_mut(std::mem::take)
}
"""


def run(work, arm, make=fixture, extra=None):
    """Build a private test on the two source trees. Compare every exit and reserve request."""
    with tempfile.TemporaryDirectory(dir=work) as temp:
        root = Path(temp)
        shutil.copytree(work / "artifacts" / arm, root, dirs_exist_ok=True)
        dec = root / "src/decode"
        old = dec / "baseline_tokens.rs"
        new = dec / "tokens.rs"
        shutil.copy(work / "artifacts/base/src/decode/tokens.rs", old)
        for path, n in [(old, 2), (new, 1)]:
            with path.open("a") as f:
                print(LEDGER + TRACE, file=f)
            mark = "fn reserve_stripe(lits: &mut Vec<u8>, cmds: &mut Vec<u32>) -> Result<(), Err> {"
            change(
                path,
                mark,
                mark
                + " REQUESTS.with_borrow_mut(|v| v.push([lits.len(),lits.capacity(),cmds.len(),cmds.capacity()]));",
            )
            mark = "retired += o - WINDOW;"
            s = path.read_text()
            need(s.count(mark) == n, "slide marker")
            path.write_text(
                s.replace(mark, "slide(pos,bc,o,lit_run,lits.len(),cmds.len());" + mark)
            )
        mark = "retired += ring.o - WINDOW;"
        change(new, mark, "slide(b.pos,b.bc,ring.o,lit_run,lits.len(),cmds.len());" + mark)
        with (dec / "mod.rs").open("a") as f:
            print("\n#[cfg(test)] mod baseline_tokens;\n#[cfg(test)] mod deep;", file=f)
        shutil.copy(Path(__file__).with_suffix(".rs"), dec / "deep.rs")
        if extra is not None:
            extra(new, dec / "deep.rs")
        for offset in range(-5, 6):
            for phase in range(3):
                for kind in range(4):
                    (root / f"{offset}-{phase}-{kind}").write_bytes(
                        make(65214 + offset, phase, kind)
                    )
        log = subprocess.check_output(
            [
                "cargo",
                "test",
                "--profile",
                "checked",
                "--offline",
                "--locked",
                "--lib",
                "deep_boundary",
                "--",
                "--nocapture",
            ],
            text=True,
            cwd=root,
            env={**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"},
        )
        result = [s for s in log.splitlines() if s.startswith("deep cases")]
        need(len(result) == 1 and "1 passed" in log, "test count")
        print(arm, (work / "bin" / (arm + ".id")).read_text().strip())
        print(result[0])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    a = p.parse_args()
    for arm in a.arms:
        run(a.work.resolve(), arm)
