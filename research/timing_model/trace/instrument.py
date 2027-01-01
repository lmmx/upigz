#!/usr/bin/env python3
"""Make a traced copy of a published upigz crate.

    python3 -I instrument.py CRATE.tar.gz OUT_DIR [--sha256 HEX] [--counters]

The crate is the one on crates.io, checked by its digest. Each change below is an exact piece of its
source and what replaces it. One that isn't found exactly as often as expected stops the build, so a
new release can't be traced by a patch that no longer fits it. No change touches what is decoded or in
what order: they only read the clock. `probe.rs` also gets copies of three kernels with parts taken out.
"""

import argparse
import hashlib
import io
import re
import shutil
import sys
import tarfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SHA256 = {
    "0.1.5": "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197",
    "0.1.6": "df442cc0bda43ff5fde38fe1604db75a95425232caf95863a9c192aae2febacb",
    "0.1.8": "9c9cbf9a81ad4578015e7ad456f9527aa665a775c60b1cf68b3e3ac2d156bf27",
}
T = "super::trace"

COMMIT_OLD = "let further = if st.fatal.is_none() {"
TAKE_OLD = "let mut st = shared.lock().unwrap();\n{pad}loop {{"

# (file, what is there, what goes in, how many times it is there)
PATCHES = [
    ("lib.rs", "mod decode;", "pub mod decode;", 1),
    (
        "decode/mod.rs",
        "mod direct;",
        "pub mod trace;\npub mod pmc;\npub mod probe;\nmod direct;",
        1,
    ),
    # ---------------------------------------------------------------- the search for block starts
    (
        "decode/mod.rs",
        "            let starts = searches\n",
        f"            let t_find = trace::begin();\n            let starts = searches\n",
        1,
    ),
    (
        "decode/mod.rs",
        "            stats.chunks_found += starts.len() - 1;",
        "            trace::end(trace::FINDALL, starts.len() as u64 - 1, t_find, [0; 4]);\n"
        "            stats.chunks_found += starts.len() - 1;",
        1,
    ),
    (
        "decode/finder.rs",
        "                let mut dec = Decoder;\n                loop {\n"
        "                    let k = next.fetch_add(1, Ordering::Relaxed);\n"
        "                    if k >= n || several.load(Ordering::Relaxed) {\n"
        "                        break;\n                    }\n"
        "                    if one_member && self.another_member(k) {\n",
        "                let mut dec = Decoder;\n                let life = super::trace::begin_life();\n"
        "                let _life = Life(life);\n                loop {\n"
        "                    let k = next.fetch_add(1, Ordering::Relaxed);\n"
        "                    if k >= n || several.load(Ordering::Relaxed) {\n"
        "                        break;\n                    }\n"
        "                    let t_member = super::trace::begin();\n"
        "                    let more = one_member && self.another_member(k);\n"
        "                    if one_member {\n"
        "                        super::trace::end(super::trace::MEMBER, k as u64, t_member, [self.chunk as u64, 0, 0, 0]);\n"
        "                    }\n"
        "                    if more {\n",
        1,
    ),
    (
        "decode/finder.rs",
        "                    if let Some(at) = find(&mut dec, k) {\n"
        "                        found[k].store(at, Ordering::Relaxed);\n"
        "                    }\n",
        "                    let t_find = super::trace::begin();\n"
        "                    let hit = find(&mut dec, k);\n"
        "                    let from = ((self.start / 8) as usize + k * self.chunk) as u64 * 8;\n"
        "                    let scanned = hit.map_or(self.chunk as u64 * 8, |at| at - from);\n"
        "                    super::trace::end(super::trace::FIND, k as u64, t_find, [scanned, 0, 0, 0]);\n"
        "                    if let Some(at) = hit {\n"
        "                        found[k].store(at, Ordering::Relaxed);\n"
        "                    }\n",
        1,
    ),
    (
        "decode/finder.rs",
        "/// A stretch's search intervals.",
        "/// A searching thread's span, and its events handed over when it ends.\n"
        "struct Life(super::trace::Begun);\n"
        "impl Drop for Life {\n    fn drop(&mut self) {\n"
        "        super::trace::end(super::trace::LIFE, 0, self.0, [0; 4]);\n"
        "        super::trace::flush();\n    }\n}\n\n"
        "/// A stretch's search intervals.",
        1,
    ),
    # ---------------------------------------------------------------- pass 1
    (
        "decode/tokens.rs",
        "                self.tables_opt(&mut b, t)?;\n",
        "                let t_tables = super::trace::now();\n"
        "                self.tables_opt(&mut b, t)?;\n"
        "                super::trace::add(super::trace::A_TABLES, t_tables);\n",
        1,
    ),
    (
        "decode/tokens.rs",
        "                ring.push_stored(src);\n",
        "                ring.push_stored(src);\n                super::trace::add_stored(src.len());\n",
        1,
    ),
    # ---------------------------------------------------------------- pass 2
    (
        "decode/replay.rs",
        "            h.update(&out[hashed..o]);\n            hashed = o;\n",
        "            let t_crc = super::trace::now();\n"
        "            h.update(&out[hashed..o]);\n            hashed = o;\n"
        "            super::trace::add(super::trace::A_CRC, t_crc);\n",
        2,
    ),
    (
        "decode/replay.rs",
        "                h.update(&out[hashed..o]);\n                hashed = o;\n",
        "                let t_crc = super::trace::now();\n"
        "                h.update(&out[hashed..o]);\n                hashed = o;\n"
        "                super::trace::add(super::trace::A_CRC, t_crc);\n",
        1,
    ),
    (
        "decode/replay.rs",
        "    if hashed < o {\n        h.update(&out[hashed..o]);\n    }\n",
        "    if hashed < o {\n        let t_crc = super::trace::now();\n"
        "        h.update(&out[hashed..o]);\n"
        "        super::trace::add(super::trace::A_CRC, t_crc);\n    }\n",
        1,
    ),
    (
        "decode/replay.rs",
        '    h.update(chunk);\n    sink.write_all(chunk).map_err(|_| "sink write failed")?;\n'
        "    *emitted += cur - WINDOW;\n    buf.copy_within(cur - WINDOW..cur, 0);\n",
        "    let t0 = super::trace::now();\n    h.update(chunk);\n"
        "    super::trace::add(super::trace::A_CRC, t0);\n"
        "    let t0 = super::trace::now();\n"
        '    sink.write_all(chunk).map_err(|_| "sink write failed")?;\n'
        "    super::trace::add(super::trace::A_WRITE, t0);\n"
        "    *emitted += cur - WINDOW;\n    let t0 = super::trace::now();\n"
        "    buf.copy_within(cur - WINDOW..cur, 0);\n"
        "    super::trace::add(super::trace::A_REWIND, t0);\n",
        1,
    ),
    (
        "decode/replay.rs",
        '        h.update(tail);\n        sink.write_all(tail).map_err(|_| "sink write failed")?;\n',
        "        let t0 = super::trace::now();\n        h.update(tail);\n"
        "        super::trace::add(super::trace::A_CRC, t0);\n"
        "        let t0 = super::trace::now();\n"
        '        sink.write_all(tail).map_err(|_| "sink write failed")?;\n'
        "        super::trace::add(super::trace::A_WRITE, t0);\n",
        1,
    ),
]

