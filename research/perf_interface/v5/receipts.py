"""Read archived W3 measurements. This module has no network or benchmark entry point."""
from __future__ import annotations

import csv
import io
import itertools
import json
import math
import subprocess
import sys
import tarfile
import tempfile
from collections import defaultdict
from contextlib import contextmanager
from pathlib import Path
from statistics import fmean

from .design import CALL, DROP, HUGE, HUGE_DROP, M0, M1, M3, STREAM, Cell
from .evaluate import MS, Measurements
from .inputs import PIN, git_bytes, manifest, sha
from .observe import need

PRIMARY = "269128ff8ae104b124a3a3f95a8ef0bd325a778e"
SECONDARY = "832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba"
RETAINED = "8f1a13e9b60e5ee0caf9d1b60ae7dad632e0dc09"
ARCHIVES = {
    PRIMARY: "i9-physical/20261227T055836Z.tar.gz",
    SECONDARY: "i9-qual-overnight/20261227T013206Z.tar.gz",
    RETAINED: "i9-w6/20261227T123656Z.tar.gz",
}
HASHES = {
    PRIMARY: "e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb",
    SECONDARY: "4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907",
    RETAINED: "52b59060e9989c3eb4ac5747ab5f97d6e01711209a6a87be4dc8366f8fa52e5d",
}
CHUNKS = {"source": 64, "binary": 256, "wd-64": 1024, "wd-256": 1024}
LAYOUTS = {"D": "default", "J": "jcc32"}
ARMS = {"m3a_lin_composed": (M3, 0), "m3a_lin_composed_aa1": (M3, 1),
        "m3a_lin_composed_aa2": (M3, 2), "m0_branchless_composed": (M0, 0),
        "m1_lin_composed": (M1, 0), "m0_master": (None, 0)}
BOUNDARIES = {("stream_bounded", "call_ms"): STREAM, ("calloc_4k", "call_ms"): CALL,
              ("calloc_4k", "drop_inc_ms"): DROP, ("madv_hugepage", "call_ms"): HUGE,
              ("madv_hugepage", "drop_inc_ms"): HUGE_DROP}
TIMED = {1: 4, 4: 12, 10: 36, 20: 36}
TRACKS = ("stream", "fresh")


@contextmanager
def archive(commit):
    """Read a pinned Git blob into memory. Never unpack or run anything from it."""
    path = ARCHIVES[commit]
    data = git_bytes(commit, path)
    sidecar = git_bytes(commit, path+".sha256").decode().split()
    need(sidecar == [HASHES[commit], Path(path).name] and sha(data) == HASHES[commit], "archive digest mismatch")
    prefix = Path(path).name.split(".")[0] + "/run/"
    provenance = dict(commit=commit, archive=path, sha256=sha(data), bytes=len(data))
    # Keep uncompressed storage in a seekable temporary file for random access to CSV starts.
    import gzip
    import shutil
    with tempfile.TemporaryFile() as f:
        with gzip.GzipFile(fileobj=io.BytesIO(data)) as stream:
            shutil.copyfileobj(stream, f)
        f.seek(0)
        with tarfile.open(fileobj=f, mode="r:") as tar:
            files = {}
            for member in tar:
                if member.name.startswith(prefix) and member.isfile():
                    key = member.name.removeprefix(prefix)
                    need(key not in files, "duplicate archived file")
                    files[key] = member

            def get(key):
                need(key in files, f"missing archived file {key}")
                return tar.extractfile(files[key]).read()

            yield get, set(files), provenance


def verify_inputs(data):
    pinned = manifest()
    need(set(data) == set(CHUNKS), "wrong corpus set")
    for name, row in data.items():
        need(row["chunk_kib"] == CHUNKS[name] and
             all(row[k] == pinned[name][k] for k in ("raw_bytes", "gz_sha256", "raw_sha256")),
             "corpus differs from the forecast")


# The only Python loaded from another revision is the registered reader, from
# the same source pin as the models. The measurement driver is never loaded.
CHECK = """
import sys
sys.path.insert(0, ".")
import score
p = score.panels.load("plan.json")
score.grid(p, score.lines("samples.jsonl"), score.lines("batches.jsonl"))
reason = score.unchecked(p, score.lines("exactness.jsonl"))
if reason:
    raise ValueError(reason)
"""


