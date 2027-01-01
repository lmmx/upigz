"""damage3.py WORK: damage.py's 2,000 cases again: status and message equal, and the outputs nested."""
import collections, sys, subprocess, hashlib, random, tempfile
from concurrent.futures import ThreadPoolExecutor
src = open(sys.argv[0].replace("damage3", "damage")).read().split("with ThreadPoolExecutor(4) as ex: res")[0]
src = src.replace("hashlib.sha256(x.stdout).digest()", "x.stdout").replace('return out[0] == out[1] and out[2] == out[3], out[0][0], out[0][1][-60:].replace(t.name.encode(), b"F")',
  'return len({v[:2] for v in out}) == 1, all(max(out, key=lambda v: v[3])[2].startswith(v[2]) for v in out), out[0][0], out[0][1].split(b": ")[-1].strip()')
exec(src)
with ThreadPoolExecutor(4) as ex: res = list(ex.map(case, range(2000)))
print("cases", len(res), "status or message differs", sum(not r[0] for r in res), "outputs not nested", sum(not r[1] for r in res)); print(collections.Counter(r[2:] for r in res).most_common(9))
