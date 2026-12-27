"""Reconcile semantic work against zlib, without using the outer call as a calibration target."""
from __future__ import annotations

import bisect
import json
import os
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path

from .inputs import check, guard, manifest, read, sha

TOKEN_KEYS = ("raw lit cmds matches copy tiny long overlap far cross history runs singles "
              "smallruns lit_only switches").split()
CHUNK_KEYS = "start end offset raw blocks hist markers".split()


def compact(obj):
    return json.dumps(obj, separators=(",", ":"), sort_keys=True, allow_nan=False)


def need(condition, why):
    if not condition:
        raise ValueError(why)


def binary(bins, name):
    meta = read(bins / "probe_build.json")
    dest = bins / ("kernels_" + name if name != "blocks" else name)
    digest = meta["blocks_sha256"] if name == "blocks" else meta["binaries"][name]["sha256"]
    need(sha(dest.read_bytes()) == digest, "binary changed")
    return dest


def scan_costs(mode, lo, hi, hit, btype, fp=False):
    """Bytes offered to each search. An unsuccessful dynamic pass covers the full window."""
    need(hi >= lo and (not hit or lo <= hit < hi), "scan range mismatch")
    distance = ((hit or hi) - lo + 7) // 8
    length = (hi - lo + 7) // 8
    stored = hit and btype == 0
    if mode == "w3":
        dyn = length if stored else distance
        probe = distance if stored or not hit else 0
    else:
        budget = 0 if mode == "w6" else min(length, 16384)
        limit = min(length, 65544)
        if stored:
            dyn = budget if distance < limit else length
            probe = distance
        elif hit and distance < budget:
            dyn, probe = distance, 0
        elif hit:
            dyn, probe = distance, limit
        else:
            dyn, probe = length, length
    return dict(lo=lo, hi=hi, hit=hit, btype=btype, dynamic=dyn, probe=probe, squash=fp)


