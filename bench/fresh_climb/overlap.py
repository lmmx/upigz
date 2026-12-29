"""Observe finder/pass-1 overlap in the combined wave; includes descheduling, never used for speed."""

import json
import random
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

import lab
from phases import mark


def instrument(out):
    src = out / lab.CAND / "src"
    with (src / "lib.rs").open("a") as f:
        f.write("\npub mod events {\n" + (lab.HERE / "events.rs").read_text() + "\n}\n")
    child = out / lab.CHILD / "src/main.rs"
    mark(child, "let peak = peak_kb();", "repaired::events::dump();")
    p = src / "fresh.rs"
    with p.open("a") as f:
        f.write("\nuse crate::events::{log,now};\n")
    mark(p, "    let stats = each_stretch(", "let tick=now();")
    mark(p, "        stats.chunks_found +=", 'log("both",0,tick,starts.len()-1,searches.count);')
    arg = "None" if "searches.find(None," in p.read_text() else "lut"
    lab.replace(
        p,
        f"|| searches.find({arg}, &mut dec, k)",
        """|| {
        let work=now();
        let found=searches.find(ARG, &mut dec, k);
        log("search",k,work,0,found.is_some() as usize);
        found
    }""".replace("ARG", arg),
    )
    # Time just token work, excluding the search for a right endpoint or second successor.
    for method, label, indent in [("start", "tokens", 8), ("continue", "extension", 16)]:
        anchor = f"self.dec.run_tokens_fused_lin_{method}_bce("
        if method == "continue" and anchor not in p.read_text():
            continue  # R9 has no worker-side extension
        lab.replace(p, anchor, "let job=now(); let result=" + anchor)
        end = "&mut phi,\n" + " " * indent + ")?;"
        lab.replace(
            p,
            end,
            end[:-2]
            + f'; log("{label}",start as usize,job,tok.out_len,result.is_err() as usize); result?;',
        )
    for anchor, body in [
        ("    // 2. Chain the chunks", "let chain=now();"),
        ("    // 3. One allocation", 'log("chain",0,chain,0,0); let alloc=now();'),
        ("    let mut windows = ", 'log("alloc",0,alloc,0,0); let hand=now();'),
        ("    let mut rest = ", 'log("handoff",0,hand,0,0); let replay=now();'),
        ("            let mut slot = slots[m]", "let work=now();"),
        ("            if crc.is_err()", 'log("rjob",m,work,tok.out_len,tok.cmds.len());'),
        ("    for (crc, c) in crcs.into_iter().zip(&kept)", 'log("replay",0,replay,0,0);'),
    ]:
        mark(p, anchor, body)


def describe(rows):
    by = defaultdict(list)
    for key, t, ev in rows:
        events = defaultdict(list)
        for label, i, start, end, worker, size, extra in ev:
            events[label].append((i, start, end, worker, size, extra))
        n = events["both"][0][-1]
        if sorted(x[0] for x in events["search"]) != list(range(1, n)):
            raise ValueError("missing or duplicate search")
        # Union of nonempty intersections on *different* worker IDs.
        overlaps = sorted(
            (max(a, c), min(b, d))
            for _, a, b, u, *_ in events["search"]
            for _, c, d, v, *_ in events["tokens"] + events["extension"]
            if u != v and max(a, c) < min(b, d)
        )
        total = right = 0
        for a, b in overlaps:
            total += max(0, b - max(a, right))
            right = max(right, b)
        # Longest per-start span through a possible extension on the
        # same worker. Time in between includes successor lookup.
        done = {(e[0], e[3]): e[2] for e in events["extension"]}
        longest = max(
            (done.pop((i, w), end) - start) for i, start, end, w, _, _ in events["tokens"]
        )
        if done:
            raise ValueError("extension without initial work")
        token_count = len(events["tokens"])
        if token_count != events["both"][0][-2]:
            raise ValueError("missing starts on a single-member diagnostic file")
        by[key, t].append(
            [total / 1e6]
            + [
                (events[l][0][2] - events[l][0][1]) / 1e6
                for l in ("both", "chain", "handoff", "replay")
            ]
            + [
                longest / 1e6,
                token_count,
                len(events["extension"]),
                len(events["rjob"]),
                sum(row[-1] for row in events["tokens"] + events["extension"]),
            ]
        )
    print(
        "file T calls overlapping_calls overlap_ms both_ms chain_ms handoff_ms replay_ms longest_start_ms starts extensions replays errors"
    )
    for k, v in sorted(by.items()):
        print(
            *k,
            len(v),
            sum(r[0] > 0 for r in v),
            *(round(median(c), 4) for c in zip(*v, strict=True)),
        )


def main():
    out = Path(sys.argv[1]).resolve()
    if len(sys.argv) == 2:
        describe([json.loads(r) for r in (out / "events.jsonl").read_text().splitlines()])
        return
    out.mkdir()
    info = lab.sources(out, sys.argv[2], {})
    instrument(out)
    info["D"] = lab.build(out, "D")
    info["harness"] = lab.git("rev-parse", "HEAD")
    (out / "inputs.json").write_text(json.dumps(info, indent=2))
    work = lab.TARGETS + [("binary", 10), ("wd-64", 20), ("wd-256", 10), ("source", 20)]
    lab.verify_inputs(work)
    for cell in work:
        lab.call(out / "D", "cand", cell, check=True)
    rows = []
    rng = random.Random(2910)
    with (out / "events.jsonl").open("x") as f:
        for _ in range(int(sys.argv[3])):
            rng.shuffle(work)
            for key, t in work:
                _, stderr = lab.call(out / "D", "cand", (key, t))
                events = []
                for line in stderr.splitlines():
                    label, k, b, e, tid, size, info = line.split(",")
                    events.append((label, int(k), int(b), int(e), tid, int(size), int(info)))
                rows.append([key, t, events])
                print(json.dumps(rows[-1]), file=f)
    describe(rows)


if __name__ == "__main__":
    main()
