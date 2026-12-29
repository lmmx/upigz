"""Closed case registry, command builder and measurement gates. No decoder inputs."""

from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
from statistics import median
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from independent_i9 import recipe as old
from stable.cpu import trial
from stable.signal import check as handoff
from stable.audit39 import stability

require, canon = old.require, old.canon
CLOCKS = ("wall", "cpu")
SOURCES = {
    "cache": "cache/chase.c",
    "cpu": "cpu/probe.c",
    "queue": "signal/probe.c",
    "mix": "mix.c",
    "pages": "../independent_i9/probe.c",
}
# Mechanism choices for the next experiment, never inferred from its observations.
BACKING = "huge"
STEPS = 1 << 23
CLOSURE = "yield"


@dataclass(frozen=True)
class Case:
    family: str
    mode: str
    n: int
    k: int
    count: int = 0
    warm: int = 0
    seed: int = 0
    tours: int = 0
    layout: str = "spread"

    def key(self):
        return "/".join(
            map(
                str,
                (
                    self.family,
                    self.mode,
                    self.n,
                    self.k,
                    self.count,
                    self.warm,
                    self.seed,
                    self.tours,
                    self.layout,
                ),
            )
        )

    def arms(self):
        return {"cpu": "ABEX", "cache": "ABO", "queue": "ABO"}.get(self.family, "AB")

    def lanes(self, pairs):
        # Empty pairs denotes only the VM. It has four lanes for up to 20 waiters.
        if not pairs:
            return list(range(min(max(1, self.n), 4)))
        return old.placement(pairs, (self.mode, self.k, self.n, self.layout))

    def args(self, arm, pairs):
        require(arm in tuple(self.arms()), "arm")
        args = {
            "cpu": [
                self.mode,
                {"E": "exit", "X": "both"}.get(arm, "plain"),
                self.k,
                self.count,
                self.n,
            ],
            "cache": [self.mode, self.k, self.count, self.seed, int(arm == "O")],
            "queue": [self.mode, self.k, self.n, self.count, self.warm, int(arm == "O")],
            "mix": [
                self.mode,
                BACKING,
                self.n,
                self.k,
                self.count,
                self.warm,
                self.seed,
                self.tours,
            ],
            "pages": [6 if self.mode == "base" else 7, self.k],
        }[self.family]
        return list(map(str, [*args, *self.lanes(pairs)]))

    def parse(self, arm, pairs, raw):
        opts = self.args(arm, pairs)
        if self.family == "cpu":
            return {
                "run": trial.validate(
                    raw, self.mode, opts[1], self.k, self.count, self.n, self.lanes(pairs)
                )
            }
        if self.family == "pages":
            return old.parse((self.mode, self.k, self.n, self.layout), raw)
        if self.family == "queue":
            return {
                "run": handoff.parse(
                    raw, self.mode, self.k, self.n, self.count, self.warm, int(arm == "O")
                )
            }
        require(
            type(raw) is list and all(type(x) is int and 0 <= x < 2**64 for x in raw), "counters"
        )
        r = dict(zip(old.FIELDS, raw[:8], strict=True))
        require(
            not r["major"]
            and min(r["mono"], r["wall"]) > 0
            and abs(r["mono"] - r["wall"]) <= 3000 + 0.01 * r["wall"],
            "fault or clock",
        )
        if self.family == "cache":
            work, thp, spans, effort = raw[8:]
            require(
                work == self.n * self.count
                and thp == (self.n * max(2048, self.k) if self.mode == "huge" else 0),
                "chase count or backing",
            )
            if arm == "O":
                require(
                    0 < spans <= self.n * r["wall"] and 0 < effort <= 1.1 * spans + 50000 * self.n,
                    "nested clocks",
                )
                r.update(loops=spans, threads=effort)
            else:
                require(spans == effort == 0, "plain observer")
        else:
            jobs, bursts, wakes, product, lookups, thp = raw[8:14]
            factor = pow(3, self.k, 2**64)
            total = self.count * (2 * self.warm + self.count + 1) // 2
            require(
                len(raw) == 14 + self.n
                and jobs == sum(raw[14:]) == self.count
                and bursts == jobs // (1 if self.mode == "single" else self.n)
                and wakes >= bursts
                and product == (total * factor) % 2**64
                and lookups == jobs * self.tours * 2048
                and thp == (self.n * 2048 if BACKING == "huge" else 0),
                "mixed work",
            )
            r.update(jobs=jobs, returns=wakes, claims=raw[14:])
        return {"run": r}


def controls(widths, waves, sizes):
    for n in widths:
        for k in sizes:
            yield Case("cpu", CLOSURE if n else "raw", n, k, waves[0 if k <= 1 << 17 else 1])