# ---------------------------------------------------------------- the one-pass decoder


def direct(src):
    """Its checksums, writes, moves and tables, wherever they are. The counts are fixed."""

    def sub(pattern, new, count):
        nonlocal src
        src, n = re.subn(pattern, new, src, flags=re.M)
        if n != count:
            sys.exit(f"direct.rs: {pattern!r} is there {n} times, not {count}")

    def timed(share, body):
        return (
            r"\1{ let t0 = super::trace::now();"
            + body
            + rf" super::trace::add(super::trace::{share}, t0); }}"
        )

    head, mark, tail = src.partition("/// Direct single-worker bounded-streaming decoder")
    if not mark:
        sys.exit("direct.rs: the decoders have moved")
    src = tail
    sub(
        r"^( *)(crc\.update\(&(?:st\.buf|out(?:\.bytes\(\))?)\[\w+\.\.o\]\);)$",
        timed("A_CRC", r" \2"),
        DIRECT["crc"],
    )
    sub(
        r"^( *)(sink\.write_all\(&st\.buf\[WINDOW\.\.o\]\))\n *(\.map_err\(\|_\| \"sink write failed\"\)\?;)$",
        timed("A_WRITE", r" \2\3"),
        DIRECT["write"],
    )
    sub(
        r"^( *)(st\.buf\.copy_within\(o - h\.\.o, WINDOW - h\);)$",
        timed("A_REWIND", r" \2"),
        DIRECT["rewind"],
    )
    sub(
        r"^( *)(st\.tables_opt\(&mut b, t\)(?:\n *\.map_err\(super::super::Error::Invalid\))?\?;)$",
        timed("A_TABLES", r" \2"),
        DIRECT["tables"],
    )
    return head + mark + src


