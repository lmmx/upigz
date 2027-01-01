"""Offline integrity and schedule audit. Requires commit 36319fb for physical model inputs."""

import gzip
import hashlib
import itertools
import json
import random
import re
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
    regenerate("guards", "guards.md")
    for tag, checks, samples in [
        ("history", 56, 1792),
        ("cause", 32, 768),
        ("split", 24, 384),
    ]:
        rows = list(map(json.loads, (data / (tag + ".jsonl")).read_text().splitlines()))
        assert len(rows) == checks + samples and sum(r[1] == -1 for r in rows) == checks
        for cell, i, label, fields in rows[:checks]:
            assert i == -1 and fields[1] == CORPORA[cell[0]]["decoded_sha256"]
            if tag == "history":
                identity = (label, cell[-1], "cli" if cell[2] == "cli" else "history")
            elif tag == "cause":
                identity = ("hint", cell[-1], cell[2])
                assert programs[identity] == fields[0]
            else:
                identity = ("hint" if label == "hint" else "base", cell[-1], "split")
            assert programs.setdefault(identity, fields[0]) == fields[0]
        regenerate(tag, tag + ".txt", "score")
        print(tag, checks, "full checks", samples, "timed samples")
    print(len(programs), "stable binary identities across seven screens")
    subprocess.run([sys.executable, root / "images.py", "recheck"], check=True)
    regenerate("transfer", "transfer.txt")
    regenerate("boundaries", "boundaries.txt")
    regenerate("flow", "flow.txt", "score")
    regenerate("depend", "depend.txt")
    print("flow traces, time and byte partitions and live slot counts verified")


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
        ("required", "required.txt"),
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
    print("traces, memory, sensitivity and kernel screens reproduced")


def resources(folder):
    """Validate a complete standalone ownership and startup pressure screen."""
    for arm in ("base", "hint", "share"):
        assert (folder / (arm + "-own.txt")).read_bytes() == (data / "base-own.txt").read_bytes()
    assert (data / "base-own.txt").read_text().endswith("passed 80 fresh and 80 stream\n")
    pressure = list(map(json.loads, (folder / "pressure.jsonl").read_text().splitlines()))
    limits = (10, 20, 32, 44, 51, 78, 100, 160, 300, 700, 900, 1500, 3000)
    arms = ("base", "hint", "share")
    expected = [
        [m, t, limit, i, a]
        for m, t, limit, i in itertools.product(("fresh", "stream"), (4, 20), limits, range(3))
        for a in (arms if i % 2 == 0 else arms[::-1])
    ]
    assert len(pressure) == 468 and [r[:5] for r in pressure] == expected
    for r in pressure:
        assert r[6] == {"oom": 2, "exact": 0, "abort": -6}[r[5]]
        if r[5] == "exact":
            assert r[7] == 12590001
        else:
            assert 0 <= r[7] <= 12590001
    assert all(r[7] == 0 for r in pressure if r[0] == "fresh" and r[5] != "exact")
    print(folder, "pressure outcomes", sorted(Counter((r[4], r[5]) for r in pressure).items()))
    hints = (folder / "hints.txt").read_text().splitlines()[1:]
    assert len(hints) == 72
    for row in hints:
        arm, t, hint, bound, status, rss, faults, reason = row.split()
        if int(hint) == 14687153:
            assert status == "0" and reason == "exact"
        else:
            assert status == "3" and reason == "invalid_gzip_data:_ISIZE_mismatch"


def retained():
    """Check the sequences of simultaneously live outputs."""
    held = iter((data / "live.txt").read_text().splitlines())
    for arm, layout in itertools.product(["base", "hint", "share"], "DJ"):
        assert next(held) == f"{arm} {layout}"
        for j, expected in enumerate([1, 2, 3, 4, 1, 0, 1, 0]):
            label, n, rss, thp, high = next(held).split()
            assert label == ("held" if j < 4 else "freed") and int(n) == expected
            assert int(rss) > 0 and int(high) > 0
            assert (int(thp) == 0) == (arm == "base" or j == 7)
    assert next(held, None) is None


