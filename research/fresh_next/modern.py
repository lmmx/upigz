"""Reconstruct N49 interval replay versus N38 using only complete local screens."""

import json
from pathlib import Path
from statistics import median
import sys

from comparisons import fraction, generated
from screen import cases
from selected import read, require, signature

CHOSEN = Path("data/chosen")
CHILD = "target/release/fresh_next"
CUT = "target/release/cuts"
SIZES = ("wd-64", "wd-256")
TOKENS = ("literals", "cmd_bytes", "peak_token", "slot_capacity")


def records(path):
    """Read all rows without dropping failed or noisy observations."""
    return [json.loads(line) for line in path.read_text().splitlines()]


def pins(d, filename):
    """Load exact hashes for the two release programs at the same source path."""
    h = {
        path: key
        for key, path in (line.split() for line in (d / filename).read_text().splitlines())
    }
    require(set(h) == {CHILD, CUT}, "executable set")
    return h


def fixed(d, before, after):
    """Compare the same compressed cuts. Only the baseline materializes commands."""
    report = []
    for file in (*SIZES, "binary", "heldout-docs", "wd8"):
        for kb in (160, 192):
            for mode in ("build", "full"):
                key = f"{file}-next-{kb}-{mode}.json"
                a = read(d / "control" / key)
                b = read(d / "interval" / key)
                ref = read(CHOSEN / "cuts" / key)
                require(a["binary"] == before[CUT] and b["binary"] == after[CUT], "cuts binary")
                fields = ("compressed", "bytes", "chunks", "key", "arm", "cb", "mode", "exact")
                require(
                    all(a[k] == b[k] == ref[k] for k in fields) and a["exact"] is True, "cut drift"
                )
                require(all(a[k] == ref[k] > b[k] == 0 for k in TOKENS), "token storage")
                delta = {k: fraction(b[k], a[k]) for k in ("Ir", "Dr", "Dw", "Bcm", "D1mw", "DLmw")}
                report.append(
                    dict(
                        file=file,
                        cut_kib=kb,
                        mode=mode,
                        chunks=a["chunks"],
                        percent=delta,
                        fewer_instructions=b["Ir"] < a["Ir"],
                        misses_within_limit=100 * b["Bcm"] <= 101 * a["Bcm"],
                    )
                )
    for subdir in ("control", "interval"):
        require(len(list((d / subdir).glob("*.json"))) == len(report), "cut population")
    return report


