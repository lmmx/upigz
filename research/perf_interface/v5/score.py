"""Score fixed forecasts from read-only observations. Create a separate report directory."""
from __future__ import annotations

import argparse
from collections import Counter
from pathlib import Path

from .design import DIRECT, SPLIT, STUDIES, W6, Cell, is_replica
from .evaluate import local_measurements
from .frozen import Panel
from .inputs import EVIDENCE, ROOT, read, sha, write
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


def local(out, receipt, study="vm"):
    panel = Panel(study)
    observed, exact = local_measurements(panel, receipt)
    expected = read(ROOT/"v5/reference_builds.json")["w3" if study == "matched_w3" else "w6"]
    observed.provenance.update(receipt_sha256=sha((receipt/"completion.json").read_bytes()),
                               original_build=(read(receipt/"experiment.json")["build"] == expected),
                               usage=read(receipt/"completion.json")["usage"], cluster="mirrored block pair")
    replicas = [k for k in panel.cells if is_replica(study, Cell.decode(k))]
    report = observed.save(out, list(panel.pairs), panel.cells, replicas)
    if study != "matched_w3":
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


def score(out, selection="published", receipt=None):
    need(receipt is None or selection in STUDIES, "select one VM study for a custom receipt")
    if selection == "published":
        print("Scoring the new VM inputs and historical i9 archives. Use --selection all for both extra VM studies.",
              flush=True)
    out.mkdir(parents=True)
    for study in STUDIES:
        if selection in (study, "all") or (selection == "published" and study == "vm"):
            source = receipt or EVIDENCE/("validation" if study == "vm" else study)
            announce(study, local(out/study, source, study))
    if selection in ("i9", "all", "published"):
        from .w6 import score as score_w6
        panel = Panel("i9")
        announce("primary", historical(out/"primary", primary(panel), "primary"))
        qual, chunks = secondary(panel)
        announce("secondary", historical(out/"secondary", qual, "secondary"))
        announce("qualification_chunks", historical(out/"qualification_chunks", chunks, "qualification_chunks"))
        announce("retained", score_w6(panel, out/"primary", out/"retained"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--selection", choices=(*STUDIES, "i9", "published", "all"), default="published",
                        help="published uses the new VM inputs and archives, all also needs the two matched VM studies")
    parser.add_argument("--receipt", type=Path)
    score(**vars(parser.parse_args()))
