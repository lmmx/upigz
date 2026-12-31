#!/usr/bin/env python3
"""Write the competitive benchmark's page sections from its raw receipts.

    python3 docs/scripts/competition.py [--evidence-ref origin/evidence]

Reads the receipts that bench/compete/receipts.json lists, oldest first, and the research VM's committed
rows. Writes, as static HTML that needs no script:

- docs/generated/competition-scaling.md: the place of compete.js's scaling chart, and what run it shows;
- docs/generated/competition-i9.md: the newest i9 receipt's summary matrix, ranked bars and full table;
- docs/generated/competition-earlier.md: the same for each older receipt, folded (empty when there is none);
- docs/generated/competition-vm.md: the VM's;
- docs/site/assets/competition.json: the newest i9 receipt's figures, for compete.js's controls and curves.

Nothing is typed in. Each i9 bundle must have its registered digest, and its report must be what
bench/compete/measure.py computes from its raw rows. One receipt is one run: figures from two are
never put in the same matrix or panel.
"""

import argparse
import functools
import hashlib
import html
import io
import json
import re
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bench/compete"))
import contracts  # noqa: E402
import measure  # noqa: E402
from contracts import CONTRACTS, FILES, PINS, aa_holds, need  # noqa: E402

# The same few quantiles serve every interval, and each is a slow bisection.
contracts.t_quantile = functools.cache(contracts.t_quantile)

REPO = "https://github.com/lmmx/upigz"
DATA = ROOT / "docs/site/assets/competition.json"
GENERATED = ROOT / "docs/generated"
RECEIPTS = ROOT / "bench/compete/receipts.json"
VM = ROOT / "docs/journal/2026-12-30-compete-0.1.0/vm"

CONTRACT = {
    "cli": "CLI end-to-end",
    "fresh": "Fresh whole output",
    "stream": "Bounded streaming",
}
# The matrix's columns, and the bars a reader without scripts gets. compete.js offers every measured count.
SUMMARY = (1, 4, 10, 20)
CORPUS = {"wd-256": "Wikidata 268 MB", "wd-race": "Wikidata 1.34 GB", "silesia": "Silesia 212 MB"}
# (contracts.py's names, as a reader knows them; the ones not here are already so)
NAME = {
    "isa-l": "ISA-L",
    "gzip": "GNU gzip",
    "gzfast-marker": "gzfast marker-path",
    "pigz-helpers": "pigz helpers",
}


def name(arm):
    return NAME.get(arm, arm)


def colour(arm):
    """The class that carries a decoder's colour (competition.css). A program keeps one in all its modes."""
    return "cp-" + {"gzfast-marker": "gzfast", "pigz-helpers": "pigz"}.get(arm, arm)


def git(*args):
    return subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, check=True).stdout


def unpack(blob, receipt):
    """The bundle's files, if it is the registered one and whole."""
    need(hashlib.sha256(blob).hexdigest() == receipt["sha256"], "wrong evidence digest")
    root = Path(receipt["bundle"]).name.removesuffix(".tar.gz") + "/"
    files = {}
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
        for f in tar:
            key = f.name.removeprefix(root)
            need(f.isfile() and f.name == root + key and f.size < 50 << 20, "bad bundle entry")
            need(key not in files and "/" not in key, "duplicate or nested entry")
            files[key] = tar.extractfile(f).read()
    need("DRY-RUN.txt" not in files and files["outcome.txt"].startswith(b"COMPLETE "), "no result")
    sums = dict(reversed(x.split("  ")) for x in files["SHA256SUMS"].decode().splitlines())
    # outcome.txt and toolchain.txt are written after the sums, by the recipe and the bundler
    need(
        set(files) - set(sums) <= {"SHA256SUMS", "console.log", "outcome.txt", "toolchain.txt"},
        "unlisted file",
    )
    for k, want in sums.items():
        need(hashlib.sha256(files[k]).hexdigest() == want, f"{k} changed")
    return files


