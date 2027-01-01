"""Tie cold capacity witnesses, slide transcripts and direct listings to the measured binaries."""

from collections import Counter
from contextlib import redirect_stdout
import io

import consumer_direct
import replay_builds
from joint_routes import price
import gzip
import hashlib
import json
from pathlib import Path
import re
import subprocess

from screen import ROOT, need
from stripe_api import fixture
from resume import verify

DATA = Path(__file__).resolve().parent / "data"


def archive():
    """Get identities only from completed grids."""
    ids = {}
    binaries = {}
    for path in sorted([*DATA.glob("*-grid.jsonl.gz"), *DATA.glob("*-ordinary.jsonl.gz")]):
        with gzip.open(path, "rt") as f:
            h = json.loads(next(f))
        for source, table in [(h["ids"], ids), (h["hashes"], binaries)]:
            for k, v in source.items():
                need(table.setdefault(k, v) == v, (path, k))
    return ids, binaries


def direct(ids, binaries, name):
    """Require the same direct code listings in all four measured v3 binaries."""
    rows = (DATA / (name + "-direct.txt")).read_text().splitlines()
    for arm, row in zip(("base", name), rows[:2], strict=True):
        src = subprocess.check_output(
            ["git", "show", ids[arm][0] + ":src/decode/direct.rs"], cwd=ROOT
        )
        need(
            row.split() == [arm, *ids[arm], hashlib.sha256(src).hexdigest()], "direct source " + arm
        )
    sections = {}
    for row in rows[2:]:
        a = row.split()
        if a[0] in ("d", "j"):
            layout, which, *hashes = a
            prefix = {"api-": "api-", "cli": ""}[which]
            need(
                hashes == [binaries[prefix + k + "-" + layout] for k in ("base", name)],
                "direct binaries " + name,
            )
            section = layout, which
            need(section not in sections, "repeated layout")
            sections[section] = {}
        else:
            sym, status, size, insns, digest = a
            need(
                status == "same"
                and int(size) > 0
                and int(insns) > 0
                and len(bytes.fromhex(digest)) == 32,
                row,
            )
            need(sym not in sections[section], "repeated symbol")
            sections[section][sym] = a[2:]
    need(len(sections) == 4 and sum(map(len, sections.values())) == 38, "symbol count")
    return sections


def compare_fixture(ids, tag, arms, mixed=True):
    """Verify the full success and refusal matrix, including its negative control."""
    raw = fixture(mixed)
    info = f"input {len(raw)} {hashlib.sha256(raw).hexdigest()}"
    expected = []
    for a in arms:
        fail = mixed and a in ("c1", "c2", "c3", "c4", "c5", "c6", "c6r", "c7")
        req = "10 ['reserve 65214 66050 0 22528']" if fail else "0 []"
        expected.append(" ".join([a, *ids[a], info]))
        for decline in (False, True):
            expected.extend([f"inject_refusal {decline} requests {req}", "T stream fresh"])
            result = "oom" if decline and fail else "ok(326062)"
            expected.extend(f"{t} {result} {result}" for t in (1, 4, 10, 16, 20))
    name = tag + ("-inject-mixed.txt" if mixed else "-inject.txt")
    need((DATA / name).read_text().splitlines() == expected, name)


def cold(ids, arm, tag, total):
    """Reconcile every positive or negative change in retained capacity with the ledger."""
    rows = (DATA / (arm + "-" + tag + ".txt")).read_text().splitlines()
    need(rows[0].split() == [arm, *ids[arm]], "stripe identity")
    diff = Counter()
    for x in rows[1:-1]:
        match = re.fullmatch(
            r"different pre=(\d+) length=(\d+) good=(true|false) base=(\d+) variant=(\d+)", x
        )
        need(match, x)
        _, _, ok, src, dst = match.groups()
        need(int(src) != int(dst), x)
        diff["large" if int(dst) > int(src) else "small"] += 1
        diff["error"] += ok == "false"
    stats = [total, 0, diff["small"], diff["large"], diff["error"]]
    need(rows[-1].endswith(str(stats)), (arm, tag, stats))
    if arm == "c3":
        need(
            stats[2:] == ([114, 5, 67] if tag == "stripes" else [201, 201, 201]),
            "lost negative control",
        )
    else:
        need(not diff, arm + " reservation change")


