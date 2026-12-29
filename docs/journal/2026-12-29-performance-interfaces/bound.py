"""Exact rational lower bound on work for mixed cuts with whole-body release."""
from fractions import Fraction
from itertools import combinations

from report import groups, rows


def work(r, metric):
    return r["reads"] if metric == "reads" else r["moves"] + r["lit_hits"]


def bound(edges, limit):
    # Dual relaxation. Any nonnegative slope proves a bound. The maximum
    # of this concave piecewise-linear function occurs at an intersection.
    slopes = {Fraction(0)}
    for choices in edges:
        for (x, u), (y, v) in combinations(choices, 2):
            if x != y and (u-v)*(y-x) > 0:
                slopes.add(Fraction(u-v, y-x))
    best = (0, Fraction(0))
    for slope in sorted(slopes):
        p, q = slope.numerator, slope.denominator
        value = sum(min(q*w + p*c for c, w in choices) for choices in edges)
        best = max(best, (-((p*limit-value) // q), slope))
    return best


def solve(edges, sizes, limit):
    # State (earliest release, work so far, choices). Both objectives are
    # monotone, so a later no-cheaper state cannot improve any suffix.
    frontier = [(0, 0, "")]
    for choices, n in zip(edges, sizes[:-1], strict=True):
        options = sorted((t+c, cost+w, path+label)
                         for t, cost, path in frontier if t+n <= limit
                         for (c, w), label in zip(choices, "FS123E"))
        frontier = []
        for row in options:
            if not frontier or row[1] < frontier[-1][1]:
                frontier.append(row)
    last = sizes[-1]
    return min((cost, path) for t, cost, path in frontier if t+last <= limit)


def main():
    by_arm = {r["mode"]: {} for r in rows("cost.csv")}
    g = dict(groups(rows("cost.csv")))["wd-256", 1024]
    for r in g:
        assert r["roots"] > 0
        by_arm[r["mode"]][r["i"]] = r
    baseline = by_arm["full"]
    labels = dict(zip("FS123", by_arm, strict=True))
    assert list(baseline) == list(range(1, 38))
    assert all(sorted(a) == list(range(1, 38)) for a in by_arm.values())
    last = baseline[37]["next_n"]
    total = sum(r["n"] for r in baseline.values()) + last
    print("replay bytes", total, "last", last)
    for metric in ("reads", "visits"):
        ref = sum(work(r, metric) for r in baseline.values())
        edges = [[(a[i]["cut"], work(a[i], metric)) for a in by_arm.values()]
                 + [(r["n"], 0)] for i, r in baseline.items()]
        sizes = [r["n"] for r in baseline.values()] + [last]
        assert list(by_arm) == ["full", "selected", "q1", "q2", "q3"]
        for p in [2, 4, 10]:
            budget = total//p-last
            minimum, slope = bound(edges, budget)
            exact, path = solve(edges, sizes, total//p)
            assert exact >= minimum
            release = 0
            for n, choices, action in zip(sizes[:-1], edges, path, strict=True):
                assert release+n <= total//p
                release += choices["FS123E".index(action)][0]
            assert release+last <= total//p
            print(metric, "span <= 1/"+str(p), "cut budget", budget, "lambda", slope,
                  "at least", minimum, "/", ref, f"({100*minimum/ref:.3f}%)",
                  "exact", exact, f"({100*exact/ref:.3f}%)", path)
            print("  schedule totals", end="")
            for key in ["reads", "visits"]:
                counter = sum(work(by_arm[labels[arm]][i], key)
                              for i, arm in enumerate(path, 1) if arm != "E")
                if key == metric:
                    assert counter == exact
                print("", key, counter, end="")
            print()


if __name__ == "__main__":
    main()
