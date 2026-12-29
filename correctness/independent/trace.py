"""Read the prior, separately instrumented R6 trace. No decoder or benchmark runs."""

import collections
import hashlib
import json
import subprocess

ref = "ba38b38902175a75f7e347606219ddc44a14a2bc"
repo = "/workspace/upigz"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=repo)


def blob(name):
    b = git("show", ref + ":r9/mechanism-r6/" + name)
    print(name, hashlib.sha256(b).hexdigest())
    return b


print("evidence", ref)
src = json.loads(blob("inputs.json"))
tree = git("rev-parse", src["cand"] + ":research/m3a_repaired/src").decode().strip()
assert tree == "3c491320c635de48344a5c9f92d43fd18ec8db01"
print("cand", src["cand"], "tree", tree, "harness", src["harness"])
summary = collections.Counter()
for line in blob("events.jsonl").splitlines():
    file, threads, events = json.loads(line)
    group = collections.defaultdict(list)
    for typ, i, start, end, thread, size, extra in events:
        assert start <= end
        group[typ].append((i, start, end, thread, size, extra))
    [(i, start, end, tid, nstarts, nslots)] = group["both"]
    scans = group["search"]
    tokens = group["tokens"]
    extra = group["extension"]
    replay = group["rjob"]
    assert sorted(t[0] for t in scans) == list(range(1, nslots))
    assert (
        len(tokens)
        == len(set(t[0] for t in tokens))
        == nstarts
        == sum(t[-1] for t in scans) + 1
    )
    assert all(start <= t[1] <= t[2] <= end for t in scans + tokens + extra)
    assert sorted(t[0] for t in replay) == list(range(len(replay)))
    assert len(set(t[0] for t in extra)) == len(extra)
    for i, s, e, w, _, _ in extra:
        assert sum(x[0] == i and x[2] <= s and x[3] == w for x in tokens) == 1
    overlap = any(
        a[3] != b[3] and a[1] < b[2] and b[1] < a[2] and a[1] < a[2] and b[1] < b[2]
        for a in scans
        for b in tokens + extra
    )
    signature = len(tokens), len(extra), len(replay), sum(t[-1] for t in tokens + extra)
    if file == "heldout-docs":
        assert signature == (17, 3, 14, 1)
    if file == "binary":
        assert signature == (19, 0, 19, 0)
    summary[(file, threads, overlap, *signature)] += 1

print("file threads overlap tokens extensions replays errors calls")
for key, n in sorted(summary.items()):
    print(*key, n)
print(
    "overlap", sum(n for k, n in summary.items() if k[2]), "of", sum(summary.values())
)
