"""Offline integrity and schedule audit. Requires commit 36319fb for physical model inputs."""

import gzip
import itertools
import json
import random
import subprocess
import sys
from collections import Counter
from pathlib import Path

assert __debug__, "run Python without -O"
root = Path("research/fresh")
data = root / "data"
sys.path.insert(0, "bench/qual_0_1_5")
from protocol import CORPORA


def git(*args):
    """Run a read-only Git query."""
    return subprocess.check_output(["git", *args], text=True).strip()


def verify_sources():
    """Compare the timed and current source trees."""
    assert git("rev-parse", "v0.1.5^{commit}") == "82faf6d60cc887c1d3dec695ffca30dd523f5ca1"
    assert git("rev-parse", "v0.1.5:src") == "e41cd979e57fbaff517f6beaa05e81945743b290"
    assert git("rev-parse", "cfeb1d2:src") == "90636ba7ca14a49449a7679e369d014cc038ff03"
    assert git("rev-parse", "cfeb1d2") == "cfeb1d286f65064cd1cfacef8dd32eb6a17c3ff3"
    assert git("rev-parse", "31c2726") == "31c27262c2daf3418be45b71641b6883ff6e1ae8"
    assert git("rev-parse", "31c2726:src") == "5e85b259d59de2b6ac31418d5b2380c07b2a83bd"
    assert git("diff", "--name-only", "v0.1.5", "31c2726", "--", "src").splitlines() == [
        "src/decode/fresh.rs",
        "src/decode/mod.rs",
        "src/decode/pages.rs",
    ]
    assert not git(
        "diff",
        "cfeb1d2",
        "31c2726",
        "--",
        "Cargo.toml",
        "Cargo.lock",
        "src/decode/fresh.rs",
        "src/decode/mod.rs",
    )
    assert (
        git("show", "cfeb1d2:src/decode/pages.rs")
        == git("show", "31c2726:src/decode/pages.rs").split("#[cfg(all(test,")[0].strip()
    )
    assert not git("diff", "v0.1.5", "31c2726", "--", "bench", "tests")
    assert not git(
        "diff", "--name-only", "v0.1.5", "HEAD", "--", ".", ":(exclude)research/fresh/**"
    )
    assert not git("diff", "HEAD", "--", "src", "Cargo.lock", "Cargo.toml", "bench")
    print("source identities and published comparison boundaries verified")


def regenerate(script, expected, *args):
    """Require byte-identical analysis output."""
    result = subprocess.check_output([sys.executable, root / (script + ".py"), *args])
    assert result == (data / expected).read_bytes(), expected


def schedules():
    """Reconstruct the complete trial order and validate raw checks."""
    programs = {}
    for tag, seed, pairs, arms, files, workers, modes in [
        ("ablation", 904, 8, "base,hint,share", "wd-256", "4,10,16,20", "fresh"),
        ("confirm", 905, 16, "base,dup,hint", "wd-256", "16,20", "fresh"),
        ("disabled", 907, 8, "base,hint", "wd-256", "4,20", "fresh"),
        (
            "breadth",
            906,
            4,
            "base,hint",
            "wd-256,silesia",
            "1,2,4,6,8,10,12,16,20",
            "fresh,stream,cli",
        ),
    ]:
        path = data / (tag + ".jsonl")
        records = iter(map(json.loads, path.read_text().splitlines()))
        assert next(records)[2:] == [str(seed), str(pairs), arms, files, workers, modes, "DJ"]
        rng = random.Random(seed)
        cells = list(
            itertools.product(
                files.split(","), map(int, workers.split(",")), modes.split(","), "DJ"
            )
        )
        order = arms.split(",")
        checks = timings = 0
        for cell in cells:
            for arm in order:
                if arm == "dup":
                    continue
                key, i, label, (binary, digest) = next(records)
                assert (tuple(key), i, label) == (cell, "check", arm)
                identity = arm, cell[3], "cli" if cell[2] == "cli" else "api"
                assert (
                    len(bytes.fromhex(binary)) == 32
                    and programs.setdefault(identity, binary) == binary
                )
                assert digest == CORPORA[cell[0]]["decoded_sha256"]
                checks += 1
        for pair in range(pairs):
            rng.shuffle(cells)
            for cell in cells:
                rng.shuffle(order)
                for arm in order + order[::-1]:
                    key, i, label, v = next(records)
                    assert (tuple(key), i, label) == (cell, pair, arm)
                    assert len(v) == (8 if cell[2] == "cli" else 14)
                    assert 0 < v[0] <= v[2] <= v[6] and v[1] > 0 and v[3] > 0 and min(v) >= 0
                    timings += 1
        assert next(records, None) is None
        regenerate("score", tag + ".txt", path)
        print(tag, len(cells), "cells", checks, "full checks", timings, "timed samples")
    print(len(programs), "stable binary identities")
    regenerate("guards", "guards.md")


def mechanisms():
    """Validate the diagnostics independently of the timing schedules."""
    tr = list(map(json.loads, gzip.open(data / "base.jsonl.gz")))
    assert len(tr) == 80
    for name, n, touch, m, events in tr:
        counts = Counter(e[0] for e in events)
        assert counts["pool"] == counts["find"] == counts["alloc"] == counts["total"] == 1
        assert counts["commit"] == counts["first"] == counts["replay"] > 1
        assert counts["touch"] == touch * counts["replay"]
        assert sum(x[4] for x in events if x[0] == "replay") == CORPORA[name]["decoded_bytes"]
        assert sum(
            x[2] - x[1] for x in events if x[0] in ("wait", "first", "commit", "touch", "replay")
        ) <= n * sum(x[2] - x[1] for x in events if x[0] == "pool")
    regenerate("account", "base.txt", data / "base.jsonl.gz")
    for script, expected in [
        ("finish", "finish.txt"),
        ("find_score", "find.txt"),
        ("memory_score", "memory-summary.txt"),
        ("fold_score", "fold.txt"),
    ]:
        regenerate(script, expected)
    mapping = (data / "mapping.txt").read_text().splitlines()[1:]
    assert len(mapping) == 60
    for line in mapping:
        file, t, off, i, arm, size, cap, whole, rss, huge, hg, counter = line.split()
        assert int(size) == CORPORA[file]["decoded_bytes"] and int(cap) == int(size) + 323
        assert int(huge) == (int(whole) * 2048 if arm != "base" and not int(off) else 0)
    for arm in ("hint", "share"):
        assert (data / (arm + "-own.txt")).read_bytes() == (data / "base-own.txt").read_bytes()
    assert (data / "base-own.txt").read_text().endswith("passed 80 fresh and 80 stream\n")
    pressure = list(map(json.loads, (data / "pressure.jsonl").read_text().splitlines()))
    assert len(pressure) == 468
    assert all(r[7] == 0 for r in pressure if r[0] == "fresh" and r[5] != "exact")
    print("pressure outcomes", sorted(Counter((r[4], r[5]) for r in pressure).items()))
    hints = (data / "hints.txt").read_text().splitlines()[1:]
    assert len(hints) == 72
    for row in hints:
        arm, t, hint, bound, status, rss, faults, reason = row.split()
        if int(hint) == 14687153:
            assert status == "0" and reason == "exact"
        else:
            assert status == "3" and reason == "invalid_gzip_data:_ISIZE_mismatch"
    print("traces, memory, sensitivity and kernel screens reproduced")


if __name__ == "__main__":
    verify_sources()
    mechanisms()
    schedules()
