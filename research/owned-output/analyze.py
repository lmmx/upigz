"""Reconstruct paired statistics, capacity checks and exact comparisons from raw records."""
from collections import Counter, defaultdict
from statistics import mean, median, stdev
from math import exp, log
from summary import rows, data
import sys


def ratio(pairs, metric):
    x = [log(a[metric] / b[metric]) for a, b in pairs]
    mid = mean(x)
    if len(x) not in (12, 16):
        return f"{exp(mid):.3f}"
    h = {12: 2.2009851601, 16: 2.1314495456}[len(x)] * stdev(x) / len(x)**0.5
    return f"{exp(mid):.3f} [{exp(mid-h):.3f},{exp(mid+h):.3f}]"


def comparisons(name):
    cells = defaultdict(dict)
    for r in rows(name):
        if r.get("exact"):
            continue
        layout = r["exe"][-1]
        tag = r["exe"][:-1]
        if name == "control":
            idx = int(r["mode"] in ("aa2", "on"))
            arm = tag
        else:
            idx = int(tag == "overlap")
            arm = "pair"
        key = (r["case"], layout, r["w"], arm)
        slots = cells[key].setdefault(r["i"], {})
        assert idx not in slots
        slots[idx] = r
    print("case layout w arm n speed [95%] inclusive [95%] cpu-ratio peakMiB A/B capMiB A/B faults A/B")
    for key, by_round in cells.items():
        pairs = [(r[0], r[1]) for r in by_round.values()]
        def both(metric, scale=1):
            return "/".join(str(round(median(row[metric] for row in arm)/scale, 2))
                            for arm in zip(*pairs))
        print(*key, len(pairs), ratio(pairs, "ns"), ratio(pairs, "incl_ns"), ratio(pairs, "cpu_ns"),
              both("VmHWM", 1024), both("capacity", 2**20), both("faults"))


def contract():
    cells = defaultdict(list)
    for r in rows("contract"):
        if not r.get("exact"):
            cells[r["exe"], r["w"], r["mode"]].append(r)
    print("exe w mode n wall_ms cpu_ms faults peakMiB retainedMiB drop_ms")
    for key, group in cells.items():
        print(*key, len(group), *(round(median(r[field] for r in group)/scale, 3)
                                 for field, scale in (("ns", 1e6), ("cpu_ns", 1e6), ("faults", 1),
                                                      ("VmHWM", 1024), ("retained_kib", 1024))),
              round(median((r["incl_ns"] - r["ns"]) / 1e6 for r in group), 3))


def memory(name):
    counts = Counter()
    groups = defaultdict(Counter)
    outcomes = defaultdict(dict)
    for r in rows(name):
        outcome = "ok" if r.get("exact") else "oom" if r.get("error") == "ERROR Io(Kind(OutOfMemory))" else f'rc{r["rc"]}'
        key = r["case"], r["w"], r["exe"][-1], r["limit"], r["i"]
        tag = r["exe"][:-1]
        assert tag not in outcomes[key]
        outcomes[key][tag] = outcome
    for (case, w, layout, limit, i), arms in outcomes.items():
        a, b = arms["stock"], arms["overlap"]
        counts[a, b] += 1
        key = (case, w, limit, layout) if name == "confirm" else (case, w)
        groups[key][a, b] += 1
        if a == "ok" and b != "ok" and name == "memory":
            print("regression", case, w, layout, limit, i, b)
    print(name, len(outcomes), counts)
    for k, v in groups.items():
        print(*k, dict(v))


def pages():
    cells = defaultdict(list)
    for row in (data / "pages.txt").read_text().splitlines():
        n, w, *times = map(int, row.split())
        cells[n >> 20, w].append(times)
    print("MiB w n allocation_ms first_ms second_ms zero_ms copy_ms drop_ms")
    for key, group in cells.items():
        print(*key, len(group), *(round(median(c)/1e6, 4) for c in zip(*group)))


def ownership():
    groups = defaultdict(dict)
    for r in rows("ownership"):
        if not r.get("exact"):
            groups[r["exe"], r["w"]].setdefault(r["i"], {})[r["mode"]] = r
    print("exe w n paired median delta untouched minus resident")
    print("wall_ms cpu_ms user_ms sys_ms faults incl_prep_ms")
    for key, group in groups.items():
        def fields(r):
            return [r["ns"]/1e6, r["cpu_ns"]/1e6, r["usage_us"][0]/1e3, r["usage_us"][1]/1e3,
                    r["faults"], (r["ns"] + r["prep"][1])/1e6]
        deltas = [[x - y for x, y in zip(fields(pair["oracle"]), fields(pair["resident"]))]
                  for pair in group.values()]
        print(*key, len(group), *(round(median(col), 3) for col in zip(*deltas)))


def maps():
    print("case exe anonymous_rw_maps unmaps remaps moved capacityMiB")
    for r in rows("maps"):
        events = r["events"]
        moves = [e for e in events if e[1] == "mremap" and not e[3]]
        print(r["case"], r["exe"], sum(e[5] and not e[3] for e in events),
              sum(e[1] == "munmap" and not e[3] for e in events),
              len(moves), sum(e[4] for e in moves), round(r["capacity"]/2**20, 3))


if __name__ == "__main__":
    for batch in sys.argv[1:]:
        if batch in ("screen", "guards", "control"):
            comparisons(batch)
        elif batch in ("memory", "confirm"):
            memory(batch)
        elif batch in ("contract", "pages", "ownership", "maps"):
            globals()[batch]()
        else:
            raise ValueError(batch)
