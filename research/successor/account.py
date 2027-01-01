"""Reconcile counted data movement, instruction costs and untimed dry receipts."""

from collections import Counter, defaultdict
import csv
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
data = here / "data"
sys.path.insert(0, str(here.parents[1] / "bench/qual_group"))
import protocol


def get(name):
    """Load an archived JSON value."""
    return json.loads((data / name).read_text())


def dry():
    """Verify the frozen source, exact output grid and absence of timings in the dry receipt."""
    context = get("dry/identity.json")
    pin = protocol.load_pin()
    assert context["pin"] == pin and context["baseline"] == protocol.BASELINE
    assert context["dry"] and context["machine"]["virtual"]
    assert context["head"] == "2b74f629e82f413aacdd0b00e70a99274edb0c9d"
    for rev in (pin["candidate_commit"], context["head"], "HEAD"):
        for path, sha in pin["candidate_source"].items():
            assert (
                subprocess.check_output(["git", "rev-parse", f"{rev}:{path}"], text=True).strip()
                == sha
            )
    expected = [
        [
            corpus,
            contract,
            arm,
            t,
            True,
            protocol.CORPORA[corpus]["decoded_bytes"],
            protocol.CORPORA[corpus]["decoded_sha256"],
        ]
        for corpus, contract, workers, *_ in protocol.STEPS
        for arm in ("base", "cand")
        for t in workers
    ]
    checks = data / "dry/checks.jsonl"
    assert (
        len(expected) == 84 and list(map(json.loads, checks.read_text().splitlines())) == expected
    )
    assert not (data / "dry/samples.jsonl").exists()
    assert (data / "dry/outcome.txt").read_text().strip() == "DRY: exit 0 (not evidence)"
    assert len(list(protocol.full_plan())) == 5212
    return hashlib.sha256(checks.read_bytes()).hexdigest()


def cache(name):
    """Require per-line sums to reproduce the raw whole-process simulator total."""
    counts = defaultdict(Counter)
    with gzip.open(data / "cache" / (name + ".cg.gz"), "rt") as f:
        for line in f:
            if line.startswith("events:"):
                header = line.split()[1:]
            elif line.startswith("fn="):
                fn = line[3:].strip()
            elif line[0].isdigit():
                counts[fn].update(dict(zip(header, map(int, line.split()[1:]), strict=True)))
            elif line.startswith("summary:"):
                total = dict(zip(header, map(int, line.split()[1:]), strict=True))
    assert sum(counts.values(), Counter()) == Counter(total)
    return counts, total


def classify(name):
    """Charge every machine function once, including out-of-line overlap."""
    if name == "???":
        return "unresolved"
    if (
        name.startswith(
            (
                "upigz::decode::tokens::",
                "<upigz::decode::tokens::",
                "<upigz::decode::tables::lit_entry ",
            )
        )
        or name == "upigz::decode::replay::overlap::<u16>"
    ):
        return "first_pass"
    if name.startswith("upigz::decode::replay::"):
        return "byte_replay"
    if name.startswith("crc32fast::"):
        return "crc"
    if name.endswith("::memrchr_aligned"):
        return "reverse_scan"
    return "other"


def reconcile(counts, total):
    """Balance instruction, memory-reference and branch costs against process totals."""
    by_group = defaultdict(Counter)
    for k, v in counts.items():
        by_group[classify(k)].update(v)
    assert sum(by_group.values(), Counter()) == Counter(total)
    rows = {}
    for k, x in sorted(by_group.items()):
        rows[k] = {
            "instructions": x["Ir"],
            "reads": x["Dr"],
            "writes": x["Dw"],
            "conditional": x["Bc"],
            "conditional_misses": x["Bcm"],
            "D1_misses": x["D1mr"] + x["D1mw"],
            "second_misses": x["DLmr"] + x["DLmw"],
        }
    return rows


