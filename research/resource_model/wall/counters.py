"""Optional interchange for the independent instrumentation study. Never refits."""
import json
import sys

from inputs import FIELDS, HERE, validate
from measure import BUILDS, CONTRACTS, WORKERS

TREE = "e41cd979e57fbaff517f6beaa05e81945743b290"
SEMANTICS = FIELDS[2:10]


def compare(work, row):
    matches = [n for n, x in work.items() if x["gzip_sha256"] == row["gzip_sha256"]]
    if (len(matches) != 1 or row["tree"] != TREE or row["build"] not in BUILDS
            or row["contract"] not in CONTRACTS or row["workers"] not in WORKERS
            or row["chunk_policy"] != "default"):
        raise ValueError("wrong measurement scope")
    x = work[matches[0]]
    if row["decoded_sha256"] != x["decoded_sha256"]:
        raise ValueError("wrong output")
    expected = dict(zip(SEMANTICS, map(sum, zip(*(r[2:10] for r in x["chunks"]["1048576"])))))
    for k, v in expected.items():
        if type(row["committed"][k]) != int or row["committed"][k] != v:
            raise ValueError(f"{matches[0]}: expected committed {k} = {v}")
    return matches[0]


if __name__ == "__main__":
    data = json.loads((HERE / "work.json").read_text())
    validate(data)
    rows = [json.loads(line) for line in sys.stdin]
    if not rows:
        raise ValueError("no counts")
    print(json.dumps([compare(data, r) for r in rows]))
