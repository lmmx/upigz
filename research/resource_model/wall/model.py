"""0.1.5 work -> milliseconds. No hardware-counter or decoder dependencies."""
from heapq import heappop, heappush
from itertools import groupby
from math import ceil, exp, log
from statistics import geometric_mean, mean

from inputs import M

# Chunk rows use inputs.FIELDS. All rates below use decimal millions.
# Fit effective costs, never separate CRC, fault, lock or memory-bandwidth prices.
# Starting scales for regularised log fit. No imported primitive prices.
START = dict(call=.05, literal=3., match=12., output=.2, fresh=.35,
             parallel=1.3, stored=.8, pool=1., helper=.2, cli=1., input=.5)


def schedule(jobs, t, fresh, capacity, steal=True, output=None, chunk=M):
    """Deterministic event projection; [tokenise, commit, replay, head, deliver] ms.

    Ordered commit gate, bounded token and output windows, one caller. A worker
    reply stays resident through ordered delivery. A stolen head replaces that
    replay. Charge CRC inside replay. Capacity bounds *total* CPU incl. caller.
    """
    n = len(jobs)
    free = min(n, t)
    tokens = t + (2 if fresh else max(1, min(4, 2 * t // 5)))
    buffers = max(1, min(6, (t + 1) // 2, n - 1))
    start = commit = replay = written = live = outs = 0
    caller = gate = False
    done, ready, events = set(), set(), []
    now = work = 0.
    heads = 0
    pool, held = [], {}

    def launch(cost, kind, i):
        nonlocal work
        heappush(events, (now + cost, kind, i))
        work += cost

    while True:
        if not gate and commit in done:
            gate = True
            launch(jobs[commit][1], "commit", commit)
        if not fresh and not caller:
            if written in ready:
                caller = True
                launch(jobs[written][4], "write", written)
            elif steal and written == replay and replay < commit:
                caller = True
                launch(jobs[replay][3] + jobs[replay][4], "head", replay)
                heads += 1
                replay += 1
        while free:
            if replay < commit and (fresh or (outs < buffers and replay <= written + buffers)):
                cost = jobs[replay][2]
                if not fresh and output:
                    need, touch = output[replay]
                    size, used = (0, 0)
                    if pool:
                        size, used = min(pool, key=lambda b: (b[0] < need, b[0]))
                        pool.remove((size, used))
                    if size < need:
                        size, used = need + need // 4, 0
                    cost += max(0, need - used) * touch
                    held[replay] = (size, max(need, used))
                launch(cost, "replay", replay)
                outs += int(not fresh)
                replay += 1
            elif start < n and live < tokens:
                launch(jobs[start][0], "p1", start)
                start += 1
                live += 1
            else:
                break
            free -= 1
        if not events:
            if live or written != n or outs:
                raise RuntimeError("scheduler stalled")
            return max(now, work / capacity), work, heads
        now = events[0][0]
        while events and events[0][0] == now:
            _, kind, i = heappop(events)
            if kind == "p1":
                free += 1
                done.add(i)
            elif kind == "commit":
                gate = False
                commit += 1
            elif kind == "replay":
                free += 1
                live -= 1
                if fresh:
                    written += 1
                else:
                    ready.add(i)
            else:
                caller = False
                written += 1
                if kind == "head":
                    live -= 1
                else:
                    outs -= 1
                    if output:
                        buf = held.pop(i)
                        if buf[0] <= max(output[i][0] * 4, chunk * 16, 8 * M):
                            pool.append(buf)


def stretches(x, t):
    size = str(M // 4) if t >= 10 and str(M // 4) in x["chunks"] else str(M)
    rows = x["chunks"][size]
    if t == 1:
        return [rows]
    return [list(group) for _, group in groupby(rows, key=lambda r: r[0])]


def predict(x, t, contract, p, *, machine=None, cut=None, steal=True, sink_ms_mb=0., shares=(.765, .006)):
    """Cold API or full CLI. 'cut' scales one service class before rescheduling."""
    fresh = contract == "fresh"
    physical = machine is not None
    cap = machine["capacity"] if physical else 4
    def factor(k):
        return .9 if cut == k else 1.

    chunk = M // 4 if t >= 10 and str(M // 4) in x["chunks"] else M
    wall = p["call"] if not physical else 0.
    if contract == "cli":
        io = machine["io"] * x["c"] / 1e6 if physical else p["cli"] + p["input"] * x["c"] / 1e6
        wall += io * factor("command")
    # Direct growth, allocator size classes and reallocation placement are unknown.
    hint = min(x["isize"], x["c"] * 1032) + 323
    placed = 0
    for rows in stretches(x, t):
        parallel = t > 1 and rows[0][1] > 1
        scale = machine["parallel" if parallel else "direct"] if physical else 1.
        jobs, output = [], []
        spill = 0
        for r in rows:
            u, lit, matches, _, stored = (a / 1e6 for a in r[2:7])
            body = lit * p["literal"] + matches * p["match"] + u * p["output"]
            alloc = u * p["fresh"] * factor("fresh") if fresh else 0.
            delivery = 0. if fresh else u * sink_ms_mb * factor("delivery")
            if not parallel:
                wall += scale * (factor("direct") * body + alloc) + delivery
                placed += r[2]
                continue
            if fresh and (spill or placed + r[2] > hint):
                spill += r[2]
            placed += r[2]
            demand = scale * (p["parallel"] * body + stored * p["stored"])
            # Conditional service shares from the mirrored ship probe. The division
            # is a scenario for exposure, not an identified physical decomposition.
            front = demand * shares[0] * factor("tokens")
            replay = demand * (1 - sum(shares)) * factor("replay")
            carry = demand * shares[1] * factor("commit")
            jobs.append((front, carry, replay + scale * alloc, replay, delivery))
            output.append((r[2], scale * p["fresh"] * factor("buffers") / 1e6))
        if jobs:
            # Lump finder, startup and VM scheduling pressure into the exposed
            # barrier. The physical curve folds this into its aggregate anchors.
            width = min(t, rows[0][1])
            helpers = width - int(fresh) + min(t, rows[0][1] - 1) - 1
            if not physical:
                wall += (p["pool"] + p["helper"] * helpers) * factor("pool")
            wall += schedule(jobs, t, fresh, cap, steal, output, chunk)[0]
            # Serial join after parallel replay. Copy price unknown. Use the
            # fresh allocation differential as a sensitivity proxy only.
            wall += scale * spill / 1e6 * p["fresh"] * factor("join")
    return wall


def fit(work, observations):
    """Robust multiplicative fit to measured training cells. Positive ridge in log space."""
    cells = [(work[n], t, c, v) for (n, c, t), v in observations.items()]
    p = START.copy()

    def loss():
        penalty = sum(log(p[k] / START[k]) ** 2 for k in p) * .08
        for x, t, c, actual in cells:
            e = abs(log(predict(x, t, c, p) / actual))
            penalty += e * e if e <= .35 else .7 * e - .1225
        return penalty

    best = loss()
    for step in (.7, .7, .7, .35, .35, .18, .18, .09, .09, .045, .0225):
        for k in p:
            was = chosen = p[k]
            for sign in (1, -1):
                p[k] = was * exp(sign * step)
                cost = loss()
                if cost < best:
                    best, chosen = cost, p[k]
            p[k] = chosen
    return p


def baselines(work, obs, cores):
    """Bytes-only at each worker count and ideal scaling of the 1T byte price."""
    rates = {}
    for c, t in sorted({(c, t) for n, c, t in obs}):
        rates[c, t] = geometric_mean(y * 1e6 / work[n]["u"] for (n, a, b), y in obs.items()
                                    if (a, b) == (c, t))
    return {(c, t): (v, rates[c, 1] / min(t, cores)) for (c, t), v in rates.items()}


def i9(work, tracks, p):
    """Anchor v3 only on wd-256. Reserve 4/6/8/12/16 for retrospective interpolation."""
    x = work["wd-256"]
    ms = {(c.removesuffix("ing"), cell["threads"]): x["u"] / 1e6 / cell["gbps"][0]
          for c, curve in tracks.items() for cell in curve}
    machines = {}
    for c in ("stream", "fresh"):
        def rate(t, capacity):
            unit = dict(direct=1., parallel=1., capacity=capacity)
            return ms[c, t] / predict(x, t, c, p, machine=unit)

        direct = rate(1, 1)
        low, high = rate(2, 10), rate(10, 10)
        # Net SMT benefit. Parallel work per CPU stays fixed beyond 10.
        # Solve the work floor against the 20T anchor, subject to the span.
        left, right = 10., 20.
        for _ in range(40):
            mid = (left + right) / 2
            if rate(20, mid) < high:
                left = mid
            else:
                right = mid
        for t in sorted({t for _, t in ms}):
            u = min(1., max(0., (t - 2) / 8))
            io = mean(ms["cli", k] - ms["stream", k] for k in (1, 2, 10, 20))
            machines[c, t] = dict(direct=direct, parallel=low + u * (high - low),
                                  capacity=10 + max(0, t - 10) * (right - 10) / 10,
                                  io=io * 1e6 / x["c"])
            if c == "stream":
                machines["cli", t] = machines[c, t]
    return ms, machines
