"""Construct one DAG per selected decoder path. Physical and VM grids use the same code."""
from __future__ import annotations

from .design import BCE, DIRECT, HT, M0, M1, M3, MASTER, SPLIT, W6
from .engine import ANY, CALLER, WORKER, REPLAY, START, WASTE, WRITE, Work
from .observe import need
from .stages import Stages


class Builder(Stages):
    def build(self):
        if self.arm in (DIRECT, BCE, MASTER):
            self.whole()
        elif self.arm == SPLIT:
            self.split()
        elif self.cell.stream and self.arm in (M3, HT, W6):
            self.pipeline()
        else:
            self.finder()
            self.barriers()
        return self.finish()

    def parallel(self, name, jobs, cooperate=False, finder=False):
        """Most W3 scopes either run inline or use t workers while the caller waits."""
        if not jobs:
            return
        count = min(self.t, len(jobs))
        if self.t == 1 or (not finder and len(jobs) == 1):
            count = 0
        else:
            count -= int(cooperate)
        p = self.plan.phase(name, count)
        for w in jobs:
            p.add(w, role=WORKER if count and not cooperate else ANY)

    def finder(self):
        if self.arm in (W6, HT):
            self.plan.serial(self.header(0))
            if self.scans and len(self.o["headers"]) > 1:
                if self.arm == HT:
                    self.plan.serial(self.header(-1))
                else:
                    rest = len(self.o["headers"])-1
                    self.parallel("member_scan", [self.header(i, min(self.t, rest)>1)
                                                  for i in range(1, rest+1)], cooperate=True)
        self.lut()
        self.parallel("chunk_search", [self.find(i) for i in range(len(self.scans))], finder=True)

    def pass1(self, indices):
        jobs = []
        for i in indices:
            jobs.append(self.first(i, starter=i < self.active))
            jobs.extend(self.waste(i, s) for s in self.spec.get(i, ()))
        self.parallel("pass1", jobs, cooperate=self.arm == W6)

    def barriers(self):
        # Fresh retains all P1 results. M1 streaming retains its dry P1 globally,
        # then batches output buffers. M0 streaming batches both passes.
        fresh = self.cell.fresh
        if fresh or self.arm == M1:
            self.pass1(range(self.n))
        size = self.n if fresh else self.cap
        for start in range(0, self.n, size):
            indices = range(start, min(start+size, self.n))
            if not fresh and self.arm == M0:
                self.pass1(indices)
            self.chain("window", [self.link(i) for i in indices])
            self.parallel("replay", [self.replay(i) for i in indices], cooperate=self.arm == W6)
            self.chain("ordered_crc", [self.emit(i) for i in indices])

    def chain(self, name, pieces):
        p = self.plan.phase(name)
        last = None
        for w in pieces:
            last = p.add(w, [last], CALLER)

    def epoch(self):
        """W6 pays one launch for the remaining header stripes, finder and stream."""
        self.plan.serial(self.header(0))
        count = min(self.t-1, len(self.scans))
        p = self.plan.phase("epoch", count, self.cap, "one")
        stripes = [p.add(self.header(i, True)) for i in range(1, len(self.o["headers"]))]
        ready = p.add(Work("header_fence", lines=count), stripes, CALLER, order=0)
        scans = [p.add(self.find(i), [ready]) for i in range(len(self.scans))]
        release = p.add(Work("plan_fence", lines=count), scans or [ready], CALLER, order=0)
        p.restrict_after = release, self.active-1
        return p, release

    def pipeline(self):
        # W3 gives the writer an additional thread. W5 and W6 use the caller for
        # writing *and* decoding. Only W6 forces direct C0 before more caller work.
        dedicated = self.arm == M3
        direct = self.arm == W6
        if direct:
            p, release = self.epoch()
        else:
            self.finder()
            p = self.plan.phase("pipeline", self.t-int(not dedicated), self.cap, "all")
            release = None
        role = WORKER if dedicated else ANY
        window = written = None
        for i in range(self.n):
            if direct and i == 0:
                # W6 bypasses the token/replay queues and writes C0 directly.
                window = written = p.add(self.direct(i), [release], CALLER, order=-1)
            else:
                first = p.add(self.first(i), [release], role, order=10, pool=START)
                # Commit in sequence even when P1 finishes out of order.
                window = p.add(self.link(i), [first, window], role, order=0)
                decoded = p.add(self.replay(i), [window], role, order=2, pool=REPLAY)
                written = p.add(self.emit(i), [decoded, written], CALLER, order=1, pool=WRITE)
            # A speculative parse can consume a token slot but never an output slot.
            for scan in self.spec.get(i, ()):
                p.add(self.waste(i, scan), [release], role, order=10, pool=WASTE)

    def split(self):
        # Core 0 decodes through S1. Core 1 searches, then parses [S1,mid) and
        # [mid,end) in sequence. During replay Core 1 resolves W(mid) while
        # Core 0 replays the first portion. The stream worker survives superchunks.
        if self.cell.fresh:
            self.split_zero()
        self.lut()
        count = len(self.o["splits"])
        need(len(self.scans) == count and self.n == 3*count, "unsupported retry or single-tail split")
        p = self.plan.phase("split", 1, signal="one")
        prior = []
        for j, (start, _, mid) in enumerate(self.o["splits"]):
            i = j*3
            need([c["start"] for c in self.chunks[i:i+3]] == [start, self.scans[j]["hit"], mid],
                 "split boundaries changed")
            a = p.add(self.direct(i), prior, CALLER)
            found = p.add(self.find(j), prior, WORKER)
            b = p.add(self.first(i+1, starter=not j), [found], WORKER)
            c = p.add(self.first(i+2), [b], WORKER)
            if self.cell.fresh:
                p = self.plan.phase("split_replay", 1)
                after = []
            else:
                after = [a, c]
            ready = p.add(Work("split_window", lines=2).add("clone", self.cost("clone", i)), after, CALLER)
            x = p.add(self.replay(i+1), [ready], CALLER)
            link = p.add(self.link(i+1), [ready], WORKER)
            y = p.add(self.replay(i+2), [link], WORKER)
            merge = p.add(self.emit(i+1), [x, y], CALLER)
            prior = [p.add(self.emit(i+2), [merge], CALLER)]


def build(cell, observation, book, context):
    need(cell.geometry(observation["gz"]) ==
         tuple(observation[k] for k in ("corpus", "route", "cb")), "wrong input geometry")
    return Builder(cell, observation, book, context).build()
