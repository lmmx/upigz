#!/usr/bin/env python3
"""The timing model: prices from the price files, forecasts for the rest, and their score.

    model.py fit EVIDENCE OUT        prices, and how well they fit the files that set them
    model.py prices EVIDENCE OUT     the same prices, as the site shows them
    model.py forecast EVIDENCE OUT   absolute times for the held-out files, with the baselines'
    model.py score FORECAST TIMES OUT

EVIDENCE is a directory with work.json.gz (counted), probe.json.gz, trace.json.xz and time-price.json
(measure.py), and machine.json. Nothing but the standard library is used, so that the i9 run can fit and freeze its own
forecast. Times are nanoseconds.
"""

import argparse
import bisect
import gzip
import hashlib
import json
import lzma
import math
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import schedule  # noqa: E402
from measure import CONTRACTS, CRATE, FILES, WORKERS, chunk_kib, unpack  # noqa: E402

# trace.rs's stages
STAGES = [
    "find",
    "member",
    "pass1",
    "commit",
    "replay",
    "head",
    "write",
    "direct",
    "alloc",
    "spawn",
    "lock",
    "wait",
    "join",
    "life",
    "findall",
    "call",
    "trim",
]
ID = {s: i for i, s in enumerate(STAGES)}
# work in a chunk, in probe.rs's order from `out`
WORK = [
    "out",
    "blocks",
    "lits",
    "cmds",
    "match_bytes",
    "long_matches",
    "near_matches",
    "far_matches",
    "runs",
]
SYMBOLS = ["lits", "cmds", "match_bytes", "long_matches", "near_matches", "far_matches", "runs"]
if CRATE != "0.1.5":
    # Bytes of stored blocks are only copied. 0.1.5's evidence counts them as literals, which is why its
    # forecast missed on files that hardly compress
    WORK.append("stored")
    # `turns`: how uncertain it is whether the next symbol is a literal or a match, in bits, summed over the symbols. It
    # stands for mispredicted branches, which the research host can't count
    SYMBOLS += ["stored", "turns"]
# The one pass joins two short literals in one look-up, so the bits that they take count too
ONE_PASS = SYMBOLS + ["bits"] if CRATE != "0.1.5" else SYMBOLS
LEADS = CRATE not in ("0.1.5", "0.1.6")  # two workers decode as src/decode/lead.rs does, and the command reads on its threads
SCRATCH = 200 << 10  # a thread's own pass-1 state
MODELS = ("stages", "rate", "fixed+rate")
EVIDENCE = ("work.json.gz", "probe.json.gz", "trace.json.xz", "time-price.json", "machine.json")
T95 = {6: 1.943, 7: 1.895, 8: 1.860, 9: 1.833}  # (one-sided 95% Student t, by price files less one)


def load(path):
    path = Path(path)
    opener = {".gz": gzip.open, ".xz": lzma.open}.get(path.suffix, open)
    with opener(path, "rt") as f:
        return json.load(f)


def nnls(rows, ys, weigh=None, rounds=3000):
    """Least squares with no coefficient below zero: cyclic coordinate descent.

    On relative errors, unless `weigh` gives each row's own size. With that, one coefficient is total
    time over total size, so a price keeps the time that a few slow pieces took.
    """
    k = len(rows[0])
    weigh = [math.sqrt(max(w, 1e-9)) for w in weigh] if weigh else ys
    scaled = [[x / w for x in r] for r, w in zip(rows, weigh)]
    size = [max(max(r[j] for r in scaled), 1e-300) for j in range(k)]
    scaled = [[x / s for x, s in zip(r, size)] for r in scaled]
    gram = [[math.fsum(r[i] * r[j] for r in scaled) for j in range(k)] for i in range(k)]
    goal = [y / w for y, w in zip(ys, weigh)]
    rhs = [math.fsum(r[i] * g for r, g in zip(scaled, goal)) for i in range(k)]
    b = [0.0] * k
    for _ in range(rounds):
        moved = 0
        for i in range(k):
            if gram[i][i] > 0:
                new = max(
                    0.0, b[i] + (rhs[i] - math.fsum(g * x for g, x in zip(gram[i], b))) / gram[i][i]
                )
                moved = max(moved, abs(new - b[i]))
                b[i] = new
        if moved < 1e-12:
            break
    return [x / s for x, s in zip(b, size)]


