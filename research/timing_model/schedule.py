"""The schedule of upigz 0.1.5's two many-thread decoders, run on prices instead of a processor.

Each function follows the source it names, rule by rule: what a free thread takes next, which buffers
it may use, when the next window is handed on, and who writes. Only the durations come from outside.
So waiting isn't priced: it is what the rules leave when the durations are laid out in time.

Simplified: the lock is held only while windows are handed on, a thread that is woken starts `wake`
later, and threads share the processor only through prices fitted at that thread count.
"""

import heapq
from collections import deque

OK, FINISHED, ERROR = 0, 1, 2
AHEAD, BEHIND = 2, 2  # (src/decode/lead.rs, as the next three)
DIRECT, REPLAY, FIRST_PASS = 10, 4, 13
HANDED_ON = 4 * 32768


def search(scans, chunk, workers, prices, one_member):
    """src/decode/finder.rs find_chunks: intervals taken in turn by every thread, the caller's too."""
    jobs = [(0, None)] if one_member else []
    jobs += list(enumerate(scans, 1))
    threads = min(workers, len(scans))
    free = [(i * prices.spawn, i) for i in range(1, threads)] + [
        (max(0, threads - 1) * prices.spawn, 0)
    ]
    heapq.heapify(free)
    log, end = [], 0
    for _, bits in jobs:
        t, who = heapq.heappop(free)
        for stage, d in (
            ("member", prices.member(chunk) if one_member else 0),
            ("find", prices.find(bits) if bits is not None else 0),
        ):
            if d:
                log.append((stage, who, t, t + d))
                t += d
        heapq.heappush(free, (t, who))
        end = max(end, t)
    return end, log


def shared(log, end, cpus):
    """The same schedule on `cpus` processors shared evenly.

    Busy threads all slow down together, so the order of events stays, and each stretch of time only
    grows by threads over processors.
    """
    steps = sorted([(a, 1) for _, _, a, _ in log] + [(b, -1) for _, _, _, b in log] + [(end, 0)])
    real, busy, was, now = {0: 0.0}, 0, 0.0, 0.0
    for t, d in steps:
        now += (t - was) * max(1, busy / cpus)
        real[t] = now
        busy, was = busy + d, t
    return real[end], [(s, w, real[a], real[b]) for s, w, a, b in log]


