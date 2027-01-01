"""Compare attainable savings to the measured C8 work, without refitting or extrapolating rates."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
from statistics import median

from i9_prices import PRICES, BASE, show
from screen import CORPORA, need

DATA = Path(__file__).parent / "data"


def packed(limit=12):
    """Price narrower literal fields with free removal of width, mask and spill instructions."""
    rows = (DATA / "c12-paths.txt").read_text().splitlines()
    print("C12 repricing on covered routes only. No allowance for costs of new fields")
    print(
        f"file turns added/turn extra_stack/turn after_all_extra_stack after_six_more fraction_stack_needed_for_{limit}"
    )
    for f in CORPORA:
        before, after = [
            [int(x) for x in row.split("] ")[1].split()] for row in rows if row.startswith(f + " ")
        ]
        need(before[:2] == after[:2], "covered turns")
        n = before[0]
        added = (after[2] - before[2]) / n
        stack = (after[4] - before[4]) / n
        print(
            f,
            n,
            *[
                round(x, 3)
                for x in (
                    added,
                    stack,
                    added - stack,
                    added - stack - 6,
                    (added - 6 - limit) / stack,
                )
            ],
        )
    need(
        show("90a6b95", "src/decode/tokens.rs") == show("8e0b991", "src/decode/tokens.rs"),
        "different literal test source",
    )
    # The original sensitivity of 12 comes from a08b515. The reviewed value is 8 at 6815a8e.


def price():
    """Use separate and explicitly optimistic cases, never add their effects."""
    packed()
    physical = json.loads((DATA / "i9-prices.json").read_text())
    filename = "account-0.1.6-i9.json"
    account = show(PRICES, BASE + filename)
    need(sha256(account).hexdigest() == physical["exports"][filename], "account digest")
    print("i9 #100 half-stage sensitivity in percent, from", PRICES)
    print("file contract workers handover huffman replay placement")
    for cell in json.loads(account)["cells"]:
        f, c, n = cell["file"], cell["contract"], cell["workers"]
        if f in CORPORA and n in (4, 10, 20) and c in ("stream", "fresh", "cli"):
            print(
                f,
                c,
                n,
                *[
                    round(100 * cell["halved"][k], 2)
                    for k in ("handover", "huffman", "replay", "placement")
                ],
            )
    data = json.loads((DATA / "c13-cost.json").read_text())
    freq = json.loads((DATA / "c13-joint-check.json").read_text())
    resources = (DATA / "c13-c8-resources.txt").read_text().splitlines()
    need(data["ids"]["c8"] == resources[0].split() and data["ids"]["c13"] == freq["ids"], "pins")
    stages = json.loads((DATA / "c13-service.json").read_text())
    for f in CORPORA:
        calls = {
            (int(t), c): float(cpu)
            for name, t, c, wall, cpu, rss, faults in (line.split() for line in resources[2:])
            if name == f
        }
        service = [r for name, _, a, r in stages["data"] if a == "c8" and name == f]
        first, worker, striped = [
            median(row[stages["cols"].index(k)] for row in service) * 1e-6
            for k in ("first", "worker", "striped")
        ]
        print(
            f,
            "guest C8 first worker striped ms",
            round(first, 3),
            round(worker, 3),
            round(striped, 3),
        )
        print("T call CPU ms 5% ms equivalent pct first or pct replay")
        for key in [(4, "stream"), (4, "fresh"), (4, "cli"), (16, "stream"), (20, "fresh")]:
            cost = calls[key]
            print(
                *key,
                cost,
                round(0.05 * cost, 3),
                round(5 * cost / first, 2),
                round(5 * cost / max(worker, striped), 2),
            )
        observations = {a: [v for _, arm, v in data[f]["samples"] if arm == a] for a in data["ids"]}
        print(
            "C13 dense blocks", data[f]["selected"], "of", data[f]["blocks"], "C8 matched by offset"
        )
        need(
            data["cols"] == ["headers", "skipped", "selected", "build", "selected_net", "total"],
            "cost columns",
        )
        savings = [
            [x - y for x, y in zip(ref, v, strict=True)]
            for ref, v in zip(observations["c8"], observations["c13"], strict=True)
        ]
        ideal = median(row[4] for row in savings) * 1e-6
        print(
            "net dense body credit ms, all screening, building and skipped overhead free",
            round(ideal, 3),
        )
        for j in (1, 2, 4, 5):
            signed = [row[j] * 1e-6 for row in savings]
            print(
                data["cols"][j],
                "lower in",
                sum(x > 0 for x in signed),
                "of",
                len(signed),
                "range",
                round(min(signed), 3),
                round(max(signed), 3),
            )
        copies = 2 * 2342 * 4 * data[f]["selected"]
        print(
            "two copies, logical MB one way and cost ms at 25, 50 and 100 GB/s",
            round(copies / 1e6, 3),
            *[round(copies / 1e6 / rate, 3) for rate in (25, 50, 100)],
        )
        print(
            "needed ns per selected hit for 5% of 4T stream CPU, even if preparation is free",
            round(calls[(4, "stream")] * 50_000 / freq[f]["hits"][1], 3),
        )
        for kib in (1024, 256):
            sub = physical["files"][f + "/" + str(kib)]
            cmds = sub["counts"]["cmds"]
            print(
                "5% CPU in ns per command at",
                kib,
                "KiB",
                *[
                    round(calls[key] * 50_000 / cmds, 3)
                    for key in (
                        [(4, "stream"), (4, "fresh")]
                        if kib == 1024
                        else [(16, "stream"), (20, "fresh")]
                    )
                ],
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--review", action="store_true", help="show the corrected budget separately")
    if p.parse_args().review:
        packed(8)
    else:
        price()