def replay(files, receipt, plan):
    """The report, recomputed from the raw rows of every registered step."""
    identity = json.loads(files["identity.json"])
    need(identity["dry"] is False and identity["head"] == receipt["head"], "another commit")
    need(identity["plan"] == plan, "another plan")
    need(
        plan.get("release", {"version": "0.1.0"})["version"] == receipt["version"],
        "another release",
    )
    left_out = json.loads(files["left-out.json"])
    steps = [s for s in plan["plan"] if s["file"] not in left_out]
    names = [f"{s['file']}-{s['contract'].split(',')[0]}.jsonl" for s in steps]
    need(
        {n for n in files if n.endswith(".jsonl")} == {*names, "checks.jsonl", "health.jsonl"},
        "steps",
    )
    need(all(json.loads(x)[4] is True for x in files["checks.jsonl"].splitlines()), "inexact")
    report = []
    with tempfile.TemporaryDirectory() as d:
        for n, step in zip(names, steps):
            p = Path(d) / n
            p.write_bytes(files[n])
            head = json.loads(files[n].split(b"\n", 1)[0])
            for k in ("file", "threads", "pairs", "batch", "roster"):
                need(head[k] == step[k], f"{n}: another {k}")
            need(head["contracts"] == step["contract"], f"{n}: other contracts")
            need(all(plan["bins"][b] == sha for b, sha in head["bins"].items()), "other programs")
            report.append(measure.read(p))
    need(report == json.loads(files["report.json"]), "the report does not replay")
    return report


def paired(text):
    """What the report leaves out, from one step's raw rows, by its own rules: {(contract, arm, workers):
    CPU seconds} and {(contract, arm, requested workers): (wall ratio, CPU ratio)}, each [mean, low, high].

    A ratio is the decoder's time over upigz's in the same round, so above 1 upigz takes less. A decoder with one
    thread is also set against upigz at every other worker count: a fixed reference, with no registered verdict.
    CPU time never had one."""
    head, *rows = map(json.loads, text.splitlines())
    batch, got = head["batch"], {}
    for r in rows:
        if r[0]:
            got.setdefault(tuple(r[1:4]), []).append(r[4:6])
    cpu = {
        arm: contracts.interval([x[1] / 1e9 for x in v], 1, batch)
        for arm, v in got.items()
        if arm[0] in CONTRACTS and arm[1] != "duplicate"
    }
    counts = {(c, a): sum(k[:2] == (c, a) for k in cpu) for c, a, _ in cpu}
    ratios = {}
    for c, a, w in cpu:
        if a == "upigz":
            continue
        family = sum(k[0] == c and k[1] != "upigz" for k in cpu)
        for t in head["threads"] if counts[c, a] == 1 else [w]:
            base = got[c, "upigz", t]
            ratios[c, a, t] = tuple(
                contracts.interval([x[i] / y[i] for x, y in zip(got[c, a, w], base)], family, batch)
                for i in (0, 1)
            )
    return cpu, ratios


