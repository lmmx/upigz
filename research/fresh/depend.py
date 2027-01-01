"""Recover observable dependency overlap in the archived single-member traces."""

from collections import defaultdict
from itertools import accumulate
import gzip
import json
from pathlib import Path
from statistics import median

raw = Path(__file__).parent / "data/flow.jsonl.gz"


def summarize(events, stream, workers):
    """Measure unfinished predecessors and wait overlap without a scheduling counterfactual."""
    groups = defaultdict(list)
    for k, *event in events:
        groups[k].append(event)
    (pool,) = groups["pool"]
    begin, end = pool[:2]
    span = end - begin
    starts = sorted(groups["first"], key=lambda e: e[2])
    replays = sorted(groups["replay"] + groups["head"], key=lambda e: e[2])
    commits = groups["commit"]
    n = len(starts)
    assert len({e[2] for e in starts}) == n == len(commits) == len(replays)
    # 'first' ids are bit positions. The ordinary no-recovery trace has one
    # first pass per committed job, so their sorted positions give sequence.
    first_done = [e[1] for e in starts]
    final_first = list(accumulate(first_done, max))
    reply_done = [e[1] for e in replays]
    final_reply = list(accumulate(reply_done, max))
    for i, (commit, replay) in enumerate(zip(commits, replays)):
        assert i == commit[2] == replay[2]
        assert final_first[i] <= commit[0] <= commit[1] <= replay[0] <= replay[1] <= end
        if i:
            assert commits[i - 1][1] <= commit[0]
    hashes = groups["combine"]
    assert len(hashes) == n
    if stream:
        assert [e[2] for e in hashes] == list(range(n))
        assert all(h[0] >= r for h, r in zip(hashes, final_reply))
    else:
        assert hashes[-1][2] == n
        last = 0
        for h in hashes:
            assert h[2] >= last
            if h[2] > 0:
                assert final_reply[h[2] - 1] <= h[0]
            last = h[2]

    # Integrate worker-wait time with the live cap and ordering state.
    # All counters refer to actions already logged at that timestamp.
    changes = defaultdict(lambda: [0, 0, 0])
    bound = workers + (min(4, max(1, 2 * workers // 5)) if stream else 2)
    for a, b, *_ in groups["wait"]:
        changes[a][0] += 1
        changes[b][0] -= 1
    for a, b in zip(first_done, final_first):
        changes[a][1] += 1
        changes[b][1] -= 1
    prev = 0
    for _, b, _, num, _ in groups["tokens"]:
        changes[b][2] += num - prev
        prev = num
    assert prev == 0
    at = begin
    wait = blocked = live = 0
    time = joint = full = overlap = 0
    for ts, (w, p, l) in sorted(changes.items()):
        assert begin <= ts <= end
        delta = ts - at
        time += wait * delta
        if live == bound:
            full += wait * delta
        if blocked:
            overlap += wait * delta
            if live == bound:
                joint += wait * delta
        wait += w
        blocked += p
        live += l
        assert 0 <= wait <= workers and 0 <= blocked <= live <= bound
        at = ts
    assert live == blocked == wait == 0
    assert time == sum(b - a for a, b, *_ in groups["wait"])
    assert 0 <= joint <= min(full, overlap) <= max(full, overlap) <= time
    suffix = [final_first[-1], commits[-1][1], final_reply[-1], hashes[-1][1], end]
    assert suffix == sorted(suffix)
    return [
        sum(a < b for a, b in zip(first_done, final_first)) / n,
        sum(b - a for a, b in zip(first_done, final_first)) / span,
        sum(a < b for a, b in zip(reply_done, final_reply)) / n,
        full / max(1, time),
        overlap / max(1, time),
        joint / max(1, time),
        (end - final_first[-1]) / 1e6,
        *[(b - a) / 1e6 for a, b in zip(suffix, suffix[1:])],
        int(reply_done[-1] != max(reply_done)),
    ]


values = defaultdict(list)
for (name, workers), i, mode, record, events in map(json.loads, gzip.open(raw)):
    v = summarize(events, mode == "stream", workers)
    if i >= 0:
        values[name, workers, mode].append(v)
print(
    "corpus n mode p1_overtake blocked_slots replay_overtake wait_at_cap wait_with_gap wait_both suffix_ms commit_ms replay_ms retire_ms join_ms earlier_last_of_4"
)
for k, rows in sorted(values.items()):
    assert len(rows) == 4
    *cells, earlier = zip(*rows)
    print(*k, *(f"{median(v):.4f}" for v in cells), sum(earlier))
