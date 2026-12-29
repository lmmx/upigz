"""One-process traces. python3 bench/fresh_climb/phases.py NEW_DIR REV [REPEATS]"""

import json
import random
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

import lab


def mark(file, before, code):
    lab.replace(file, before, code + "\n" + before)


def instrument(out):
    new = out / lab.CAND / "src"
    old = out / lab.CTRL / "src"
    for root in (old, new):
        with (root / "lib.rs").open("a") as f:
            f.write("\npub mod events {\n" + (lab.HERE / "events.rs").read_text() + "\n}\n")
    child = out / lab.CHILD / "src/main.rs"
    mark(
        child,
        "let peak = peak_kb();",
        "repaired::events::dump(); upigz_integration_candidate::events::dump();",
    )
    p = new / "fresh.rs"
    q = old / "m3a/pipeline.rs"
    a = new / "lib.rs"
    for file in (p, q):
        with file.open("a") as f:
            f.write("\nuse crate::events::{log,now};\n")
    mark(a, "        horizon.member(raw, body);", "        let start_finder=events::now();")
    mark(
        a, "            stats.stretches += 1;", 'events::log("finder",0,start_finder,s.len()-1,0);'
    )
    mark(
        q,
        "        let s = if COMPOSED {\n            find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads)\n        } else {\n            find_chunks_parallel(padded, body, body_end, chunk_bytes, threads)\n        };\n        let n = s.len() - 1;\n        stats.chunks_found += n;\n\n        // 1.",
        "let start_finder=now();",
    )
    mark(q, "        // 1. Parallel Pass", 'log("finder",0,start_finder,n,0); let start_p1=now();')
    mark(p, "    // 1. Pass 1.", "let start_p1=now();")
    for file, needle in [
        (p, "    // 2. Chain the chunks"),
        (q, "        // 2. Exact false-positive"),
    ]:
        mark(file, needle, 'log("pass1",0,start_p1,n,0); let chain=now();')
    # The chunks that straddle a speculative start keep their carried state.
    mark(p, "            let c = p.chunk(padded, s, k);\n            if ends", "let work=now();")
    mark(
        p,
        "            if ends(&c) {",
        'log("p1job",k,work,c.as_ref().map_or(0,|x| x.tok.out_len),c.as_ref().map_or(0,|x| x.ring.is_some() as usize));',
    )
    if "extended: bool" in p.read_text():
        mark(
            p,
            "            if ends(&c) {",
            'if c.as_ref().is_ok_and(|x| x.extended) { log("extended",k,now(),0,0); }',
        )
    mark(
        q,
        "                            let mut tok = TokenStream::default();\n                            let mut phi:",
        "let work=now();",
    )
    mark(
        q,
        "                            **slots[k].lock().unwrap() = Some(res);",
        'log("p1job",k,work,res.as_ref().map_or(0,|x| x.tok.out_len),res.as_ref().map_or(0,|x| x.fp_ring.is_some() as usize));',
    )
    for file, chain_end, window_start, replay_start, job_start, job_end, close in [
        (
            p,
            "    // 3. One allocation",
            "    let mut windows = Vec::with_capacity(kept.len());",
            "    let mut rest = &mut out[base..];",
            "            let mut slot = slots[m].lock().unwrap();",
            "            if crc.is_err() {",
            "    for (crc, c) in crcs.into_iter().zip(&kept) {",
        ),
        (
            q,
            "        // 3. Exact prefix-sum",
            "        // 5. Serial WindowMap",
            "        // 6. Parallel direct replay",
            "                        let mut dst = slice_slots[m].lock().unwrap();",
            "                        match r {\n                            Ok(c) => **crc_slots[m]",
            "        // 7. CRC-32 combine",
        ),
    ]:
        mark(file, chain_end, 'log("chain",0,chain,0,0); let alloc=now();')
        mark(file, window_start, 'log("alloc",0,alloc,0,0); let hand=now();')
        mark(file, replay_start, 'log("handoff",0,hand,0,0); let replay=now();')
        mark(file, job_start, "let work=now();")
        tok = "tok" if file == p else "active[m].tok"
        mark(file, job_end, f'log("rjob",m,work,{tok}.out_len,{tok}.cmds.len());')
        mark(file, close, 'log("replay",0,replay,0,0);')
    # Marker census after the replay so it cannot warm windows for handoff.
    for file, needle, chunks in [
        (p, "    for (crc, c) in crcs.into_iter().zip(&kept) {", "kept"),
        (q, "        // 7. CRC-32 combine", "active"),
    ]:
        mark(
            file,
            needle,
            f'for (i,c) in {chunks}.iter().enumerate() {{log("markers",i,now(),c.tok.out_len,c.phi.iter().filter(|v| **v>=256).count());}}',
        )
    # Finder skew, including spawns with nothing left to claim.
    for path, begin, finish in [
        (
            new / "finder.rs",
            "                **slots[k].lock().unwrap() = find(&mut dec, k);",
            "                **slots[k].lock().unwrap() = find(&mut dec, k);",
        ),
        (
            old / "lut_finder.rs",
            "                    **slots[k].lock().unwrap() =\n                        find_block_nibble_with_stored_fallback",
            "find_block_nibble_with_stored_fallback(lut, &mut dec, inp, from, to, body_end);",
        ),
    ]:
        mark(path, begin, "let work=crate::events::now();")
        lab.replace(path, finish, finish + '\ncrate::events::log("search", k, work, 0, 0);')