class Board:
    """One run's verified points: {(contract, file, workers): [point, fastest first]}."""

    def __init__(self, key, version, report):
        self.key, self.version = key, version
        self.cells, self.valid, self.unverified, self.aa = {}, {}, [], {}
        for r in report:
            for p in r["points"]:
                c, f = p["contract"], r["file"]
                if "aa" in p:
                    self.aa[c, f] = p["aa"]
                    self.valid[c, f] = aa_holds(p["aa"])
                elif c in CONTRACTS:
                    self.cells.setdefault((c, f, p["workers"]), []).append(p)
                elif c == "unverified":
                    self.unverified.append((f, p))
        for v in self.cells.values():
            v.sort(key=lambda p: -p["gbps"][0])
        self.files = [f for f in CORPUS if any(k[1] == f for k in self.cells)]
        self.workers = sorted({k[2] for k in self.cells})
        self.columns = [t for t in self.workers if t in SUMMARY]
        self.settled = all(self.valid.values())

    def cell(self, c, f, t):
        """upigz's row, its rank, the fastest rival and upigz's lead over it, or None if not run."""
        rows = self.cells.get((c, f, t))
        if not rows:
            return None
        rank = [p["arm"] for p in rows].index("upigz")
        rival = next(p for p in rows if p["arm"] != "upigz")
        lead = rows[rank]["gbps"][0] / rival["gbps"][0] - 1
        return {
            "rows": rows,
            "rank": rank + 1,
            "rival": rival,
            "lead": lead,
            "verdict": rival["verdict"],
        }

    def tally(self, t):
        """(leads, cells, matched wins, matched rows) at one worker count. Where every control held, only
        a registered "ahead" counts. Otherwise the higher throughput does, and the page calls it provisional."""
        cells = [x for c in CONTRACTS for f in self.files if (x := self.cell(c, f, t))]
        rivals = [(p, x) for x in cells for p in x["rows"] if p["arm"] != "upigz"]
        if self.settled:
            leads = sum(x["verdict"] == "ahead" for x in cells)
            wins = sum(p["verdict"] == "ahead" for p, _ in rivals)
        else:
            leads = sum(x["lead"] > 0 for x in cells)
            wins = sum(p["upigz_over"][0] > 1 for p, _ in rivals)
        return leads, len(cells), wins, len(rivals)


def percent(x):
    """A signed percentage. Under 1%, one decimal, so that +0.3% doesn't read as a tie."""
    digits = 1 if abs(100 * x) < 0.95 else 0
    text = f"{abs(100 * x):.{digits}f}"
    return f"{'+' if x >= 0 else '−'}{text}%"


def tone(x):
    """close: the registered interval doesn't separate the two. Otherwise the sign of the figure."""
    if x["verdict"] in ("level", "unresolved"):
        return "close"
    return "pos" if x["lead"] > 0 else "neg"


def workers(t):
    return f"{t} worker{'' if t == 1 else 's'}"


def matrix(b):
    label = "clear leads" if b.settled else "highest"
    out = [
        f'<div class="cp-matrix" style="--cols:{len(b.columns)}" role="table" '
        f'aria-label="upigz {b.version} against the fastest other decoder in each test">',
        '<div class="cp-mrow cp-mhead" role="row"><span role="columnheader">'
        '<span class="cp-sr">Test</span></span>',
    ]
    for t in b.columns:
        leads, n, wins, rows = b.tally(t)
        kind = "pos" if 2 * leads > n else "neg"
        out.append(
            f'<span role="columnheader"><a href="#{b.key}-{t}"><b>{workers(t)}</b>'
            f'<strong class="cp-{kind}">{leads}/{n} {label}</strong>'
            f"<small>{wins}/{rows} matched wins</small></a></span>"
        )
    out.append("</div>")
    for c in CONTRACTS:
        out.append(
            f'<div class="cp-mgroup" role="row"><span role="rowheader">{CONTRACT[c]}</span></div>'
        )
        for f in b.files:
            held = b.valid[c, f]
            mark = " ✓" if held and not b.settled else ""
            out.append(
                f'<div class="cp-mrow" role="row"><span class="cp-mlabel" role="rowheader">{CORPUS[f]}{mark}</span>'
            )
            for t in b.columns:
                x = b.cell(c, f, t)
                if not x:
                    out.append('<span class="cp-cell cp-none" role="cell">not run</span>')
                    continue
                rival = x["rival"]["arm"]
                strength = round(22 + 78 * min(1, abs(x["lead"]) / 0.75))
                classes = f"cp-cell cp-{tone(x)}" + (" cp-held" if mark else "")
                out.append(
                    f'<span role="cell"><a class="{classes}" style="--a:{strength}%" href="#{b.key}-{t}-{c}-{f}">'
                    f"<strong>{percent(x['lead'])}</strong><b>#{x['rank']} / {len(x['rows'])}</b>"
                    f'<small class="{colour(rival)}"><i>vs </i>{name(rival)}</small></a></span>'
                )
            out.append("</div>")
    out.append("</div>")
    return out


