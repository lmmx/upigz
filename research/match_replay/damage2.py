"""damage2.py WORK: what differs in damage.py's cases, and whether 0.1.8 agrees with itself."""
import collections, sys, subprocess, hashlib, random, tempfile
from concurrent.futures import ThreadPoolExecutor
src = open(sys.argv[0].replace("damage2", "damage")).read().split("with ThreadPoolExecutor(4) as ex: res")[0].replace('    return out', '    return out', 1)
body = src.replace('return out[0] == out[1] and out[2] == out[3], out[0][0], out[0][1][-60:].replace(t.name.encode(), b"F")', 'return out').replace('for a in ("base", "r1"):', 'for a in ("base", "base", "r1", "r1"):')
exec(body)
with ThreadPoolExecutor(4) as ex: res = list(ex.map(case, range(600)))
c = collections.Counter()
for o in res:
    for w, x in (("2", o[:4]), ("4", o[4:])):
        b1, b2, r1, r2 = x
        c[w, "base=base", b1 == b2] += 1; c[w, "r1=r1", r1 == r2] += 1; c[w, "base=r1", b1 == r1] += 1
        c[w, "status+message agree, all four", len({(v[0], v[1]) for v in x}) == 1] += 1
        c[w, "only the length written before the error differs", len({v[3] for v in x}) > 1] += 1
for k, v in sorted(c.items()): print(k, v)
