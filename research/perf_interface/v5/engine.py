"""Discrete-event evaluation of phased, bounded decoder task graphs.

Times are in ns, traffic in bytes and CPU service in cycles. Only ready work
can spend resources. Changing concurrency changes the rate of unfinished jobs.
"""
from __future__ import annotations

import heapq
from collections import Counter, defaultdict
from dataclasses import dataclass, field

from .faults import probability
from .machine import HUGE_PAGE, PAGE, clock, interp, l3_service, pairing, random_rate
from .observe import need
from .transfer import PARTS, DEMAND

CALLER, WORKER, ANY = 0, 1, 2
NORMAL, START, REPLAY, WRITE, WASTE = range(5)
# Component columns in Job.amounts. Each is a charge per completed job.
ISSUE, DEP, BACK, BR, L2, L3, RAM, SMT, LINES, WAVES, RANDOM, FLIGHTS, SERIAL, EXTRA = range(14)


@dataclass(frozen=True)
class Scenario:
    name: str = "central"
    fold: str | None = None
    # Shared factors for named hot stages. Applied to both arms of every pair.
    stages: tuple[tuple[str, float], ...] = ()
    frequency: float = 1.
    branch: float = 1.
    transfer: float = 1.
    dependency: float = 1.
    memory: float = 1.
    serialize: float = 0.
    capacity: bool = True
    bandwidth: float = 1.
    smt: float = 1.
    launch: float = 1.
    dispatch: float = 1.
    page: float = 1.
    output: float = 1.
    auxiliary: float = 1.
    huge: float = 1.
    collision: float = 1.
    release: float = 1.
    spill: float = 1.
    speculate: float = 1.


@dataclass(slots=True)
class Work:
    label: str
    hot: list = field(default_factory=list)  # (price key, host cycles)
    read: float = 0.
    write: float = 0.
    cold: float = 0.  # subset of writes with new backing
    random: float = 0.  # subset of reads without stream prefetch
    aux: float = 0.  # 4 KiB pages
    small: float = 0.  # output pages
    huge: float = 0.  # 4 KiB equivalents, backed by THP
    extent: tuple | None = None  # byte offset and length of a slice in the shared THP output
    release: float = 0.  # auxiliary teardown ns inside the API
    lines: float = 0.  # discrete cache-line ownership transfers
    other_ns: float = 0.

    def add(self, key, cycles):
        need(cycles >= 0., "negative service")
        if cycles:
            self.hot.append((key, cycles))
        return self


@dataclass(slots=True)
class Node:
    work: Work
    after: tuple
    role: int
    order: int
    pool: int
    children: list = field(default_factory=list)


@dataclass
class Phase:
    name: str
    spawn: int = 0
    cap: int = 0
    signal: str = ""
    items: list = field(default_factory=list)
    restrict_after: tuple | None = None  # retire surplus finder workers on this gate

    def add(self, work, after=(), role=ANY, order=10, pool=NORMAL):
        j = len(self.items)
        deps = tuple(dict.fromkeys(x for x in after if x is not None))
        need(all(0 <= a < j for a in deps), "backward edge")
        need(role in (ANY, CALLER, WORKER) and (self.spawn or role != WORKER), "impossible worker")
        need(pool == NORMAL or self.cap > 0, "unbounded resource edge")
        for a in deps:
            self.items[a].children.append(j)
        self.items.append(Node(work, deps, role, order, pool))
        return j


@dataclass
class Plan:
    phases: list = field(default_factory=list)
    output: int = 0
    huge: bool = False
    route: str = ""
    metadata: dict = field(default_factory=dict)

    def phase(self, name, spawn=0, cap=0, signal=""):
        p = Phase(name, spawn, cap, signal)
        self.phases.append(p)
        return p

    def serial(self, work):
        self.phase(work.label).add(work, role=CALLER)


def share(times, demand):
    """Max-min fair allocation of one normalized bandwidth budget.

    With four users each can have at least a quarter. Return unneeded portions
    from compute-limited users to those that still need bandwidth.
    """
    n = len(times)
    rates = [b/t for b, t in zip(demand, times)]
    if sum(rates) <= 1.:
        return
    free = 1.
    for j, used in enumerate(sorted(rates)):
        cap = free/(n-j)
        if used >= cap:
            break
        free -= used
    for i in range(n):
        times[i] = max(times[i], demand[i]/cap)


