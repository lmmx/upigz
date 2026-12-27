"""Score fixed forecasts from read-only observations. Create a separate report directory."""
from __future__ import annotations

import argparse
from collections import Counter
from pathlib import Path

from .design import DIRECT, M3, SPLIT, W6, Cell
from .evaluate import local_measurements
from .frozen import Panel
from .inputs import EVIDENCE, read, sha, write
from .observe import need
from .receipts import historical_queries, primary, secondary


def census(panel, exact):
    """Check route selection and geometry without correcting forecasts after measurement."""
    counts = Counter()
    diffs = []
    for (key, layout), record in sorted(exact.items()):
        c = Cell.decode(key)
        expected = dict(path=c.decoder)
        if c.decoder == W6:
            predicted = panel.explanations[key]
            p, g = predicted["path"], predicted["input"]
            expected = dict(path={W6: "HighThread", DIRECT: "Direct1t", SPLIT: "SplitDirect2t"}[p],
                            chunks_kept=g["surviving"] if p == W6 else 0,
                            fp_recoveries=g["rejected"] if p == W6 else 0,
                            direct_c0=int(p == W6 and c.stream))
            counts["w6"] += 1
        counts["checks"] += 1
        for k, v in expected.items():
            if v != record.get(k):
                diffs.append(dict(key=key, layout=layout, counter=k, expected=v, observed=record.get(k)))
    return dict(counts, differences=diffs)


def local(out, receipt):
    panel = Panel("vm")
    observed, exact = local_measurements(panel, receipt)
    observed.provenance.update(receipt_sha256=sha((receipt/"completion.json").read_bytes()),
                               usage=read(receipt/"completion.json")["usage"], cluster="mirrored block pair")
    replicas = [k for k in panel.cells if (c := Cell.decode(k)).decoder == M3 and c.t == 4 and c.kib == 256]
    report = observed.save(out, list(panel.pairs), panel.cells, replicas)
    write(out/"census.json", census(panel, exact))
    return report


def historical(out, data, group):
    queries, keys, replicas = historical_queries(data.panel, group)
    if not data.data and group == "qualification_chunks":
        keys = replicas = set()
    expected = {1} if group == "primary" else {1, 2}
    need({(layout, key, same) for layout in data.layouts for key in replicas for same in expected} ==
         {(d, key, same) for d, key, same in data.data if same}, "wrong replica grid")
    return data.save(out, queries, keys, replicas)


def announce(label, result):
    r = result["rank"]
    print(label, result["wall"].get("median_wall_pct"), "median %", r["correct"], "correct of",
          r["called"], "calls,", r["abstain"], "abstentions,", r["missing"], "missing", flush=True)


def score(out, selection="all", receipt=EVIDENCE/"validation"):
    out.mkdir(parents=True)
    if selection in ("vm", "all"):
        announce("vm", local(out/"vm", receipt))
    if selection in ("i9", "all"):
        panel = Panel("i9")
        announce("primary", historical(out/"primary", primary(panel), "primary"))
        qual, chunks = secondary(panel)
        announce("secondary", historical(out/"secondary", qual, "secondary"))
        announce("qualification_chunks", historical(out/"qualification_chunks", chunks, "qualification_chunks"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--selection", choices=("vm", "i9", "all"), default="all")
    parser.add_argument("--receipt", type=Path, default=EVIDENCE/"validation")
    score(**vars(parser.parse_args()))