class Pipeline:
    """src/decode/stream.rs pipeline() and, with `fresh`, src/decode/fresh.rs pipeline_fresh()."""

    def __init__(self, work, workers, prices, fresh):
        self.p, self.fresh, self.workers = prices, fresh, workers
        self.first = {s[1]: s for s in work["segments"] if s[0] == 0}
        self.more = {(s[1], s[2]): s for s in work["segments"] if s[0] == 1}
        self.starts = [s[1] for s in work["segments"] if s[0] == 0]
        self.stop = work["segments"][-1][2] if work["segments"][-1][0] == 0 else 1 << 64
        self.chunks = work["chunks"]
        n = len(self.starts)
        cap = workers + 2
        if fresh:
            self.tok_cap, self.out_cap = cap, None
        else:
            self.tok_cap = min(workers + min(max(workers * 2 // 5, 1), 4), cap + 2)
            self.out_cap = max(1, min(min(max(-(-workers // 2), 1), 6), cap, max(n - 1, 1)))
        self.n = n

    def run(self, at):
        n, p = self.n, self.p
        self.next, self.dispatched, self.continuing, self.ended = 0, False, False, False
        self.commits, self.replays = deque(), deque()  # commits: [start, None or (end, how)]
        self.seq = self.written = self.tokens = self.tokens_made = self.outs = 0
        self.pool, self.sizes, self.ready, self.log, self.lock = [], {}, {}, [], at
        self.scratch = set()
        crew = min(self.workers, self.tok_cap, n)
        events = []
        if self.fresh:
            for i in range(1, crew):
                heapq.heappush(events, (at + i * p.spawn, i, i, None))
            heapq.heappush(events, (at + (crew - 1) * p.spawn, 0, 0, None))
        else:
            for i in range(1, crew + 1):
                heapq.heappush(events, (at + i * p.spawn, i, i, None))
            heapq.heappush(events, (at + crew * p.spawn, 0, 0, None))
        waiting, tick, now = deque(), crew + 1, at
        left = set()
        while events:
            now, _, who, done = heapq.heappop(events)
            now = max(now, self.lock)
            if done:
                done(now)
            # The thread itself asks first, then, if anything changed, those that were waiting
            asking, woken = [(who, now)], list(waiting) if done else []
            waiting = deque() if done else waiting
            asking += [(w, now + p.wake) for w in sorted(woken)]
            again = True
            while again:
                again, seq = False, self.seq
                later = []
                for w, t in asking:
                    job = self.take(w, max(t, self.lock))
                    if job == "exit":
                        left.add(w)
                    elif job is None:
                        later.append((w, t))
                    else:
                        stage, t0, took, then = job
                        self.log.append((stage, w, t0, t0 + took))
                        tick += 1
                        heapq.heappush(events, (t0 + took, tick, w, then))
                # (a hand-over by one thread may be what an earlier one in this round waits for)
                if later and (self.seq > seq or self.changed):
                    asking, again = later, True
                    self.changed = False
                else:
                    waiting.extend(w for w, _ in later)
        if waiting:
            raise RuntimeError("the schedule stopped with threads waiting")
        return now, self.log

    changed = False

    def take(self, who, t):
        if not self.fresh and who == 0:
            return self.caller(t)
        seq = self.seq
        further = self.drain()
        handed = self.seq - seq
        if handed:
            took = handed * self.p.commit
            self.log.append(("commit", who, t, t + took))
            t += took
            self.lock = t
            self.changed = True
        if further:
            start, end, stop = further
            s = self.more[start, stop]

            def then(_):
                self.continuing = False
                self.commits[0][1] = (s[3], s[4])

            return "pass1", t, self.p.pass1(s, 0), then
        if self.replays and (
            self.fresh
            or (self.outs < self.out_cap and self.replays[0] <= self.written + self.out_cap)
        ):
            k = self.replays.popleft()
            size = self.chunks[k][1]
            cold = size if self.fresh else self.take_out(k, size)
            self.outs += 1

            def then(_):
                self.tokens -= 1
                if self.fresh:
                    self.written += 1
                else:
                    self.ready[k] = True

            return "replay", t, self.p.replay(self.chunks[k], cold, self.fresh), then
        if (
            not self.dispatched
            and self.next < self.n
            and self.tokens < self.tok_cap
            and len(self.commits) < self.tok_cap
        ):
            start = self.starts[self.next]
            self.next += 1
            self.dispatched = self.next == self.n
            s = self.first[start]
            self.tokens += 1
            cold = 0
            if self.tokens > self.tokens_made:  # (no buffer to use again)
                self.tokens_made, cold = self.tokens, 1
            self.commits.append([start, None])

            def then(_):
                for c in self.commits:
                    if c[0] == start and c[1] is None:
                        c[1] = (s[3], s[4])
                        if s[4] == ERROR:
                            self.tokens -= 1
                        return
                self.tokens -= 1  # (an earlier chunk ran past it)

            return "pass1", t, self.p.pass1(s, cold), then
        if self.finished():
            return "exit"
        return None

    def caller(self, t):
        if self.finished():
            return "exit"
        k = self.written

        def wrote(_):
            self.written += 1

        if self.ready.pop(k, False):
            size = self.chunks[k][1]

            def then(_):
                wrote(_)
                self.outs -= 1
                if len(self.pool) < self.out_cap:
                    self.pool.append(self.sizes.pop(k))

            return "write", t, self.p.write(size), then
        if self.replays and self.replays[0] == k:
            self.replays.popleft()

            def then(_):
                wrote(_)
                self.tokens -= 1

            return "head", t, self.p.head(self.chunks[k]), then
        return None

    def take_out(self, k, need):
        """take_out(): the smallest buffer that is big enough, or else a new one. Returns its untouched bytes."""
        fits = [c for c in self.pool if c >= need]
        if fits:
            size, cold = min(fits), 0
            self.pool.remove(size)
        else:
            if self.pool:
                self.pool.remove(min(self.pool))
            size, cold = need + need // 4, need
        self.sizes[k] = size
        return cold

    def finished(self):
        return self.ended and not self.replays and self.written == self.seq and self.tokens == 0

    def commit(self):
        self.replays.append(self.seq)
        self.seq += 1

    def drain(self):
        """State::drain: commit what is ready at the front. A chunk that ran past the next start goes on."""
        while not self.continuing and self.commits and self.commits[0][1]:
            start, (end, how) = self.commits.popleft()
            if how == ERROR:
                raise RuntimeError("the true chain met an error")
            if how != FINISHED:
                while self.commits and self.commits[0][0] < end:
                    gone = self.commits.popleft()
                    if gone[1] and gone[1][1] != ERROR:
                        self.tokens -= 1
                while self.next < self.n and self.starts[self.next] < end:
                    self.next += 1
                if self.commits:
                    nxt = self.commits[0][0]
                else:
                    nxt = self.starts[self.next] if self.next < self.n else self.stop
                last = not self.commits and self.next == self.n and end >= nxt
                if end == nxt and not last:
                    self.commit()
                    continue
                if not last:
                    self.commits.appendleft([start, None])
                    self.continuing = True
                    return start, end, nxt
            self.dispatched = True
            while self.commits:
                gone = self.commits.popleft()
                if gone[1] and gone[1][1] != ERROR:
                    self.tokens -= 1
            self.commit()
            self.ended = True
        return None


class Lead:
    """src/decode/lead.rs, two workers from 0.1.8 on: one thread decodes at the front of the output in one pass, and a
    helper has chunks further on ready as tokens. With `fresh` the helper replays them too.

    Each thread is a generator of (stage, time) pieces, or None to wait until the other changes something.
    """

    def __init__(self, work, prices, fresh):
        self.p, self.fresh = prices, fresh
        self.first = {s[1]: s for s in work["segments"] if s[0] == 0}
        self.more, self.begun, end = {}, {}, {}
        for s in work["segments"]:
            if s[0] == 1:
                self.more[s[1], s[2]] = s
            self.begun[id(s)] = end.get(s[1], s[1])
            end[s[1]] = s[3]
        self.s = [s[1] for s in work["segments"] if s[0] == 0]
        self.n = len(self.s)
        self.s.append(1 << 64)

    def run(self, at):
        self.front, self.replaying, self.ended, self.changed = 0, False, False, False
        self.jobs, self.replays, self.left, self.held, self.made = deque(), deque(), 0, 0, 0
        log, at = [], at + self.p.spawn
        events, waiting = [(at, 0, 0), (at, 1, 1)], []
        threads, tick, end = [self.lead(), self.help()], 2, at
        while events:
            now, _, who = heapq.heappop(events)
            piece = next(threads[who], "exit")
            tick += 1
            if piece is None:
                waiting.append(who)
            elif piece != "exit":
                stage, took = piece
                log.append((stage, who, now, now + took))
                heapq.heappush(events, (now + took, tick, who))
            else:
                end = max(end, now)
            if self.changed:
                self.changed = False
                for w in waiting:
                    if w != who:
                        tick += 1
                        heapq.heappush(events, (now + self.p.wake, tick, w))
                waiting = [w for w in waiting if w == who]
        if waiting:
            raise RuntimeError("the schedule stopped with a thread waiting")
        return end, log

    def replay_one(self):
        seg = self.replays.popleft()
        yield "replay", self.p.replay([0, *seg[5:]], seg[5], True)
        self.left -= 1
        self.held -= 1

    def lead(self):
        k, at, orig, over = 0, self.s[0], self.s[0], False
        while k < self.n and not over or at < self.s[self.n] and not over:
            starts, ready = self.s[k] == at, None
            if starts:
                orig, self.front = at, k
                self.replaying = bool(self.jobs) and self.jobs[0][0] == k
                if self.replaying:
                    while not self.jobs[0][1]:
                        if self.replays:
                            yield from self.replay_one()
                        else:
                            yield None
                    ready = self.first[at]
                    self.jobs.popleft()
                    self.replaying = True
                k += 1
                self.changed = True
            seg = ready or (self.first[at] if starts else self.more[orig, self.s[k]])
            over = seg[4] == FINISHED
            if ready:
                yield "commit", self.p.commit
                if self.fresh and not over and seg[5] >= HANDED_ON:
                    self.left += 1
                    self.replays.append(seg)
                    self.changed = True
                else:
                    if self.fresh:
                        yield "replay", self.p.replay([0, *seg[5:]], seg[5], True)
                    else:
                        yield "head", self.p.head([0, *seg[5:]])
                    self.held -= 1
            else:
                for piece in self.p.direct(seg, seg[3] - self.begun[id(seg)], self.fresh):
                    yield piece
            at, passed = seg[3], k
            while k < self.n and self.s[k] < at and not over:
                k += 1
            if k > passed:
                self.front, self.replaying, self.changed = k - 1, False, True
                while self.jobs and self.jobs[0][0] < k:
                    self.held -= self.jobs.popleft()[1]
        self.ended = self.changed = True
        while self.left:
            if self.replays:
                yield from self.replay_one()
            else:
                yield None

    def claim(self):
        """State::claim: the first chunk that the front will take as long to reach as the helper to decode."""
        if len(self.jobs) >= AHEAD:
            return None
        away, mine = (REPLAY if self.replaying else DIRECT) // 2, deque(j[0] for j in self.jobs)
        for k in range(self.front + 1, self.n):
            if mine and mine[0] == k:
                mine.popleft()
                away += REPLAY
            elif not mine and away >= FIRST_PASS:
                return k
            else:
                away += DIRECT
        return None

    def help(self):
        while True:
            k = self.claim() if len(self.replays) < BEHIND and not self.ended else None
            if k is not None:
                job = [k, False]
                self.jobs.append(job)
                self.held += 1
                cold, self.made = self.held > self.made, max(self.made, self.held)
                yield "pass1", self.p.pass1(self.first[self.s[k]], cold)
                if any(j is job for j in self.jobs):
                    job[1] = True
                else:  # (the front went past its start)
                    self.held -= 1
                self.changed = True
            elif self.replays:
                yield from self.replay_one()
                self.changed = True
            elif self.ended:
                return
            else:
                yield None