def transcripts(ids):
    """Compare pin, block, live tape and history event counts on every production-sized piece."""
    expected = {
        "wd-256": [153, 7632, 4034, 5, 22325282, 9672603],
        "silesia": [260, 3297, 3127, 6, 28075622, 17973706],
    }
    for tag, arms in [
        ("refills", ("c8", "c10", "c12", "c13")),
        ("turn-check", ("c8", "c10", "c12", "c13")),
        ("rewinds", ("s11", "c11")),
    ]:
        for a in arms:
            rows = (DATA / (a + "-" + tag + ".txt")).read_text().splitlines()
            need(
                all(rows[i].split() == [k, *ids[k]] for i, k in enumerate(["base", a])),
                "transcript source",
            )
            for line, (f, values) in zip(rows[3:], expected.items(), strict=True):
                want = values.copy()
                if tag == "refills":
                    want.append(int(f == "wd-256"))
                if tag == "turn-check":
                    want[2] = {"wd-256": 15255833, "silesia": 24024741}[f]
                need(line == f + " " + str(want), (a, tag, f))
    for a in ("c8", "c10", "s11", "c11", "c12", "c13"):
        pin, row = (DATA / (a + "-deep.txt")).read_text().splitlines()
        need(
            pin.split() == [a, *ids[a]]
            and row.endswith("[12375, 5157, 4842, 2376, 0, 6555, 18930]"),
            a + " deep",
        )
    for tag in ("turn-check", "refills"):
        rows = (DATA / ("c8-1024-" + tag + ".txt")).read_text().splitlines()
        need(
            [r.split() for r in rows[:2]] == [[k, *ids[k]] for k in ("base", "c8")],
            "1 MiB transcript pins",
        )
        for line, (f, n, chunks, slides, reserves, commands) in zip(
            rows[3:],
            [
                ("wd-256", 15255833, 39, 4097, 8, 9672603),
                ("silesia", 24024741, 65, 3214, 10, 17973709),
            ],
            strict=True,
        ):
            values = [
                chunks,
                expected[f][1],
                n if tag == "turn-check" else slides,
                reserves,
                expected[f][4],
                commands,
            ]
            if tag == "refills":
                values.append(int(f == "wd-256"))
            need(line == f + " " + str(values), (tag, f, "1 MiB transcript"))
    resume = json.loads((DATA / "c11-resume.json").read_text())
    need(resume["ids"] == ids["c11"], "carry pins")
    for f, totals in expected.items():
        d = resume[f]
        verify(f, d)
        need(
            d["fast_crosses"][1] + d["exact_history"][1] == totals[2] + (f == "wd-256"),
            f + " crossings",
        )


def frames(ids, binaries, layouts, arms, label=None):
    """Require complete unwind results for each expected binary and recompute frame subtotals."""
    packed = json.loads((DATA / ("frames-" + (label or layouts) + ".json")).read_text())
    need(set(packed) == set(arms.split()), "frame arm list")
    total = 0
    for arm, entries in packed.items():
        need(entries.pop("ids") == ids[arm], "frame identity")
        wanted = {
            prefix + arm + "-" + l
            for l in layouts
            for prefix in (["api-"] if l == "g" else ["", "api-"])
        }
        need(set(entries) == wanted, "frame scope")
        for binary, record in entries.items():
            need(binaries[binary] == record["sha256"], binary)
            data = record["offsets"]
            extra = set(data) - {"run", "body"}
            if arm in ("base", "r1"):
                need(not extra, binary)
            elif arm in ("s11", "c11", "s13", "c13"):
                need(extra == {"batch::<true>", "batch::<false>"}, binary)
            else:
                need(extra == {"batch"}, binary)
            need(all(type(n) == int and n > 0 for n in data.values()), "frame sizes")
            need(
                record["subtotal"]
                == data["run"] + data["body"] + max([0] + [data[k] for k in extra]),
                "frame sum",
            )
            total += 1
    print("Frame totals and binary IDs checked on", total, layouts, "binaries")


def prefixes(ids, binaries):
    """Keep the tail and prefix comparison tied to the same exact sources and paths."""
    for a in ("c8", "c12", "c13"):
        lines = (DATA / (a + "-pending.txt")).read_text().splitlines()
        need(
            [line.split() for line in lines[:-1]] == [[k, *ids[k]] for k in ("base", a)],
            "pending pins " + a,
        )
        need(
            lines[-1].endswith("[3872, 4612, 32, 976, 1920, 976] max_tags 513"), a + " continuation"
        )
    pin, row = (DATA / "c13-dense.txt").read_text().splitlines()
    need(
        pin.split() == ["c13", *ids["c13"]]
        and row.endswith("[12375, 5093, 4906, 2376, 0, 7161, 20616]"),
        "dense prefix cases",
    )
    path = DATA / "c13-routes.json"
    expected = json.loads((DATA / "c13-joint-check.json").read_text())
    observed = json.loads(path.read_text())
    need(expected["ids"] == ids["c13"] and observed["ids"] == ids["c8"], "prefix census identities")
    for f, selected, slots, hits in [
        ("wd-256", 51, 39797, 77467),
        ("silesia", 2253, 1501700, 12511274),
    ]:
        need(
            [expected[f][k][1] for k in ("selection", "lengths", "hits")]
            == [selected, slots, hits],
            "prefix prediction " + f,
        )
        need(observed[f]["all_hits"][1] == hits, "route count " + f)
    for line in (DATA / "c13-paths.txt").read_text().splitlines():
        if not line.startswith("lead"):
            *_, binary, digest = line.split()
            need(digest == binaries[binary], "path hash " + binary)
    sums = io.StringIO()
    with redirect_stdout(sums):
        price(path)
    need(sums.getvalue() == (DATA / "c13-routes.txt").read_text(), "weighted path changes")
    print("Verified pending cases, dense prefixes, hit census and weighted D paths")