def extents(start, size):
    """Consecutive fractions of a job that write to each aligned output extent."""
    need(start >= 0 and size > 0, "invalid extent")
    cur, stop = start, start+size
    while cur < stop:
        page = cur//HUGE_PAGE
        end = min(stop, (page+1)*HUGE_PAGE)
        yield page, (end-cur)/size
        cur = end


class Claims:
    """Each extent is installed once. Other contenders can incur discarded allocations."""
    def __init__(self, context):
        self.origin = {}
        self.active = {}
        self.time = self.collisions = 0.
        self.curve = context.m["collision"]
        self.context = context

    def touch(self, job, now, workers):
        c = self.context
        page, share = job.parts.pop()
        job.pending = share
        job.huge = job.races = job.discard = 0.
        t = self.time+now
        clock_ghz, _, _, _, _, huge, _ = c.parameters[workers]
        if page not in self.origin:
            # The isolated page delay is a race window. The service charge is
            # the differential measured with populated writes as the control.
            delay = self.curve["window_over_increment"]*huge*(HUGE_PAGE/PAGE)/clock_ghz
            self.origin[page] = t, delay
            self.active[job] = page
            job.huge = (HUGE_PAGE/PAGE)/share
        else:
            start, delay = self.origin[page]
            need(t >= start, "page time reversed")
            if delay and c.s.output and c.s.collision:
                p = probability(self.curve["gap_fraction"], self.curve["probability"], (t-start)/delay)
                self.collisions += p
                job.races = (HUGE_PAGE/PAGE)*p*self.curve["relative_cost"]/share
                # Extra kernel zeroing writes one page, without read for ownership.
                # Normal cold output traffic is already in job.write.
                job.discard = HUGE_PAGE*p/share

    def finish(self, job):
        # Once the winning slice has been written, a later entrant cannot
        # incur a conflicting fault, even if it starts inside the fitted window.
        page = self.active.pop(job, None)
        if page is not None:
            self.origin[page] = (self.origin[page][0], 0.)


class Charge:
    __slots__ = ("work", "base", "paired", "cpu", "extra", "wait", "write", "lines", "smt_lines",
                 "pending", "parent", "start", "cost", "raw", "finish", "parts", "huge", "races", "discard")

    def __init__(self, w, context, explain):
        self.work = w
        s, m = context.s, context.m
        self.base = [0.] * len(PARTS+DEMAND)
        self.paired = [0.] * len(PARTS+DEMAND)
        for key, amount in w.hot:
            a, b = context.prices[key]
            for j, x in enumerate(a):
                self.base[j] += x*amount
                self.paired[j] += b[j]*amount
        self.cpu = sum(self.base[:8])
        self.extra = sum(self.paired[:8])-self.cpu
        need(w.write >= w.cold >= 0 and w.read >= w.random >= 0, "invalid memory demand")
        self.write = w.write - (1-m["first_write_traffic"])*w.cold
        flow = (w.read + w.write)/64
        self.lines = max(self.base[LINES], flow)
        self.smt_lines = max(self.paired[LINES], flow)-self.lines
        self.wait = 0.
        self.pending = 1.
        self.parts = None
        self.huge, self.races, self.discard = w.huge, 0., 0.
        if w.extent is not None:
            self.parts = list(extents(*w.extent))[::-1]
            self.pending = 0.
        self.parent = None
        self.start = self.finish = 0.
        self.cost = Counter() if explain else None
        self.raw = w.release*s.release + w.other_ns + w.lines*context.line

    def account(self, ns, scale, guest, smt, small, huge, queue, cpu_time):
        """Allocate elapsed ns to mutually exclusive mechanisms on the realized path."""
        c, p, q, w = self.cost, self.base, self.paired, self.work
        cycles_ns = scale / guest
        for i, k in enumerate(PARTS):
            c[k] += (p[i] + smt*(q[i]-p[i]))*cycles_ns
        c["first_touch_aux"] += w.aux*small*cycles_ns
        c["first_touch_4k"] += w.small*small*cycles_ns
        c["first_touch_thp"] += self.huge*huge*cycles_ns
        c["thp_collision"] += self.races*huge*cycles_ns
        c["llc_queue"] += queue*scale
        c["wake"] += self.wait*scale
        c["aux_release"] += w.release*scale  # account() only runs on the central scenario
        c["synchronization"] += (self.raw-w.release)*scale
        c["capacity"] += max(0., ns-cpu_time*scale)