def panel(b, c, f, t, top):
    x = b.cell(c, f, t)
    held = b.valid[c, f] and not b.settled
    out = [
        f'<section class="cp-panel{" cp-held" if held else ""}" id="{b.key}-{t}-{c}-{f}">',
        f"<h4>{CONTRACT[c]} <br>{CORPUS[f]}{' ✓' if held else ''}</h4>",
        "<ol>",
    ]
    for i, p in enumerate(x["rows"]):
        g, lo, hi = p["gbps"]
        us = p["arm"] == "upigz"
        classes = colour(p["arm"]) + (" cp-us" if us else "") + (" cp-first" if i == 0 else "")
        tip = f"{g:.3f} GB/s, 95% interval {lo:.3f} to {hi:.3f}. {p['cpus']:.1f} CPUs, {p['rss_mib']:,.0f} MiB"
        extra = ""
        if us:
            extra = f'<i class="cp-pig"></i><b class="cp-pc cp-{tone(x)}">{percent(x["lead"])}</b>'
        out.append(
            f'<li class="{classes}" style="--w:{100 * g / top:.1f}%" title="{html.escape(tip)}">'
            f"<span>{name(p['arm'])}</span><span>{g:.2f}{extra}</span></li>"
        )
    return [*out, "</ol>", "</section>"]


def panels(b, level=3):
    out = []
    label = "upigz clearly leads" if b.settled else "upigz is highest in"
    for t in b.columns:
        leads, n, _, _ = b.tally(t)
        shown = [(c, f) for c in CONTRACTS for f in b.files if (c, f, t) in b.cells]
        top = max(b.cells[c, f, t][0]["gbps"][0] for c, f in shown)
        out.append(
            f'<h{level} class="cp-sheet" id="{b.key}-{t}">{t} requested worker{"" if t == 1 else "s"} '
            f"<span>{label} {leads} of {n}</span></h{level}>"
        )
        out.append(f'<div class="cp-grid" style="--n:{len({f for _, f in shown})}">')
        for c, f in shown:
            out += panel(b, c, f, t, top)
        out.append("</div>")
    return out


def table(b):
    """Every figure behind the bars, and rapidgzip without its checksum, which is never ranked."""

    def row(c, f, p):
        ratio = verdict = ""
        if "upigz_over" in p:
            m, lo, hi = p["upigz_over"]
            ratio, verdict = f"{m:.3f} [{lo:.3f}, {hi:.3f}]", p["verdict"]
        g, lo, hi = p["gbps"]
        cells = (
            CORPUS[f],
            p["workers"],
            name(p["arm"]),
            f"{g:.3f} [{lo:.3f}, {hi:.3f}]",
            f"{p['cpus']:.2f}",
            f"{p['rss_mib']:,.0f}",
            ratio,
            verdict,
        )
        return "<tr>" + "".join(f"<td>{x}</td>" for x in cells) + "</tr>"

    head = "".join(
        f"<th>{x}</th>"
        for x in (
            "File",
            "Workers",
            "Decoder",
            "GB/s [95%]",
            "CPUs",
            "Peak MiB",
            "upigz over it",
            "Verdict on upigz",
        )
    )
    out = ['<details class="cp-all">', "<summary>Every figure, interval and verdict</summary>"]
    for c in CONTRACTS:
        out += [
            f"<h4>{CONTRACT[c]}</h4>",
            '<div class="cp-scroll"><table class="cp-table">',
            f"<tr>{head}</tr>",
        ]
        for f in b.files:
            for t in b.workers:
                out += [row(c, f, p) for p in b.cells.get((c, f, t), [])]
        out.append("</table></div>")
        shown = "; ".join(
            "{} {:.3f} [{:.3f}, {:.3f}]".format(CORPUS[f], *b.aa[c, f]) for f in b.files
        )
        out.append(f"<p>upigz against its own duplicate: {shown}.</p>")
    if b.unverified:
        out += [
            "<h4>rapidgzip without --verify: not ranked</h4>",
            "<p>Its default skips the CRC-32, and it returned success with wrong bytes on damaged files, so it "
            "isn't a compatible competitor. It was timed in the same rounds as the CLI rows.</p>",
            '<div class="cp-scroll"><table class="cp-table">',
            f"<tr>{head}</tr>",
            *(row("unverified", f, p) for f, p in b.unverified),
            "</table></div>",
        ]
    return [*out, "</details>"]


