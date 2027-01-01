"""Compare header, prefix build and body times at the identical block starts in C8 and C13.

Instrumented stages only. Split the C8 sums offline with C13's exact block decisions.
"""

from pathlib import Path
import argparse
import json
import hashlib
import os
import shutil
from statistics import median
import subprocess

from exposure import change
from screen import ROOT, CORPORA, digest, need, order

ARMS = ["c8", "c13"]
COLUMNS = ["headers", "skipped", "selected", "build", "selected_net", "total"]
DATA = Path(__file__).parent / "data"
LOG = r"""
std::thread_local! {
    static REPORT: std::cell::RefCell<Vec<[u64;5]>>=std::cell::RefCell::new(Vec::with_capacity(8192));
    static BUILD: std::cell::Cell<u64>=const{std::cell::Cell::new(0)};
}
pub(super) fn log_cost(){
    REPORT.with_borrow(|v|println!("events {v:?}"));
}
"""
REPORT = r"""
let body_ns=body.elapsed().as_nanos() as u64;
REPORT.with_borrow_mut(|v|v.push([bp,u64::from(joined),header_ns,body_ns,BUILD.replace(0)]));
"""


def compile_probe(work, arm):
    """Only the disposable stages harness changes. Timing binaries are separate."""
    root = work / ("joint-cost-" + arm)
    shutil.copytree(work / "artifacts" / arm, root)
    src = root / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    tok = dec / "tokens.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
        (tok, LOG),
    ]:
        with path.open("a") as stream:
            print("\n" + extra, file=stream)
    (src / "main.rs").write_text("//! Private diagnostic.\nfn main(){upigz::stages()}\n")
    old = "        assert_eq!(pos, raw.len());"
    change(stages, old, "        super::tokens::log_cost();\n" + old)
    yes = arm == "c13"
    header = ("let joined = " if yes else "") + "self.tables_opt(&mut b, t)?;"
    body = "lit_run = self.body(&mut b, tok, ring, lit_run" + (", joined" if yes else "") + ")?;"
    change(
        tok,
        header,
        "let h=std::time::Instant::now();"
        + header
        + "let header_ns=h.elapsed().as_nanos() as u64;",
    )
    change(
        tok,
        body,
        "let body=std::time::Instant::now();"
        + body
        + ("" if yes else "let joined=false;")
        + REPORT,
    )
    if yes:
        old = "packed = self.joined_roots();"
        change(
            tok,
            old,
            "let t=std::time::Instant::now();"
            + old
            + "std::hint::black_box(&packed);BUILD.set(t.elapsed().as_nanos() as u64);",
        )
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--offline"],
        cwd=root,
        check=True,
        env={**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"},
    )


def binary(work, a):
    """Locate the instrumented executable, outside the measurement directory."""
    return work / ("joint-cost-" + a) / "target/release/upigz"


def collect(work, pairs=5, seed=51613):
    """Check exact output and split times on both files in mirrored order."""
    checked = json.loads((DATA / "c13-joint-check.json").read_text())
    pins = json.loads((DATA / "c13-routes.json").read_text())
    ids = {a: (work / "bin" / (a + ".id")).read_text().split() for a in ARMS}
    need(ids == {"c8": pins["ids"], "c13": checked["ids"]}, "probe inputs")
    output = dict(
        ids=ids,
        sha256={a: digest(binary(work, a)) for a in ARMS},
        seed=seed,
        pairs=pairs,
        cols=COLUMNS,
    )
    for f, spec in CORPORA.items():
        inp = work / "corpus" / (f + ".gz")
        raw = work / "corpus" / (f + ".raw")
        need(digest(inp) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], f)
        observations = []
        starts = None
        groups = None
        for pair in range(pairs):
            for a in order(seed, f, ARMS, pair):
                p = subprocess.run(
                    [binary(work, a), inp, raw, "0"], capture_output=True, check=True, text=True
                )
                section = p.stdout.splitlines()
                need(
                    p.stderr.startswith("exact ")
                    and len(section) == 2
                    and section[-1].startswith("events "),
                    f,
                )
                rows = json.loads(section[-1][7:])
                bp, selected, header, body, build = zip(*rows, strict=True)
                if starts is None:
                    starts = bp
                need(starts == bp and list(bp) == sorted(set(bp)), (a, f))
                if a == "c13":
                    if groups is None:
                        groups = selected
                    need(
                        groups == selected
                        and [len(selected), sum(selected)] == checked[f]["selection"][:2],
                        f,
                    )
                else:
                    need(sum(selected) == 0, f)
                need(
                    all(
                        (cost > 0) == bool(hit) and cost <= total
                        for hit, cost, total in zip(selected, build, body, strict=True)
                    ),
                    f,
                )
                observations.append((pair, a, sum(header), body, sum(build)))
        output[f] = dict(
            blocks=len(starts),
            selected=sum(groups),
            decisions=hashlib.sha256(json.dumps([starts, groups]).encode()).hexdigest(),
            samples=[],
        )
        for pair, a, header, body, build in observations:
            skipped = sum(n for n, g in zip(body, groups, strict=True) if not g)
            selected = sum(body) - skipped
            output[f]["samples"].append(
                [pair, a, [header, skipped, selected, build, selected - build, header + sum(body)]]
            )
    print(json.dumps(output, indent=2))


def readback(path):
    """Show medians and differences, leaving all measured rows intact."""
    d = json.loads(path.read_text())
    need(d["cols"] == COLUMNS and d["seed"] == 51613 and d["pairs"] == 5, "matched cost design")
    check = json.loads((DATA / "c13-joint-check.json").read_text())
    pins = json.loads((DATA / "c13-routes.json").read_text())
    need(d["ids"] == {"c8": pins["ids"], "c13": check["ids"]}, "cost source pins")
    need(
        set(d["sha256"]) == set(ARMS)
        and all(len(bytes.fromhex(x)) == 32 for x in d["sha256"].values()),
        "build identities",
    )
    print("median summed times (ms)", *COLUMNS)
    for f in CORPORA:
        need(
            [d[f]["blocks"], d[f]["selected"]] == check[f]["selection"][:2]
            and len(bytes.fromhex(d[f]["decisions"])) == 32,
            "block counts",
        )
        arm_data = {a: [] for a in ARMS}
        rows = d[f]["samples"]
        need(len(rows) == d["pairs"] * 4, f)
        i = 0
        for pair in range(d["pairs"]):
            for a in order(d["seed"], f, ARMS, pair):
                r, name, v = rows[i]
                i += 1
                need(
                    [r, name] == [pair, a]
                    and len(v) == len(COLUMNS)
                    and all(type(x) == int and x >= 0 for x in v)
                    and sum(v[:3]) == v[-1]
                    and v[2] == sum(v[3:5])
                    and (v[3] > 0) == (a == "c13"),
                    (f, pair, a),
                )
                arm_data[a].append(v)
        for a, observations in arm_data.items():
            print(f, a, *[round(median(c) * 1e-6, 3) for c in zip(*observations, strict=True)])
        differences = [
            [i - j for i, j in zip(b, a, strict=True)]
            for a, b in zip(arm_data["c8"], arm_data["c13"], strict=True)
        ]
        print(
            f, "C13 minus C8", *[round(median(c) * 1e-6, 3) for c in zip(*differences, strict=True)]
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("path", type=Path)
    parser.add_argument("--build", choices=ARMS)
    args = parser.parse_args()
    target = args.path.resolve()
    if args.build:
        compile_probe(target, args.build)
    elif target.is_file():
        readback(target)
    else:
        collect(target)