DIRECT = {"crc": 0, "write": 0, "rewind": 0, "tables": 0}  # (set by main, per version)
DIRECT_COUNTS = {v: {"crc": 14, "write": 8, "rewind": 4, "tables": 4} for v in ("0.1.5", "0.1.6", "0.1.8")}


def split_tests(src):
    """A file's code, and its tests."""
    got = re.split(r"(#\[cfg\(test\)\]\n(?:pub\(super\) )?mod tests \{)", src, maxsplit=1)
    return got if len(got) == 3 else (src, "", "")


def span(name, stage, sig_end, body_indent="    "):
    return name, stage, sig_end, body_indent


def pipeline(src, fresh):
    """The schedulers: every lock, wait, hand-over and piece of work on the timeline."""
    who = "fresh.rs" if fresh else "stream.rs"

    def sub(old, new, count=1):
        nonlocal src
        n = src.count(old)
        if n != count:
            sys.exit(f"{who}: this is there {n} times, not {count}:\n{old}")
        src = src.replace(old, new)

    code, mark, tests = split_tests(src)
    src = code
    p = "    " if fresh else ""  # (fresh.rs's pipeline is one level deeper)
    w = "            " + p
    # The queue: the lock, the hand-over under it, and the wait
    sub(
        f"{'        ' + p}let mut st = shared.lock().unwrap();\n{'        ' + p}loop {{\n",
        f"{'        ' + p}let t_lock = {T}::begin();\n"
        f"{'        ' + p}let mut st = (shared.lock()).unwrap();\n"
        f"{'        ' + p}{T}::end({T}::LOCK, 0, t_lock, [0; 4]);\n{'        ' + p}loop {{\n",
    )
    call = "st.drain(s)" if fresh else "st.drain(s, tok_cap, chunk)"
    sub(
        f"{w}let further = if st.fatal.is_none() {{\n{w}    {call}\n{w}}} else {{\n{w}    None\n{w}}};\n",
        f"{w}let (t_commit, seq_was) = ({T}::begin(), st.seq);\n"
        f"{w}let further = if st.fatal.is_none() {{\n{w}    {call}\n{w}}} else {{\n{w}    None\n{w}}};\n"
        f"{w}if st.seq > seq_was {{\n"
        f"{w}    {T}::end({T}::COMMIT, seq_was, t_commit, [st.seq - seq_was, 0, 0, 0]);\n{w}}}\n",
    )
    outputs = "0" if fresh else "st.outs_in_flight as u64"
    full = "false" if fresh else "!st.replays.is_empty()"
    sub(
        f"{w}st = cv.wait(st).unwrap();\n{'        ' + p}}}\n{'    ' + p}}};\n",
        f"{w}let why = if {full} {{\n{w}    {T}::WHY_OUTPUTS\n"
        f"{w}}} else if !st.dispatched && st.next < n {{\n{w}    {T}::WHY_TOKENS\n"
        f"{w}}} else {{\n{w}    {T}::WHY_DRAINED\n{w}}};\n"
        f"{w}let aux = [why, st.replays.len() as u64, {outputs}, st.toks_in_flight as u64];\n"
        f"{w}let t_wait = {T}::begin();\n{w}st = cv.wait(st).unwrap();\n"
        f"{w}{T}::end({T}::WAIT, 0, t_wait, aux);\n{'        ' + p}}}\n{'    ' + p}}};\n",
    )
    # A worker's life
    sub(
        f"{'    ' + p}let worker = || {{\n",
        f"{'    ' + p}let worker = || {{\n{'        ' + p}let t_life = {T}::begin_life();\n",
    )
    sub(
        "alarm.disarm();\n" + w + "        break;\n",
        "alarm.disarm();\n"
        + w
        + f"        {T}::end({T}::LIFE, 1, t_life, [0; 4]);\n"
        + w
        + f"        {T}::flush();\n"
        + w
        + "        break;\n",
    )
    # Pass 1, first time and further
    for call_, indent in (
        ("p1.go_on(padded, stop, &mut c.tok, &mut c.phi)", None),
        ("p1.start(padded, start, stop, &mut tok, &mut phi)", None),
    ):
        tok = "c.tok" if "go_on" in call_ else "tok"
        at = "c.tok.end_bitpos" if "go_on" in call_ else "start"
        sub(
            call_,
            f"{{ let at = {at}; let t0 = {T}::begin(); let r = {call_}; let a = {T}::shares();"
            f" {T}::end({T}::PASS1, at, t0, [a[{T}::A_TABLES], {tok}.lits.len() as u64, {tok}.cmds.len() as u64, {tok}.out_len as u64]); r }}",
        )
    # After each piece of work, the lock again
    sub(
        "let mut st = shared.lock().unwrap();\n",
        f"let t_lock = {T}::begin(); let mut st = shared.lock().unwrap(); {T}::end({T}::LOCK, 1, t_lock, [0; 4]);\n",
        LOCKS[who],
    )
    if fresh:
        sub(
            "let crc = replay(&r.tok, &r.window, r.hist, dst);",
            f"let t0 = {T}::begin(); let crc = replay(&r.tok, &r.window, r.hist, dst);"
            f" {T}::end({T}::REPLAY, r.seq, t0, [{T}::shares()[{T}::A_CRC], 0, 0, len as u64]);",
        )
        sub(
            "                    match try_alloc_zeroed(hint) {",
            f"                    let t0 = {T}::begin();\n                    let got = try_alloc_zeroed(hint);\n"
            f"                    {T}::end({T}::ALLOC, 0, t0, [hint as u64, 0, 0, 0]);\n                    match got {{",
        )
        sub(
            "        std::thread::scope(|sc| {\n            let helpers = threads.min(tok_cap).min(n).saturating_sub(1);\n",
            f"        let t_join = std::cell::Cell::new(None);\n        std::thread::scope(|sc| {{\n"
            f"            let helpers = threads.min(tok_cap).min(n).saturating_sub(1);\n            let t_spawn = {T}::begin();\n",
        )
        sub(
            "            worker();\n        });\n",
            f"            {T}::end({T}::SPAWN, helpers as u64, t_spawn, [0; 4]);\n            worker();\n"
            f"            t_join.set(Some({T}::begin()));\n        }});\n"
            f"        if let Some(t) = t_join.get() {{\n            {T}::end({T}::JOIN, 1, t, [0; 4]);\n        }}\n"
            f"        let t_trim = {T}::begin();\n",
        )
        sub(
            "    scratch.windows = windows;\n    if let Some(fatal) = fatal {",
            f"    scratch.windows = windows;\n    {T}::end({T}::TRIM, 0, t_trim, [0; 4]);\n    if let Some(fatal) = fatal {{",
        )
        sub(
            "    let (fatal, kept, recoveries, direct_len, spills, p1s, phis, toks, windows) = {\n",
            f"    let t_trim;\n    let (fatal, kept, recoveries, direct_len, spills, p1s, phis, toks, windows) = {{\n",
        )
        src = src.replace(
            f"        let t_trim = {T}::begin();\n", f"        t_trim = {T}::begin();\n"
        )
        sub(
            "                match decode_direct_stretch(\n",
            f"                let t0 = {T}::begin();\n                let did = decode_direct_stretch(\n",
        )
        sub(
            "                    carry,\n                ) {\n                    Ok(()) => {",
            f"                    carry,\n                );\n                let a = {T}::shares();\n"
            f"                {T}::end({T}::DIRECT, 0, t0, [a[1], a[2], a[3], a[0]]);\n"
            "                match did {\n                    Ok(()) => {",
        )
    else:
        sub(
            "                    let prepared = if out.len() >= len {",
            f"                    let t0 = {T}::begin();\n                    let prepared = if out.len() >= len {{",
        )
        sub(
            "                    let crc = match prepared {\n"
            "                        Ok(()) => replay(&r.tok, &r.window, r.hist, &mut out[..len]),\n"
            "                        Err(e) => Err(e),\n                    };\n",
            f"                    let t_ready = {T}::now();\n"
            "                    let crc = match prepared {\n"
            "                        Ok(()) => replay(&r.tok, &r.window, r.hist, &mut out[..len]),\n"
            "                        Err(e) => Err(e),\n                    };\n"
            f"                    let replay_ns = {T}::now() - t_ready;\n"
            f"                    {T}::end({T}::REPLAY, r.seq, t0, [{T}::shares()[{T}::A_CRC], replay_ns, 0, len as u64]);\n",
        )
        sub(
            "                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);\n",
            f"                    let t0 = {T}::begin();\n"
            "                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);\n"
            f"                    let a = {T}::shares();\n"
            f"                    {T}::end({T}::HEAD, r.seq, t0, [a[1], a[2], a[3], len as u64]);\n",
        )
        sub(
            "                    let wrote = sink.write_all(&job.out[..job.len]);\n",
            f"                    let t0 = {T}::begin();\n"
            "                    let wrote = sink.write_all(&job.out[..job.len]);\n"
            f"                    {T}::end({T}::WRITE, job.seq, t0, [job.len as u64, 0, 0, 0]);\n",
        )
        sub(
            "                    st = cv.wait(st).unwrap();\n                }\n            };\n            match task {",
            f"                    let aux = [{T}::WHY_IN_ORDER, st.replays.len() as u64, st.outs_in_flight as u64, st.toks_in_flight as u64];\n"
            f"                    let t_wait = {T}::begin();\n                    st = cv.wait(st).unwrap();\n"
            f"                    {T}::end({T}::WAIT, 1, t_wait, aux);\n                }}\n            }};\n            match task {{",
        )
        sub(
            "    std::thread::scope(|sc| {\n        let alarm = Alarm(&shared, &cv);\n",
            f"    {T}::end({T}::ALLOC, 1, t_queues, [0; 4]);\n    let t_join = std::cell::Cell::new(None);\n"
            f"    std::thread::scope(|sc| {{\n        let alarm = Alarm(&shared, &cv);\n        let t_spawn = {T}::begin();\n",
        )
        sub(
            "            .count();\n        if started == 0 {",
            f"            .count();\n        {T}::end({T}::SPAWN, started as u64, t_spawn, [0; 4]);\n        if started == 0 {{",
        )
        sub(
            "                CallerTask::Done => {\n                    alarm.disarm();\n",
            f"                CallerTask::Done => {{\n                    alarm.disarm();\n                    t_join.set(Some({T}::begin()));\n",
        )
        sub(
            "    let mut st = shared.into_inner().unwrap();\n",
            f"    if let Some(t) = t_join.get() {{\n        {T}::end({T}::JOIN, 1, t, [0; 4]);\n    }}\n"
            f"    let t_trim = {T}::begin();\n    let mut st = shared.into_inner().unwrap();\n",
        )
        sub(
            "    scratch.head_buf = head_buf;\n",
            f"    scratch.head_buf = head_buf;\n    {T}::end({T}::TRIM, 0, t_trim, [0; 4]);\n",
        )
        sub(
            "    let n = s.len() - 1;\n    // Decoupled pool bounds",
            f"    let t_queues = {T}::begin();\n    let n = s.len() - 1;\n    // Decoupled pool bounds",
        )
        sub(
            "    decode_direct_stretch_to(padded, len, s[0], s[1], sink, &mut scratch.direct, carry)?;\n",
            f"    let t0 = {T}::begin();\n"
            "    decode_direct_stretch_to(padded, len, s[0], s[1], sink, &mut scratch.direct, carry)?;\n"
            f"    let a = {T}::shares();\n    {T}::end({T}::DIRECT, 0, t0, [a[1], a[2], a[3], a[0]]);\n",
        )
    return src + mark + tests


