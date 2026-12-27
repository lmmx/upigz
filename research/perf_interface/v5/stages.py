"""Turn observed semantic operations and allocation lifetimes into schedulable work."""
from __future__ import annotations

from collections import Counter
from math import ceil

from .design import BCE, DIRECT, HT, M0, M1, M3, MASTER, SPLIT, W6
from .engine import Plan, Work
from .machine import PAGE, HUGE_PAGE
from .observe import need
from .services import W, EQUIV, cycles, dots, search_cycles, work

K = 1024
ROLL = W + 256*K + 322
RINGS = {"m0": 0, "m1": 192*K, "m3": 192*K, "f6": 192*K,
         "ht5": 384*K+8192, "f5": 384*K+8192, "ht6": 192*K}
TOKENS = {"m3": "full", "f6": "full", "ht5": "ht5", "f5": "f5", "ht6": "ht6"}


def token_bytes(t):
    return t["lit"] + t["cmds"]*4


def tag(arm, stream):
    return {M0: "m0", M1: "m1", M3: "m3", W6: "ht6" if stream else "f6",
            HT: "ht5" if stream else "f5", SPLIT: "ht5"}.get(arm)


def pages(start, size, unit):
    """Charge each page to the slice containing its first byte, exactly once."""
    return ((start+size+unit-1)//unit - (start+unit-1)//unit)*(unit//PAGE)


def expected_lines(cross):
    """Uniform 32 KiB history references. Hits on a line are coalesced."""
    lines = W//64
    return lines*(1-(1-1/lines)**cross)


class Stages:
    def __init__(self, cell, observation, book, context):
        self.cell, self.o, self.book = cell, observation, book
        self.m, self.s = context.m, context.s
        self.arm = arm = cell.path(observation["gz"])
        self.k = tag(arm, cell.stream)
        # The low-thread token worker owns one 98,304-word ring. Its stream
        # uses a different layout from the high-thread W5 service proxy.
        self.ring = 192*K if arm == SPLIT else RINGS.get(self.k, 0)
        self.chunks = observation["chunks"]
        self.n = len(self.chunks)
        self.scans = observation["scans"]
        self.t = 1 if arm in (DIRECT, BCE, MASTER) else 2 if arm == SPLIT else cell.t
        self.cap = self.t+2
        self.rejects = [s for s in self.scans if s["squash"]] if self.s.speculate else []
        self.spec = {}
        for s in self.rejects:
            j = next(j for j, c in enumerate(self.chunks) if c["start"] < s["hit"] < c["end"])
            self.spec.setdefault(j, []).append(s)
        self.plan = Plan(output=observation["raw"] if cell.fresh else 0, huge=cell.thp, route=arm)
        self.pages = Counter()
        self.active = min(self.t, self.n+len(self.rejects))
        self.aux_release = 0.
        self.spill = self.pressure()
        # The input is already resident after the read and padding outside the clock.
        self.input_miss = self.spill if cell.stream else self.miss(observation["gz"])
        self.plan.metadata.update(surviving=self.n, intervals=len(self.scans), rejected=len(self.rejects),
                                  scheduled=self.t, spill=self.spill, input_miss=self.input_miss)

    def cost(self, stage, i=0):
        return cycles(self.book, stage, self.o, i)

    def miss(self, footprint):
        """Uniform interleaving capacity estimate. Saturation and no-spill are separate sensitivities."""
        q = max(0., 1-self.m["llc"]/max(1, footprint))
        return min(1., self.s.spill*q)

    def pressure(self):
        """Live capacity at a representative pass boundary. No wall time enters this estimate."""
        footprint = self.o["gz"]
        if self.arm == DIRECT:
            return self.miss(footprint+(ROLL if self.cell.stream else self.o["raw"]))
        if self.arm in (BCE, MASTER):
            return self.miss(footprint+self.o["raw"])
        k = self.k
        footprint += self.ring*(1 if self.arm == SPLIT else self.active)
        # Recycled vectors track the largest size previously used in each slot.
        # A fresh call retains all chunk results for the replay barrier.
        slots = self.n if self.cell.fresh else min(self.cap, self.n)
        if self.arm == SPLIT:
            slots = 2
            if self.cell.stream:
                footprint += ROLL  # one retained C0 buffer across all superchunks
        peaks = [0] * slots
        for i, c in enumerate(self.chunks):
            if self.arm == W6 and self.cell.stream and i == 0:
                footprint += ROLL
                continue
            if self.arm == SPLIT and i % 3 == 0:
                if self.cell.fresh:
                    footprint += c["raw"]
                continue
            if k == "m0":
                size = c["m0_init"] + c["raw"] + 3*W
            elif k == "m1":
                size = c["raw"] + 3*W
            else:
                t = c[TOKENS[k]]
                output = c["raw"] if self.cell.fresh else t["raw"]
                size = token_bytes(t)+output+t.get("tail_alloc", 0)+3*W
            # The same prefix slot always belongs to the caller. The other
            # is retained by the worker, independent of superchunk parity.
            slot = i % 3 - 1 if self.arm == SPLIT else i % slots
            peaks[slot] = max(peaks[slot], size)
        footprint += sum(peaks)
        self.plan.metadata["live_bytes"] = footprint
        return self.miss(footprint)

    def auxiliary(self, w, count, kind="word"):
        """Auxiliary first writes happen inside the API. These allocations die before return."""
        if count <= 0:
            return
        heap = self.m["heap"][kind]
        n = count*heap["pages_over_payload"] if kind == "token" else count
        w.aux += ceil(n/PAGE)
        self.pages["aux"] += ceil(n/PAGE)
        self.aux_release += count*heap["release_ns_b"]
        w.cold += count
        w.write += count

    def refill(self, w, n):
        x = dict(raw_byte=n, invocation=1, beyond_l2=max(0, n-1024*K), beyond_4m=max(0, n-4096*K))
        w.add("refill", dots(x, self.book["refill"]))

    def split_zero(self):
        """Vec::with_capacity + resize is a serial memset before the first split scope."""
        n = self.plan.output
        need(self.arm == SPLIT and self.cell.fresh and not self.cell.thp, "wrong split backing")
        need(64*K <= n <= min(512*1024*K, self.o["gz"]*32), "preallocation cannot cover the output")
        w = Work("split_zero", write=n, cold=n, small=pages(0, n, PAGE))
        self.refill(w, n)
        self.pages["output"] += w.small
        self.plan.serial(w)

    def output(self, w, i, size, passes=1):
        c = self.chunks[i]
        if self.cell.stream:
            w.write += size*passes*self.spill
            return
        need(size == c["raw"], "fresh output must cover a complete chunk")
        if self.arm == SPLIT:
            w.write += size*self.spill  # already zeroed, no second page installation
            return
        unit = HUGE_PAGE if self.cell.thp else PAGE
        page_count = pages(c["offset"], size, unit)
        if self.cell.thp:
            w.huge += page_count
            w.extent = (c["offset"], size)
        else:
            w.small += page_count
        self.pages["output"] += page_count
        w.write += size
        w.cold += size

    def whole(self):
        """BCE and master have a separate checksum. Direct folds it into the decoder."""
        c = self.chunks[0]
        stage = {BCE: "bce", MASTER: "master", DIRECT: "direct" if self.cell.stream else "direct_prealloc"}[self.arm]
        w = Work("direct", read=self.o["gz"]*self.input_miss)
        if stage != "direct":
            self.output(w, 0, c["raw"])
        self.plan.serial(w.add(stage, self.cost(stage)))
        if self.arm in (BCE, MASTER):
            self.plan.serial(Work("checksum", read=c["raw"]*self.spill).add("crc", self.cost("crc")))

    def lut(self):
        """OnceLock is warm on every timed stream invocation."""
        if self.cell.fresh and (self.scans or self.arm == SPLIT):
            k = "lut3" if self.o["route"] == "w3" else "lut5"
            self.plan.serial(Work("lookup_init").add(k, self.cost(k)))

    def header(self, i, shared=False):
        k = "header6" if self.arm == W6 else "header5"
        if shared:
            k += "_shared"
        segments = self.o["headers"]
        n = segments[i][0] if i >= 0 else sum(piece[0] for piece in segments[1:])
        return Work("member_scan", read=n*self.input_miss, lines=int(shared)).add(k, self.cost(k, i))

    def find(self, i):
        stage = "find5" if self.arm == SPLIT else "find"+self.o["route"][-1]
        scan = self.scans[i]
        w = Work("chunk_search", lines=2*int(self.t > 1),
                 read=max(scan["dynamic"], scan["probe"])*self.input_miss)
        for k, y in search_cycles(self.book, stage, scan):
            w.add(k, y)
        return w

    def direct(self, i):
        c = self.chunks[i]
        w = Work("first_chunk", read=(c["end"]-c["start"])/8*self.input_miss)
        stage = "direct" if self.cell.stream else "direct_prealloc"
        if self.cell.fresh:
            self.output(w, i, c["raw"])
        return w.add(stage, self.cost(stage, i))

    def first(self, i, starter=False):
        c, k = self.chunks[i], self.k
        cost = self.cost(k+"_p1", i)
        w = Work("pass1", read=(c["end"]-c["start"])/8*self.input_miss, lines=2*int(self.t > 1))
        if k in ("ht5", "ht6"):
            x = work(k+"_p1", self.o, i)
            suffix = sum(q*self.book[k+"_p1"][name] for name, q in x.items() if name.startswith("direct_"))
            w.add(k+"_tail", suffix)
            cost = max(0., cost-suffix)
        w.add(k+"_p1", cost)
        if starter and (self.cell.fresh or k == "m1"):
            self.auxiliary(w, self.ring)
        if k == "m0":
            # seed_markers clears, then run<u16> grows the initialized length.
            size = c["m0_init"]
            if self.cell.fresh:
                self.auxiliary(w, size)
                self.auxiliary(w, 2*W)
                w.add("clone", 2*self.cost("clone", i))  # extract_phi
            else:
                w.write += size*self.spill
            w.write += 2*c["raw"]*self.miss(size*self.active)
        elif k == "m1":
            self.auxiliary(w, 2*W)
        else:
            t = c[TOKENS[k]]
            compact = token_bytes(t)
            if self.cell.fresh:
                self.auxiliary(w, compact, "token")
                self.auxiliary(w, 2*W)
                if t.get("tail_alloc", 0):
                    self.auxiliary(w, t["tail_alloc"])
            else:
                w.write += (compact+t.get("tail", 0))*self.spill
        return w

    def waste(self, i, scan):
        """Value an extra speculative parse by nearby work per token. Never emit/retire it."""
        k, c = self.k, self.chunks[i]
        d = scan["discard"]
        # On failure a token stream may report zero final bytes but contain partial commands.
        t, actual = c["full"], d["m3"]
        mass = actual["lit"]+actual["cmds"]*4
        ratio = mass / max(1, token_bytes(t))
        w = Work("discard", lines=2*int(self.t>1))
        stage = k+"_p1"
        overhead = self.book[EQUIV.get(stage, stage)].get("invocation", 0.)
        w.add(stage, self.s.speculate*max(overhead, self.cost(stage, i)*ratio))
        key = k if k in d and k != "m0" else "m3"
        extra = d["m0"]["extent"] if k == "m0" else token_bytes(d[key])+d[key]["tail"]
        if self.cell.fresh:
            self.auxiliary(w, extra+2*W, "word" if k == "m0" else "token")
        else:
            w.write += extra*self.spill
        return w

    def link(self, i):
        c, k = self.chunks[i], self.k
        w = Work("window", lines=2*int(self.t > 1))
        if k in ("m0", "m1"):
            w.add(k+"_win", self.cost(k+"_win", i))
            if self.cell.fresh:
                self.auxiliary(w, 3*W)
            elif k == "m0":
                w.add("clone", 3*self.cost("clone", i))
        else:
            w.add("clone", self.cost("clone", i))  # save the incoming window
            if self.cell.fresh:
                self.auxiliary(w, W)
            if i+1 < self.n:
                if c[TOKENS[k]].get("extinct"):
                    w.add("clone", self.cost("clone", i))
                else:
                    w.add(k+"_win", self.cost(k+"_win", i))
        return w

    def replay(self, i):
        c, k = self.chunks[i], self.k
        w = Work("replay", lines=2*int(self.t > 1))
        if k == "m0":
            w.read += 2*c["raw"]*self.spill
            self.output(w, i, c["raw"])
            w.add("m0_resolve", self.cost("m0_resolve", i))
        elif k == "m1":
            w.read += (c["end"]-c["start"])/8*self.spill
            self.output(w, i, c["raw"])
            w.add("m1_p2", self.cost("m1_p2", i))
        else:
            t = c[TOKENS[k]]
            n = t["raw"]
            w.read += token_bytes(t)*self.spill
            w.add(k+"_replay", self.cost(k+"_replay", i))
            if self.cell.stream and n and self.arm != SPLIT:
                # Writer clears these pooled vectors. Resize zeros exactly the replay prefix.
                self.refill(w, n)
                self.output(w, i, n, passes=2)
            else:
                self.output(w, i, c["raw"] if self.cell.fresh else n)
            if t.get("tail", 0):
                w.add("combine", self.cost("combine", i))
                if self.cell.fresh:
                    # Only the split arm can copy a direct suffix into the fresh result.
                    w.read += t["tail"]*self.spill
                    w.add("clone", self.cost("clone", i)*t["tail"]/W)
        # Sparse lookups in a saved, potentially displaced 32 KiB history.
        w.random = 64*expected_lines(c["full"]["cross"])*self.spill
        w.read += w.random
        return w

    def emit(self, i):
        return Work("ordered_crc", lines=2*int(self.t>1)).add("combine", self.cost("combine", i))

    def finish(self):
        if self.aux_release:
            self.plan.serial(Work("aux_release", release=self.aux_release))
        expected = pages(0, self.plan.output, HUGE_PAGE if self.cell.thp else PAGE)
        need(self.pages["output"] == expected, "fresh backing not conserved")
        self.plan.metadata.update(pages=dict(self.pages))
        return self.plan
