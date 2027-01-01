"""Apply the fixed-binary consistency check to all eligible trials for each surviving contrast."""

from contextlib import redirect_stdout
from io import StringIO

from audit import DATA, RUNS
from identical import describe
from screen import need


def report():
    """Require all comparable D and J trials including the dedicated one-worker recordings."""
    print("""# Consistency across the same executables

[Independent confirmation](C8.md#independent-target-repeat) • [Review scope](REVIEW.md) • [Controls](CONTROLS.md)

Retrospective sensitivity only. Give a four-pair screen the same weight as a 24-pair repeat. Each entry uses the original paired log ratio within its own recording. Report the geometric mean across eligible recordings and a t interval from their dispersion. This check can expose instability across the day, including the noisier screens. The repetitions share a machine and often the same source arms. No multiple-comparison adjustment. Keep the individual confirmations and failures in view.

Include every recording of this comparison on these full files, contracts and matching D or J executable hashes. The generic consumer and concatenated members have different binaries or inputs and are reported separately. Identity checks also include the CPU affinity, quota, kernel, processor, source trees, launcher and nonoverlapping time ranges. No different candidate, parent, layout or contract enters one ratio.
""")
    sections = []
    for arm, prior, title in [
        ("c8", "base", "C8 versus the release"),
        ("c8", "r1", "Adding staging to replay"),
        ("c8", "s1", "Adding replay to staging"),
        ("r1", "base", "R1 alone versus the release"),
        ("s1", "base", "S1 alone versus the release"),
    ]:
        paths = [
            DATA / (name + ".jsonl.gz")
            for name, (grid, seed, n, arms) in RUNS.items()
            if grid not in ("ordinary", "members") and {arm, prior} <= set(arms.split())
        ]
        s = StringIO()
        with redirect_stdout(s):
            describe(arm, paths, prior)
        text = s.getvalue()
        need(text.startswith("# Same binaries across runs\n\n"), "unexpected sensitivity header")
        sections.append("## " + title + "\n\n" + text.split("\n\n", 1)[1].rstrip())
    print("\n\n".join(sections))


if __name__ == "__main__":
    report()