def lead(src):
    """0.1.8's two workers: this thread at the front, and one helper. A piece is named by the bit where it starts
    (a first pass, a direct decode) or where its chunk ends (a replay)."""
    code, mark, tests = split_tests(src)

    def sub(old, new, count=1):
        nonlocal code
        if code.count(old) != count:
            sys.exit(f"lead.rs: this is there {code.count(old)} times, not {count}:\n{old}")
        code = code.replace(old, new)

    sub("    let _ends = Ends(shared, |st| st.alone = true);\n",
        f"    let _ends = Ends(shared, |st| st.alone = true);\n    let t_life = {T}::begin_life();\n")
    sub("            } else if st.ended {\n                return;\n",
        f"            }} else if st.ended {{\n                drop(st);\n                {T}::end({T}::LIFE, 1, t_life, [0; 4]);\n"
        f"                {T}::flush();\n                return;\n")
    sub("                st = shared.wait(st);\n",
        f"                let t_wait = {T}::begin();\n                st = shared.wait(st);\n"
        f"                {T}::end({T}::WAIT, 0, t_wait, [{T}::WHY_FRONT, 0, 0, 0]);\n")
    sub("        Ok(self.wait(st))\n",
        f"        let t_wait = {T}::begin();\n        let st = self.wait(st);\n"
        f"        {T}::end({T}::WAIT, 1, t_wait, [{T}::WHY_IN_ORDER, 0, 0, 0]);\n        Ok(st)\n")
    sub("let crc = r.run();",
        f"let (t0, end, len) = ({T}::begin(), r.tok.end_bitpos, r.out.len() as u64); let crc = r.run();"
        f" {T}::end({T}::REPLAY, end, t0, [{T}::shares()[{T}::A_CRC], 0, 0, len]);", 2)
    sub("    p1.start(padded, from, stop, &mut tok, &mut phi)?;\n",
        f"    let t0 = {T}::begin();\n    let r = p1.start(padded, from, stop, &mut tok, &mut phi);\n    let a = {T}::shares();\n"
        f"    {T}::end({T}::PASS1, from, t0, [a[{T}::A_TABLES], tok.lits.len() as u64, tok.cmds.len() as u64, tok.out_len as u64]);\n    r?;\n")
    sub("            _ => front\n                .direct(s[k], scratch, carry)\n"
        "                .map_err(|e| first_error(e, padded, carry.at, s[k]))?,\n",
        f"            _ => {{\n                let (at, t0) = (carry.at, {T}::begin());\n"
        f"                let r = front.direct(s[k], scratch, carry);\n                let a = {T}::shares();\n"
        f"                {T}::end({T}::DIRECT, at, t0, [a[1], a[2], a[3], a[0]]);\n"
        "                r.map_err(|e| first_error(e, padded, carry.at, s[k]))?;\n            }\n")
    sub("    let (window, hist) = carry.try_pass(&phi, &tok, spare)?;\n",
        f"    let t_commit = {T}::begin();\n    let (window, hist) = carry.try_pass(&phi, &tok, spare)?;\n")
    sub("    let Some(out) = place else {\n        let crc = front.replay(&tok, &window, hist)?;\n",
        f"    {T}::end({T}::COMMIT, 0, t_commit, [1, 0, 0, 0]);\n    let Some(out) = place else {{\n"
        f"        let t0 = {T}::begin();\n        let crc = front.replay(&tok, &window, hist)?;\n        let a = {T}::shares();\n"
        f"        let stage = if a[{T}::A_WRITE] > 0 {{ {T}::HEAD }} else {{ {T}::REPLAY }};\n"
        f"        {T}::end(stage, tok.end_bitpos, t0, [a[1], a[2] * u64::from(stage == {T}::HEAD), a[3], tok.out_len as u64]);\n")
    sub("    let result = std::thread::scope(|sc| {\n        let _ends = Ends(&shared, |st| st.ended = true);\n",
        f"    let t_join = std::cell::Cell::new(None);\n    let result = std::thread::scope(|sc| {{\n"
        f"        let _ends = Ends(&shared, |st| st.ended = true);\n        let t_spawn = {T}::begin();\n")
    sub("        let mut before = Vec::new();\n",
        f"        {T}::end({T}::SPAWN, 1, t_spawn, [0; 4]);\n        let mut before = Vec::new();\n")
    sub("        finish(&shared, before, carry)?;\n        result\n    });\n",
        f"        finish(&shared, before, carry)?;\n        t_join.set(Some({T}::begin()));\n        result\n    }});\n"
        f"    if let Some(t) = t_join.get() {{\n        {T}::end({T}::JOIN, 1, t, [0; 4]);\n    }}\n    let t_trim = {T}::begin();\n")
    sub("    scratch.p1s.extend(p1);\n    result\n",
        f"    scratch.p1s.extend(p1);\n    {T}::end({T}::TRIM, 0, t_trim, [0; 4]);\n    result\n")
    return code + mark + tests


