"""Every interleaving of the targeted wakeups, on small cases: none hangs, all threads leave, chunks come in order.

  python3 research/m3a_tail/wake_model.py      about 197,000 states, under a minute

A model of `targeted` in src/stream.rs, written by hand from it. A step is one hold of the lock, and `notify_one`
may wake any sleeper. It has pass 1, replay, the writer and both pools. It leaves out going on past a false start,
failing sinks and panics, which tests/schedule.rs covers by running them.

A worker is L (wants the lock), W (asleep), P k or R k (in pass 1 or replay of chunk k), B job (about to pass a
wakeup on, then do its job), N (about to wake the writer) or X (gone). The writer is L, W, writing, BN or X.
"""


def successors(state, n, pool):
    first, done, committed, replayed, ready, wanted, tok, out, closed, workers, writer = state

    def runnable(first, committed, replayed, wanted, tok, out):
        return (replayed < committed and replayed < wanted + pool and out > 0) or (first < n and tok > 0)

    def wake_one(ws):
        return {ws[:i] + ("L",) + ws[i + 1 :] for i, w in enumerate(ws) if w == "W"} or {ws}

    def wake_all(ws):
        return tuple("L" if w == "W" else w for w in ws)

    def finished(committed):
        return committed == replayed == wanted == n and not ready and tok == out == pool

    for i, w in enumerate(workers):

        def put(v, i=i):
            return workers[:i] + (v,) + workers[i + 1 :]

        if w == "L":
            d, c = done, committed
            while c in d:
                d, c = d - {c}, c + 1
            if replayed < c and replayed < wanted + pool and out > 0:
                job, now = ("R", replayed), (first, replayed + 1, tok, out - 1)
            elif first < n and tok > 0:
                job, now = ("P", first), (first + 1, replayed, tok - 1, out)
            elif finished(c) and writer != "writing":
                ws, wr = put("X"), writer
                if not closed:
                    ws, wr = wake_all(ws), "L" if writer == "W" else writer
                yield first, d, c, replayed, ready, wanted, tok, out, True, ws, wr
                continue
            else:
                yield first, d, c, replayed, ready, wanted, tok, out, closed, put("W"), writer
                continue
            f, r, t, o = now
            baton = "W" in workers and runnable(f, c, r, wanted, t, o)
            yield f, d, c, r, ready, wanted, t, o, closed, put(("B", *job) if baton else job), writer
        elif w == "N":
            wr = "L" if writer == "W" else writer
            yield first, done, committed, replayed, ready, wanted, tok, out, closed, put("L"), wr
        elif w[0] == "B":
            for ws in wake_one(put(w[1:])):
                yield first, done, committed, replayed, ready, wanted, tok, out, closed, ws, writer
        elif w[0] == "P":
            yield first, done | {w[1]}, committed, replayed, ready, wanted, tok, out, closed, put("L"), writer
        elif w[0] == "R":
            then = "N" if writer == "W" and w[1] == wanted else "L"
            yield first, done, committed, replayed, ready | {w[1]}, wanted, tok + 1, out, closed, put(then), writer

    if writer == "L":
        if wanted in ready:
            yield first, done, committed, replayed, ready - {wanted}, wanted, tok, out, closed, workers, "writing"
        elif finished(committed):
            ws = workers if closed else wake_all(workers)
            yield first, done, committed, replayed, ready, wanted, tok, out, True, ws, "X"
        else:
            yield first, done, committed, replayed, ready, wanted, tok, out, closed, workers, "W"
    elif writer == "writing":
        baton = "W" in workers and runnable(first, committed, replayed, wanted + 1, tok, out + 1)
        then = "BN" if baton else "L"
        yield first, done, committed, replayed, ready, wanted + 1, tok, out + 1, closed, workers, then
    elif writer == "BN":
        for ws in wake_one(workers):
            yield first, done, committed, replayed, ready, wanted, tok, out, closed, ws, "L"


def explore(n, threads, pool, cap):
    threads = min(threads, pool, n) if cap else min(threads, pool)
    start = (0, frozenset(), 0, 0, frozenset(), 0, pool, pool, False, ("L",) * threads, "L")
    seen, todo = {start}, [start]
    while todo:
        state = todo.pop()
        after = set(successors(state, n, pool))
        if not after and not (set(state[-2]) == {"X"} and state[-1] == "X" and state[5] == n):
            raise SystemExit(f"HANGS: {n} chunks, {threads} threads, pools of {pool}: {state}")
        todo.extend(after - seen)
        seen |= after
    return len(seen)


if __name__ == "__main__":
    cases = [
        (n, w, p, c)
        for n in range(1, 6)
        for w in range(1, 5)
        for p in range(1, 5)
        for c in (False, True)
        if not c or w > n
    ]
    print("no case hangs;", sum(explore(*c) for c in cases), "states")