def snippet(*parts):
    """One raw HTML block: a blank line would end it."""
    lines = [x for part in parts for x in part]
    need(all(x.strip() and "\n" not in x for x in lines), "a blank line in the page's HTML")
    return "\n".join(['<div class="cp">', *lines, "</div>"]) + "\n"


def pin(a):
    return PINS["candidates"][{"gzfast-marker": "gzfast", "pigz-helpers": "pigz"}.get(a, a)]


def version(b, a):
    """A decoder's release, or its commit where it has none."""
    if a == "upigz":
        return b.version
    v = pin(a)["version"]
    return pin(a)["commit"][:7] if v.startswith(("master", "no release")) else v


def decoders(b):
    """What each ranked program is, from its pin."""
    arms = sorted(
        {p["arm"] for v in b.cells.values() for p in v},
        key=lambda a: (a != "upigz", name(a).lower()),
    )
    out = ["| Decoder | Version | On one ordinary member |", "|---|---|---|"]
    for a in arms:
        v = version(b, a)
        v = f"`{v}`" if a != "upigz" and v == pin(a).get("commit", "")[:7] else v
        does = {
            "gzfast": "serial",
            "gzfast-marker": "parallel, with its experimental `--marker-path`",
            "pigz": "serial, no helper threads",
            "pigz-helpers": "serial inflate; its default helper threads read, write and check",
        }.get(a, pin(a)["one_member"])
        out.append(f"| {name(a)} | {v} | {does} |")
    return "\n".join(out) + "\n"


def short(xs):
    return [float(f"{x:.6g}") for x in xs]


def data(b, r, files):
    """The newest run's figures for compete.js. Every matched wall ratio must be the report's own."""
    cells, serial = {}, {}
    for f in b.files:
        for c in CONTRACTS:
            cpu, ratios = paired(files[f"{f}-{c}.jsonl"])
            for t in b.workers:
                rows = []
                for p in b.cells.get((c, f, t), []):
                    a = p["arm"]
                    row = {"a": a, "g": short(p["gbps"]), "cpu": short(cpu[c, a, t])}
                    row["rss"] = round(p["rss_mib"], 1)
                    if a != "upigz":
                        need(list(ratios[c, a, t][0]) == p["upigz_over"], "another ratio")
                        row |= {"r": short(ratios[c, a, t][0]), "rc": short(ratios[c, a, t][1])}
                        row["v"] = p["verdict"]
                    rows.append(row)
                if not rows:
                    continue
                cells[f"{c}|{f}|{t}"] = rows
                refs = {
                    a: {"r": short(x[0]), "rc": short(x[1])}
                    for (k, a, n), x in ratios.items()
                    if k == c and n == t and (c, a, t) not in cpu
                }
                if refs:
                    serial[f"{c}|{f}|{t}"] = refs
    many = {p["arm"] for k, v in b.cells.items() if k[2] > 1 for p in v}
    arms = sorted({p["arm"] for v in b.cells.values() for p in v}, key=lambda a: name(a).lower())
    arms.sort(key=lambda a: (a != "upigz", a not in many))
    return {
        "version": b.version,
        "date": r["date"],
        "key": b.key,
        "workers": b.workers,
        "contracts": CONTRACT,
        "files": {f: CORPUS[f] for f in b.files},
        "bytes": {f: FILES[f]["decoded_bytes"] for f in b.files},
        "valid": {f"{c}|{f}": ok for (c, f), ok in b.valid.items()},
        "decoders": [
            {
                "id": a,
                "name": name(a),
                "version": version(b, a),
                "cls": colour(a),
                "serial": a not in many,
            }
            for a in arms
        ],
        "cells": cells,
        "refs": serial,
    }