LOCKS = {}
LOCK_COUNTS = {v: {"stream.rs": 6, "fresh.rs": 5} for v in ("0.1.5", "0.1.6", "0.1.8")}


def lib(src):
    """The one-thread calls, which have no scheduler to put them on the timeline."""

    def sub(old, new):
        nonlocal src
        if src.count(old) != 1:
            sys.exit(f"lib.rs: not there once:\n{old}")
        src = src.replace(old, new)

    t = "decode::trace"
    done = f"let a = {t}::shares(); {t}::end({t}::DIRECT, 0, t0, [a[1], a[2], a[3], a[0]]);"
    sub(
        "            return decode::decode_direct_vec(\n                &input.padded,\n"
        "                input.len(),\n                self.scratch.direct_mut(),\n            );\n",
        f"            let t0 = {t}::begin();\n            let r = decode::decode_direct_vec(\n"
        "                &input.padded,\n                input.len(),\n                self.scratch.direct_mut(),\n            );\n"
        f"            {done}\n            return r;\n",
    )
    sub(
        "            let result = decode::decode_direct_to(\n",
        f"            let t0 = {t}::begin();\n            let result = decode::decode_direct_to(\n",
    )
    sub(
        "            return match (result, sink.failed) {\n",
        f"            {done}\n            return match (result, sink.failed) {{\n",
    )
    return src


