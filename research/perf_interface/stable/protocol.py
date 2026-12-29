"""Offline schedule, receipt validator and service contrasts. No physical launcher."""

import hashlib
import json
import re
import sys
from collections import Counter, defaultdict
from dataclasses import replace
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from interface import CLOCKS, SOURCES, assess, canon, old, order, proposal, require
from panel import inputs


def digest():
    files = inputs()
    for name in ("protocol.py", "CALIBRATION.md", "test_protocol.py"):
        files[name] = old.sha(HERE / name)
    return hashlib.sha256(canon(files).encode()).hexdigest()


def plan():
    cases = list(proposal())
    rows = [[b, c.key(), a] for b in range(24) for c, a in order(b, True)]
    return dict(
        status="HOLD",
        machinery=digest(),
        cases=len(cases),
        children=len(rows),
        by_family=Counter(row[1].split("/")[0] for row in rows),
        order_sha256=hashlib.sha256(canon(rows).encode()).hexdigest(),
    )


def comparisons(c):
    """Pairs have matching work. Preserve ordered sign and phase identity."""
    if c.family == "queue" and c.mode == "broadcast":
        yield replace(c, mode="signal"), "run", "run", c.count
    if c.family == "mix" and c.mode in ("inside", "allocate"):
        yield (
            replace(c, mode="inside" if c.mode == "allocate" else "outside"),
            "run",
            "run",
            c.count,
        )
    if c.layout == "packed":
        yield replace(c, layout="spread"), "run", "run", c.count
    if c.family == "pages":
        yield c, "first", "rewrite", 80 << 20
        if c.k:
            yield replace(c, k=0), "first", "first", 80 << 20


def summarize(data):
    """Return whole-phase medians and block-paired deltas only after full quality."""
    result = assess(data, True)
    result.update(calibration={}, paired={}, status="HOLD", release=False)
    if not result["quality_pass"]:
        return result
    for c in proposal():
        if c.family == "cpu":
            continue
        rows = data[c, "A"]
        for phase in rows[0]:
            result["calibration"][c.key() + "/" + phase] = {
                m: median(row[phase][m] for row in rows) for m in CLOCKS
            }
        for other, phase, baseline, units in comparisons(c):
            for metric in CLOCKS:
                delta = [
                    (r[phase][metric] - s[baseline][metric]) / units
                    for r, s in zip(rows, data[other, "A"], strict=True)
                ]
                mirrored = sorted((x + y) / 2 for x, y in zip(delta[::2], delta[1::2], strict=True))
                key = f"{c.key()}/{phase} - {other.key()}/{baseline}/{metric}"
                result["paired"][key] = [mirrored[2], median(mirrored), mirrored[9]]
    return result


