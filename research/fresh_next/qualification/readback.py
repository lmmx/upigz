"""Offline, strict readback. Requires an external latest receipt digest."""

import argparse
import gzip
import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import load, require, life
from judge import judge


def unique(pairs):
    """Reject duplicate JSON object keys at any depth."""
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate JSON key")
    return obj


def finite(token):
    """Reject nonfinite values including overflow."""
    f = float(token)
    require(math.isfinite(f), "nonfinite JSON")
    return f


def parse(raw):
    """Decode an exported record without accepting ambiguous JSON."""
    return json.loads(raw, object_pairs_hook=unique, parse_float=finite, parse_constant=finite)


def readback(path, trusted, now):
    """Verify the supplied archive against the separately provided latest witness."""
    with gzip.open(path, "rb") as f:
        x = parse(f.read())
    require(set(x) == {"machine", "preflight", "events", "bundles", "inflight"}, "archive shape")
    require(now is not None, "invalid observation clock")
    return judge(
        load(),
        x["machine"],
        x["preflight"],
        x["events"],
        x["bundles"],
        now,
        trusted=trusted,
        inflight=x["inflight"],
    )


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("archive", type=Path)
    ap.add_argument("--trusted", required=True, help="separately witnessed latest receipt SHA-256")
    ap.add_argument("--now", required=True, help="observation time, UTC in YYYY-MM-DDTHH:MM:SSZ")
    args = ap.parse_args()
    try:
        result = readback(args.archive, args.trusted, life.ts(args.now))
        print(json.dumps(result, allow_nan=False, sort_keys=True))
    except (ValueError, TypeError, KeyError, IndexError, OverflowError, OSError, EOFError) as exc:
        sys.exit(f"INVALID or unresolved evidence ({exc}). No retry.")