def vm_cases():
    # All cases in a single predeclared order. No measurement changes this list.
    yield from controls((0, 1, 2, 4), (48, 12), (3 << 15, 3 << 19))
    for n in (1, 4):
        yield Case("cache", BACKING, n, 128, STEPS, seed=6101)
        yield Case("cache", BACKING, n, 128, STEPS * 3 // 2, seed=6102)
        yield Case("cache", "base", n, 1024, 1 << 21, seed=6103)
    for mode in ("signal", "broadcast"):
        for jobs in (6400, 9600):
            yield Case("queue", mode, 20, 8192, jobs, 800)
    for mode in ("single", "outside", "inside", "allocate"):
        for tours in (0, 1, 4):
            yield Case("mix", mode, 20 if mode == "single" else 4, 8192, 1200, 200, 6104, tours)
    for mode in ("base", "huge"):
        for stripe in (0, 1):
            yield Case("pages", mode, 2, stripe)


def proposal():
    yield from controls((0, 1, 4), (64, 16), (1 << 17, 1 << 21))
    for n in (1, 2, 4, 10, 20):
        for layout in ("spread", "packed") if n in (2, 10) else ("spread",):
            for kib in (128, 1024, 8192):
                yield Case(
                    "cache",
                    BACKING if kib == 128 else "base",
                    n,
                    kib,
                    STEPS if kib == 128 else 1 << 20,
                    seed=6201,
                    layout=layout,
                )
    for n in (1, 4, 10, 20):
        for k in (4096, 65536):
            for policy in ("signal",) if n == 1 else ("signal", "broadcast"):
                yield Case("queue", policy, n, k, 6400, 800)
            for mode in ("outside", "inside", "allocate"):
                yield Case("mix", mode, n, k, 1200, 200, 6202)
        for mode in ("base", "huge"):
            for stripe in range(1 + (n > 1)):
                yield Case("pages", mode, n, stripe)


def order(index, physical):
    # Adjacent independently launched replicas. Balance both within and between groups.
    seed = 6203 if physical else 6105

    def rank(key):
        return sha256(canon([seed, index // 2, key]).encode()).digest()

    cells = sorted(proposal() if physical else vm_cases(), key=lambda c: rank(c.key()))
    pairs = [(c, a) for c in cells for a in sorted(c.arms(), key=lambda a: rank([c.key(), a]))]
    return pairs[::-1] if index % 2 else pairs


def compare(x, y):
    ratios = [b / a for a, b in zip(x, y, strict=True)]
    errors = sorted(abs(v - 1) for v in ratios)
    mirror = sorted((a + b) / 2 for a, b in zip(ratios[::2], ratios[1::2], strict=True))
    return dict(
        ratio=median(ratios),
        mad_from_one=median(errors),
        p90=errors[21],
        mirror=[mirror[2], median(mirror), mirror[9]],
    )


def assess(data, physical, invalid=frozenset()):
    """data[(case, arm)] contains 24 ordered dictionaries of phases."""
    failures, diagnostics, tails = [], {}, []
    expected = set(order(0, physical))
    require(set(data) == expected and invalid <= {c for c, a in expected}, "incomplete panel")
    for c in sorted(invalid, key=lambda c: c.key()):
        failures.append(c.key() + " invalid sample, group unscored")
    for c, arm in order(0, physical):
        if c in invalid:
            continue
        samples = data[c, arm]
        phases = ("first", "rewrite", "unmap") if c.family == "pages" else ("run",)
        require(len(samples) == 24 and all(set(s) == set(phases) for s in samples), "phase count")
        for phase in phases:
            label = f"{c.key()}/{arm}/{phase}"
            d = diagnostics[label] = {}
            rows = [r[phase] for r in samples]
            if c.family in ("queue", "mix"):
                d["max_claim_share"] = max(max(r["claims"]) / r["jobs"] for r in rows)
                d["min_active_workers"] = min(sum(v > 0 for v in r["claims"]) for r in rows)
                d["returns_per_job"] = median(r["returns"] / r["jobs"] for r in rows)

            def check(ok, reason):
                if not ok:
                    failures.append(label + " " + reason)

            lanes = (max(c.n, 1) if physical else min(4, max(c.n, 1))) if phase != "unmap" else 1
            check(all(min(r["cpu"], r["usage"]) > 0 for r in rows), "nonpositive CPU")
            d["misses"] = sum(
                r["cpu"] > 1.1 * lanes * r["wall"] + 50000
                or abs(r["cpu"] - r["usage"]) > 0.1 * r["cpu"] + 20000
                for r in rows
            )
            check(d["misses"] <= 2, "accounting")
            for metric in CLOCKS:
                v = [r[metric] for r in rows]
                if min(v) <= 0:
                    check(False, metric + " nonpositive")
                    continue
                mad, drift, alternate = d[metric] = stability(v)
                check(
                    median(v) >= 1000 and mad <= 0.15 and max(drift, alternate) <= 0.20,
                    metric + " stability",
                )
                if arm != "A":
                    ref = [r[phase][metric] for r in data[c, "A"]]
                    if min(ref) <= 0:
                        continue  # already a refusal on A
                    pair = d[metric + "_vs_A"] = compare(ref, v)
                    check(0.85 <= pair["ratio"] <= 1.15, metric + " observer or replica")
                    if arm == "B":
                        check(pair["mad_from_one"] <= 0.085, metric + " A/A precision")
                        if pair["p90"] > 0.15:
                            tails.append(label + " " + metric)
            for field in ("loops", "threads"):
                if rows[0].get(field):
                    q = d["cpu_over_" + field] = median(r["cpu"] / r[field] for r in rows)
                    upper = 2 if c.family == "cpu" and c.k <= 1 << 17 else 1.5
                    check(0.85 <= q <= upper, field + " coverage")
            if c.family == "cpu" and (arm == "X" or (arm == "E" and c.n)):
                residual = [
                    r["cpu"] - r["issuer"] - sum(r["leave"]) if c.n else r["issuer"] - r["threads"]
                    for r in rows
                ]
                d["residual_ns"] = [min(residual), median(residual), max(residual)]
                check(min(residual) >= 0, "exit accounting")
    return dict(failures=failures, tails=tails, diagnostics=diagnostics, quality_pass=not failures)
