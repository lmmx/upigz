"""Bounded field synthesis + operation search. All witnesses are executable LZ traces."""
from itertools import product

W = 4
ID = tuple(range(256, 256 + W))
H = (2, 3, 4, 5)  # disjoint from the bounded literal alphabet
TOK = [0, 1] + list(product((3, 5), range(1, W + 1)))
FIELDS = ("rank", "support", "hist", "shape", "lits", "refs", "classes", "keys", "low", "high")


def run(word, history=ID, width=W):
    a = list(history)
    for tok in word:
        if isinstance(tok, int):
            a.append(tok)
        else:
            length, distance = tok
            if not 1 <= distance <= min(width, len(a)):
                raise ValueError("missing")
            for _ in range(length):
                a.append(a[-distance])
    return tuple(a[len(history):]), tuple(a[-width:])


def features(v):
    refs = tuple(x for x in v if x >= 256)
    keys = tuple(dict.fromkeys(v))
    index = {x: i for i, x in enumerate(keys)}
    return (len(set(refs)), tuple(sorted(set(refs))), tuple(sorted(v)),
            tuple(x >= 256 for x in v), tuple(x for x in v if x < 256),
            refs, tuple(index[x] for x in v), keys,
            tuple(x % 256 for x in v), tuple(x // 256 for x in v))


def subsets(n):
    return [tuple(j for j in range(n) if b >> j & 1)
            for b in sorted(range(1 << n), key=int.bit_count)]


def cases(words, masks):
    for d in masks:
        for word in words:
            y, win = run(word)
            v = tuple(win[i] for i in d)
            yield (len(y), d), word, v, features(v)


def render(s):
    return "+".join(FIELDS[i] for i in s) or "length-only"


def distinguish(a, b):
    (n, d), x, left, fx = a
    _, y, right, fy = b
    j = d[next(i for i in range(len(d)) if left[i] != right[i])]
    # Select the differing slot with the first byte of one legal, possibly
    # overlapping match. Extend the same prefix of W literal bytes on both sides.
    cont = ((3, W-j),)
    p, q = (run(w+cont, H)[0][n] for w in (x, y))
    assert p != q
    diff = {i for i, (u, v) in enumerate(zip(fx, fy)) if u != v}
    print(f"  D={d} n={n} {x} vs {y} then {cont} -> {p} vs {q}; require one of {render(sorted(diff))}")
    return diff


def search(words, masks):
    # Enumerate in increasing field count. Prefer short traces as witnesses.
    rows = list(cases(words, masks))
    constraints, solutions = [], []
    pruned = 0
    for s in subsets(len(FIELDS)):
        if any(set(t) <= set(s) for t in solutions):
            continue
        if any(c.isdisjoint(s) for c in constraints):
            pruned += 1
            continue
        seen = {}
        for r in rows:
            key = r[0], tuple(r[3][i] for i in s)
            a = seen.setdefault(key, r)
            if a[2] != r[2]:
                print("reject", render(s))
                constraints.append(distinguish(a, r))
                break
        else:
            solutions.append(s)
    print("minimal:", ", ".join(map(render, solutions)))
    print(len(rows), "examples,", len(constraints), "witnesses,", pruned, "pruned by witnesses")
    return solutions


def decode(v, mode):
    _, _, _, shape, lits, refs, classes, keys, lo, hi = features(v)
    if mode == "classes+keys":
        return tuple(keys[c] for c in classes)
    if mode == "shape+lits+refs":
        lanes = iter(lits), iter(refs)
        return tuple(next(lanes[b]) for b in shape)
    if mode == "lits+refs+high":
        lanes = iter(lits), iter(refs)
        return tuple(next(lanes[h != 0]) for h in hi)
    if mode == "low+high":
        return tuple(a + 256*b for a, b in zip(lo, hi))
    raise ValueError(mode)


def op(a, b, order, offset, literal):
    # a maps just the requested indices. Return None on an unavailable gather.
    if order == "ignore":
        return b
    return tuple(a.get(x-offset) if x >= 256 else (x if literal else 0) for x in b)


def combine(words, masks, solutions):
    modes = ["shape+lits+refs", "classes+keys", "low+high", "lits+refs+high"]
    # Verify assembly recipes independently of the finite field search. Some
    # minimal sets exploit the small alphabet or bounded phrase lengths.
    views = {v for _, _, v, _ in cases(words, masks)}
    for mode in modes:
        assert all(decode(v, mode) == v for v in views)
    print("verified decoders", modes, "on", len(views), "views")
    print("bounded minima lacking one of these decoders:",
          [render(s) for s in solutions if render(s) not in modes])
    candidates = list(product(("gather", "ignore"), (0, 255, 256, 257), (False, True)))
    # Collapse traces by their actual maps. One representative per equivalence class.
    reps = {run(w)[1]: w for w in reversed(words)}
    tests = 0
    for a, x in reps.items():
        for b, y in reps.items():
            target = run(x+y)[1]
            for d in masks:
                right = tuple(b[j] for j in d)
                left = {v-256: a[v-256] for v in right if v >= 256}
                expected = tuple(target[j] for j in d)
                for c in candidates.copy():
                    if op(left, right, *c) != expected:
                        print("reject op", c, x, y, d, "expected", expected)
                        candidates.remove(c)
                tests += 1
    print(tests, "ordered map-pair / demand tests, survivors", candidates)
    assert candidates == [("gather", 256, True)]


def widen(solutions):
    # Refute finite accidents at real width using legal DEFLATE token contexts.
    width = 32768
    ids = tuple(range(256, 256+width))
    h = tuple((i//256) % 256 for i in range(width))
    prefix = (0, (3, 259), (5, 1))  # final five copies all have low byte 0
    pairs = [(((3, 257),), ((3, 513),)),
             (prefix + (0, (3, 4)), prefix + ((3, 1), 0))]
    for x, y in pairs:
        a, b = (run(w, ids, width)[1] for w in (x, y))
        j = next(i for i in range(width) if a[i] != b[i])
        cont = ((3, width-j),)
        u, v = (run(w+cont, h, width)[0][-3] for w in (x, y))
        assert u != v
        fa, fb = features(a), features(b)
        for s in solutions.copy():
            if all(fa[i] == fb[i] for i in s):
                print("reject at full width", render(s), x, y, cont, u, v)
                solutions.remove(s)
    print("after widening", [render(s) for s in solutions])
    return solutions


def controls():
    # Real scale rank controls. Overlap by literal forward copying.
    for d, want in [(1, 1), (32768, 32768)]:
        a = list(range(256, 256+32768))
        for _ in range(128):
            for _ in range(256):
                a.append(a[-d])
        assert len(set(a[-32768:])) == want
    a = list(range(256, 256+32768))
    for _ in range(3):
        a.append(a[-1])
    a.extend([0]*32768)
    assert max(a[32768:]) >= 256 and max(a[-32768:]) < 256
    # No body demand in a one-literal chunk. A successor still sees carried
    # slot 3, or fails if that history did not exist.
    assert run((0,))[1][2] == ID[3]
    assert run((0, (3, 2)), (9,))[0] == (0, 9, 0, 9)
    try:
        run((0, (3, 2)), ())
    except ValueError:
        pass
    else:
        raise AssertionError
    # Tail alone cannot certify legality of the discarded body.
    assert run((0,)*7, ())[0] == (0,)*7
    try:
        run(((3, 1), 0, 0, 0, 0), ())
    except ValueError:
        pass
    else:
        raise AssertionError
    assert run(((3, 1), 0, 0, 0, 0))[1] == (0,)*W
    # Specialization is not closed under arbitrary right extension.
    assert run((0,))[1][0] == run((1,))[1][0]
    assert run((0, (3, 1)))[1] != run((1, (3, 1)))[1]
    print("rank, carry, absence, forgotten body, changed demand controls passed")


if __name__ == "__main__":
    controls()
    words = [w for n in range(4) for w in product(TOK, repeat=n)]
    masks = subsets(W)
    print("universal")
    universal = widen(search(words, [tuple(range(W))]))
    print("selected (includes universal)")
    selected = widen(search(words, masks))
    assert universal == selected
    combine(words, masks, selected)
