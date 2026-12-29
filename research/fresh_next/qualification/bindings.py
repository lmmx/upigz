"""Cross-check two local preflights and reject substitution of synthetic receipts."""

import gzip
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, ARMS, check_row, digest, life, load, require
from judge import judge
from readback import parse

DATA = HERE.parent / "data"
REVIEW = DATA / "review-n38"


def dry(plan, directory):
    """Check actual invocation metadata, independently of receipt generation."""
    layout = parse((directory / "layout.json").read_bytes())
    crossings = layout["crossings"]
    require(
        layout["builds"]["D"] != layout["builds"]["J"]
        and crossings["D"][1] > 0
        and 20 * crossings["J"][1] <= crossings["D"][1],
        "layout",
    )
    rows = [parse(r) for r in (directory / "exactness.jsonl").read_bytes().splitlines()]
    expected = [(p, a) for p in plan["panels"] for a in ARMS]
    for row, (p, a) in zip(rows, expected, strict=True):
        require((row["panel"], row["arm"]) == (p["id"], a), "arm order")
        check_row(plan, p, a, row, True)
    return layout, rows


def fixture(plan, directory, rows):
    """Check the correspondence of the artificial export and the real preflight."""
    x = parse(gzip.decompress((directory / "archive.json.gz").read_bytes()))
    desc = parse((directory / "witness.json").read_bytes())
    require(x["machine"]["host"] == "synthetic" and desc["synthetic"] is True, "fixture only")
    ignore = {
        "rss_kb",
        "read_ms",
        "api_ms",
        "cpu_ms",
        "minflt",
        "nivcsw",
        "drop_ms",
        "drop_cpu_ms",
        "drop_minflt",
    }
    for r, s in zip(rows, x["preflight"], strict=True):
        require(set(r) == set(s) and all(s[k] == r[k] for k in r.keys() - ignore), "fixture drift")
    inputs = [plan, x["machine"], x["preflight"], x["events"], x["bundles"], life.ts(desc["at"])]
    got = judge(*inputs, trusted=desc["sha256"], inflight=x["inflight"])
    require(
        digest(got) == parse((directory / "fixture.json").read_bytes())["result_sha256"],
        "final result",
    )
    return inputs, desc["sha256"], digest(got)


def main():
    """Check both valid chains, then deliberately swap the witness and setup."""
    plan = load()
    a, b = (dry(plan, d) for d in (REVIEW / "initial-dry", DATA / "dry"))
    require(a[0] == b[0], "binary drift")
    changes = []
    for r, s in zip(a[1], b[1], strict=True):
        if any(r.get(k) != s.get(k) for k in ("chunks_kept", "fp_recoveries")):
            require(r["decoder"] == s["decoder"] == "pay_once_fresh", "candidate drift")
            changes.append(
                dict(
                    panel=r["panel"],
                    arm=r["arm"],
                    decoder=r["decoder"],
                    chunks=[r["chunks_kept"], s["chunks_kept"]],
                    recoveries=[r["fp_recoveries"], s["fp_recoveries"]],
                )
            )
    original = fixture(plan, REVIEW / "initial/receipts", a[1])
    final = fixture(plan, DATA / "receipts", b[1])
    require(original[1] != final[1] and changes, "need distinct test inputs")
    errors = []
    for one, other in [(original, final), (final, original)]:
        for key in ("witness", "setup"):
            args = one[0].copy()
            if key == "setup":
                args[2] = other[0][2]
            try:
                judge(*args, trusted=other[1] if key == "witness" else one[1], inflight=None)
            except ValueError as e:
                require(
                    str(e)
                    == ("setup drift" if key == "setup" else "stale or incomplete receipt log"),
                    "wrong refusal",
                )
                errors.append(dict(chain=one[1], swapped=key, refusal=str(e)))
            else:
                raise ValueError("accepted mismatched " + key)
    print(
        json.dumps(
            dict(
                synthetic=True,
                registration=life.registration_digest(plan),
                layout=a[0],
                exact_checks=[len(a[1]), len(b[1])],
                routing_changes=changes,
                valid_result_digests=[original[2], final[2]],
                crossed=errors,
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