# ---------------------------------------------------------------- kernels with parts taken out


def function(src, start):
    """The text of one item, from `start` to its closing brace at the same indent."""
    i = src.index(start)
    indent = re.match(r" *", src[src.rindex("\n", 0, i) + 1 :])[0]
    j = src.index(f"\n{indent}}}\n", i) + len(indent) + 3
    return src[i:j]


def without(text, parts):
    for pattern, new, at_least in parts:
        text, n = re.subn(pattern, new, text, flags=re.S | re.M)
        if n < at_least:
            sys.exit(f"a probe kernel: {pattern!r} is there {n} times, not {at_least}")
    return text


NO_TOKENS = [
    (r"^ *lits\.push\(l\);\n", "", 5),
    (r"cmds\.push\(\(lit_run << 23\).*?\);\n", "std::hint::black_box(len);\n", 2),
]
NO_RING = [
    (r"^ *buf\[o\] = l as u16;\n", "", 5),
    (r"^ *super::replay::copy_groups::<u16, 16>\(buf, o, len, dst\);\n", "", 1),
    (r"for t in o\.\.o \+ len \{\n *buf\[t\] = buf\[t - dst\];\n *\}\n", "", 1),
    (r"^ *buf\.copy_within\(o - WINDOW\.\.o, 0\);\n", "", 2),
]
NO_CRC = [
    (
        r"^ *let t_crc = [^\n]*\n *h\.update\([^\n]*\n( *hashed = o;\n)? *super::trace::add[^\n]*\n",
        r"\1",
        4,
    )
]
NO_MATCH = [(r"^ *copy_groups::<u8, 32>\(out, o, len, dist\);\n", "", 1)]


