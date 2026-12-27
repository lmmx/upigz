"""Panel identities only. Neither historical rates nor previous prediction signs enter v5."""
from __future__ import annotations

import json
from dataclasses import dataclass
from collections import Counter, defaultdict

from i9_calibration.grid import FROZEN, plan
from .inputs import MIB, ROOT, VALIDATION, manifest, read, sha
from .observe import need

M3 = "w3_m3a_lin_composed"
M0 = "w3_m0_branchless_composed"
M1 = "w3_m1_lin_composed"
BCE = "w3_fast_bce_direct"
MASTER = "master_fast_u8"
W5 = "w5_candidate"
HT = "w5_highthread"
DIRECT = "w5_direct_1t"
SPLIT = "w5_split_direct_2t"
W6 = "w6_retained"
STREAM = "streaming"
CALL, DROP = "fresh_4k_call", "fresh_4k_drop"
HUGE, HUGE_DROP = "fresh_thp_call", "fresh_thp_drop"
FOUR = {CALL, DROP}
THP = {HUGE, HUGE_DROP}
DECODERS = (M3, M0, M1, BCE, MASTER, W5, HT, DIRECT, SPLIT, W6)
REPEATS = 12
SEED = 150181
STUDIES = ("vm", "matched_w3", "matched_waves")
SEEDS = dict(vm=SEED, matched_w3=150182, matched_waves=150183)
VM_WARM, VM_TIMED = 2, 3
REGISTRATION = {
    "w3": "861b00677832da634c40a3eede4fc910de49b8fc72928e6630db1b7328ffe038",
    "w5": "837d27d275dafb7ed4b1312cc5a21545f5e86f5320ccbd7ebd668149da56d12c",
    "w6": "39ad841e1c6fb85724d32d107f328beb56cf51d22b6cf4660be1ba5daa11873a",
}


@dataclass(order=True, frozen=True)
class Cell:
    corpus: str
    decoder: str
    t: int
    kib: int
    boundary: str

    def __post_init__(self):
        need(self.decoder in DECODERS and self.t > 0 and self.kib > 0 and
             self.boundary in (STREAM, CALL, DROP, HUGE, HUGE_DROP), "invalid cell")

    @property
    def key(self):
        return f"{self.corpus}/{self.decoder}/{self.t}/{self.kib}/{self.boundary}"

    @property
    def stream(self):
        return self.boundary == STREAM

    @property
    def fresh(self):
        return not self.stream

    @property
    def thp(self):
        return self.boundary in THP

    @property
    def drop(self):
        return self.boundary in (DROP, HUGE_DROP)

    @property
    def call(self):
        return self.at(HUGE if self.thp else CALL) if self.fresh else self

    def at(self, boundary):
        return Cell(self.corpus, self.decoder, self.t, self.kib, boundary)

    @property
    def spec(self):
        return f"{self.decoder}:{self.t}:{self.kib}"

    def path(self, gz):
        # Pinned W5 select_path and the high-thread retention exceptions in W5 and W6.
        if self.decoder in (W5, W6):
            if self.t == 1 or (self.t == 2 and gz < MIB) or (
                    self.t >= 3 and gz < 2 * max(65536, self.kib * 1024)):
                return DIRECT
            if self.t == 2:
                return SPLIT
            if self.decoder == W5:
                return HT if self.stream else M3
            return W6
        if self.decoder == SPLIT and gz < MIB:
            return DIRECT
        return self.decoder

    def geometry(self, gz):
        arm = self.path(gz)
        if arm in (DIRECT, BCE, MASTER):
            return self.corpus, "one", 0
        if arm == SPLIT:
            return self.corpus, "split", (8*MIB if self.stream else 0)
        route = {HT: "w5", W6: "w6"}.get(arm, "w3")
        return self.corpus, route, self.kib*1024

    @classmethod
    def decode(cls, key):
        name, arm, t, cb, boundary = key.split("/")
        return cls(name, arm, int(t), int(cb), boundary)

    @classmethod
    def panel(cls, panel, which, boundary):
        arm, t, kib = panel[which].split(":")
        return cls(panel["corpus"], arm, int(t), int(kib), boundary)


