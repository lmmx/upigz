"""Audit the partial-publication visit optimum at 1/4. Count work outside the DP."""
from early import problem, solve
from report import rows

a, reset, n = problem()
labels = dict(zip(["q1", "q2", "q3", "end"], "123E"))
best, path = solve(a, reset, n//4, "visits")
assert "F" not in path
print("quarter-span visit optimum", best, path)
print("all replay bytes", n)
print("all tapes", sum(v["F"]["tape"] for v in a.values()) + a[37]["F"]["next_tape"])
print("wait edges (dense seed copies)", path.count("E"), path.count("E")*32768)
selected = [a[i][c] for i, c in enumerate(path, 1) if c != "E"]
for key in ("discover", "sets", "d", "refs", "reads", "words", "moves", "lit_hits", "merges", "roots"):
    print(key, sum(r[key] for r in selected))
print("bitmap words", len(selected)*512)
print("tag + slot bytes", sum(r["d"]*4 for r in selected))
print("cut lookahead bound", sum(r["cut"] > 0 for r in selected))
# Practical two-stage variant. At time zero, scatter all entries into
# partial u16 windows. Positive cuts have no early roots. A zero cut
# forwards only the pending subset. Revisit exactly those slots via a list.
late = 0
last = None
states = {(r["i"], labels[r["mode"]], r["body"]): r for r in rows("release.csv")}
for i, c in enumerate(path, 1):
    if c == "E":
        last = i, c
        continue
    if c in "123":
        last = i, c
    if last:
        state = states[*last, i+1]
        late += state["late"]
        if not state["late"]:
            last = None
print("late slot IDs and second writes (excluding E)", late)
print("three tapes for bypass", sum(a[i]["S"]["tape"] for i in (3, 4, 5)))