def reader(get, program, extra=()):
    """Run only the pinned reader in a clean directory, never the producer."""
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        for name in ("score.py", "panels.py", "mibz2/coop_measure.py"):
            (root/name).parent.mkdir(exist_ok=True)
            (root/name).write_bytes(git_bytes(PIN, "bench/physical/"+name))
        for name in ("plan.json", "samples.jsonl", "batches.jsonl", "exactness.jsonl", *extra):
            (root/name).write_bytes(get(name))
        subprocess.run([sys.executable, "-I", "-B", "-c", program], cwd=root, check=True)


def verify_grid(get):
    plan = json.loads(get("plan.json"))
    need(plan == json.loads(git_bytes(PIN, "bench/physical/plan.json")), "wrong physical registration")
    verify_inputs(plan["corpora"])
    reader(get, CHECK)
    return plan


def primary_cell(s, info):
    kind, suffix = s["arm"].split("-")
    need(kind in ("cand", "ctrl", "same") and suffix in LAYOUTS and s["termination"] == "success",
         "foreign or failed process")
    name = info["corpus"]
    need(s["threads"] == info["threads"], "wrong thread count")
    mode = STREAM if info["mode"] == "stream" else BOUNDARIES[info["how"], "call_ms"]
    for key in ("minflt", "nivcsw"):
        need(len(s[key]) == len(s["api_ms"]), "counter count mismatch")
    cell = Cell(name, M0 if kind == "ctrl" else M3, info["threads"], CHUNKS[name], mode)
    return cell, LAYOUTS[suffix], kind == "same"


def primary(panel):
    need(panel.target == "i9", "wrong machine")
    observed = Measurements(panel, PRIMARY[:8], tuple(LAYOUTS.values()))
    with archive(PRIMARY) as (get, files, provenance):
        need("complete.txt" in files, "physical run did not finish")
        plan = verify_grid(get)
        panels = {f"{p['mode']}-{p['how'].replace('/', '+')}-{p['corpus']}-{p['threads']}": p
                  for p in plan["panels"]}
        samples = get("samples.jsonl")
        n = aa = calls = 0
        for line in io.BytesIO(samples):
            s = json.loads(line)
            c, layout, replica = primary_cell(s, panels[s["panel"]])
            observed.process(c, layout, s, s["batch"], s["round"], replica, mhz=s["mhz"] or None,
                             rss_kb=[s["rss_kb"]])
            n += 1
            aa += replica
            calls += len(s["api_ms"])
        need(n == 67536 and aa * 3 == n, "wrong physical sample count")
        observed.provenance.update(provenance, verifier=PIN, verified=len(get("exactness.jsonl").splitlines()),
                                   samples_sha256=sha(samples), processes=n, api_calls=calls, aa_processes=aa,
                                   unit="process retaining every API call", cluster="registered batch",
                                   original_outcome=json.loads(get("report.json"))["outcome"])
    return observed


def historical_queries(panel, source):
    if source == "primary":
        targets = [p for p in panel.pairs.values() if p["source"] == "v4"]
        available = [p for p in targets if p["group"] == "w3_m3a_vs_m0"]
    elif source == "secondary":
        targets = available = [p for p in panel.pairs.values()
                               if p["source"] == "secondary" or
                               (p["source"] == "v4" and p["group"] == "w3_m3a_vs_m0")]
    else:
        need(source == "qualification_chunks", "unknown W3 receipt")
        targets = available = [p for p in panel.pairs.values() if p["source"] == source]
    keys = {p[k] for p in available for k in ("a", "b")}
    return [p["id"] for p in targets], keys, {key for key in keys if Cell.decode(key).decoder == M3}


def good_row(r, track):
    need((r["status"], r["exact"], r["madvise_rc"]) == ("0", "true", "0"), "failed qualification sample")
    ms = float(r["ms"])
    need(math.isfinite(ms) and ms > 0, "invalid qualification clock")
    b = BOUNDARIES[r["alloc_mode"], r["metric"]]
    need(track == r["track"] and (track == "stream") == (b == STREAM), "wrong qualification track")
    return (r["corpus"], r["arm"], b), ms


def epochs(get):
    out = {}
    for track in TRACKS:
        for r in csv.DictReader(io.StringIO(get(f"samples_{track}.csv").decode())):
            key, ms = good_row(r, track)
            k = int(r["round"]), track, int(r["threads"]), key
            need(k not in out, "duplicate epoch mean")
            out[k] = ms
    return out