class Probe:
    """Validate both sides of every timing or feature extraction."""
    def __init__(self, bins: Path, data: Path, name: str):
        self.name = name
        self.bins = bins
        self.meta = manifest()[name]
        self.path = data / self.meta["filename"]
        check(self.path, self.meta)
        self.oracle = subprocess.check_output([binary(bins, "blocks"), self.path])
        self.blocks = [tuple(map(int, line.split())) for line in self.oracle.splitlines()]
        self.starts = [a for a, *_ in self.blocks]
        self.by_bit = {b[0]: b for b in self.blocks}
        need(len(self.by_bit) == len(self.blocks) and self.blocks[-1][3] == self.meta["raw_bytes"],
             "incomplete zlib block sequence")
        self.gz = self.path.read_bytes()

    @contextmanager
    def command(self, mode, cb, layout="default", reps=0):
        if reps:
            need(reps > 0 and self.name in guard(manifest()), "refuse timing outside calibration")
        with tempfile.NamedTemporaryFile() as oracle:
            oracle.write(self.oracle)
            oracle.flush()
            yield [str(binary(self.bins, layout)), mode, str(cb), str(self.path),
                   str(self.meta["raw_bytes"]), str(reps), oracle.name]

    def observe(self, mode, cb, layout="default", reps=0, cpu=None, stages=None):
        with self.command(mode, cb, layout, reps) as cmd:
            if cpu is not None:
                cmd = ["taskset", "-c", str(cpu)] + cmd
            env = os.environ.copy()
            env.pop("CFAR_TWIN", None)
            env.pop("CFAR_STAGES", None)
            if stages:
                env["CFAR_STAGES"] = ",".join(stages)
            lines = subprocess.check_output(cmd, text=True, env=env)
        return self.parse(lines, mode, cb, reps)

    def stored_in(self, start, stop, offset, n):
        a = bisect.bisect_left(self.starts, start)
        b = bisect.bisect_left(self.starts, stop)
        seq = self.blocks[a:b]
        need(seq and seq[0][0] == start and seq[0][2] == offset and
             (seq[-1][1] == stop or (b == len(self.blocks) and 0 <= stop-seq[-1][1] < 8)) and
             seq[-1][3] == n+offset, "zlib/chunk boundary mismatch")
        return [(l-offset, h-offset) for _, _, l, h, t in seq if t == 0], len(seq)

    def parse(self, lines, mode, cb, reps):
        times, scans, squashed, chunks, splits = {}, [], {}, [], []
        digest = None
        for line in lines.splitlines():
            op, key, *args = line.split()
            if op == "digest":
                need(digest is None, "duplicate digest")
                digest = key
                continue
            i = int(key)
            if op == "ns":
                label, denom, *samples = args
                need(reps and len(samples) == reps and int(denom) > 0 and min(map(int, samples)) > 0
                     and label not in times.setdefault(i, {}), "unexpected stage timings")
                times[i][label] = [round(int(x)/int(denom), 3) for x in samples]
            elif op == "scan":
                need(i == len(scans), "non-contiguous scan")
                scans.append(tuple(map(int, args)))
            elif op == "squash":
                squashed[i] = tuple(map(int, args))
            elif op == "split":
                need(i == len(splits), "non-contiguous split")
                splits.append(list(map(int, args)))
            elif op == "chunk":
                need(i == len(chunks), "non-contiguous chunk")
                c = dict(zip(CHUNK_KEYS, map(int, args), strict=True))
                spans, count = self.stored_in(c["start"], c["end"], c["offset"], c["raw"])
                need(c["hist"] == min(32768, c["offset"]) and count == c["blocks"], "hist/blocks")
                c["_spans"] = spans
                chunks.append(c)
            elif op == "tokens":
                tag, *counts = args
                tok = dict(zip(TOKEN_KEYS, map(int, counts), strict=True))
                tok["stored"] = sum(max(0, min(h, tok["raw"])-l) for l, h in chunks[i]["_spans"])
                need(tok["stored"] <= tok["lit"] and tok["lit"] + tok["copy"] == tok["raw"]
                     and tok["raw"] <= chunks[i]["raw"], "token conservation")
                chunks[i][tag] = tok
            elif op == "tail":
                tag, tail, extinct, cap = args
                need(int(tail) + chunks[i][tag]["raw"] == chunks[i]["raw"], "suffix mismatch")
                chunks[i][tag].update(tail=int(tail), extinct=int(extinct), tail_alloc=int(cap))
            elif op == "m0":
                size, cap = map(int, args)
                need(cap >= size >= 2*(chunks[i]["raw"]+32768), "M0 word extent")
                chunks[i].update(m0_init=size, m0_capacity=cap)
            else:
                raise ValueError(f"unexpected probe token {op!r}")
        need(digest == self.meta["raw_sha256"] and sum(c["raw"] for c in chunks) == self.meta["raw_bytes"],
             "probe output mismatch")
        rows = []
        for i, (lo, hi, hit) in enumerate(scans):
            fp = bool(hit and hit not in self.by_bit)
            need(fp == (i in squashed), "missed speculative start")
            btype = -1
            if hit:
                btype = (int.from_bytes(self.gz[hit//8:hit//8+2], "little") >> (hit % 8 + 1)) & 3
            r = scan_costs(mode, lo, hi, hit, btype, fp)
            if fp:
                need(hit == squashed[i][0], "squash start")
                r["resume"] = squashed[i][1]
            rows.append(r)
        for c in chunks:
            del c["_spans"]
        if mode not in ("one", "split"):
            need([c["start"] for c in chunks[1:]] ==
                 [s["hit"] for s in rows if s["hit"] and not s["squash"]], "start reconciliation")
        obs = dict(corpus=self.name, route=mode, cb=cb, raw=self.meta["raw_bytes"],
                   gz=self.meta["gz_bytes"], digest=digest, scans=rows, chunks=chunks, splits=splits)
        return obs, times