def growth(folder):
    """Check the original and reproduced allocator failures separately."""
    resize = list(map(json.loads, (folder / "resize.jsonl").read_text().splitlines()))
    assert len(resize) == 18 and len({tuple(r[:4]) for r in resize}) == 18
    for name, mode, limited, arm, before, after, trace in resize:
        n = CORPORA[name]["decoded_bytes"]
        assert int(before[1]) == n + (65536 if mode == "concat" else 0)
        assert int(before[2]) == (n + 323) * (2 if mode == "concat" else 1)
        if limited:
            assert not trace and mode == "grow"
            assert (after[0] == "refused") == (arm != "base")
        else:
            assert "mremap(" in trace[-1]
            assert ("EFAULT" in trace[-1]) == (arm != "base")
        if mode == "grow":
            assert int(after[1]) == n
            assert int(after[2]) == (int(before[2]) if after[0] == "refused" else n + 65536)
    assert (folder / "spill.txt").read_bytes() == (data / "spill.txt").read_bytes()
    print(folder, "18 resize trials checked")


def spill(folder):
    """Check the 840 MiB result separately from variable adjacent limits."""
    regenerate(
        "spill", str(folder.relative_to(data) / "spill.txt"), "score", folder / "spill.jsonl"
    )
    rows = list(map(json.loads, (folder / "spill.jsonl").read_text().splitlines()))
    assert len(rows) == 198
    for (name, layout, mode, mib, i, arm), result, code, size, err, trace, sha in rows:
        assert result in ("exact", "oom")
        if mib == 840:
            failure = mode != "single" and arm != "base"
            assert failure == (result == "oom")
            if i == 0:
                assert any("mremap(" in line and "EFAULT" in line for line in trace) == failure
                assert any("mmap(" in line and "ENOMEM" in line for line in trace) == failure
    print(folder, "198 constrained decodes checked")
    return rows


def suites():
    """Check both sets of recorded test summaries and the restored build."""
    passed = re.compile(
        r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; (\d+) filtered out;",
        re.MULTILINE,
    )

    def count_tests(log):
        assert len(passed.findall(log)) == log.count("test result:")
        return [(int(n), int(skipped)) for n, skipped in passed.findall(log)]

    baseline = [(28, 0), (0, 0), (7, 0), (22, 0), (2, 0)]
    for folder in (data, data / "recheck"):
        log = (folder / "tests.txt").read_text()
        assert count_tests(log) == 2 * baseline + [(31, 0), *baseline[1:], (1, 21)]
        assert "UPIGZ_CASES=3000 UPIGZ_SEED=401" in log
        assert "985 valid, 1962 refused" in log
        assert log.count("cargo clippy") == 3
        assert "cargo +1.80.0 check --locked --all-targets" in log
        assert (folder / "extra.txt").read_bytes() == (data / "extra.txt").read_bytes()
    assert count_tests((data / "recheck/restored.txt").read_text()) == baseline
    print("both test summaries, legacy harness, storage witnesses and restored tests verified")


def manifest():
    """Account for every archived evidence file exactly once."""
    expected = (root / "SHA256SUMS").read_text().splitlines()
    actual = [
        hashlib.sha256(file.read_bytes()).hexdigest() + "  " + str(file.relative_to(root))
        for file in sorted(data.rglob("*"))
        if file.is_file()
    ]
    assert expected == actual
    print(len(actual), "evidence files match the SHA-256 manifest")


if __name__ == "__main__":
    manifest()
    verify_sources()
    suites()
    retained()
    for folder in (data, data / "recheck"):
        resources(folder)
        growth(folder)
    first, second, third = [spill(f) for f in (data, data / "recheck", data / "replay")]
    changes = []
    for a, b, c in zip(first, second, third, strict=True):
        assert a[:5] == b[:5] and b[-1] == c[-1]
        if b[:5] != c[:5]:
            assert c[1] == "oom" and b[1] == "exact"
            assert c[0][:4] == ["silesia", "D", "concat", 920]
            changes.append(tuple(c[0][4:]))
    assert changes == [(1, "share"), (1, "hint"), (2, "share")]
    print("three additional 920 MiB Silesia OOMs in standalone replay verified")
    regenerate("prefix", "prefix.txt", "score")
    mechanisms()
    schedules()
