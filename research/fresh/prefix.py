"""Check bytes already delivered to the stream sink on a memory error."""

from collections import Counter
import hashlib
from itertools import zip_longest
import json
import os
from pathlib import Path
import random
import resource
import subprocess as sp
import sys

path = Path("research/fresh/data/prefix.jsonl")


def order():
    """Focus on both limits where failed writes had a nonzero length."""
    arms = ["base", "hint", "share"]
    for mode in ["stream", "fresh"]:
        for workers, mib in [(4, 10), (20, 20)]:
            for i in range(12):
                for arm in arms if i % 2 == 0 else arms[::-1]:
                    yield mode, workers, mib, i, arm


def run():
    """Use the original linked pressure drivers on the valid 12,590,001-byte input."""
    lab = Path(os.environ["LAB"])
    raw = (lab / "own.raw").read_bytes()
    assert len(raw) == 12590001
    with path.open("x") as out:
        for key in order():
            mode, n, mib, i, arm = key

            def limit(mib=mib):
                resource.setrlimit(resource.RLIMIT_AS, (mib << 20,) * 2)
                resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

            r = sp.run(
                [lab / (arm + "-pressure"), lab / "own.gz", str(n), mode],
                capture_output=True,
                preexec_fn=limit,
                timeout=60,
            )
            size = len(r.stdout)
            assert r.stdout == raw[:size]
            if r.returncode == 0:
                assert size == len(raw)
            elif mode == "fresh":
                assert size == 0
            print(
                json.dumps(
                    [
                        key,
                        r.returncode,
                        size,
                        hashlib.sha256(r.stdout).hexdigest(),
                        r.stderr.decode(errors="replace")[:512],
                    ]
                ),
                file=out,
                flush=True,
            )


def score():
    """Keep all failures, including startup aborts. Count correct prefixes by length."""
    rng = random.Random(731)
    parts = [rng.randbytes(1500) for _ in range(7)]
    reference = b"".join(parts[i % 7] + rng.randbytes(500) for i in range(6295)) + b"!"
    digests = {}
    counts = Counter()
    for key, row in zip_longest(order(), map(json.loads, path.read_text().splitlines())):
        k, status, size, sha, error = row
        assert k == list(key)
        mode, n, mib, i, arm = key
        assert 0 <= size <= len(reference)
        if size not in digests:
            digests[size] = hashlib.sha256(reference[:size]).hexdigest()
        assert digests[size] == sha
        if status == 0:
            assert size == len(reference)
        elif mode == "fresh":
            assert size == 0
        counts[mode, n, mib, arm, status, size] += 1
    print("mode workers limit_MiB arm exit prefix_bytes count")
    for k, v in sorted(counts.items()):
        print(*k, v)


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run()
    else:
        score()