def probes(out):
    """Pass 1 and pass 2 again, less one part of their work, for probe.rs to time side by side."""
    tokens = out / "src/decode/tokens.rs"
    src = tokens.read_text()
    body = function(src, "#[inline(never)]\n    fn body(")
    run = function(src, "fn run(\n")
    extra = "\n// (instrument.py: for probe.rs)\nimpl TokenDecoder {\n"
    for name, parts in (
        ("huffman", NO_TOKENS + NO_RING),
        ("no_ring", NO_RING),
        ("no_tokens", NO_TOKENS),
    ):
        extra += "    " + without(body, parts).replace("fn body(", f"fn body_{name}(") + "\n"
        r = run.replace("fn run(", f"pub fn run_{name}(", 1).replace(
            "self.body(", f"self.body_{name}("
        )
        extra += "    " + r + "\n"
    extra += "    pub fn run_full(&mut self, inp: &[u8], bitpos: u64, stop_bitpos: u64, tok: &mut TokenStream, ring: &mut RingLinear, phi: &mut [u16; WINDOW]) -> Result<(), Err> {\n        self.run(inp, bitpos, stop_bitpos, tok, ring, phi)\n    }\n}\n"
    head, mark, tests = src.partition("#[cfg(test)]\nmod tests")
    tokens.write_text(head + extra + mark + tests)
    replay = out / "src/decode/replay.rs"
    src = replay.read_text()
    full = function(src, "pub fn replay(\n")
    extra = "\n// (instrument.py: for probe.rs)\n"
    for name, parts in (("no_crc", NO_CRC), ("no_match", NO_CRC + NO_MATCH)):
        extra += (
            "#[inline(never)]\n"
            + without(full, parts).replace("pub fn replay(", f"pub fn replay_{name}(")
            + "\n"
        )
    head, mark, tests = src.partition("#[cfg(test)]\nmod tests")
    replay.write_text(head + extra + mark + tests)


