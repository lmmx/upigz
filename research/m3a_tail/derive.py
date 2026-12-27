"""Write src/lib.rs, src/stream.rs and src/fresh.rs from the repaired M3a's, by the edits below.

  python3 derive.py            write them
  python3 derive.py --check    fail if they are not what the edits give

Every edit names the text it replaces, and fails unless that text is there exactly once. So what this
crate changes is what is written here, and a change to the repaired M3a can't be missed.
"""

import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = os.path.join(HERE, "..", "m3a_repaired", "src")


def edit(name, edits):
    with open(os.path.join(BASE, name)) as f:
        text = f.read()
    for old, new in edits:
        if text.count(old) != 1:
            sys.exit(f"derive: {name} has {text.count(old)} of: {old}")
        text = text.replace(old, new)
    return text


LIB = [
    (
        "//! M3a, the decoder qualified",
        "//! The repaired M3a with its stream's scheduling switchable ([`Sched`]) and a probe. Derived from\n//! research/m3a_repaired by derive.py: change that file's edits, not this text.\n//!\n//! M3a, the decoder qualified",
    ),
    (
        "mod finder;\nmod fresh;\nmod stream;\nmod tables;\nmod tokens;\n",
        '#[path = "../../m3a_repaired/src/finder.rs"]\nmod finder;\nmod fresh;\nmod sched;\nmod stream;\n#[path = "../../m3a_repaired/src/tables.rs"]\nmod tables;\n#[path = "../../m3a_repaired/src/tokens.rs"]\nmod tokens;\n',
    ),
    (
        "pub use fresh::decode_fresh;\npub use stream::{decode_stream, Scratch};\n",
        "pub use fresh::decode_fresh;\npub use sched::{Event, Kind, Probe, Sched};\npub use stream::{decode_stream, Scratch};\n",
    ),
]