def read_start(data, track, threads, divisor=1, diagnostic=False):
    """Check every raw round, even the discarded warmup and excluded arms."""
    modes = (STREAM,) if track == "stream" else (CALL, DROP) if diagnostic else (CALL, DROP, HUGE, HUGE_DROP)
    wanted = set(itertools.product(CHUNKS, ARMS, modes))
    count = (40 if diagnostic else TIMED[threads])+1
    raw = defaultdict(list)
    for r in csv.DictReader(io.StringIO(data.decode())):
        key, ms = good_row(r, track)
        need(key in wanted and int(r["threads"]) == threads and
             int(r["chunk_kib"]) == CHUNKS[key[0]]//divisor, "wrong setting")
        need(int(r["round"]) == len(raw[key]), "round out of order")
        drop = float(r["drop_ms"])
        need(0 <= drop < math.inf and (track != "stream" or drop == 0), "invalid drop time")
        raw[key].append((ms, drop, int(r["minflt"]), float(r["sys_ms"]), int(r["anon_huge_kb"])))
    need(set(raw) == wanted and all(len(v) == count for v in raw.values()), "incomplete start")
    for (name, arm, b), values in raw.items():
        if b in (CALL, HUGE):
            pairs = raw[name, arm, DROP if b == CALL else HUGE_DROP]
            for x, y in zip(values, pairs, strict=True):
                # Each of call, release and total was printed to four decimal places.
                need(x[1] == y[1] and abs(x[0]+x[1]-y[0]) < .000151, "unmatched inclusive sample")
    return {k: v[1:] for k, v in raw.items()}


def add_start(observed, start, threads, divisor, cluster, repeat, means=None, epoch=None, track=None):
    for key, values in sorted(start.items()):
        name, arm, b = key
        api, drop, faults, sys_ms, huge_kib = zip(*values, strict=True)
        if means is not None:
            ms = means.pop((epoch, track, threads, key))
            need(abs(ms-fmean(api)) < .00000051, "epoch mean differs from raw start")
            api = [ms]
        decoder, replica = ARMS[arm]
        if decoder is None:
            continue
        c = Cell(name, decoder, threads, CHUNKS[name]//divisor, b)
        need(c.key in observed.panel.cells, "missing qualification forecast")
        need(min(huge_kib) >= -1, "invalid THP counter")
        observed.data["native", c.key, replica].add(
            cluster, repeat, [v*MS for v in api], minflt=faults, sys_ms=sys_ms,
            release_ns=[v*MS for v in drop] if c.fresh else None,
            anon_huge_kib=[x for x in huge_kib if x != -1] or None)


def secondary(panel):
    need(panel.target == "i9", "wrong machine")
    observed = Measurements(panel, SECONDARY[:8], ("native",))
    chunks = Measurements(panel, SECONDARY[:8]+"-chunks", ("native",))
    with archive(SECONDARY) as (get, files, provenance):
        need("complete.txt" in files, "qualification did not finish")
        corp = json.loads(get("corpus_manifest.json"))["corpora"]
        need(len(corp) == 4, "wrong manifest")
        verify_inputs({r["key"]: r for r in corp})
        means = epochs(get)
        n = len(means)
        for epoch, track, threads in itertools.product(range(1, 37), TRACKS, TIMED):
            name = f"e{epoch:02}-{track}-{threads}.csv"
            start = read_start(get(name), track, threads)
            add_start(observed, start, threads, 1, (epoch-1)//6, (epoch-1)%6, means, epoch, track)
        need(not means and n == 36*4*4*5*6, "wrong epoch coverage")
        observed.provenance.update(provenance, starts=288, epoch_means=n, verified="all raw rounds and epoch means",
                                   unit="one mean per harness start and arm", cluster="six-epoch Latin square",
                                   excluded="m0_master has no matching forecast")
        # The producer permits an early stop in the optional diagnostics. Never
        # mix settings across passes or call a missing start a measured tie.
        completed = []
        for i in range(1, 5):
            batch = [(f"d{i}-{label}-{t}-{track}.csv", track, t, divisor)
                     for (label, divisor), t, track in itertools.product(
                         (("default", 1), ("quarter-chunks", 4)), (10, 20), TRACKS)]
            if not all(name in files for name, *_ in batch):
                continue
            for name, track, t, divisor in batch:
                start = read_start(get(name), track, t, divisor, diagnostic=True)
                add_start(chunks, start, t, divisor, i, 0)
            completed.append(i)
        chunks.provenance.update(provenance, completed_passes=completed, starts=8*len(completed),
                                 unit="one start retaining its 40 timed rounds", cluster="diagnostic pass",
                                 excluded="m0_master and one-CPU-per-core diagnostic")
    return observed, chunks