def describe(rows):
    groups = defaultdict(list)
    for key, t, arm, events in rows:
        group = groups[key, t, arm]
        vals = {name: (end - begin) * 1e-6 for name, _, begin, end, *_ in events}
        for name, phase in [("search", "finder"), ("p1job", "pass1"), ("rjob", "replay")]:
            jobs = [e for e in events if e[0] == name]
            vals[name + "_active"] = len(set(e[4] for e in jobs))
            vals[name + "_max"] = max(e[3] - e[2] for e in jobs) * 1e-6
            vals[name + "_span"] = sum(e[3] - e[2] for e in jobs) * 1e-6 / vals[phase]
        group.append(vals)
    cols = "finder pass1 chain alloc handoff replay search_active p1job_active rjob_active p1job_max rjob_max p1job_span rjob_span".split()
    print("file T arm", *cols)
    for key, g in sorted(groups.items()):
        print(*key, *(round(median(r[c] for r in g), 3) for c in cols))


def main():
    out = Path(sys.argv[1]).resolve()
    out.mkdir()
    info = lab.sources(out, sys.argv[2], {})
    instrument(out)
    info["D"] = lab.build(out, "D")
    (out / "inputs.json").write_text(json.dumps(info, indent=2))
    cells = lab.TARGETS + [
        ("binary", 10),
        ("wd-64", 20),
        ("wd-256", 10),
        ("source", 20),
        ("heldout-docs", 4),
    ]
    lab.verify_inputs(cells)
    work = [(key, t, arm) for key, t in cells for arm in ("cand", "ctrl")]
    for key, t, arm in work:
        lab.call(out / "D", arm, (key, t), check=True)
    rows = []
    rng = random.Random(29)
    with (out / "events.jsonl").open("x") as f:
        for _ in range(int(sys.argv[3]) if len(sys.argv) > 3 else 16):
            rng.shuffle(work)
            for key, t, arm in work:
                _, stderr = lab.call(out / "D", arm, (key, t))
                events = []
                for line in stderr.splitlines():
                    label, k, b, e, tid, size, info = line.split(",")
                    events.append((label, int(k), int(b), int(e), tid, int(size), int(info)))
                rows.append([key, t, arm, events])
                print(json.dumps(rows[-1]), file=f)
    describe(rows)


if __name__ == "__main__":
    main()