def native(d, before, after, truth):
    """Check counterbalancing, method, geometry, and individual call order before summarizing."""
    root = d / "lifetime"
    meta = read(root / "meta.json")
    builds = dict(n38=before[CHILD], n49=after[CHILD])
    require(meta["binaries"] == builds and meta["repetitions"] == 10, "native pins")
    expected = {
        (f, a)
        for f, a in truth
        if f in (*SIZES, "binary", "heldout-docs") and int(a.split(":")[1]) >= 10
    }
    require(
        len(meta["grid"]) == len(expected) == 7 and set(map(tuple, meta["grid"])) == expected,
        "cell count",
    )
    rows = records(root / "raw.jsonl")
    require(len(rows) == 154, "14 parity invocations and 140 timed")
    groups = {}
    for i in range(0, len(rows), 2):
        x, y = rows[i : i + 2]
        k = (x["corpus"], x["arm"])
        require(k in expected and k == (y["corpus"], y["arm"]), "paired descriptors")
        seq = groups.setdefault(k, [])
        require(
            [x["position"], y["position"]] == [0, 1] and {x["name"], y["name"]} == set(builds),
            "pair order",
        )
        require(x["rep"] == y["rep"] == len(seq) - 1 == i // 14 - 1, "sequence")
        if x["rep"] % 2 and x["rep"] >= 0:
            require(seq[-1][0]["name"] == y["name"], "adjacent reversal")
        for r in (x, y):
            require(signature(r) == truth[k] and r["parity"] == (r["rep"] < 0), "route or parity")
            require(
                r["major"] == 0
                and r["life_fault"] >= r["api_fault"] > 0
                and r["life_us_cpu"] >= r["api_us_cpu"] > 0,
                "resources",
            )
            require(
                all(
                    (r[key] == 0 if r["name"] == "n49" else r[key] > 0)
                    for key in ("payload", "reserved")
                ),
                "retention",
            )
            r["life_ns"] = r["api_ns"] + r["drop_ns"]
        seq.append((x, y))
    report = []
    for (file, arm), seq in sorted(groups.items()):
        require(len(seq) == 11, "sample count")
        cells = {}
        metrics = (
            "api_ns",
            "drop_ns",
            "life_ns",
            "life_us_cpu",
            "life_fault",
            "peak_kib",
            "payload",
            "reserved",
        )
        for name in builds:
            data = [r for pair in seq[1:] for r in pair if r["name"] == name]
            cells[name] = {m: median(r[m] for r in data) for m in metrics}
        delta = {m: fraction(cells["n49"][m], cells["n38"][m]) for m in metrics}
        report.append(dict(file=file, arm=arm, median=cells, percent=delta))
    return report


def parity(d, after):
    """Bind the full descriptor grid and the exact overlap and generated inputs to N49."""
    exact = d / "exact"
    meta = read(exact / "meta.json")
    require(
        meta["binary"] == after[CHILD] and meta["grid"] == cases(["next"]) and meta["reps"] == 0,
        "exact pin",
    )
    truth = {
        (r["corpus"], r["arm"]): signature(r)
        for r in records(CHOSEN / "raw.jsonl")
        if r["rep"] == -1 and r["arm"].startswith("next:")
    }
    rows = records(exact / "raw.jsonl")
    require(
        len(rows) == len(truth) == 19 and {(r["corpus"], r["arm"]) for r in rows} == set(truth),
        "exact grid",
    )
    for r in rows:
        require(
            signature(r) == truth[r["corpus"], r["arm"]]
            and r["rep"] == -1
            and r["parity"] is True
            and r["reserved"] == r["payload"] == 0,
            "exact output",
        )
    require(read(d / "overlaps/meta.json")["binaries"] == after, "overlap builds")
    for a, b in zip(
        records(CHOSEN / "overlaps/checks.jsonl"), records(d / "overlaps/checks.jsonl"), strict=True
    ):
        for x, y in zip(a["calls"], b["calls"], strict=True):
            require(x["payload"] > 0 and y["payload"] == 0 and y["largest"] > 0, "suffix")
            require(y == dict(x, payload=0), "overlap route drift")
        require(b["cut"] == dict(a["cut"], **dict.fromkeys(TOKENS, 0)), "overlap cuts")
        require(
            all(a[k] == b[k] for k in ("group", "size", "compressed", "sha256", "gz_sha256")),
            "overlap corpus",
        )
    overlap = read(d / "overlaps/summary.json")
    require(overlap == read(CHOSEN / "overlaps/summary.json"), "overlap checks")
    for a, b in zip(
        records(CHOSEN / "differential/checks.jsonl"),
        records(exact / "differential/checks.jsonl"),
        strict=True,
    ):
        require(
            all(a[k] == b[k] for k in ("index", "case", "compressed", "plaintext", "n", "members")),
            "generated corpus",
        )
    result = generated(exact)
    require(result == generated(CHOSEN), "generated coverage")
    wrap = (d / "wrap.log").read_text()
    require(
        wrap.count("out_bytes: 4294967419")
        == wrap.count("token_reserved: 0, token_payload: 0")
        == 2
        and "test real_isize_wrap ... ok" in wrap,
        "wrap",
    )
    return truth, dict(exact=len(rows), generated=result, overlaps=overlap, wrap=True)


def main(d):
    """Keep the space frontier distinct from the total-work decision."""
    before, after = pins(d, "base.sha256"), pins(d, "arm.sha256")
    truth, coverage = parity(d, after)
    cuts = fixed(d, before, after)
    pairs = native(d, before, after, truth)
    full = [r for r in cuts if r["mode"] == "full"]
    primary = [r["median"] for r in pairs if r["file"] in SIZES]
    checks = dict(
        lower_full_instructions=all(r["fewer_instructions"] for r in full),
        conditional_miss_ceiling=all(r["misses_within_limit"] for r in full),
        lower_target_faults=all(r["n49"]["life_fault"] < r["n38"]["life_fault"] for r in primary),
        target_cpu_ceiling=all(
            100 * r["n49"]["life_us_cpu"] <= 105 * r["n38"]["life_us_cpu"] for r in primary
        ),
    )
    print(
        json.dumps(
            dict(
                local_only=True,
                percent_relative_to="N38 in the same checkout",
                coverage=coverage,
                checks=checks,
                passed=all(checks.values()),
                fixed=cuts,
                native=pairs,
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main(Path(sys.argv[1] if len(sys.argv) > 1 else "data/modern"))