def i9(ref):
    registry = json.loads(RECEIPTS.read_text())
    boards = []
    for r in registry["receipts"]:
        for k in ("head", "commit"):
            need(re.fullmatch("[0-9a-f]{40}", r[k]), f"invalid {k}")
        git("merge-base", "--is-ancestor", r["commit"], ref)
        blob = git("show", f"{r['commit']}:{r['bundle']}")
        plan = json.loads(git("show", f"{r['head']}:bench/compete/i9.json"))
        files = unpack(blob, r)
        report = replay(files, r, plan)
        key = "i9-" + r["version"].replace(".", "-")
        boards.append((r, Board(key, r["version"], report), files))
    need(boards, "no receipt")
    return registry, boards


def source(r):
    return (
        f"upigz {r['version']} · Intel Core i9-10900K, 10 cores, 20 threads · {r['date']} · "
        f'<a href="{REPO}/blob/{r["commit"]}/{r["bundle"]}">receipt</a>'
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--evidence-ref", default="origin/evidence")
    args = parser.parse_args()
    registry, boards = i9(args.evidence_ref)
    *earlier, (r, b, files) = boards
    GENERATED.mkdir(parents=True, exist_ok=True)

    def write(name, text):
        (GENERATED / name).write_text(text)

    def stamp(r):
        return [f'<p class="cp-source">{source(r)}</p>']

    wait = registry.get("awaiting")
    behind = f", not the current {wait['version']}" if wait else ""
    chart = [
        '<div id="scaling" class="cp-app" data-src="../assets/competition.json">',
        '<p class="cp-caption">This chart needs JavaScript. The matrix and bars below don\'t.</p>',
        "</div>",
    ]
    first = f"<b>upigz {r['version']}{behind}</b>" + source(r).removeprefix(f"upigz {r['version']}")
    write("competition-scaling.md", snippet([f'<p class="cp-source">{first}</p>'], chart))
    write("competition-i9.md", snippet(matrix(b)))
    app = [
        '<div id="compete" class="cp-app" data-src="../assets/competition.json">',
        '<p class="cp-caption">Decoded GB/s, higher is better. The bars for one worker count are on one scale. '
        "The percentage is upigz against the fastest rival.</p>",
    ]
    write("competition-i9-bars.md", snippet(app, panels(b), ["</div>"], table(b)))
    DATA.write_text(json.dumps(data(b, r, files), separators=(",", ":")) + "\n")
    write("competition-decoders.md", decoders(b))
    old = []
    for r0, b0, _ in reversed(earlier):
        old += [
            '<details class="cp-old">',
            f"<summary>upigz {r0['version']}, {r0['date']}: a separate run</summary>",
            *stamp(r0),
            *matrix(b0),
            *panels(b0),
            *table(b0),
            "</details>",
        ]
    write("competition-earlier.md", snippet(old) if old else "")
    vm = Board("vm", "0.1.0", [measure.read(VM / f"{f}.jsonl") for f in CORPUS])
    write("competition-vm.md", snippet(matrix(vm)))
    write("competition-vm-bars.md", snippet(panels(vm), table(vm)))
    note = ""
    if wait:
        note = (
            f"**These are upigz {r['version']}'s results, not {wait['version']}'s.** The current release, {wait['version']}, "
            f"will get a [matched rerun]({REPO}/blob/master/{wait['registration']}) against the same decoders on "
            "the same machine, at every worker count from 1 to 20. It hasn't run yet. This page will lead with it once it has. "
            f"Until then, {wait['version']}'s own i9 figures are on [Benchmarks](index.md), beside libdeflate only.\n"
            "{ .cp-note }\n"
        )
    write("competition-note.md", note)
    print(
        "docs/generated/competition-*.md: i9",
        ", ".join(x.version for _, x, _ in boards),
        "and the VM",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
