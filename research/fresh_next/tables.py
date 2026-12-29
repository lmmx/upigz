"""Make a readable cell-by-cell companion to the machine-readable comparisons."""

import sys
from pathlib import Path

from comparisons import summarize
from selected import audit_cuts, audit_native, audit_profiles, require


def row(*values):
    """Write one unambiguous Markdown table row."""
    print("| " + " | ".join(map(str, values)) + " |")


def table(*labels):
    """Print the header and delimiter."""
    row(*labels)
    row(*(["---"] * len(labels)))


def report(d):
    """Keep fixed, whole and native observations from different processes separate."""
    meta, groups = audit_native(d)
    cuts = {(r["corpus"], r["cut"], r["mode"], r["arm"]): r for r in audit_cuts(d)}
    profiles = {(r["corpus"], r["arm"]): r for r in audit_profiles(d, meta, groups)}
    comparisons = summarize(d)
    print(
        """# Selected decoder, local controls

All value pairs give **successor / named control**, in that order. PO is
the original code rebuilt locally. No observation comes from a workstation
attempt. Timings are diagnostics on a CPU-limited VM.

## Constructor and full kernel

Each row uses identical compressed cuts, output length and token payload.
Each value is a whole Cachegrind process divided by the decoded size.
Build includes construction and teardown. Full includes construction,
window resolution, actual output, CRC, trailer and release. Counts include
setup. Ir counts instructions, Dw counts write references and Bcm counts
simulated conditional branch misses. A write reference can span many bytes.

""".rstrip()
    )
    print()
    table("Input", "T", "Cut KiB", "Stage vs PO", "Ir/B", "Dw/B", "Bcm/B")
    for c in comparisons:
        if "matched_cut_kib" not in c:
            continue
        for stage in ("build", "full"):
            k, cb = c["corpus"], c["matched_cut_kib"]
            a, b = (cuts[k, cb, stage, v] for v in ("next", "po"))
            row(
                k,
                c["candidate"].split(":")[1],
                cb,
                stage,
                *(f"{a[f]:.4f} / {b[f]:.4f}" for f in ("Ir", "Dw", "Bcm")),
            )
    print(
        """
## Complete decode processes

Medians of three simulations per descriptor, including reading and padding
the input, worker startup, allocation, finding splits, decoding and drop.
No consumer. W3 provides its requested descriptor only. PO comparisons
are withheld on any split variation. The final column asks whether all
three successor instruction counts fall below all three control counts.
This is a stability check, without statistical significance.

""".rstrip()
    )
    print()
    table("Input", "T", "Control", "Ir/B", "Dw/B", "Bcm/B", "Ir ranges separated")
    for c in comparisons:
        k, ca, cb = c["corpus"], c["candidate"], c["control"]
        if (k, ca) not in profiles or (k, cb) not in profiles:
            continue
        if "excluded" in c:
            row(k, ca.split(":")[1], f"`{cb}`", "split changed", "—", "—", "—")
            continue
        a, b = profiles[k, ca], profiles[k, cb]
        row(
            k,
            ca.split(":")[1],
            f"`{cb}`",
            *(f"{a[f]:.4f} / {b[f]:.4f}" for f in ("Ir", "Dw", "Bcm")),
            "yes" if c["ranges_do_not_overlap"]["Ir"] else "no",
        )
    print(
        """
## Native resources and time

Fifteen independent calls per descriptor. Values are medians. The API
starts with padded input. Life is each process's API plus immediate
release, with no intervening consumer. CPU and minor faults run through
release. Peak memory includes setup. The same candidate observations
appear once for each applicable control. Each control is named with its
own thread count and requested chunk size in KiB. There is no pooling.

""".rstrip()
    )
    print()
    table(
        "Panel",
        "Input",
        "Candidate T",
        "Control",
        "API ms",
        "Life ms",
        "CPU ms",
        "Faults",
        "Peak KiB",
    )
    for c in comparisons:
        ca, cb = c["candidate"], c["control"]
        a, b = (c["native_iqr_median"][x] for x in (ca, cb))
        pairs = []
        for f, scale in (
            ("api_ns", 1e6),
            ("life_ns", 1e6),
            ("life_us_cpu", 1000),
            ("life_fault", 1),
            ("peak_kib", 1),
        ):
            fmt = ".2f" if scale > 1 else ".0f"
            pairs.append(" / ".join(format(x[f][1] / scale, fmt) for x in (a, b)))
        row(c["panel"], c["corpus"], ca.split(":")[1], f"`{cb}`", *pairs)
    require(len(comparisons) == 26, "incomplete")
    print(
        """
[Native quartiles and changes](comparisons.json) · [Split ranges](routes.json) ·
[All fixed cuts and profile ranges](summary.txt) · [Native records](raw.jsonl)
""".rstrip()
    )


if __name__ == "__main__":
    report(Path(sys.argv[1] if len(sys.argv) > 1 else "data/chosen"))