STREAM = [
    ("use crate::tokens::", "use crate::sched::{Kind, Probe, Sched};\nuse crate::tokens::"),
    (
        "    kept: usize,\n    recoveries: usize,\n}\n\nenum Work",
        """    kept: usize,
    recoveries: usize,
    /// Workers waiting for a job, and whether the writer waits for its next chunk
    idle: usize,
    writer_idle: bool,
    /// The end has been announced (targeted wakeups only)
    closed: bool,
}

enum Work""",
    ),
    (
        "    fn finished(&self, cap: usize) -> bool {",
        """    /// Whether a worker could take a job now: `take`'s own two tests
    fn runnable(&self, n: usize, cap: usize) -> bool {
        let replay = !self.outs.is_empty()
            && self
                .replays
                .front()
                .is_some_and(|r| r.seq < self.written + cap as u64);
        replay || (!self.dispatched && self.next < n && !self.slots.is_empty())
    }

    fn finished(&self, cap: usize) -> bool {""",
    ),
    (
        "struct Alarm<'a, 'b>(&'a Mutex<State<'b>>, &'a Condvar);",
        "struct Alarm<'a, 'b>(&'a Mutex<State<'b>>, &'a Condvar, &'a Condvar);",
    ),
    ("        self.1.notify_all();\n", "        self.1.notify_all();\n        self.2.notify_all();\n"),
    (
        "    repairs: Repairs,\n) -> Result<Stats, Err> {",
        "    repairs: Repairs,\n    sched: Sched,\n    probe: Option<&Probe>,\n) -> Result<Stats, Err> {",
    ),
    (
        "            pipeline(padded, s, threads, cap, &mut sink, scratch, carry, stats)",
        "            pipeline(\n                padded, s, threads, cap, &mut sink, scratch, carry, stats, sched, probe,\n            )",
    ),
    (
        "    stats: &mut Stats,\n) -> Result<(), Err> {\n    let n = s.len() - 1;",
        "    stats: &mut Stats,\n    sched: Sched,\n    probe: Option<&Probe>,\n) -> Result<(), Err> {\n    let n = s.len() - 1;",
    ),
    (
        "        recoveries: 0,\n    });\n    let cv = Condvar::new();\n",
        """        recoveries: 0,
        idle: 0,
        writer_idle: false,
        closed: false,
    });
    // The workers wait on `cv`. So does the writer as M3a has it, and with targeted wakeups on its own.
    let (cv, own) = (Condvar::new(), Condvar::new());
    let targeted = sched.targeted;
    let cv_write = if targeted { &own } else { &cv };
    let sleepers = |st: &State| st.idle + usize::from(st.writer_idle);
    let all = |sleepers| {
        if let Some(p) = probe {
            p.broadcast(sleepers);
        }
        cv.notify_all();
        if targeted {
            own.notify_all();
        }
    };
    let one = |cv: &Condvar| {
        if let Some(p) = probe {
            p.one();
        }
        cv.notify_one();
    };
    Probe::phase(probe, "find");
""",
    ),
    (
        "    let take = || {\n        let mut st = shared.lock().unwrap();\n        loop {\n            let further",
        """    //
    // Targeted, whoever takes a job wakes one more worker if another job is ready. No job is then left
    // to a sleeper: a job becomes ready only by a worker, which comes here next, or by the writer, which
    // wakes one itself.
    let take = || {
        let mut st = Probe::lock(probe, &shared);
        let mut woken = None;
        let pass_on = |st: std::sync::MutexGuard<State>, work| {
            let more = targeted && st.idle > 0 && st.runnable(n, cap);
            drop(st);
            if more {
                one(&cv);
            }
            work
        };
        loop {
            let further""",
    ),
    (
        "                cv.notify_all();\n                return Work::Done;",
        "                all(sleepers(&st));\n                return Work::Done;",
    ),
    (
        "                cv.notify_all();\n                return Work::GoOn(slot, stop);",
        "                if !targeted {\n                    all(sleepers(&st));\n                }\n                return pass_on(st, Work::GoOn(slot, stop));",
    ),
    (
        "                    return Work::Replay(st.replays.pop_front().unwrap(), out);",
        "                    let r = st.replays.pop_front().unwrap();\n                    return pass_on(st, Work::Replay(r, out));",
    ),
    (
        "                    return Work::Start(s[k], s[k + 1], slot);",
        "                    return pass_on(st, Work::Start(s[k], s[k + 1], slot));",
    ),
    (
        "            if st.finished(cap) {\n                return Work::Done;\n            }\n            st = cv.wait(st).unwrap();\n",
        """            if st.finished(cap) {
                if targeted && !std::mem::replace(&mut st.closed, true) {
                    all(sleepers(&st));
                }
                return Work::Done;
            }
            if let Some(p) = probe {
                p.sleep(woken);
            }
            st.idle += 1;
            st = cv.wait(st).unwrap();
            st.idle -= 1;
            woken = probe.map(|p| p.now());
""",
    ),
    (
        "    let worker = || {\n        let alarm = Alarm(&shared, &cv);\n        loop {\n            match take() {",
        """    let ids = AtomicUsize::new(0);
    let worker = || {
        let alarm = Alarm(&shared, &cv, &own);
        let id = ids.fetch_add(1, Ordering::Relaxed);
        loop {
            let work = take();
            let t0 = probe.map(|p| p.now());
            let mut write = false;
            let st = match work {""",
    ),
    (
        "                    let r = slot.go_on(padded, stop);\n                    let mut st = shared.lock().unwrap();",
        "                    let r = slot.go_on(padded, stop);\n                    Probe::end(probe, Kind::GoOn, 0, id, t0);\n                    let mut st = Probe::lock(probe, &shared);",
    ),
    (
        "                        Err(e) => st.fatal = Some(e),\n                    }\n                }\n                Work::Replay(r, mut out) => {",
        "                        Err(e) => st.fatal = Some(e),\n                    }\n                    st\n                }\n                Work::Replay(r, mut out) => {",
    ),
    (
        "                        &mut out[..len],\n                    );\n                    let mut st = shared.lock().unwrap();",
        "                        &mut out[..len],\n                    );\n                    Probe::end(probe, Kind::Replay, r.seq, id, t0);\n                    let mut st = Probe::lock(probe, &shared);",
    ),
    (
        "                        Err(e) => st.fatal = Some(e),\n                    }\n                }\n                Work::Start(start, stop, mut slot) => {",
        "                        Err(e) => st.fatal = Some(e),\n                    }\n                    write = targeted && st.writer_idle && r.seq == st.written;\n                    st\n                }\n                Work::Start(start, stop, mut slot) => {",
    ),
    (
        "                    let r = slot.start(padded, start, stop);\n                    let mut st = shared.lock().unwrap();",
        "                    let r = slot.start(padded, start, stop);\n                    Probe::end(probe, Kind::Pass1, start, id, t0);\n                    let mut st = Probe::lock(probe, &shared);",
    ),
    (
        "                        (None, _) => st.slots.push(slot),\n                    }\n                }\n            }\n            cv.notify_all();\n",
        "                        (None, _) => st.slots.push(slot),\n                    }\n                    st\n                }\n            };\n            // (targeted, this worker looks for the next job itself)\n            let (asleep, broadcast) = (sleepers(&st), !targeted || st.fatal.is_some());\n            drop(st);\n            if broadcast {\n                all(asleep);\n            } else if write {\n                one(&own);\n            }\n",
    ),
    (
        "        let alarm = Alarm(&shared, &cv);\n        // The system",
        "        let alarm = Alarm(&shared, &cv, &own);\n        // A chunk is in pass 1 or in replay, never in both, so at most `n` workers have a job at once.\n        let most = if sched.cap_workers { n } else { usize::MAX };\n        // The system",
    ),
    ("        let started = (0..threads.min(cap))", "        let started = (0..threads.min(cap).min(most))"),
    (
        "        loop {\n            let mut st = shared.lock().unwrap();\n            let mut job = loop {\n                if st.fatal.is_some() || st.finished(cap) {\n",
        """        loop {
            let mut st = shared.lock().unwrap();
            let mut woken = None;
            let mut job = loop {
                if st.fatal.is_some() || st.finished(cap) {
                    if targeted && !std::mem::replace(&mut st.closed, true) {
                        all(sleepers(&st));
                    }
""",
    ),
    (
        "                    break job;\n                }\n                st = cv.wait(st).unwrap();\n",
        """                    break job;
                }
                if let Some(p) = probe {
                    p.writer_sleep(woken);
                }
                st.writer_idle = true;
                st = cv_write.wait(st).unwrap();
                st.writer_idle = false;
                woken = probe.map(|p| p.now());
""",
    ),
    (
        "            job.out.clear(); // (as M3a does, so the next chunk in it is zeroed first)\n",
        "            if !sched.keep_len {\n                job.out.clear(); // (as M3a does, so the next chunk in it is zeroed first)\n            }\n",
    ),
    (
        "                st.outs.push(job.out);\n            }\n            cv.notify_all();\n",
        """                st.outs.push(job.out);
            }
            if !targeted || st.fatal.is_some() {
                all(sleepers(&st));
            } else if st.idle > 0 && st.runnable(n, cap) {
                drop(st);
                one(&cv);
            }
""",
    ),
    (
        "use std::sync::{Condvar, Mutex};\n",
        "use std::sync::atomic::{AtomicUsize, Ordering};\nuse std::sync::{Condvar, Mutex};\n",
    ),
    # the worker-panic test, on every setting
    (
        "        for threads in [1, 2, 4, 10] {\n",
        """        for (threads, b) in [1, 2, 4, 10].into_iter().flat_map(|t| (0..8).map(move |b| (t, b))) {
            let sched = Sched {
                cap_workers: b & 1 > 0,
                targeted: b & 2 > 0,
                keep_len: b & 4 > 0,
            };
""",
    ),
    (
        "                    Repairs::default(),\n                )\n                .map(|_| out)",
        "                    Repairs::default(),\n                    sched,\n                    None,\n                )\n                .map(|_| out)",
    ),
]