def instrument(crate, out, sha256=None, counters=False):
    blob = Path(crate).read_bytes()
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
        top = tar.getnames()[0].split("/")[0]
        version = top.removeprefix("upigz-")
        want = sha256 or SHA256.get(version)
        if hashlib.sha256(blob).hexdigest() != want:
            sys.exit(f"{crate} isn't the published {version}")
        if out.exists():
            sys.exit(f"{out} is already there")
        out.mkdir(parents=True)
        tar.extractall(out, filter="data")
    for f in (out / top).iterdir():
        shutil.move(f, out / f.name)
    (out / top).rmdir()
    if version not in LOCK_COUNTS:
        sys.exit(f"no patch counts for {version}: read its source, then add them")
    LOCKS.update(LOCK_COUNTS[version])
    DIRECT.update(DIRECT_COUNTS[version])
    for path, old, new, count in PATCHES:
        f = out / "src" / path
        src = f.read_text()
        code, mark, tests = split_tests(src)
        n = code.count(old)
        if n != count:
            sys.exit(f"{path}: this is there {n} times, not {count}:\n{old}")
        f.write_text(code.replace(old, new) + mark + tests)
    for path, change in (
        ("decode/direct.rs", direct),
        ("decode/stream.rs", lambda s: pipeline(s, False)),
        ("decode/fresh.rs", lambda s: pipeline(s, True)),
        ("lib.rs", lib),
        ("decode/lead.rs", lead),
    ):
        if path.endswith("lead.rs") and version in ("0.1.5", "0.1.6"):
            continue
        f = out / "src" / path
        f.write_text(change(f.read_text()))
    probes(out)
    decode = out / "src/decode"
    shutil.copyfile(HERE / "trace.rs", decode / "trace.rs")
    shutil.copyfile(HERE / "probe.rs", decode / "probe.rs")
    shutil.copyfile(HERE / ("pmc_on.rs" if counters else "pmc_off.rs"), decode / "pmc.rs")
    # The copy's visibility lints don't matter, and it is its own workspace
    f = out / "src/lib.rs"
    f.write_text(
        f.read_text().replace(
            "pub mod decode;",
            "#[allow(missing_docs, private_interfaces, dead_code)]\npub mod decode;",
            1,
        )
    )
    (out / "src/bin").mkdir()
    driver = (HERE / "driver.rs").read_text()
    if version not in ("0.1.5", "0.1.6"):  # (the command reads a long file on its threads)
        old = "let input = Input::open(&args[1]).unwrap();"
        new = ('let input = if args[3] == "cli" { Decoder::new().threads(n).open(&args[1]) }'
               " else { Input::open(&args[1]) }.unwrap();")
        if driver.count(old) != 1:
            sys.exit("driver.rs: where the file is read has moved")
        driver = driver.replace(old, new)
    (out / "src/bin/traced.rs").write_text(driver)
    f = out / "Cargo.toml"
    f.write_text(f.read_text() + '\n[[bin]]\nname = "traced"\npath = "src/bin/traced.rs"\n')
    if counters:
        f.write_text(
            f.read_text().replace(
                "[dependencies.crc32fast]",
                '[dependencies.perf-event2]\nversion = "=0.7.4"\n\n[dependencies.crc32fast]',
                1,
            )
        )
    return version


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("crate")
    ap.add_argument("out", type=Path)
    ap.add_argument("--sha256")
    ap.add_argument("--counters", action="store_true")
    a = ap.parse_args()
    print("traced", instrument(a.crate, a.out, a.sha256, a.counters))


if __name__ == "__main__":
    main()
