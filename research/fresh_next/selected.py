"""Audit selected fresh-process screens and fixed-cut work from the retained raw records."""

import gzip
import json
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

from screen import cases

sys.path.insert(0, str(Path(__file__).resolve().parent / "qualification"))
from grid import make, require, old


def read(f):
    """Load one retained JSON record."""
    return json.loads(f.read_bytes())


def signature(row):
    """Return the fields that identify the actual split and any recovery."""
    return tuple(row[k] for k in ("n", "path", "front", "eff", "chunks", "members", "fp", "spills"))


def audit_native(d):
    """Check process coverage, output dimensions and every candidate route."""
    plan = make()
    meta = read(d / "meta.json")
    require(meta["grid"] == cases(["next", "po", "control"]) and meta["reps"] == 15, "screen")
    expected = {(k, a) for k, arms in meta["grid"].items() for a in arms}
    probes = {("wd-64", x + ":1:0") for x in ("alloc", "pages", "fill")}
    groups = defaultdict(list)
    params = {(p["corpus"], p["cand"]): p for p in plan["panels"] if p["route"] != "predecessor"}
    for line in (d / "raw.jsonl").read_text().splitlines():
        r = json.loads(line)
        k, a = r["corpus"], r["arm"]
        require(r["n"] == plan["corpora"][k]["raw_bytes"], "size")
        groups[k, a].append(r)
        if a.startswith("next:"):
            p = params[k, a]
            proxy = dict(r, chunks_kept=r["chunks"], eff_cb=old.EFFECTIVE[k][p["threads"]])
            reason = old.misrouted(p, "cand-D", proxy)
            require(reason is None and r["eff"] == p["eff"], f"route {k}/{a} {reason}")
            if p["threads"] in (10, 20) and k in ("wd-64", "wd-256"):
                require(
                    1 <= r["slots"] <= p["threads"] and r["reserved"] < r["payload"],
                    "slot count/capacity",
                )
    require(set(groups) == expected | probes, "missing fresh case")
    for key, rs in groups.items():
        seq = list(range(0 if key in probes else -1, meta["reps"]))
        require(
            [r["rep"] for r in rs] == seq and [r["parity"] for r in rs] == [i < 0 for i in seq],
            "missing parity or repetition",
        )
        for r in rs:
            if r["rep"] < 0:
                continue
            require(
                r["life_fault"] >= r["api_fault"] >= 0
                and r["life_us_cpu"] >= r["api_us_cpu"] >= 0
                and r["peak_kib"] > 0
                and r["api_ns"] > 0
                and r["drop_ns"] >= 0,
                "lifetime",
            )
    return meta, groups


def audit_cuts(d):
    """Validate identical compressed geometry and token volume across both builds."""
    jobs = {"wd8", "wd-64", "wd-256", "binary", "heldout-docs"}
    sizes = (160, 192, 256, 512)
    paths = list((d / "cuts").glob("*.json"))
    require(len(paths) == len(jobs) * len(sizes) * 4, "number of cuts")
    pins = set()
    out = []
    raw = make()["corpora"]
    for k in sorted(jobs):
        for cb in sizes:
            counts = set()
            for mode in ("build", "full"):
                for name in ("po", "next"):
                    x = read(d / "cuts" / f"{k}-{name}-{cb}-{mode}.json")
                    require(
                        x["exact"] is True
                        and (x["key"], x["cb"], x["arm"], x["mode"]) == (k, cb, name, mode),
                        "profile identity",
                    )
                    if k != "wd8":
                        require(
                            x["compressed"] == raw[k]["gz_sha256"]
                            and x["bytes"] == raw[k]["raw_bytes"],
                            "compressed or plaintext pin",
                        )
                    pins.add(x["binary"])
                    counts.add(
                        tuple(
                            x[m]
                            for m in (
                                "compressed",
                                "bytes",
                                "chunks",
                                "literals",
                                "cmd_bytes",
                                "peak_token",
                            )
                        )
                    )
                    out.append(
                        dict(
                            corpus=k,
                            cut=cb,
                            mode=mode,
                            arm=name,
                            **{
                                m: x[m] / x["bytes"]
                                for m in ("Ir", "Dw", "Dr", "Bcm", "D1mw", "DLmw")
                            },
                            capacity=x["slot_capacity"],
                            live=x["peak_token"],
                            chunks=x["chunks"],
                        )
                    )
            require(len(counts) == 1, "different boundaries or commands")
    require(len(pins) == 1, "changed cuts executable")
    return out


