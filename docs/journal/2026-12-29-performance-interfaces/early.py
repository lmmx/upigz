"""Partially available seeds. Each positive cut starts a new delayed batch."""
from collections import defaultdict
from bound import work
from report import groups, rows


def solve(cost, reset, limit, metric):
    # After a positive cut the current mask is fixed by that cut. Two masks
    # with the same first free body behave identically until the next cut,
    # which overwrites both masks. 39 means no reset in these 38 bodies.
    front = {39: [(0, 0, "")]}
    for i, arms in cost.items():
        options = defaultdict(list)
        for expires, states in front.items():
            for t, price, seq in states:
                if t + arms["F"]["n"] > limit:
                    continue
                for code, r in arms.items():
                    deadline = expires if code in "FS" else reset.get((i, code), 39)
                    start = t + r["cut"]
                    if deadline == i+1:
                        deadline, start = 39, 0
                    options[deadline].append((start, price+work(r, metric), seq+code))
        front = defaultdict(list)
        for deadline, states in options.items():
            for state in sorted(states):
                if not front[deadline] or state[1] < front[deadline][-1][1]:
                    front[deadline].append(state)
    return min((value, seq) for states in front.values() for t, value, seq in states
               if t+cost[37]["F"]["next_n"] <= limit)


def problem():
    labels = dict(zip(["full", "selected", "q1", "q2", "q3", "end"], "FS123E"))
    reset = {(r["i"], labels[r["mode"]]): r["body"]
             for r in rows("release.csv") if r["late"] == 0}
    cost = defaultdict(dict)
    for r in dict(groups(rows("cost.csv")))["wd-256", 1024]:
        cost[r["i"]][labels[r["mode"]]] = r
        cost[r["i"]]["E"] = dict(cut=r["n"], reads=0, moves=0, lit_hits=0)
    assert list(cost) == list(range(1, 38))
    total = sum(a["F"]["n"] for a in cost.values()) + cost[37]["F"]["next_n"]
    return cost, reset, total


def main():
    cost, reset, total = problem()
    print("first free body by preceding cut", sorted(reset.items()))
    for metric in ["reads", "visits"]:
        baseline = sum(work(a["F"], metric) for a in cost.values())
        for p in (2, 4, 10):
            best, path = solve(cost, reset, total//p, metric)
            t = longest = 0
            jumps = []
            prev = None
            for i, code in enumerate(path, 1):
                longest = max(longest, t+cost[i]["F"]["n"])
                if code not in "FS":
                    prev = (i, code)
                t += cost[i][code]["cut"]
                if reset.get(prev) == i+1:
                    jumps.append((prev, i+1, t))
                    t = 0
            longest = max(longest, t+cost[37]["F"]["next_n"])
            assert longest*p <= total
            ledger = {k: sum(work(cost[i][c], k) for i, c in enumerate(path, 1))
                      for k in ("reads", "visits")}
            assert ledger[metric] == best
            print(metric, p, best, f"{100*best/baseline:.3f}%", path, "resets", jumps, ledger)


if __name__ == "__main__":
    main()