class Context:
    """Shared machine price sheet with precomputed solo / sibling vectors for a scenario."""
    def __init__(self, m, book, scenario=Scenario()):
        self.m, self.s = m, scenario
        s = self.s
        self.prices = {}
        scales = dict(s.stages)
        for key, profiles in book.items():
            def vector(arch):
                row = profiles[arch]
                costs = []
                for j, label in enumerate(PARTS + DEMAND):
                    x = row[label]
                    if j < 8:
                        if j == BR:
                            x *= s.branch
                        if j == DEP:
                            x *= s.dependency
                        if j in (L2, L3, RAM):
                            x *= s.memory
                        if m["arch"] == "i9":
                            x = max(0., x + (s.transfer-1)*(profiles["i9"][label]-profiles["vm"][label]))
                        x *= scales.get(key, 1.)
                    costs.append(x)
                # Move part or all of the coalesced misses to their own fill waves.
                # At 1, every isolated miss has the unloaded serial latency and no MLP.
                costs[L2] += s.serialize*row["serialized"]
                costs[WAVES] += s.serialize*row["extra_uncovered"]
                costs[FLIGHTS] += s.serialize*max(0., row["random"]-row["flights"])
                return tuple(costs)
            solo = vector(m["arch"])
            self.prices[key] = (solo, vector("smt") if m["arch"] == "i9" else solo)
        sync = m["schedule"]
        self.line = sync["line_ns"]*s.dispatch
        self.first, self.issue, self.join = [sync[k+"_ns"]*s.launch for k in ("first", "issue", "join")]
        self.wake = sync["wake_ns"]*s.dispatch
        self.broadcast = [interp(sync["waiters"], sync["broadcast_extra_cpu_ns"], t)*s.dispatch
                          for t in range(65)]
        self.parameters = {}
        self.max_active = m["cores"]*(2 if m["arch"] == "i9" else 1)
        for n in range(1, 65):
            ghz = clock(m, n)*s.frequency
            p = pairing(m, n)
            rd = interp(m["read_workers"], m["read"], n)*s.bandwidth
            wr = interp(m["write_workers"], m["write"], n)*s.bandwidth
            small = interp(m["fault_workers"], m["small_cycles"], n)*s.page
            huge = interp(m["fault_workers"], m["huge_cycles"], n)*s.page*s.huge
            self.parameters[n] = ghz, p*s.smt, rd, wr, small, huge, max(1., n/self.max_active)

    def rates(self, jobs, explain):
        m, s = self.m, self.s
        n = len(jobs)
        ghz, paired, rd, wr, small, huge, sharing = self.parameters[n]
        times, lines = [], []
        for job in jobs:
            w = job.work
            page = (w.aux*s.auxiliary+w.small*s.output)*small+(job.huge+job.races)*s.output*huge
            t = ((job.cpu + paired*job.extra + page)/ghz
                 + job.raw+job.wait)
            times.append(max(t, 1e-6))  # an empty barrier has no service at wall resolution
            lines.append(job.lines+paired*job.smt_lines)
        load = sum(b/t for b, t in zip(lines, times))
        latency, cap = l3_service(m, load)
        increase = max(0., latency-m["l3_ns"][0])*s.memory if s.capacity else 0.
        queue = []
        for i, job in enumerate(jobs):
            waves = job.base[WAVES] + paired*(job.paired[WAVES]-job.base[WAVES])
            extra = increase*waves
            times[i] += extra
            if explain:
                queue.append(extra)
        flags = (ghz, paired, small, huge, queue, times.copy()) if explain else None
        if s.memory and s.capacity:
            if load > cap*s.bandwidth:
                share(times, [b/(cap*s.bandwidth) for b in lines])
            # MLP uses irregular line count divided by the number of fill waves.
            # Keep this as a second ceiling on reads already present in traffic.
            irregular = []
            for job in jobs:
                a, b = job.base, job.paired
                count = a[RANDOM]+paired*(b[RANDOM]-a[RANDOM])
                waves = a[FLIGHTS]+paired*(b[FLIGHTS]-a[FLIGHTS])
                total = max(64*count, job.work.random)
                if total:
                    lanes = count/waves if waves > 0 else 1.
                    irregular.append(total/(s.bandwidth*random_rate(m, n, lanes)))
                else:
                    irregular.append(0.)
            if any(irregular):
                share(times, irregular)
            share(times, [(job.work.read+job.discard)/rd + job.write/wr for job in jobs])
        if sharing > 1.:
            times = [t*sharing for t in times]
        return times, flags

    def run(self, plan, explain=False):
        need(not explain or self.s.release == self.s.output == self.s.auxiliary == 1,
             "explanations require central page and release scales")
        totals = Counter()
        path, order, phase_wall, occupancy = Counter(), Counter(), Counter(), Counter()
        claims = Claims(self) if plan.huge else None
        for p in plan.phases:
            t = self.execute(p, explain, totals, path, order, occupancy, claims)
            if claims is not None:
                claims.time += t
            phase_wall[p.name] += t
        if claims is not None:
            need(not claims.active and len(claims.origin) == (plan.output+HUGE_PAGE-1)//HUGE_PAGE,
                 "incomplete shared mapping")
            totals.update(huge_installed=len(claims.origin), huge_collisions=claims.collisions)
        wall = sum(phase_wall.values())
        drop = plan.output*self.m["huge_drop" if plan.huge else "small_drop"]*self.s.release
        result = {"wall_ns": wall, "release_ns": drop}
        if explain:
            need(abs(sum(path.values())-wall) <= max(.01, wall*1e-8), "incomplete mechanism path")
            need(abs(sum(order.values())-wall) <= max(.01, wall*1e-8), "incomplete stage path")
            result.update(phase=dict(phase_wall), stages=dict(order), mechanism=dict(path),
                          totals=dict(totals), active_ns=dict(occupancy))
        return result

    def execute(self, p, explain, totals, path, order, occupancy, claims):
        """Work conservation with caller affinity, pool credits, barriers and delayed arrivals."""
        nodes = p.items
        if not nodes:
            return 0.
        need(claims is not None or all(n.work.extent is None for n in nodes), "unexpected shared pages")
        jobs = [Charge(item.work, self, explain) for item in nodes]
        if explain:
            self.summary(p, jobs, totals)

        degree = [len(n.after) for n in nodes]
        queues = defaultdict(list)
        def ready(i):
            n = nodes[i]
            heapq.heappush(queues[n.role, n.pool], (n.order, i))
        for i, val in enumerate(degree):
            if not val:
                ready(i)
        launches = [(self.first+j*self.issue, j+1) for j in range(p.spawn)]
        heapq.heappush(launches, (p.spawn*self.issue, 0))
        free = {}  # worker -> time at which the worker became available
        running = {}
        token, out = p.cap, p.cap
        max_lane = p.spawn
        now, left, last = 0., len(nodes), None
        while left or launches:
            while launches and launches[0][0] <= now:
                _, lane = heapq.heappop(launches)
                if lane <= max_lane:
                    free[lane] = now
                last = None  # a launch can be critical, independently of completed CPU work
            # Try the highest priority eligible job. Prefer a work-conserving worker
            # that has just finished over one parked on the condition variable.
            broadcast = False
            while free and queues:
                options = []
                for (role, kind), heap in queues.items():
                    if role == CALLER and 0 not in free:
                        continue
                    if role == WORKER and len(free) == int(0 in free):
                        continue
                    if (kind in (START, WASTE) and token == 0) or (kind == REPLAY and out == 0):
                        continue
                    options.append((heap[0], role, kind))
                if not options:
                    break
                (_, j), role, kind = min(options)
                heapq.heappop(queues[role, kind])
                if not queues[role, kind]:
                    del queues[role, kind]
                if role == CALLER:
                    lane = 0
                elif role == WORKER:
                    lane = max((l for l in free if l), key=free.get)
                else:
                    lane = max(free, key=lambda l: (free[l], l != 0))
                job = jobs[j]
                if p.signal and now > free[lane]+self.wake:
                    job.wait = self.wake
                    if p.signal == "all" and not broadcast:
                        sleepers = sum(now > t+self.wake for t in free.values())
                        job.wait += self.broadcast[sleepers]/max(1, sleepers)
                        broadcast = True
                del free[lane]
                if kind in (START, WASTE):
                    token -= 1
                if kind == REPLAY:
                    out -= 1
                job.start = now
                job.parent = last
                running[lane] = j
            if not running:
                if not launches:
                    need(left == 0, f"blocked graph {p.name}")
                    break
                if explain:
                    occupancy[0] += launches[0][0]-now
                now = launches[0][0]
                continue

            active = [jobs[j] for j in running.values()]
            if claims is not None:
                for job in active:
                    if job.pending < 1e-12 and job.parts:
                        claims.touch(job, now, len(active))
            times, flags = self.rates(active, explain)
            dt = min(job.pending*t for job, t in zip(active, times))
            if launches:
                dt = min(dt, launches[0][0]-now)
            if explain:
                ghz, paired, small, huge, queue, service = flags
                occupancy[len(active)] += dt
                totals["busy_ns"] += len(active)*dt
            now += dt
            finished = []
            for k, (lane, j) in enumerate(running.items()):
                job = jobs[j]
                progress = dt/times[k]
                if explain:
                    job.account(dt, progress, ghz, paired, small, huge, queue[k], service[k])
                job.pending -= progress
                if job.pending < 1e-12:
                    if claims is not None:
                        claims.finish(job)
                    if not job.parts:
                        finished.append(lane)
            for lane in finished:
                j = running.pop(lane)
                jobs[j].finish = now
                n = nodes[j]
                if p.restrict_after and p.restrict_after[0] == j:
                    max_lane = p.restrict_after[1]
                    free = {lane_id: t for lane_id, t in free.items() if lane_id <= max_lane}
                if n.pool in (REPLAY, WASTE):
                    token += 1
                if n.pool == WRITE:
                    out += 1
                need(0 <= token <= p.cap and 0 <= out <= p.cap, "unbalanced pool")
                for k in n.children:
                    degree[k] -= 1
                    if not degree[k]:
                        ready(k)
                if lane <= max_lane:
                    free[lane] = now
                last = j
                left -= 1
        need(not left and token == out == p.cap, "incomplete phase")
        join = self.join if p.spawn else 0.
        if explain:
            # At a dispatch the last event is either the last dependency / busy
            # lane / resource credit, or a worker arrival. Walk that realized path.
            t = now
            while last is not None:
                job = jobs[last]
                need(abs(job.finish-t) < .01, "broken critical path")
                path.update(job.cost)
                order[job.work.label] += job.finish-job.start
                t = job.start
                last = job.parent
            path["launch"] += t+join
            order["launch"] += t+join
            occupancy[0] += join
        return now+join

    def summary(self, p, jobs, totals):
        """Three independent phase bounds at one-worker turbo, before queue or allocation costs."""
        ghz = self.parameters[1][0]
        span = []
        roles = [0., 0., 0.]
        for j, job in enumerate(jobs):
            w = job.work
            core = job.cpu/ghz
            roles[p.items[j].role] += core
            span.append(core+max((span[i] for i in p.items[j].after), default=0.))
            totals.update(tasks=1, read_bytes=w.read, write_bytes=w.write, cold_writes=w.cold,
                          random_bytes=max(job.base[RANDOM]*64, w.random), aux_pages=w.aux,
                          small_output_pages=w.small, huge_output_4k=w.huge, transfers=w.lines)
        work = sum(roles)
        slots = work/min(p.spawn+1, self.max_active)
        affinity = max(slots, roles[CALLER], roles[WORKER]/max(1, min(p.spawn, self.max_active)))
        path = max(span)
        # A phase must obey all bounds at once. Take the maximum within
        # each phase, then sum across barriers. Increments are in this order.
        totals.update(spawned=p.spawn, solo_hot_ns=work, dag_hot_ns=path,
                      slot_floor_ns=slots, affinity_increment_ns=affinity-slots,
                      precedence_increment_ns=max(0., path-affinity), phase_bound_ns=max(affinity, path))
