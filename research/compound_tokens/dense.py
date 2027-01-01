"""Drive selected blocks across batch and history boundaries, and compare with #100."""

from pathlib import Path
import sys
import zlib

from deep import run
from exposure import change
from screen import need


def fixture(n, phase, kind):
    """Complete canonical trees with short far matches and unequal extra-field limits."""
    lit = [0, 257, 265, 256, 276, 1, 2, 3, 4, 5, 255, 6, 7, 8, 9, 282]
    dist = [8, 29, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 28]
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

    def match(lsym, extras, dsym, bits):
        base, w = {257: (3, 0), 265: (11, 1), 276: (59, 3), 282: (163, 5)}[lsym]
        distance, dw = {8: (17, 3), 28: (16385, 13), 29: (24577, 13)}[dsym]
        emit(lit, lsym)
        put(extras, w)
        emit(dist, dsym)
        put(bits, dw)
        for _ in range(base + extras):
            raw.append(raw[-distance - bits])

    # A complete 4-bit precode. An invalid distance needs a second block here,
    # because a one-symbol incomplete distance tree cannot pass the 80% gate.
    put(4 + int(kind < 2), 3)
    put(282 - 256, 5)
    put(29, 5)
    put(15, 4)
    for sym in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]:
        put(4 if sym < 16 else 0, 3)
    for table, count in [(lit, 283), (dist, 30)]:
        for sym in range(count):
            put(min(table.index(sym) + 1, 15) if sym in table else 0, 4, True)

    zeros(1021)
    emit(lit, 255)
    emit(lit, 255)
    match(276, 5, 8, 0)  # length 64 at distance 17, group overlap
    zeros(32766)
    emit(lit, 255)
    emit(lit, 255)
    match(276, 5, 29, 8191)  # two 11-bit literals, 23-bit match, maximum distance
    match(276, 6, 29, 8190)  # length 65 must fall back
    match(276, 7, 28, 8191)  # length 66 with secondary distance
    zeros(n - 3 - phase)
    emit(lit, 9)  # secondary literal starts a fresh turn
    emit(lit, 9)
    emit(lit, 9)
    for _ in range(phase):
        emit(lit, 255)
    need(len(raw) == n, n)
    if kind == 0:
        match(276, 5, 29, 8191)
        match(282, 30, 8, 0)  # 64+193=257 for the independent output checker
    elif kind == 1:
        match(265, 1, 8, 7)
    emit(lit, 256)
    if kind == 2:
        put(3, 3)
        put(1, 7, True)
        put(30, 5, True)
        put(0, 7, True)
    if kind == 3:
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
        except zlib.error as err:
            need("invalid distance code" in str(err), str(err))
        else:
            raise AssertionError("bad distance accepted")
    else:
        need(zlib.decompress(result, -15) == raw, "dense fixture")
    return result


def require_hit(tok, test):
    """Prove that the intended dense route actually ran on every full fixture."""
    mark = "let joined = self.tables_opt(&mut b, t)?;"
    change(tok, mark, mark + " if t==2 {assert!(joined);}")
    with tok.open("a") as file:
        print(
            """
        thread_local!{pub(super) static HITS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
        """,
            file=file,
        )
    mark = "if JOINED && e & JOIN != 0 {"
    change(tok, mark, mark + " HITS.set(HITS.get()+1);")
    mark = "let q = b.start(input, shift, u64::MAX, &mut tb, &mut rb, &mut pb);"
    change(
        test,
        mark,
        "new::HITS.set(0);"
        + mark
        + """
        if pad==64{
            assert_eq!(new::HITS.get(),2+usize::from(kind<2),"hit count {context:?}");
        }
        """,
    )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), sys.argv[2], fixture, require_hit)
