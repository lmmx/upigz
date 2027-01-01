"""Trace the actual C3 fresh pipeline in a disposable diagnostic build, separate from comparisons."""

import argparse
import gzip
import json
from pathlib import Path
import os
import shutil
import statistics as st
import subprocess

from exposure import change
from screen import CORPORA, digest, need

LOGGER = """
use std::time::Instant;
thread_local! {
    static TRACE:std::cell::RefCell<Vec<[u64;7]>>=const { std::cell::RefCell::new(Vec::new()) };
}
fn event(kind:u64,t:u64,u:u64,a:usize,b:usize,c:usize,d:usize) {
    TRACE.with_borrow_mut(|v|v.push([kind,t,u,a as u64,b as u64,c as u64,d as u64]));
}
"""


def prepare(work, name):
    """Measure queue blocking, ordered work and worker scope boundaries only."""
    dest = work / (name + "-fresh-trace")
    shutil.copytree(work / "artifacts" / name, dest)
    source = dest / "src" / "decode/fresh.rs"
    change(source, "const OOM_ERR:", LOGGER + "\nconst OOM_ERR:")
    old = "        let take = |local_p1:"
    change(
        source,
        old,
        """
        let logs = Mutex::new(Vec::with_capacity(threads));
        let clock=Instant::now();
        let now=||clock.elapsed().as_nanos() as u64;
"""
        + old,
    )
    old = "                let further = if st.fatal.is_none() {"
    change(source, old, "let before=now();" + old)
    old = "                if st.fatal.is_some() {\n                    if let Some(p1)"
    change(
        source,
        old,
        """                event(1,before,now(),st.next,st.commits.len(),st.replays.len(),st.toks_in_flight);
"""
        + old,
    )
    old = "                st = cv.wait(st).unwrap();"
    change(
        source,
        old,
        """                let t=now();
                let exhausted=usize::from(st.dispatched);
                let outstanding=st.commits.len();
                let active=st.toks_in_flight;
                let started=st.next;
                st = cv.wait(st).unwrap();
                event(2,t,now(),started,outstanding,active,exhausted);""",
    )
    old = "            let alarm = Alarm(&shared, &cv);"
    change(
        source,
        old,
        """            TRACE.with_borrow_mut(|v|v.reserve(12*n+64));
            let birth=now();
"""
        + old,
    )
    old = "                match take(&mut local_p1) {"
    change(
        source,
        old,
        """                let work=take(&mut local_p1);
                let t=now();
                match work {""",
    )
    old = "                        alarm.disarm();"
    change(
        source,
        old,
        """                        event(0,birth,t,n,threads,tok_cap,0);
                        logs.lock().unwrap().push(TRACE.with_borrow_mut(std::mem::take));
"""
        + old,
    )
    old = "                                let crc = replay(&r.tok, &r.window, r.hist, dst);"
    change(
        source,
        old,
        old
        + """
                                event(4,t,now(),usize::try_from(r.seq).unwrap(),len,r.tok.lits.len(),r.tok.cmds.len());""",
    )
    old = "                        let mut st = shared.lock().unwrap();\n                        let pending = st"
    change(
        source,
        old,
        """                        let chunk=res.as_ref().ok().expect("ordinary chunk");
                        event(3,t,now(),s.binary_search(&start).unwrap(),chunk.tok.out_len,chunk.tok.lits.len(),chunk.tok.cmds.len());
"""
        + old,
    )
    old = "        let st = shared.into_inner().unwrap();"
    change(
        source,
        old,
        """        let finish=now();
        eprintln!("stats [{}, {:?}]",finish,logs.into_inner().unwrap());
"""
        + old,
    )
    shutil.copy(Path(__file__).parent / "memory.rs", dest / "src/main.rs")
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release"], cwd=dest, env=env, check=True
    )
    return dest / "target/release/upigz"


def sample(work, name, pairs):
    """Run cold decodes. All successful outputs must agree with the stored uncompressed digests."""
    binary = prepare(work, name)
    record = dict(
        arm=name,
        ids=(work / "bin" / (name + ".id")).read_text().split(),
        type_names=["worker", "drain", "wait", "pass1", "replay"],
        binary=digest(binary),
        data=[],
    )
    for f, spec in CORPORA.items():
        inp = work / "corpus" / (f + ".gz")
        need(digest(inp) == spec["gzip_sha256"], f)
        out = work / (name + "-fresh-trace") / "out"
        for i in range(2 * pairs):
            for t in [4, 10, 16, 20] if i % 2 == 0 else [20, 16, 10, 4]:
                with out.open("wb") as buf:
                    r = subprocess.run(
                        [binary, inp, "fresh", str(t), str(spec["decoded_bytes"])],
                        stdout=buf,
                        stderr=subprocess.PIPE,
                        check=True,
                        text=True,
                    )
                need(digest(out) == spec["decoded_sha256"], f)
                need(r.stderr.startswith("stats "), "missing trace")
                duration, logs = json.loads(r.stderr[6:])
                record["data"].append([f, t, i, duration, logs])
    return record


def breakdown(t, wall, workers):
    """Separate already-dispatched sleep from earlier stalls and measure the tail after pass 1."""
    need(len(workers) == t, "missing worker")
    events = [[row for rows in workers for row in rows if row[0] == i] for i in range(5)]
    lives, drains, waits, passes, replays = events
    n = lives[0][3]
    for jobs in (passes, replays):
        need(sorted(x[3] for x in jobs) == list(range(n)), "not ordinary no-recovery path")
    need(sorted((r[3], r[4]) for r in passes) == sorted((r[3], r[4]) for r in replays), "bytes")

    def avg(items):
        return sum(r[2] - r[1] for r in items) / t / 1e6

    end = max(r[2] for r in passes)
    free = sum(r[2] - max(end, r[1]) for r in waits if r[2] > end) / t / 1e6
    return [
        wall / 1e6,
        avg(passes),
        avg(replays),
        avg(drains),
        avg(waits),
        avg(r for r in waits if r[-1] == 0),
        (wall - end) / 1e6,
        free,
        (wall - max(r[2] for r in replays)) / 1e6,
        len(waits),
        len(passes),
        sum(1 for r in drains if r[5] > 0 and r[4] == 0 and r[3] < n),
        max(r[5] for r in drains),
    ]


def describe(record):
    """Show median elapsed milliseconds per requested position, never implying CPU work."""
    print(
        "file T pool pass replay drain waits before_dispatched after_pass1 waits_after_pass1 after_replay wakeups jobs queue_no_active_pass1 peak_queue"
    )
    for f in CORPORA:
        for t in (4, 10, 16, 20):
            rows = [
                breakdown(tt, wall, w)
                for ff, tt, _, wall, w in record["data"]
                if (ff, tt) == (f, t)
            ]
            print(f, t, *(round(st.median(x), 3) for x in zip(*rows, strict=True)))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("file", type=Path)
    p.add_argument("--work", type=Path)
    p.add_argument("--arm", default="c3")
    p.add_argument("--pairs", type=int, default=3)
    args = p.parse_args()
    if args.work:
        info = sample(args.work.resolve(), args.arm, args.pairs)
        with gzip.open(args.file, "xt") as out:
            json.dump(info, out, separators=(",", ":"))
    with gzip.open(args.file, "rt") as stream:
        describe(json.load(stream))
