"""Source overlay for the digest-checked, unpacked 0.1.5 crate only."""

import re


def instrument(src):
    # All edits are local to the private build copy. A changed anchor is fatal.
    def edit(file, changes):
        path = src / (file + ".rs")
        text = path.read_text()
        for old, new, count in changes:
            if text.count(old) != count:
                raise ValueError(f"{file}: expected {count} occurrences of {old!r}")
            text = text.replace(old, new)
        path.write_text(text)

    def function(file, name, stage):
        path = src / (file + ".rs")
        text = path.read_text()
        start = text.index(f"fn {name}(")
        body = text.index("{", start) + 1
        path.write_text(
            text[:body] + f'\n    let _phase = stage_probe::enter("{stage}");' + text[body:]
        )

    def wrap(expr, stage, count=1):
        return expr, f'{{ let _phase = stage_probe::enter("{stage}"); {expr} }}', count

    edit(
        "main",
        [
            (
                "decoder.decode_to(&input, &mut *out)",
                "stage_probe::call(|| decoder.decode_to(&input, &mut *out), |r| *r.as_ref().unwrap())",
                1,
            ),
        ],
    )
    function("lib", "write_all", "delivery")
    function("decode/finder", "find_chunks", "finder")
    function("decode/mod", "try_pass", "window")
    function("decode/mod", "checksum", "combine")
    edit(
        "decode/mod",
        [
            (
                ".spawn_scoped(sc, &work)",
                '.spawn_scoped(sc, || stage_probe::helper("finder", &work))',
                1,
            ),
            (
                "        for _ in 0..helpers {",
                '        stage_probe::set("startup");\n        for _ in 0..helpers {',
                1,
            ),
            (
                "        work();\n    });",
                '        stage_probe::set("finder");\n        work();\n        stage_probe::set("join");\n    });\n    stage_probe::set("finder");',
                1,
            ),
            wrap(
                "verify_trailer(raw, end, carry.crc.finalize(), carry.out_bytes as u32)", "combine"
            ),
        ],
    )

    # Only outer jobs and stripe boundaries. No per-match probes.
    for name in ("start", "go_on"):
        function("decode/stream", name, "pass1")
    for name in ("replay", "replay_to_sink"):
        function("decode/replay", name, "replay")
    for name in ("decode_direct_stretch", "decode_direct_stretch_to"):
        function("decode/direct", name, "direct")
    function("decode/direct", "try_alloc_zeroed", "placement")
    for file, expected in (("direct", 14), ("replay", 6)):
        path = src / "decode" / (file + ".rs")
        text, n = re.subn(
            r"(?m)^( *)([a-z]+\.update\(.*?\);)$",
            r'\1{ let _phase = stage_probe::enter("checksum"); \2 }',
            path.read_text(),
        )
        if n != expected:
            raise ValueError(f"{file}: {n} CRC updates")
        path.write_text(text)
    edit(
        "decode/direct",
        [
            ("let mut pos = 0usize;", 'stage_probe::set("direct");\n    let mut pos = 0usize;', 2),
            ("    Ok(total_out)", '    stage_probe::set("teardown");\n    Ok(total_out)', 1),
            (
                "\n    out.truncate(o);",
                '\n    stage_probe::set("teardown");\n    out.truncate(o);',
                1,
            ),
            wrap("verify_trailer(raw, end, crc.finalize(), member_out as u32)", "combine"),
            wrap("verify_trailer(raw, end, crc.finalize(), member_out)", "combine"),
            wrap("out.resize(next_len, 0);", "placement", 2),
            wrap("out.resize(target_len, 0);", "placement", 2),
            wrap("st.buf.copy_within(o - h..o, WINDOW - h);", "placement", 4),
        ],
    )
    edit(
        "decode/replay",
        [
            wrap("buf.copy_within(cur - WINDOW..cur, 0);", "placement"),
            wrap("buf[base..WINDOW].copy_from_slice(&window[base..WINDOW]);", "placement"),
            wrap("h.finalize()", "combine", 2),
        ],
    )
    for file, locks, waits in (("fresh", 6, 1), ("stream", 8, 2)):
        function("decode/" + file, "commit", "commit")
        edit(
            "decode/" + file,
            [
                wrap("shared.lock().unwrap()", "lock", locks),
                wrap("cv.wait(st).unwrap()", "idle", waits),
                (
                    ".spawn_scoped(sc, worker)",
                    '.spawn_scoped(sc, || stage_probe::helper("worker", worker))',
                    1,
                ),
                (
                    "std::thread::scope(|sc| {",
                    'stage_probe::set("startup");\n    std::thread::scope(|sc| {',
                    1,
                ),
                (
                    "shared.into_inner().unwrap()",
                    '{ stage_probe::set("teardown"); shared.into_inner().unwrap() }',
                    1,
                ),
            ],
        )
    edit(
        "decode/stream",
        [
            (
                "        if started == 0 {",
                '        stage_probe::set("schedule");\n        if started == 0 {',
                1,
            ),
            ("CallerTask::Done => {", 'CallerTask::Done => { stage_probe::set("join");', 1),
            wrap("take_out(&mut st.outs, job.tok.out_len)", "placement"),
            wrap("out.resize(len, 0);", "placement"),
            wrap("return_out(&mut st.outs, job.out, job.len, out_cap, chunk);", "placement"),
        ],
    )
    edit(
        "decode/fresh",
        [
            (
                "            worker();",
                '            stage_probe::set("schedule");\n            worker();\n            stage_probe::set("join");',
                1,
            ),
            wrap("rem.split_at_mut(len)", "placement"),
            wrap("out.extend_from_slice(&buf);", "placement"),
        ],
    )