def audit_profiles(d, meta, groups):
    """Recheck trace counts and withhold contrasts with varying front splits."""
    expected = {
        (k, a)
        for k, arms in meta["grid"].items()
        for a in arms
        if k in ("wd-64", "wd-256", "heldout-docs", "binary") and a.split(":")[1] in ("10", "20")
    }
    out = []
    for k, a in sorted(expected):
        calls = groups[k, a]
        native = {signature(r) for r in calls}
        n = calls[0]["n"]
        records = []
        for dirname in ("whole", "repeat-1", "repeat-2"):
            key = d / dirname / (k + "-" + a.replace(":", "-"))
            x = read(key.with_suffix(".json"))
            require(
                x["binary"] == meta["binary"] and x["exact"]["parity"] is True, "child or exactness"
            )
            require(
                all(x[m]["arm"] == a and x[m]["n"] == n for m in ("exact", "strace", "observed")),
                "descriptor",
            )
            require(not x["strace"]["parity"] and not x["observed"]["parity"], "consumer")
            trace = gzip.decompress(key.with_suffix(".trace.gz").read_bytes()).decode()
            for m, count in x["calls"].items():
                require(trace.count(m + "(") == count, "syscall count")
            records.append(x)
        name = a.split(":")[0]
        stable = len(native) == 1 and all(
            signature(x[m]) in native for x in records for m in ("exact", "strace", "observed")
        )
        if name == "next":
            require(stable, f"candidate changed route {k}/{a}")
        item = dict(
            corpus=k,
            arm=a,
            n=n,
            route=("consistent" if stable else "exclude")
            if name in ("next", "po")
            else "opaque-control",
            remaps=[x["calls"]["mremap"] for x in records],
        )
        for m in ("Ir", "Dr", "Dw", "Bcm", "D1mw", "DLmw"):
            vals = [x[m] / n for x in records]
            item[m] = median(vals)
            item[m + "_range"] = [min(vals), max(vals)]
        rows = calls[1:]
        for m in (
            "api_fault",
            "life_fault",
            "api_us_cpu",
            "life_us_cpu",
            "peak_kib",
            "api_ns",
            "drop_ns",
            "slots",
            "reserved",
            "payload",
        ):
            item[m] = median(r[m] for r in rows)
        item["excess"] = item["life_fault"] - (n + 4095) // 4096
        item["life_ns"] = median(r["api_ns"] + r["drop_ns"] for r in rows)
        out.append(item)
    require(
        len(out) == 23
        and all(len(list((d / x).glob("*.json"))) == 23 for x in ("whole", "repeat-1", "repeat-2")),
        "full process coverage",
    )
    return out


def main(d):
    """Print audited medians, ranges and deterministic costs."""
    meta, groups = audit_native(d)
    cuts = audit_cuts(d)
    profiles = audit_profiles(d, meta, groups)
    print(
        "file arm route Ir/B range_lo range_hi Dw/B Bcm/B mremap excess peak_KiB CPU_ms API_ms life_ms"
    )
    for p in profiles:
        print(
            p["corpus"],
            p["arm"],
            p["route"],
            *[round(v, 5) for v in (p["Ir"], *p["Ir_range"], p["Dw"], p["Bcm"])],
            median(p["remaps"]),
            p["excess"],
            p["peak_kib"],
            round(p["life_us_cpu"] / 1000, 2),
            round(p["api_ns"] / 1e6, 3),
            round(p["life_ns"] / 1e6, 3),
        )
    print("file cut mode arm Ir/B Dw/B Bcm/B capacity peak_bytes chunks")
    for x in cuts:
        print(
            x["corpus"],
            x["cut"],
            x["mode"],
            x["arm"],
            *[round(x[k], 5) for k in ("Ir", "Dw", "Bcm")],
            x["capacity"],
            x["live"],
            x["chunks"],
        )


if __name__ == "__main__":
    main(Path(sys.argv[1] if len(sys.argv) > 1 else "data/chosen"))
