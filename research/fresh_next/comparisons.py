"""Report separate structural and resource comparisons. Never ingest a workstation bundle."""

import json
import sys
from pathlib import Path
from statistics import median, quantiles
from selected import audit_profiles, audit_native, audit_cuts, signature, read, require, make

D = Path(sys.argv[1] if __name__ == "__main__" and len(sys.argv) > 1 else "data/chosen")


def fraction(a, b):
    """Report signed percentage change relative to the named control."""
    return round(100 * (float(a) / b - 1), 3)


def summarize(d):
    """Reconstruct the complete 26-panel comparison with no pooling or substitution."""
    meta, groups = audit_native(d)
    cuts = {(r["corpus"], r["cut"], r["mode"], r["arm"]): r for r in audit_cuts(d)}
    profiles = {(r["corpus"], r["arm"]): r for r in audit_profiles(d, meta, groups)}
    plan = make()
    out = []
    for p in plan["panels"]:
        k, a = p["corpus"], p["cand"]
        other = p["ctrl"].replace("pay_once_fresh:", "po:")
        entry = dict(panel=p["id"], corpus=k, candidate=a, control=other)
        pair = {}
        for arm in (a, other):
            rows = groups[k, arm][1:]
            signatures = {signature(r) for r in rows}

            def spread(key):
                vs = [r[key] if key != "life_ns" else r["api_ns"] + r["drop_ns"] for r in rows]
                q = quantiles(vs, n=4, method="inclusive")
                return [q[0], median(vs), q[-1]]

            summary = {
                key: spread(key)
                for key in (
                    "api_ns",
                    "life_ns",
                    "drop_ns",
                    "api_us_cpu",
                    "life_us_cpu",
                    "api_fault",
                    "life_fault",
                    "peak_kib",
                    "reserved",
                    "payload",
                )
            }
            summary["excess"] = summary["life_fault"][1] - (rows[0]["n"] + 4095) // 4096
            summary["route_signatures"] = (
                len(signatures) if arm.startswith(("po:", "next:")) else None
            )
            pair[arm] = summary
        entry["native_iqr_median"] = pair
        entry["percent_changes"] = {
            m: fraction(pair[a][m][1], pair[other][m][1])
            for m in ("api_fault", "life_fault", "peak_kib")
        }
        if pair[other]["excess"] > 0:
            entry["percent_changes"]["excess"] = fraction(pair[a]["excess"], pair[other]["excess"])
        if (k, a) in profiles and (k, other) in profiles:
            x = profiles[k, a]
            y = profiles[k, other]
            if y["route"] == "exclude":
                entry["excluded"] = (
                    "control front/chunk variation under instrumentation or across native calls"
                )
            else:
                entry["simulated_whole_percent"] = {
                    m: fraction(x[m], y[m]) for m in ("Ir", "Dw", "Dr", "D1mw", "DLmw", "Bcm")
                }
                entry["ranges_do_not_overlap"] = {
                    m: x[m + "_range"][1] < y[m + "_range"][0] for m in ("Ir", "Dw")
                }
            if p["route"] == "predecessor":
                cut = p["eff"] // 1024
                entry["matched_cut_kib"] = cut
                entry["fixed_percent"] = {
                    mode: {
                        m: fraction(cuts[k, cut, mode, "next"][m], cuts[k, cut, mode, "po"][m])
                        for m in ("Ir", "Dw", "Dr", "Bcm", "D1mw", "DLmw")
                    }
                    for mode in ("build", "full")
                }
        out.append(entry)
    require(len(out) == 26, "control omission")
    return out


def generated(d):
    """Verify build identity and coverage of valid and damaged cases."""
    checks = d / "differential"
    require(
        read(checks / "meta.json")["binary"] == read(d / "meta.json")["binary"], "generated binary"
    )
    cases = [json.loads(line) for line in (checks / "checks.jsonl").read_text().splitlines()]
    valid = [r for r in cases if r["case"] == "valid"]
    bad = [r for r in cases if r["case"] != "valid"]
    require([r["index"] for r in valid] == list(range(1024)) and len(bad) == 256, "case coverage")
    require(all(c["ok"] for r in cases for c in r["calls"]), "differential failure")
    require(
        all({10, 20}.issubset({int(c["arm"].split(":")[1]) for c in r["calls"]}) for r in cases),
        "threads",
    )
    return dict(
        valid_streams=len(valid),
        members=sum(r["members"] for r in valid),
        valid_calls=sum(len(r["calls"]) for r in valid),
        damaged_calls=sum(len(r["calls"]) for r in bad),
        plaintext_bytes=sum(r["n"] for r in valid),
    )


if __name__ == "__main__":
    print(
        json.dumps(
            dict(
                local_only=True,
                native_units="lower quartile, median, upper quartile",
                generated=generated(D),
                comparisons=summarize(D),
            ),
            indent=2,
        )
    )