def validate(meta, lines, revision, machinery):
    """Review parsed canonical records, with external pins supplied by the caller."""
    require(re.fullmatch("[0-9a-f]{40}", revision) and machinery == digest(), "external pins")
    require(
        set(meta) == {"revision", "machinery", "machine", "throttle", "compiler", "bins", "flags"}
        and meta["revision"] == revision
        and meta["machinery"] == machinery
        and meta["flags"] == old.FLAGS
        and meta["compiler"].startswith("gcc ")
        and set(meta["bins"]) == set(SOURCES)
        and all(re.fullmatch("[0-9a-f]{64}", v) for v in meta["bins"].values()),
        "build",
    )
    machine = meta["machine"]
    old.validate_host(machine)
    require(
        set(machine)
        == {
            "host",
            "model",
            "kernel",
            "pairs",
            "policy",
            "page",
            "thp",
            "turbo",
            "affinity",
            "quota",
            "online",
        }
        and canon(machine["affinity"]) == canon(machine["online"]) == canon(list(range(20)))
        and machine["quota"] == "unlimited"
        and all(type(v) is int for pair in machine["pairs"] for v in pair)
        and machine["pairs"] == sorted(map(sorted, machine["pairs"])),
        "topology or quota",
    )
    require(
        type(machine["page"]) is int
        and all(type(machine[k]) is str and machine[k] for k in ("model", "kernel", "host")),
        "host identity",
    )
    data, hot, high = defaultdict(list), [], 0
    count = meta["throttle"]
    it = iter(lines)

    def take():
        item = next(it, None)
        require(type(item) is list, "missing record")
        return item

    last = None
    for b in range(24):
        block, host, idle, tries, start = take()
        require(canon([block, host]) == canon([b, machine]), "block or host drift")
        old.quality(idle, tries)
        require(
            last is None or all(a >= z for a, z in zip(start, last, strict=True)), "time reversal"
        )
        require(last is None or start[0] - last[0] >= tries * 2_000_000_000, "quiet duration")
        before, mhz, total = count, [], 0
        for c, a in order(b, True):
            index, key, arm, argv, heat, freq, raw, child_ns = take()
            require(
                canon([index, key, arm, argv])
                == canon([b, c.key(), a, c.args(a, machine["pairs"])]),
                "order, placement or arguments",
            )
            count = old.check_heat(heat, count)
            high = max(high, heat[0])
            mhz.append(freq)
            parsed = c.parse(a, machine["pairs"], raw)
            require(
                type(child_ns) is int
                and 0 < child_ns <= 20_000_000_000
                and sum(r["mono"] for r in parsed.values()) <= child_ns,
                "enclosing duration",
            )
            require(
                all(r["mono"] > 0 and r["usage"] % 1000 == 0 for r in parsed.values()),
                "monotonic or usage encoding",
            )
            if c.family == "cpu":
                require(parsed["run"]["issuer"] <= parsed["run"]["cpu"], "issuer accounting")
            if c.family == "cpu" and not c.n and a in ("E", "X"):
                r = parsed["run"]
                require(
                    all(x < y for x, y in zip(r["leave"], r["leave"][1:]))
                    and r["leave"][-1] - r["leave"][0] <= r["issuer"],
                    "caller exit ordering",
                )
                if a == "X":
                    require(
                        all(x <= y for x, y in zip(r["leave"], r["entry"][1:])),
                        "overlapping caller intervals",
                    )
            total += child_ns + 100_000_000
            data[c, a].append(parsed)
        index, heat, end = take()
        require(type(index) is int and index == b, "trailer")
        count = old.check_heat(heat, count)
        high = max(high, heat[0])
        old.check_clock(mhz)
        old.check_effort(start, end)
        require(end[0] - start[0] >= total, "missing spin or child")
        if count > before:
            hot.append(b)
        last = end
    require(list(it) == [] and len(hot) <= old.HOT, "extra records or throttle")
    return dict(summarize(data), throttled_blocks=hot, hottest=high)


def readback(path, revision, machinery, completion_digest):
    """Check a candidate bundle with externally pinned completion, never executing binaries."""

    def read(name):
        payload = (path / name).read_bytes()
        value = json.loads(payload)
        require(payload == (canon(value) + "\n").encode(), "noncanonical " + name)
        return value

    require(old.sha(path / "complete.json") == completion_digest, "external completion pin")
    require(
        read("complete.json") == {k: old.sha(path / k) for k in ("manifest.json", "raw.jsonl")},
        "completion hash",
    )
    meta = read("manifest.json")
    require(meta["bins"] == {k: old.sha(path / k) for k in SOURCES}, "binary hashes")

    def records():
        with (path / "raw.jsonl").open("rb") as stream:
            for line in stream:
                value = json.loads(line)
                require(line == (canon(value) + "\n").encode(), "noncanonical raw")
                yield value

    result = validate(meta, records(), revision, machinery)
    require(canon(read("review.json")) == canon(result), "review mismatch")
    return result


def offline():
    """Print counts and design identity. Never run a measurement."""
    print(json.dumps(plan(), indent=2, sort_keys=True))


if __name__ == "__main__":
    require(len(sys.argv) == 1, "no collection action")
    offline()