class Grid:
    def __init__(self):
        self.cells = set()
        self.aliases = defaultdict(dict)
        self.pairs = []
        self._ids = set()

    def contrast(self, source, group, a, b, tag=None):
        need(a != b and a.corpus == b.corpus and a.boundary == b.boundary, "unmatched pair")
        key = f"{source}/{tag or (group+'/'+a.key+'/'+b.spec)}"
        need(key not in self._ids, "duplicate contrast")
        self._ids.add(key)
        self.cells.update([a, b])
        self.pairs.append(dict(id=key, source=source, group=group, a=a.key, b=b.key))

    def legacy(self, kind):
        grid = read(FROZEN[kind])
        lookup = self.aliases[kind]
        for run, labels in plan(grid).items():
            if run.layout != "default":
                continue
            for label, boundary in labels:
                c = Cell(run.corpus, run.decoder, run.threads, run.chunk_bytes//1024, boundary)
                self.cells.add(c)
                lookup[label] = c.key
        need(len(lookup) == len(grid["cells"]), "legacy join")
        if kind == "v4":
            for p in grid["contrasts"]:
                self.contrast(kind, p["group"], Cell.decode(lookup[p["cell_a"]]),
                              Cell.decode(lookup[p["cell_b"]]), p["id"])

    def panels(self, wave):
        # Exact plan snapshots at PIN. Repricing a clean clone needs no benchmark checkout.
        data = (ROOT / f"v5/registration_{wave}.json").read_bytes()
        need(sha(data) == REGISTRATION[wave], "changed registration")
        registration = json.loads(data)
        m = manifest()
        for name, spec in registration["corpora"].items():
            for k in ("raw_bytes", "raw_sha256", "gz_sha256"):
                need(spec[k] == m[name][k], "registration corpus mismatch")
        for i, p in enumerate(registration["panels"]):
            for boundary in ((STREAM,) if p["mode"] == "stream" else (CALL, DROP)):
                a = Cell.panel(p, "cand", boundary)
                b = Cell.panel(p, "ctrl", boundary)
                group = f"{wave}_{p['route']}_vs_{b.decoder}"
                self.contrast(f"registration_{wave}", group, a, b, f"{i:03}/{boundary}")

    def summary(self):
        return {"cells": len(self.cells), "runs": len({c.call for c in self.cells}),
                "contrasts": len(self.pairs), "by_source": dict(Counter(p["source"] for p in self.pairs)),
                "by_group": dict(Counter(p["group"] for p in self.pairs)),
                "legacy_labels": {k: len(v) for k, v in self.aliases.items()}}


def physical():
    grid = Grid()
    for legacy in ("v2", "v3", "v4"):
        grid.legacy(legacy)
    for wave in ("w5", "w6"):
        grid.panels(wave)
    # Same historical geometry for the secondary readout, plus all W5/W3 high-thread cells.
    m = manifest()
    for name, kib in [("wd-64", 1024), ("wd-256", 1024), ("binary", 256), ("source", 64)]:
        for t in (1, 4, 10, 20):
            for b in (STREAM, CALL, DROP, HUGE, HUGE_DROP):
                grid.contrast("secondary", "m3a_vs_m1", Cell(name, M3, t, kib, b), Cell(name, M1, t, kib, b))
        # The qualification also registered separate diagnostic starts. Their
        # default and quarter settings share a pass, not a process or an epoch.
        for t in (10, 20):
            for b in (STREAM, CALL, DROP):
                for d in (M3, M0, M1):
                    grid.contrast("qualification_chunks", "quarter_vs_default_"+d,
                                  Cell(name, d, t, kib//4, b), Cell(name, d, t, kib, b))
        for t in (4, 10, 20):
            for k in ((1024, 256) if name.startswith("wd-") else (kib,)):
                a, b, c = [Cell(name, d, t, k, STREAM) for d in (W6, HT, M3)]
                need(a.path(m[name]["gz_bytes"]) == W6, "unexpected direct bypass")
                grid.contrast("triangle", "w6_vs_w5", a, b)
                grid.contrast("triangle", "w5_vs_w3", b, c)
                grid.contrast("triangle", "w6_vs_w3", a, c)
    return grid


def local():
    grid = Grid()
    for name in sorted(VALIDATION):
        def cell(d, t=4, k=256, boundary=STREAM):
            return Cell(name, d, t, k, boundary)

        for t, k in ((3, 256), (4, 256), (4, 1024)):
            a, b, c = [cell(d, t, k) for d in (W6, HT, M3)]
            if a.path(manifest()[name]["gz_bytes"]) == W6:
                grid.contrast("local", "w6_stream_vs_w5_ht", a, b)
                grid.contrast("local", "w5_ht_vs_w3_m3a", b, c)
                grid.contrast("local", "w6_stream_vs_w3_m3a", a, c)
                if t == 4:
                    for boundary in (CALL, DROP):
                        grid.contrast("local", "w6_fresh_vs_w3", a.at(boundary), c.at(boundary))
                        grid.contrast("local", "w6_fresh_vs_w5_ablation", a.at(boundary), b.at(boundary))
            elif k == 1024:
                grid.contrast("local", "small_input_bypass_vs_w3", a, c)
        grid.contrast("local", "quarter_chunk_w3_vs_w3", cell(M3), cell(M3, k=1024))
        if cell(W6, k=1024).path(manifest()[name]["gz_bytes"]) == W6:
            grid.contrast("local", "quarter_chunk_w3_vs_w6", cell(M3), cell(W6, k=1024))
            grid.contrast("local", "quarter_chunk_w6_vs_w6", cell(W6), cell(W6, k=1024))
        for boundary in (STREAM, CALL, DROP):
            def low(d, threads=1):
                return cell(d, threads, 1024, boundary)
            grid.contrast("local", "w5_direct_vs_bce", low(DIRECT), low(BCE))
            grid.contrast("local", "w5_direct_vs_w3", low(DIRECT), low(M3))
            grid.contrast("local", "w5_split_vs_direct", low(SPLIT, 2), low(DIRECT))
            grid.contrast("local", "w5_split_vs_w3", low(SPLIT, 2), low(M3, 2))
            grid.contrast("local", "w3_m3a_vs_m0", cell(M3, boundary=boundary), cell(M0, boundary=boundary))
    return grid


def w3_plan():
    data = (ROOT/"v5/registration_w3.json").read_bytes()
    need(sha(data) == REGISTRATION["w3"], "changed W3 registration")
    plan = json.loads(data)
    m = manifest()
    for name, row in plan["corpora"].items():
        need(all(row[k] == m[name][k] for k in ("gz_sha256", "raw_sha256", "raw_bytes")),
             "wrong W3 input identity")
    return plan


def matched_w3():
    """All W3 panels within the analysis machine's four-CPU quota."""
    grid = Grid()
    plan = w3_plan()
    for p in plan["panels"]:
        if p["threads"] > 4:
            continue
        name = p["corpus"]
        kib = plan["corpora"][name]["chunk_kib"]
        boundaries = (STREAM,) if p["mode"] == "stream" else {
            "calloc_4k": (CALL, DROP), "madv_hugepage": (HUGE, HUGE_DROP)}[p["how"]]
        for b in boundaries:
            grid.contrast("matched_w3", "w3_m3a_vs_m0", Cell(name, M3, p["threads"], kib, b),
                          Cell(name, M0, p["threads"], kib, b))
    return grid


def matched_waves():
    """Known input geometries. Separate from the six new local validation inputs."""
    grid = Grid()
    for name, entry in w3_plan()["corpora"].items():
        def cell(arm, t=4, k=entry["chunk_kib"], boundary=STREAM):
            return Cell(name, arm, t, k, boundary)

        def pair(label, a, b):
            grid.contrast("matched_waves", label, a, b)

        for k in ((1024, 256) if name.startswith("wd-") else (entry["chunk_kib"],)):
            a, b, c = [cell(arm, k=k) for arm in (W6, HT, M3)]
            need(a.path(manifest()[name]["gz_bytes"]) == W6, "unexpected high-thread bypass")
            pair("w6_stream_vs_w5_ht", a, b)
            pair("w5_ht_vs_w3_m3a", b, c)
            pair("w6_stream_vs_w3_m3a", a, c)
            for boundary in (CALL, DROP):
                pair("w6_fresh_vs_w3", a.at(boundary), c.at(boundary))
                pair("w6_fresh_vs_w5_ablation", a.at(boundary), b.at(boundary))
        if name.startswith("wd-"):
            pair("quarter_chunk_w3_vs_w3", cell(M3, k=256), cell(M3))
            pair("quarter_chunk_w3_vs_w6", cell(M3, k=256), cell(W6))
            pair("quarter_chunk_w6_vs_w6", cell(W6, k=256), cell(W6))
        for mode in (STREAM, CALL, DROP):
            a = cell(DIRECT, 1, boundary=mode)
            pair("w5_direct_vs_bce", a, cell(BCE, 1, boundary=mode))
            pair("w5_direct_vs_w3", a, cell(M3, 1, boundary=mode))
            b = cell(SPLIT, 2, boundary=mode)
            if b.path(manifest()[name]["gz_bytes"]) == SPLIT:
                pair("w5_split_vs_direct", b, a)
                pair("w5_split_vs_w3", b, cell(M3, 2, boundary=mode))
            else:
                pair("w5_bypass_vs_w3", b, cell(M3, 2, boundary=mode))
    return grid


def experiment(study):
    return {"vm": local, "matched_w3": matched_w3, "matched_waves": matched_waves}[study]()


def is_replica(study, c):
    return c.decoder == M3 and (study == "matched_w3" or
                                (c.t == 4 and (study == "matched_waves" or c.kib == 256)))


def geometries(grid):
    m = manifest()
    return sorted({c.geometry(m[c.corpus]["gz_bytes"]) for c in grid.cells})