def work():
    """Keep body, root preparation, replay and both modeled cache levels distinct."""
    rows = {}
    for name in ("base", "root", "pack", "combo", "emit"):
        counts, total = cache(name)
        saved = get(name + ".json")["functions"]
        assert saved["total"] == total
        assert all(counts[k] == v for k, v in saved.items() if k != "total")
        rows[name] = {
            "partition": reconcile(counts, total),
            "instructions": total["Ir"],
            "p1_body": counts["<upigz::decode::tokens::TokenDecoder>::body"]["Ir"],
            "p1_run": counts["<upigz::decode::tokens::TokenDecoder>::run"]["Ir"],
            "join": sum(
                x["Ir"]
                for k, x in counts.items()
                if k in ("upigz::decode::tokens::join_literals", "upigz::decode::tokens::compose")
            ),
            "replay_bodies": sum(
                x["Ir"] for k, x in counts.items() if k.startswith("upigz::decode::replay::replay")
            ),
            "conditional_misses": total["Bcm"],
            "D1_fill_proxy_bytes": 64 * (total["D1mr"] + total["D1mw"]),
            "second_fill_proxy_bytes": 64 * (total["DLmr"] + total["DLmw"]),
        }
    for path, runs in get("direct.json").items():
        for arm, existing in runs.items():
            counts, total = cache(path + "-" + arm)
            assert total == existing["summary"]
            for method, kernel in existing["kernels"].items():
                assert (
                    counts[f"<upigz::decode::direct::DirectScratch>::{method}"] == kernel["events"]
                )
            assert not any(
                x in k for x in ("TokenDecoder", "::replay::", "State>::commit") for k in counts
            )
    return rows


def decoded(tools):
    """Use the prior model only for stream invariants, checking the measured geometry."""
    traffic = get("traffic.json")
    pairs = [
        int(l.split()[1])
        for l in (data / "origins.txt").read_text().splitlines()
        if l.startswith("pairs ")
    ]
    result = {}
    for (corpus, spec), joined in zip(protocol.CORPORA.items(), pairs, strict=True):
        receipt = json.loads((tools / f"{corpus}-ledger.json").read_text())
        with (tools / f"{corpus}-ship-m1.csv").open() as f:
            rounds = list(csv.DictReader(f))
        samples = [x for x in rounds if x["round"] == "1"]
        assert len(samples) == receipt["chunks_kept"] and receipt["fp_recoveries"] == 0
        for x in rounds:
            chunk = receipt["chunks"][int(x["chunk"])]
            for key, col in (("out", "out_len"), ("cmds", "cmds"), ("markers", "phi_markers")):
                assert int(x[key]) == chunk[col]
        n, l, c = [sum(int(x[k]) for x in samples) for k in ("out", "lits", "cmds")]
        m = receipt["matches"]
        assert n == spec["decoded_bytes"] and n - l == receipt["match_bytes"]
        assert l == receipt["literals"] + receipt["stored_bytes"] and m <= c
        assert l + 4 * c == receipt["token_stream_write_bytes"]
        codes = receipt["literals"] + 2 * m + receipt["blocks_dyn"] + receipt["blocks_fix"]
        surplus = {}
        for arm, costs in traffic[corpus].items():
            assert costs["p1"]["rewind_rw"] == receipt["ring_rewind_rw"]
            assert costs["p1"]["fast_matches"] == m
            surplus[arm] = {
                route: sum(
                    costs[k][col]
                    for k in ("p1", route)
                    for col in ("match_surplus_rw", "literal_surplus_rw")
                )
                for route in ("worker", "striped")
            }
        result[corpus] = dict(
            chunks=len(samples),
            decoded=n,
            tape_literals=l,
            commands=c,
            matches=m,
            self_references=receipt["mat_overlap"],
            symbols_including_distances=codes,
            paired_literals=joined,
            root_decisions_after=codes - joined,
            secondary_lookups=receipt["lit_sub_hits"] + receipt["dist_sub_hits"],
            tape_one_way=l + 4 * c,
            u16_match_live_rw=4 * (n - l),
            byte_match_live_rw=2 * (n - l),
            u16_rewinds_rw=receipt["ring_rewind_rw"],
            resolved_entries=(len(samples) - 1) * 32768,
            resolved_markers=sum(int(r["markers"]) for r in samples[:-1]),
            distinct_origins_summed=sum(x["phi_rank"] for x in receipt["chunks"][:-1]),
            surplus_bytes=surplus,
        )
    return result


if __name__ == "__main__":
    assert __debug__
    print(
        json.dumps(
            dict(dry_checks_sha256=dry(), workload=decoded(Path(sys.argv[1])), cachegrind=work()),
            indent=2,
        )
    )