def linked_code(binaries):
    """Tie raw bytes of the hot functions and CLI text sections to actual timed code."""
    rows = (DATA / "direct-offsets.txt").read_text().splitlines()
    need(rows[0] == "binary executable_sha256", "position header")
    need(rows[1] == "function virtual_address address_mod_64 bytes raw_sha256", "symbol header")
    data = {}
    for i in range(2, len(rows), 4):
        binary, digest = rows[i].split()
        need(binary not in data and binaries[binary] == digest, binary)
        section = {}
        for label, line in zip(
            (".text", "body_fast", "body_warm"), rows[i + 1 : i + 4], strict=True
        ):
            name, addr, low, size, code = line.split()
            need(
                name == label
                and int(addr, 16) % 64 == int(low)
                and int(size) > 0
                and len(bytes.fromhex(code)) == 32,
                binary,
            )
            section[name] = (int(addr, 16), int(size), code)
        start, size, _ = section[".text"]
        for name in ("body_fast", "body_warm"):
            address, length, _ = section[name]
            need(start <= address and address + length <= start + size, name)
        data[binary] = section
    need(len(data) == 37, "linked comparison coverage")
    for suffix in "dj":
        for a, b in [("c7", "c3"), ("f1", "base"), ("f2", "base"), ("r9", "r1"), ("c9", "c8")]:
            first, second = [a + "-" + suffix, b + "-" + suffix]
            need(
                binaries[first] != binaries[second]
                and data[first][".text"] == data[second][".text"],
                first,
            )
        for prefix in ("api-", ""):
            base = data[prefix + "base-" + suffix]["body_fast"]
            for a in ("r1", "s1", "c8", "c3", "c7"):
                name = prefix + a + "-" + suffix
                need(data[name]["body_fast"][1:] == base[1:], name)
    for k in ("api-{}-d", "{}-j"):
        for name in ("body_warm", "body_fast"):
            need(
                data[k.format("s1")][name][0] % 64 == data[k.format("c8")][name][0] % 64,
                "alignment",
            )
    fast = {a: data["api-" + a + "-g"]["body_fast"][1:] for a in ("base", "r1", "c8", "c3", "c7")}
    need(fast["base"] == fast["r1"] == fast["c8"] != fast["c3"] == fast["c7"], "G fast body")
    return data


def run():
    """Check stored evidence. Rebuild the actual probes separately when doing an independent review."""
    ids, binaries = archive()
    replay_builds.check(ids, binaries, DATA / "replay-builds.txt")
    frames(ids, binaries, "g", "base r1 c8 c3 c7")
    consumer_direct.compare(json.loads((DATA / "direct-g.json").read_text()), ids, binaries)
    print("Matched linked code records on", len(linked_code(binaries)), "executables")
    frames(ids, binaries, "dj", "base r1 s1 c8 c3 s10 c10 s11 c11")
    frames(ids, binaries, "dj", "s13 c13", "c13")
    prefixes(ids, binaries)
    listings = direct(ids, binaries, "c8")
    all_trials = sorted(set(ids) - {"base"})
    need(len(all_trials) == 23, "source count")
    for a in all_trials:
        need(direct(ids, binaries, a) == listings, "normalized functions " + a)
    for arm in ("c3", "c8", "c10", "c11", "c12", "c13"):
        for tag, n in [("stripes", 432), ("joined", 1296)]:
            cold(ids, arm, tag, n)
    compare_fixture(ids, "c8", ["base", "c3", "c8"], False)
    checked = set()
    for tag in ("c8", "c10", "c11", "c12", "c13"):
        tested = ["base", "c3", "c8"] + ([tag] if tag != "c8" else [])
        compare_fixture(ids, tag, tested)
        checked.update(tested)
    for tag, names in [
        ("early", "c1 c2 c4 c5 c6 c6r c7 f1"),
        ("later", "r1 s1 f2 r9 c9 s10 s11 s12 s13"),
    ]:
        compare_fixture(ids, tag, names.split())
        checked.update(names.split())
    need(checked == set(ids), "public refusal coverage")
    transcripts(ids)
    print(
        "Direct binary and source IDs checked on",
        len(all_trials),
        "variants, 38 normalized listings each",
    )
    print(
        "Verified 6 cold reserve matrices, 8 public witness recordings, 6 secondary-code summaries and 12 turn or slide transcripts"
    )
    print(
        "C3 failed both reserve matrices. C1 through C7, including C6R, failed the mixed public refusal test."
    )


if __name__ == "__main__":
    run()