FRESH = [
    ("use crate::tokens::", "use crate::sched::{Kind, Probe};\nuse crate::tokens::"),
    (
        "    repairs: Repairs,\n) -> Result<(Vec<u8>, Stats), Err> {",
        "    repairs: Repairs,\n    probe: Option<&Probe>,\n) -> Result<(Vec<u8>, Stats), Err> {",
    ),
    (
        "            padded, s, threads, repairs, &mut one, &mut out, carry, stats,\n",
        "            padded, s, threads, repairs, &mut one, &mut out, carry, stats, probe,\n",
    ),
    (
        "    results: &mut [Option<Result<Chunk, Err>>],\n) {",
        "    results: &mut [Option<Result<Chunk, Err>>],\n    probe: Option<&Probe>,\n) {",
    ),
    (
        "    crate::on_threads(threads.min(n - first), || {\n",
        "    let ids = AtomicUsize::new(0);\n    crate::on_threads(threads.min(n - first), || {\n        let id = ids.fetch_add(1, Ordering::Relaxed);\n",
    ),
    (
        "            let c = p.chunk(padded, s, k);\n            if ends(&c) {",
        "            let t0 = probe.map(|p| p.now());\n            let c = p.chunk(padded, s, k);\n            Probe::end(probe, Kind::Pass1, k as u64, id, t0);\n            if ends(&c) {",
    ),
    (
        "    stats: &mut Stats,\n) -> Result<(), Err> {",
        '    stats: &mut Stats,\n    probe: Option<&Probe>,\n) -> Result<(), Err> {\n    Probe::phase(probe, "find");',
    ),
    (
        "        one,\n        &mut results,\n    );\n",
        '        one,\n        &mut results,\n        probe,\n    );\n    Probe::phase(probe, "pass1");\n',
    ),
    (
        "            pass1(padded, s, k, threads, repairs, false, one, &mut results);",
        "            pass1(\n                padded,\n                s,\n                k,\n                threads,\n                repairs,\n                false,\n                one,\n                &mut results,\n                probe,\n            );",
    ),
    (
        "    let mut crcs: Vec<Result<u32, Err>>",
        '    Probe::phase(probe, "chain");\n    let mut crcs: Vec<Result<u32, Err>>',
    ),
    (
        "        crate::on_threads(threads.min(count), || loop {\n",
        "        let ids = AtomicUsize::new(0);\n        crate::on_threads(threads.min(count), || loop {\n",
    ),
    (
        "            let mut slot = slots[m].lock().unwrap();\n",
        "            let t0 = probe.map(|p| p.now());\n            let mut slot = slots[m].lock().unwrap();\n",
    ),
    (
        "            if crc.is_err() {",
        "            Probe::end(probe, Kind::Replay, m as u64, ids.fetch_add(1, Ordering::Relaxed), t0);\n            if crc.is_err() {",
    ),
    ("    for (crc, c) in crcs", '    Probe::phase(probe, "replay");\n    for (crc, c) in crcs'),
]

out = {"lib.rs": edit("lib.rs", LIB), "stream.rs": edit("stream.rs", STREAM), "fresh.rs": edit("fresh.rs", FRESH)}
for name, text in out.items():
    text = subprocess.run(
        ["rustfmt", "--edition", "2021"], input=text, check=True, capture_output=True, text=True
    ).stdout
    path = os.path.join(HERE, "src", name)
    if "--check" in sys.argv:
        with open(path) as f:
            if f.read() != text:
                sys.exit(f"derive: src/{name} is not what the edits give")
    else:
        with open(path, "w") as f:
            f.write(text)
