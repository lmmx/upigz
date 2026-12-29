"""Nearest-rank summaries. No pooling across targets or streams."""
import csv
import math
from itertools import groupby
from pathlib import Path

out = Path("../../../target/demand")


def rows(name):
    with (out / name).open() as f:
        return [{k: int(v) if v.isdigit() else v for k, v in r.items()}
                for r in csv.DictReader(f)]


def q(data, key, p=0.5):
    return sorted(r[key] for r in data)[math.ceil(len(data) * p) - 1]


def groups(data):
    for key, grp in groupby(data, lambda r: (r["stream"], r["kib"])):
        yield key, list(grp)


def spans():
    data = rows("spans.csv")
    assert len(data) == 5034
    assert sum(r["k"] == 1 and r["next_len"] != "" for r in data) == 376
    print("stream kib cohort k n rank50 rank90 rankMax zero zeroB% runs50 fan90 | nextN free freeB% roots50 roots90 depB% prefix50 nextFan90")
    for (name, kib), g in groups(data):
        last = max(r["i"] for r in g)
        for cohort in ("all", "start16", "next16"):
            for k in [1, 2, 4, 8, 16]:
                s = [r for r in g if r["k"] == k and
                     (cohort == "all" or
                      (cohort == "start16" and r["i"] + 15 <= last) or
                      (cohort == "next16" and 17 <= r["i"] + k <= last))]
                if not s:
                    continue
                z = [r for r in s if not r["rank"]]
                a = [r for r in s if r["next_len"] != ""]
                free = [r for r in a if not r["roots"]]
                print(name, kib, cohort, k, len(s), q(s, "rank"), q(s, "rank", .9),
                      q(s, "rank", 1), len(z), round(100*sum(r["len"] for r in z)/sum(r["len"] for r in s), 3),
                      q(s, "runs"), q(s, "fan", .9), "|", len(a), end="")
                if a:
                    n = sum(r["next_len"] for r in a)
                    print("", len(free), round(100*sum(r["next_len"] for r in free)/n, 3),
                          q(a, "roots"), q(a, "roots", .9),
                          round(100*sum(r["dependent"] for r in a)/n, 3),
                          q(a, "prefix"), q(a, "next_fan", .9))
                else:
                    print()


if __name__ == "__main__":
    spans()