def dot(coefs, work, fields):
    return sum(c * work[f] for c, f in zip(coefs, fields))


def named(row):
    return derived(dict(zip(WORK, row)))


def derived(w):
    """`w` with what is worked out from its counts. Not additive, so it is done for each piece and then summed."""
    n = w["lits"] + w["cmds"]
    p = w["cmds"] / n if n else 0
    w["turns"] = -n * (p * math.log2(p) + (1 - p) * math.log2(1 - p)) if 0 < p < 1 else 0.0
    if "in_bits" in w:
        w["bits"] = w["in_bits"] - 8 * w.get("stored", 0)
    return w


def tape(w):
    """The bytes of a token buffer."""
    return w["lits"] + w.get("stored", 0) + 4 * w["cmds"]


def median_by(rows, key, value):
    got = {}
    for r in rows:
        got.setdefault(key(r), []).append(value(r))
    return {k: statistics.median(v) for k, v in got.items()}


class Fit:
    """Every price, from some of the price files."""

    def __init__(self, ev, files):
        self.files, self.ev = files, ev
        self.base_prices()
        self.trace_prices()
        self.residual_prices()

    # ---------------------------------------------------------------- one thread, one chunk at a time

    def base_prices(self):
        f = self.ev["probe"]["fields"]
        rows = [
            derived(dict(zip(f, c)))
            for n in self.files
            for k, p in self.ev["probe"]["files"].items()
            if k.split("/")[0] == n
            for c in p["chunks"]
        ]
        # (0.1.5 was fitted on relative errors. A price should keep the time that slow chunks took)
        fit = nnls if CRATE == "0.1.5" else lambda xs, ys: nnls(xs, [max(1, y) for y in ys], [max(1, y) for y in ys])
        self.base = {
            "tables": fit([[r["blocks"]] for r in rows], [max(1, r["tables_ns"]) for r in rows]),
            "pass1": fit(
                [[r[s] for s in SYMBOLS] for r in rows], [r["p1_ns"] - r["tables_ns"] for r in rows]
            ),
            "copy": fit(
                [[r[s] for s in SYMBOLS] for r in rows],
                [r["replay_ns"] - r["crc_ns"] for r in rows],
            ),
            "crc": fit([[r["out"]] for r in rows], [r["crc_ns"] for r in rows]),
            "direct_tables": fit(
                [[r["blocks"]] for r in rows], [max(1, r["direct_tables_ns"]) for r in rows]
            ),
            "direct": fit(
                [[r[s] for s in ONE_PASS] for r in rows],
                [r["direct_ns"] - r["direct_tables_ns"] - r["direct_crc_ns"] for r in rows],
            ),
            "direct_crc": fit(
                [[r["out"]] for r in rows], [max(1, r["direct_crc_ns"]) for r in rows]
            ),
        }

    def pass1_base(self, w):
        return dot(self.base["tables"], w, ["blocks"]) + dot(self.base["pass1"], w, SYMBOLS)

    def replay_base(self, w):
        return dot(self.base["copy"], w, SYMBOLS) + self.base["crc"][0] * w["out"]

    def direct_base(self, w):
        return (
            dot(self.base["direct_tables"], w, ["blocks"])
            + dot(self.base["direct"], w, ONE_PASS)
            + self.base["direct_crc"][0] * w["out"]
        )

    # ---------------------------------------------------------------- in the decoder, at each count

    def trace_prices(self):
        runs = [r for r in self.ev["trace"]["runs"] if r["file"] in self.files]
        self.at, self.cpus = {}, self.ev["machine"]["cpus"]
        for t in WORKERS:
            if (
                t > self.cpus
            ):  # (a piece's time there is mostly its share of a processor: schedule.shared)
                self.at[t] = self.at[max(w for w in WORKERS if w <= self.cpus)]
                continue
            here = [r for r in runs if r["workers"] == t]
            p = {}
            if t == 1:
                rows, ys = [], []
                for r in here:
                    w = total(self.ev["work"]["files"][f"{r['file']}/{chunk_kib(r['file'], 1)}"])
                    fresh = r["contract"] == "fresh"
                    # call time outside the decoder's own span is under a microsecond
                    rows.append([self.direct_base(w), w["out"] * fresh, w["out"] * (not fresh)])
                    ys.append(span(r, "direct"))
                p["direct"], p["direct_fresh_byte"], p["direct_stream_byte"] = nnls(rows, ys)
            else:
                p.update(self.pipeline_prices(here, LEADS and t == 2))
            self.at[t] = p
        # Only 10 threads and more look for a second member. Half of the looks aren't interrupted
        looks = [(e[4] - e[3]) / e[5] for r in runs for e in r["events"] if e[0] == ID["member"]]
        self.member = statistics.median(looks) if looks else 0.0
        # Outside the decoder: loading the file, freeing it, and the process around both
        cli = [r for r in runs if r["contract"] == "cli"]
        size = lambda r: FILES[r["file"]]["gzip_bytes"]  # noqa: E731
        self.load = nnls([[1, size(r)] for r in cli], [r["head"][3] for r in cli])
        self.loads = {}
        for t in WORKERS:
            here = [r for r in cli if r["workers"] == t or not LEADS]
            self.loads[t] = nnls([[1, size(r)] for r in here], [r["head"][3] for r in here])
        self.free = nnls([[1, size(r)] for r in cli], [max(1, r["head"][4]) for r in cli])
        self.process = statistics.median(r["wall"] - r["head"][5] for r in cli if r["workers"] == 1)

    def pipeline_prices(self, runs, lead=False):
        p = {}
        rows = {s: ([], []) for s in ("pass1", "replay", "head", "find", "write", "lead")}
        commit, spawn, trim, outside = [], [], {"fresh": [], "stream": []}, []
        for r in runs:
            kind = "fresh" if r["contract"] == "fresh" else "stream"
            work = self.ev["work"]["files"][f"{r['file']}/{chunk_kib(r['file'], r['workers'])}"]
            segs = {
                (s[1] if s[0] == 0 else prev): named(s[5:])
                for prev, s in continued(work["segments"])
            }
            chunks = [named(c[1 : 1 + len(WORK)]) for c in work["chunks"]]
            if lead:  # (by the bit where a replayed chunk ends, and where a direct decode starts)
                chunks = {s[3]: named(s[5:]) for s in work["segments"] if s[0] == 0 and s[4] != schedule.ERROR}
                pieces = {}
                for prev, s in continued(work["segments"]):
                    at = s[1] if s[0] == 0 else prev
                    pieces[at] = derived(dict(zip(["in_bits", *WORK], [s[3] - at, *s[5:]])))
            held, made = tokens_made(r["events"])
            for i, e in enumerate(r["events"]):
                s, _, ident, t0, t1, *aux = e
                d, name = max(1, t1 - t0), STAGES[s]
                if name == "pass1":
                    w = segs.get(ident)
                    if w and w["lits"] + w["cmds"] > 2000:  # (not a false start that fails at once)
                        cold = tape(w) * (i in made)
                        add(rows[name], [self.pass1_base(w), cold], d)
                elif name == "replay":
                    w = chunks[ident]
                    cold = w["out"] if kind == "fresh" or d - aux[1] > 2000 else 0
                    add(rows[name], [self.replay_base(w), cold], d)
                elif name == "direct" and lead:
                    w = pieces[ident]
                    add(rows["lead"], [self.direct_base(w), w["out"] * (kind == "fresh"), w["out"] * (kind != "fresh")], d)
                elif name == "head":
                    add(rows[name], [self.replay_base(chunks[ident])], d)
                elif name == "find":
                    add(rows[name], [1, aux[0]], d)
                elif name == "write":
                    add(rows[name], [1, aux[0]], d)
                elif name == "commit":
                    commit.append(d / max(1, aux[0]))
                elif name == "spawn" and ident:
                    spawn.append(d / ident)
                elif name == "trim":
                    trim[kind].append(d)
            del held
        if lead:
            p["lead"] = nnls(*rows["lead"], [x[0] for x in rows["lead"][0]])
        del rows["lead"]
        for name, (xs, ys) in rows.items():
            p[name] = (
                nnls(
                    xs,
                    ys,
                    [sum(x[:1]) if name != "find" and name != "write" else 1 + x[1] for x in xs],
                )
                if xs
                else [0.0, 0.0]
            )
        p["commit"] = statistics.median(commit)
        p["spawn"] = statistics.median(spawn)
        p["wake"] = statistics.median(d for r in runs for d in wakes(r["events"]))
        p["trim"] = {k: statistics.median(v) for k, v in trim.items()}
        return p

    # ---------------------------------------------------------------- what is left

    def residual_prices(self):
        """A factor for what the account leaves out, from the published crate's own times."""
        self.rest = {}
        for t in WORKERS:
            cells = {
                (n, c): v for (n, c, w), v in self.ev["plain"].items() if w == t and n in self.files
            }
            for c in CONTRACTS:
                self.rest[c, t] = math.exp(
                    statistics.mean(
                        math.log(v / self.seconds(n, c2, t, raw=True))
                        for (n, c2), v in cells.items()
                        if c2 == c
                    )
                )

    # ---------------------------------------------------------------- a forecast

    def prices(self, t, change=None):
        return Prices(self, t, change or {})

    def seconds(self, name, contract, t, raw=False, change=None, log=None):
        """One cell, in nanoseconds. `log` collects (stage, thread, from, to)."""
        work = self.ev["work"]["files"][f"{name}/{chunk_kib(name, t)}"]
        change = change or {}
        size = FILES[name]["gzip_bytes"]
        log = [] if log is None else log
        at = 0.0
        if contract == "cli":
            for stage, d in (
                ("process", self.process),
                ("load", self.loads[t][0] + self.loads[t][1] * size),
            ):
                d *= change.get(stage, 1)
                log.append((stage, 0, at, at + d))
                at += d
        fresh = contract == "fresh"
        if t == 1:
            w, p = total(work), self.at[1]
            parts = {
                "direct": self.direct_base(w) * p["direct"],
                "place" if fresh else "deliver": w["out"]
                * p["direct_fresh_byte" if fresh else "direct_stream_byte"],
            }
            for stage, d in parts.items():
                d *= change.get(stage, 1)
                log.append((stage, 0, at, at + d))
                at += d
        else:
            p = self.prices(t, change)
            # (a file in which a second member seems to start goes back to long chunks: none here)
            if work["several"] and t >= 10:
                raise ValueError(f"{name}: the schedule for several members isn't modelled")
            one = chunk_kib(name, t) == 256
            end, found = schedule.search(work["scans"], work["chunk"], t, p, one)
            if LEADS and t == 2:
                end, rows = schedule.Lead(work, p, fresh).run(end)
            else:
                # (stream.rs workers(): one fewer where they would take every processor)
                spare = LEADS and not fresh and t >= 20 and t == self.cpus and -(-size // work["chunk"]) >= t
                end, rows = schedule.Pipeline(work, t - spare, p, fresh).run(end)
            end, rows = schedule.shared(found + rows, end, self.cpus)
            log += [(s, w, a + at, b + at) for s, w, a, b in rows]
            end += at
            trim = self.at[t]["trim"]["fresh" if fresh else "stream"] * change.get("trim", 1)
            log.append(("trim", 0, end, end + trim))
            at = end + trim
        if contract == "cli":
            d = (self.free[0] + self.free[1] * size) * change.get("free", 1)
            log.append(("free", 0, at, at + d))
            at += d
        return at if raw else at * self.rest[contract, t]


class Prices:
    """What schedule.py asks for, at one thread count."""

    def __init__(self, fit, t, change):
        self.fit, self.at = fit, fit.at[t]
        self.by = lambda s: change.get(s, 1)
        self.more = lambda s: change.get(s + "+", 0)  # (nanoseconds on every piece)
        self.commit = self.at["commit"] * self.by("commit")
        self.spawn = self.at["spawn"] * self.by("spawn")
        self.wake = self.at["wake"] * self.by("wake")

    def member(self, chunk):
        return self.fit.member * chunk * self.by("member")

    def find(self, bits):
        a, b = self.at["find"]
        return (a + b * bits) * self.by("find")

    def pass1(self, seg, cold):
        w = named(seg[5:])
        a, b = self.at["pass1"]
        return (self.fit.pass1_base(w) * a + b * cold * tape(w)) * self.by(
            "pass1"
        ) + self.more("pass1")

    def replay(self, chunk, cold, _fresh):
        a, b = self.at["replay"]
        return self.fit.replay_base(named(chunk[1 : 1 + len(WORK)])) * a * self.by(
            "replay"
        ) + b * cold * self.by("place") + self.more("replay")

    def head(self, chunk):
        return self.fit.replay_base(named(chunk[1 : 1 + len(WORK)])) * self.at["head"][0] * self.by("replay")

    def direct(self, seg, bits, fresh):
        """One stretch decoded in one pass beside a helper: its decoding, then what its output costs by the byte."""
        w = derived(dict(zip(["in_bits", *WORK], [bits, *seg[5:]])))
        a, new, sent = self.at["lead"]
        yield "direct", self.fit.direct_base(w) * a * self.by("direct") + self.more("direct")
        yield ("place", w["out"] * new * self.by("place")) if fresh else ("deliver", w["out"] * sent * self.by("deliver"))

    def write(self, size):
        a, b = self.at["write"]
        return (a + b * size) * self.by("write")


def add(pair, x, y):
    pair[0].append(x)
    pair[1].append(y)


def span(run, stage):
    return sum(e[4] - e[3] for e in run["events"] if e[0] == ID[stage])


def total(work):
    pieces = [derived(dict(zip(["in_bits", *WORK], c))) for c in work["chunks"]]
    return {f: sum(p[f] for p in pieces) for f in pieces[0]}


def continued(segments):
    """Each segment with the bit it goes on from."""
    end = {}
    for s in segments:
        yield end.get(s[1]), s
        end[s[1]] = s[3]


def wakes(events):
    """From the end of the work that let a waiting thread go on, to that thread running again."""
    done = sorted(
        (e[4], e[1])
        for e in events
        if STAGES[e[0]] in ("pass1", "replay", "head", "write", "commit")
    )
    ends = [t for t, _ in done]
    for e in events:
        if e[0] == ID["wait"]:
            i = bisect.bisect_left(ends, e[4]) - 1
            while i >= 0 and done[i][1] == e[1]:
                i -= 1
            if i >= 0 and ends[i] >= e[3]:
                yield e[4] - ends[i]


def tokens_made(events):
    """Which pass-1 events (by index) had to make a token buffer: those that found none free."""
    steps = []
    for i, e in enumerate(events):
        if e[0] == ID["pass1"]:
            steps.append((e[3], 1, i))
        elif e[0] in (ID["replay"], ID["head"]):
            steps.append((e[4], -1, i))
    held = most = 0
    made = set()
    for _, d, i in sorted(steps):
        held += d
        if held > most:
            most = held
            made.add(i)
    return held, made


# -------------------------------------------------------------------- bytes only


class Bytes:
    """What a rate knows: the decoded size. `fixed` adds a cost that every file pays."""

    def __init__(self, plain, files, fixed):
        self.fits = {}
        for c in CONTRACTS:
            for t in WORKERS:
                cells = [(FILES[n]["decoded_bytes"], plain[n, c, t]) for n in files]
                if fixed:
                    self.fits[c, t] = nnls([[1, u] for u, _ in cells], [y for _, y in cells])
                else:  # (the geometric mean of the files' rates)
                    self.fits[c, t] = [
                        0,
                        math.exp(statistics.mean(math.log(y / u) for u, y in cells)),
                    ]

    def seconds(self, name, c, t):
        a, b = self.fits[c, t]
        return a + b * FILES[name]["decoded_bytes"]


def evidence(where):
    where = Path(where)
    ev = {
        "work": load(where / "work.json.gz"),
        "probe": load(where / "probe.json.gz"),
        "trace": load(where / "trace.json.xz"),
        "machine": load(where / "machine.json"),
    }
    for r in ev["trace"]["runs"]:
        r["events"] = unpack(r["events"])
    ev["plain"] = median_by(
        load(where / "time-price.json")["rows"], lambda r: (r[0], r[1], r[2]), lambda r: r[4]
    )
    return ev


def models(ev, files):
    return {
        "stages": Fit(ev, files),
        "rate": Bytes(ev["plain"], files, False),
        "fixed+rate": Bytes(ev["plain"], files, True),
    }


def leave_one_out(ev):
    """Each price file forecast by the others: [model][(file, contract, workers)] -> log error."""
    files = [n for n, f in FILES.items() if f["role"] == "price"]
    out = {}
    for n in files:
        for m, fit in models(ev, [x for x in files if x != n]).items():
            for c in CONTRACTS:
                for t in WORKERS:
                    out.setdefault(m, {})[n, c, t] = math.log(
                        fit.seconds(n, c, t) / ev["plain"][n, c, t]
                    )
    return out


def group(t):
    return "1" if t == 1 else "2-4" if t <= 4 else "10-20"


def spreads(loo):
    """The 90% half-width, in logs: the spread of the left-out files' errors, by route."""
    out = {}
    for m, cells in loo.items():
        for g in ("1", "2-4", "10-20"):
            by_file = {}
            for (n, _, t), e in cells.items():
                if group(t) == g:
                    by_file.setdefault(n, []).append(e * e)
            # (a file's cells move together, so the files are what is counted)
            out[m, g] = T95[len(by_file) - 1] * math.sqrt(
                statistics.mean(statistics.mean(v) for v in by_file.values())
                * (1 + 1 / len(by_file))
            )
    return out


def ape(logs):
    return [100 * abs(math.exp(e) - 1) for e in logs]


def fit_command(where, out):
    ev = evidence(where)
    files = [n for n, f in FILES.items() if f["role"] == "price"]
    fit = Fit(ev, files)
    loo = leave_one_out(ev)
    inside = [
        math.log(fit.seconds(n, c, t) / ev["plain"][n, c, t])
        for n in files
        for c in CONTRACTS
        for t in WORKERS
    ]
    data = {
        "base": {
            k: dict(
                zip(
                    (ONE_PASS if k == "direct" else SYMBOLS)
                    if k in ("pass1", "copy", "direct")
                    else ["blocks" if "tables" in k else "out"],
                    v,
                )
            )
            for k, v in fit.base.items()
        },
        "at": fit.at,
        "member": fit.member,
        "load": fit.loads,
        "free": fit.free,
        "process": fit.process,
        "rest": {f"{c}/{t}": v for (c, t), v in fit.rest.items()},
        "fit_median_ape": statistics.median(ape(inside)),
        "left_out": {
            m: {
                "median_ape": statistics.median(ape(v.values())),
                "mean_ape": statistics.mean(ape(v.values())),
                "by_workers": {
                    t: statistics.median(ape([e for k, e in v.items() if k[2] == t]))
                    for t in WORKERS
                },
                "by_file": {
                    n: statistics.mean(ape([e for k, e in v.items() if k[0] == n])) for n in files
                },
            }
            for m, v in loo.items()
        },
        "half_width": {f"{m}/{g}": v for (m, g), v in spreads(loo).items()},
    }
    Path(out).write_text(json.dumps(data, indent=1) + "\n")
    print(
        json.dumps(
            {k: data[k] for k in ("fit_median_ape", "left_out", "half_width", "rest")}, indent=1
        )
    )


def prices_command(where, out):
    """The prices by themselves, in the units that the page shows (readout.toml registers each)."""
    ev = evidence(where)
    fit = Fit(ev, [n for n, f in FILES.items() if f["role"] == "price"])
    most = max(t for t in WORKERS if t <= fit.cpus)
    at, b = fit.at[most], fit.base
    sym = lambda k, f, by=1: b[k][ONE_PASS.index(f)] * by  # noqa: E731
    got = {"one_pass_table_us": b["direct_tables"][0] * fit.at[1]["direct"] / 1e3, "pass1_table_us": b["tables"][0] * at["pass1"][0] / 1e3}
    for name, key, by in (("one_pass", "direct", fit.at[1]["direct"]), ("pass1", "pass1", at["pass1"][0]), ("replay", "copy", at["replay"][0])):
        for what, f in (("literal", "lits"), ("command", "cmds"), ("match_byte", "match_bytes"), ("long_match", "long_matches"), ("near_match", "near_matches"), ("far_match", "far_matches"), ("run", "runs"), ("stored_byte", "stored"), ("turn", "turns"), ("bit", "bits")):
            if f in (ONE_PASS if key == "direct" else SYMBOLS) and sym(key, f):  # (a term that fitted at nothing has no price)
                got[f"{name}_{what}_ns"] = sym(key, f, by)
    got |= {
        "crc_ns_per_kb": b["crc"][0] * 1e3, "one_pass_fresh_ns_per_kb": fit.at[1]["direct_fresh_byte"] * 1e3,
        "one_pass_stream_ns_per_kb": fit.at[1]["direct_stream_byte"] * 1e3, "first_touch_ns_per_kb": at["replay"][1] * 1e3,
        "find_us": at["find"][0] / 1e3, "find_us_per_kb": at["find"][1] * 8, "member_us_per_kb": fit.member,
        "handover_us": at["commit"] / 1e3, "spawn_us": at["spawn"] / 1e3, "wake_us": at["wake"] / 1e3,
        "process_ms": fit.process / 1e6, "load_ms_per_mb": fit.loads[1][1], "free_ms_per_mb": fit.free[1],
    }
    for c in CONTRACTS:
        got[f"left_over_{c}"] = {str(t): fit.rest[c, t] for t in WORKERS}
    Path(out).write_text(json.dumps({"schema": "upigz-stage-prices/v1", "crate": CRATE, "machine": ev["machine"],
                                     "threads": most, "prices": got}, indent=1) + "\n")
    print(json.dumps({k: v if isinstance(v, dict) else round(v, 3) for k, v in got.items()}))


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def forecast_command(where, out):
    """Every held-out cell by every model, with its 90% interval, and what they were made from."""
    ev = evidence(where)
    price = [n for n, f in FILES.items() if f["role"] == "price"]
    half, made = spreads(leave_one_out(ev)), models(ev, price)
    cells = []
    for n in (n for n, f in FILES.items() if f["role"] == "heldout"):
        for c in CONTRACTS:
            for t in WORKERS:
                cell = {"file": n, "contract": c, "workers": t}
                for m, fit in made.items():
                    ns, h = fit.seconds(n, c, t), half[m, group(t)]
                    cell[m] = [round(ns), round(ns * math.exp(-h)), round(ns * math.exp(h))]
                cells.append(cell)
    sources = {p.name: digest(p) for p in sorted(Path(where).iterdir()) if p.name in EVIDENCE}
    sources |= {
        p: digest(HERE / p) for p in ("files.json", "measure.py", "model.py", "schedule.py")
    }
    data = {
        "schema": "upigz-timing-forecast/v1",
        "crate": CRATE,
        "machine": ev["machine"],
        "columns": ["ns", "low", "high"],
        "interval": 0.9,
        "sources": sources,
        "cells": cells,
    }
    Path(out).write_text(json.dumps(data, indent=1) + "\n")
    for n in dict.fromkeys(c["file"] for c in cells):
        print(f"{n:17}", *(f"{c['stages'][0] / 1e6:7.1f}" for c in cells if c["file"] == n))


def median_interval(values):
    """The narrowest pair of order statistics that holds the median at least 95% of the time."""
    v, n = sorted(values), len(values)
    k = 0
    while k + 1 < n // 2 and 2 * sum(math.comb(n, i) for i in range(k + 2)) / 2**n <= 0.05:
        k += 1
    return v[k], v[n - 1 - k]


def calls(cells, value):
    """Which way each comparison goes: pairs of files per byte, and each step up in workers."""
    out = {}
    for c in CONTRACTS:
        for t, more in zip(WORKERS, WORKERS[1:]):
            for n in {k[0] for k in cells}:
                out["workers", n, c, t, more] = (value(n, c, t), value(n, c, more))
        for t in WORKERS:
            files = sorted({k[0] for k in cells})
            for i, a in enumerate(files):
                for b in files[i + 1 :]:
                    out["files", a, b, c, t] = tuple(
                        tuple(x / FILES[n]["decoded_bytes"] for x in value(n, c, t)) for n in (a, b)
                    )
    return out


def way(a, b):
    """-1 or 1 when two ranges are apart, else 0."""
    return -1 if a[1] < b[0] else 1 if b[1] < a[0] else 0


def score_command(forecast, times, out):
    f, got = load(forecast), load(times)
    rounds = {}
    for n, c, t, _, ns, *_ in got["rows"]:
        rounds.setdefault((n, c, t), []).append(ns)
    seen = {k: statistics.median(v) for k, v in rounds.items()}
    sure = {k: median_interval(v) for k, v in rounds.items()}
    said = {(c["file"], c["contract"], c["workers"]): c for c in f["cells"]}
    if set(said) != set(seen):
        sys.exit("the forecast and the times are of different cells")
    truth = calls(seen, lambda *k: sure[k])
    data = {
        "forecast_sha256": digest(forecast),
        "times_sha256": digest(times),
        "forecast_commit": got.get("forecast_commit"),
        "rounds": got["rounds"],
        "cells": [
            {
                "file": k[0],
                "contract": k[1],
                "workers": k[2],
                "ns": seen[k],
                "sure": sure[k],
                **{m: said[k][m] for m in MODELS},
            }
            for k in said
        ],
        "models": {},
    }
    for m in MODELS:
        logs = {k: math.log(said[k][m][0] / seen[k]) for k in said}

        def stats(pick):
            e = [v for k, v in logs.items() if pick(k)]
            return {
                "cells": len(e),
                "median_ape": statistics.median(ape(e)),
                "mean_ape": statistics.mean(ape(e)),
                "bias": 100 * (math.exp(statistics.mean(e)) - 1),
                "held": sum(said[k][m][1] <= seen[k] <= said[k][m][2] for k in said if pick(k))
                / len(e),
            }

        mine = calls(seen, lambda *k: (said[k][m][0],) * 2)
        direction = {}
        for kind in ("files", "workers"):
            decided = [k for k, v in truth.items() if k[0] == kind and way(*v)]
            # (one rate for every file says nothing of which is faster)
            tied = [k for k in decided if math.isclose(mine[k][0][0], mine[k][1][0], rel_tol=1e-6)]
            direction[kind] = {
                "compared": sum(k[0] == kind for k in truth),
                "decided": len(decided),
                "no_call": len(tied),
                "right": sum(
                    way(*mine[k]) == way(*truth[k]) for k in decided if k not in set(tied)
                ),
            }
        data["models"][m] = {
            "all": stats(lambda k: True),
            "within_cpus": stats(lambda k: k[2] <= f["machine"]["cpus"]),
            "over_cpus": stats(lambda k: k[2] > f["machine"]["cpus"])
            if max(WORKERS) > f["machine"]["cpus"]
            else None,
            "by_workers": {t: stats(lambda k: k[2] == t) for t in WORKERS},
            "by_contract": {c: stats(lambda k: k[1] == c) for c in CONTRACTS},
            "by_file": {n: stats(lambda k: k[0] == n) for n in dict.fromkeys(k[0] for k in said)},
            "direction": direction,
        }
    mods = data["models"]
    strong = min(MODELS[1:], key=lambda m: mods[m]["all"]["median_ape"])
    wins = [
        n
        for n, v in mods["stages"]["by_file"].items()
        if v["mean_ape"] < mods[strong]["by_file"][n]["mean_ape"]
    ]
    lower = all(
        mods["stages"]["all"]["median_ape"] < mods[m]["all"]["median_ape"] for m in MODELS[1:]
    )
    data["verdict"] = {
        "lower_median": lower,
        "stronger_baseline": strong,
        "files_won": wins,
        "better": lower and len(wins) >= 7,
    }
    Path(out).write_text(json.dumps(data, indent=1) + "\n")
    for m in MODELS:
        a = mods[m]["all"]
        print(
            f"{m:11} median {a['median_ape']:5.1f}% mean {a['mean_ape']:5.1f}% bias {a['bias']:+5.1f}% in interval {a['held']:.0%}",
            {t: round(v["median_ape"], 1) for t, v in mods[m]["by_workers"].items()},
            mods[m]["direction"],
        )
        print(" " * 11, {n: round(v["mean_ape"], 1) for n, v in mods[m]["by_file"].items()})
    print(data["verdict"])


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("what", choices=("fit", "prices", "forecast", "score"))
    ap.add_argument("paths", nargs="+")
    a = ap.parse_args()
    {"fit": fit_command, "prices": prices_command, "forecast": forecast_command, "score": score_command}[a.what](*a.paths)


if __name__ == "__main__":
    main()
