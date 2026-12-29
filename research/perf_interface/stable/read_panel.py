"""Recompute a compact diagnostic ledger. No price or forecast file is written."""

import sys
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import panel


def report(out):
    r = panel.replay(out)
    panel.require(panel.canon(panel.read(out / "review.json")) == panel.canon(r), "review")
    panel.require(r["paired"] == r["calibration"] == {}, "VM release")
    print("Pass", r["quality_pass"], "seconds", round(sum(r["block_ns"]) / 1e9, 3))
    print("Throttled blocks", r["throttled"])
    print("Parse failures", r["errors"])
    print("Measurement refusals", len(r["failures"]))
    for failure in sorted(r["failures"]):
        print(failure)
    print("A/A median absolute errors and p90 in percent")
    print("case\tphase\twall\tp90\tCPU\tp90")
    for key, d in sorted(r["diagnostics"].items()):
        case, arm, phase = key.rsplit("/", 2)
        if arm == "B":
            fields = [
                d.get(clock + "_vs_A", {}).get(k)
                for clock in panel.CLOCKS
                for k in ("mad_from_one", "p90")
            ]
            print(case, phase, *["-" if x is None else f"{100 * x:.2f}" for x in fields], sep="\t")
    print("Identity residuals in percent, paired spread and positive increments /24")
    print("case\tcentral\tthird\tmiddle\ttenth\tpositive")
    for k, d in sorted(r["identities"].items()):
        if d is None:
            print(k, "unscored", sep="\t")
        else:
            print(
                k,
                *[f"{100 * x:+.2f}" for x in [d["relative_residual"], *d["mirror"]]],
                d["positive"],
                sep="\t",
            )
    for metric in panel.CLOCKS:
        for family in ("cache", "queue", "mix", ""):
            cases = [
                v
                for k, v in r["identities"].items()
                if k.endswith("/" + metric) and k.startswith(family)
            ]
            errors = sorted(abs(x["relative_residual"]) * 100 for x in cases if x is not None)
            if errors:
                print(
                    metric,
                    family or "all",
                    f"{len(errors)}/{len(cases)}",
                    f"median absolute {median(errors):.2f}% worst {max(errors):.2f}%",
                )
    print("Calibration withheld")


if __name__ == "__main__":
    report(HERE / "panel-vm")
