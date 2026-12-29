"""Check the outer receipt using fabricated files and the unmodified dry scorer."""

import contextlib
import hashlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import qualification as reg  # noqa: E402
from test_receipt import fixture  # noqa: E402

COMPILER = "/toolchain/1.99.1-x86_64-unknown-linux-gnu/bin/rustc"


def command(layout):
    lines = []
    for crate in ("child", *reg.m3a.CRATES):
        specific = (
            "lto=fat --extern upigz_m3a_repaired=x --extern upigz_integration_candidate=y"
            if crate == "child"
            else "linker-plugin-lto"
        )
        lines.append(
            f"Running `{COMPILER} --crate-name {crate} -C opt-level=3 -C codegen-units=1 -C debuginfo=line-tables-only -C {specific} {reg.FLAGS[layout]}`"
        )
    return "\n".join(lines)


def put(path, data):
    path.write_text(json.dumps(data) + "\n")


def synthetic(out):
    d = fixture(reg.DRY)
    run = out / "run"
    (run / "bin").mkdir(parents=True)
    (out / "build").mkdir()
    (out / "toolchain.txt").write_text(
        f"rustc 1.99.1 (test)\nrelease: 1.99.1\ncargo 1.99.1 (test)\ncompiler: {COMPILER}\n"
    )
    (out / "lscpu.txt").write_text(
        "Architecture: x86_64\nModel name: test cpu\nOn-line CPU(s) list: 0-19\n"
    )
    initial = {
        k: v for k, v in d["batches"][0]["machine"].items() if k not in ("files", "executables")
    }
    put(out / "machine.json", initial)
    put(run / "plan.json", reg.DRY)
    put(run / "layout.json", {"D": [100, 20], "J": [100, 1]})
    for layout in reg.FLAGS:
        (out / f"build-{layout}.txt").write_text(command(layout))
        data = layout.encode()
        (out / "build" / layout).write_bytes(data)
        d["builds"][layout] = hashlib.sha256(data).hexdigest()
    for arm in reg.panels.ARMS:
        (run / "bin" / arm).write_bytes(arm[-1].encode())
    for b in d["batches"]:
        b["machine"]["executables"] = {a: d["builds"][a[-1]] for a in reg.panels.ARMS}
    for name, key in [
        ("samples", "samples"),
        ("batches", "batches"),
        ("exactness", "exact"),
    ]:
        (run / f"{name}.jsonl").write_text("".join(json.dumps(r) + "\n" for r in d[key]))
    (run / "complete.txt").write_text(d["complete"])
    d["timeline"]["affinity"] = d["cpus"]
    put(out / "timeline.json", d["timeline"])
    put(out / "scored.json", dict(elapsed=d["timeline"]["elapsed"] + 1))
    put(
        out / "first-batch.json",
        dict(id=out.name, first_batch=d["timeline"]["first_batch"]),
    )
    put(
        out / "attempt.json",
        dict(
            id=out.name,
            dry=True,
            source="pin",
            files=reg.inputs(reg.FULL),
            builds=d["builds"],
            model="test cpu",
            cpus=d["cpus"],
        ),
    )
    (out / "exit-status.txt").write_text("0\n")
    r = reg.score_run(out, True)
    for k, v in reg.reports(r).items():
        (out / k).write_text(v)
    (out / "console.log").write_text(r["outcome"] + "\n")
    return r


class Outer(unittest.TestCase):
    def test_exact_flags(self):
        for layout in "DJ":
            log = command(layout)
            self.assertFalse(reg.check_build(log, layout, COMPILER))
            clang = log.replace("-C opt-level", "-C linker=clang -C opt-level")
            self.assertTrue(reg.check_build(clang, layout, COMPILER))
            for drift in [
                clang.replace("-C linker=clang", "", 1),
                clang.replace("linker=clang", "linker=clang -C linker=clang"),
                clang.replace("linker=clang", "linker=gcc"),
                log.replace("units=1", "units=16"),
                log.replace("opt-level=3", "opt-level=3 -Copt-level=2"),
                log.replace(
                    "target-cpu=x86-64-v3",
                    "target-cpu=x86-64-v3 --codegen=target-cpu=native",
                ),
                log.replace("linker-plugin-lto", "lto=no", 1),
                log.replace("lto=fat", "lto=thin"),
                log.replace(COMPILER, "/usr/bin/rustc", 1),
                log.replace("--extern upigz_m3a_repaired", "--extern wrong"),
                command("D" if layout == "J" else "J"),
            ]:
                with self.assertRaises(ValueError):
                    reg.check_build(drift, layout, COMPILER)

    def test_held_and_stale_pin(self):
        with (
            mock.patch.object(reg, "read", return_value={"status": "held"}),
            mock.patch.object(reg, "git") as git,
        ):
            with self.assertRaisesRegex(ValueError, "HOLD"):
                reg.identity(False)
            git.assert_not_called()
        with (
            mock.patch.object(reg, "read", return_value={"status": "held", "objects": {}}),
            mock.patch.object(reg, "git", return_value=""),
        ):
            with self.assertRaisesRegex(ValueError, "source drift"):
                reg.identity(True)
        with mock.patch.dict("os.environ", {"RUSTFLAGS": "-C target-cpu=native"}):
            with self.assertRaisesRegex(ValueError, "overrides"):
                reg.clean_environment()

    def test_complete_and_resealed_dry_receipt(self):
        with (
            tempfile.TemporaryDirectory() as td,
            mock.patch.object(reg, "identity", return_value="pin"),
            mock.patch.object(
                reg.m3a,
                "branches",
                side_effect=lambda p: (100, 20 if p.name == "D" else 1),
            ),
        ):
            out = Path(td) / "20261229T163001Z"
            synthetic(out)

            def seal():
                (out / "SHA256SUMS").write_text(reg.files(out))

            seal()
            display = io.StringIO()
            with contextlib.redirect_stdout(display):
                reg.replay(out, True)
            self.assertIn("DRY ONLY", display.getvalue())
            with self.assertRaises(ValueError):
                reg.replay(out, False)
            for file, change in [
                ("exit-status.txt", lambda _: "124\n"),
                ("machine.json", None),
                ("machine.json", lambda text: text.replace("powersave", "drift")),
                ("console.log", None),
                (
                    "timeline.json",
                    lambda text: json.dumps(dict(json.loads(text), affinity=[0])),
                ),
                ("scored.json", lambda _: '{"elapsed":3601}'),
                ("attempt.json", lambda text: text.replace("pin", "unknown")),
                ("lscpu.txt", lambda text: text.replace("0-19", "0-3")),
                ("run/bin/cand-J", lambda _: "D"),
                (
                    "build-D.txt",
                    lambda text: text.replace("-C opt-level", "-C linker=clang -C opt-level"),
                ),
                ("report.md", lambda _: "release"),
            ]:
                with self.subTest(file=file):
                    path = out / file
                    original = path.read_text()
                    if change:
                        path.write_text(change(original))
                    else:
                        path.unlink()
                    with self.assertRaisesRegex(ValueError, "digest mismatch"):
                        reg.replay(out, True)
                    seal()
                    with self.assertRaises((ValueError, FileNotFoundError)):
                        reg.replay(out, True)
                    path.write_text(original)
                    seal()


if __name__ == "__main__":
    unittest.main()
