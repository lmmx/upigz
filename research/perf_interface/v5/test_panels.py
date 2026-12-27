"""End-to-end loss and coverage checks with manufactured clocks. Never open a measurement file."""
import tempfile
import unittest
from xml.etree import ElementTree as ET
from pathlib import Path

from .audit import expanded_dry_run, verify_panel
from .baseline import rescore
from .design import STUDIES, Cell, is_replica
from .evaluate import Measurements
from .figures import deltas, render, walls
from .forecast import lines
from .frozen import DEFAULT, Panel, records
from .inputs import read
from .metrics import panel_report
from .residuals import diagnose
from .score import historical, historical_queries


def simulate(panel, folder, group):
    vm = group in STUDIES
    primary = group == "primary"
    if vm:
        queries = list(panel.pairs)
        keys = set(panel.cells)
        replicas = {k for k in keys if is_replica(group, Cell.decode(k))}
    else:
        queries, keys, replicas = historical_queries(panel, group)
    layouts = ("default", "jcc32") if (vm or primary) else ("native",)
    observed = Measurements(panel, "synthetic-"+group, layouts)
    for layout in layouts:
        for ident, key in enumerate(sorted(keys)):
            c = Cell.decode(key)
            if c.drop:
                continue
            count = (2 if vm or primary else 3) if key in replicas else 1
            for replica in range(count):
                for block in range(3):
                    # Deliberately unrelated to any price or past measurement.
                    t = 1+(ident % 7)/10+.01*block
                    ms = [t, t+.02, t] if c.stream else [t]
                    trial = dict(api_ms=ms, drop_ms=0 if c.stream else .07, cpu_ms=[t*1.25]*len(ms),
                                 minflt=[10]*len(ms), nivcsw=[0]*len(ms))
                    observed.process(c, layout, trial, block, 0, replica)
    if vm:
        return observed.save(folder, queries, keys, replicas)
    return historical(folder, observed, group)


@unittest.skipUnless((DEFAULT/"seal.json").is_file(), "requires the completed forecast")
class EndToEnd(unittest.TestCase):
    def test_scenarios(self):
        self.assertEqual(verify_panel(Panel("vm"))["triangles"], 17)
        self.assertEqual(verify_panel(Panel("matched_w3"))["triangles"], 0)
        self.assertEqual(verify_panel(Panel("matched_waves"))["triangles"], 6)
        i9 = Panel("i9")
        self.assertEqual(verify_panel(i9)["unordered_pairs"], 460)
        grid = expanded_dry_run(i9)
        self.assertEqual(grid["simulated_processes_per_fixture"], 830)
        for key in ("central_roundtrip", "equal_times"):
            fixture = grid[key]
            self.assertEqual((fixture["walls"], fixture["contrasts"], fixture["missing"]), (1282, 1086, 0))
            self.assertEqual(fixture["correct"], fixture["directions"] if key == "central_roundtrip" else 0)
            self.assertEqual(fixture["abstained"]+fixture["directions"], 1086)

    def test_incomplete_supplements(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder/"vm").mkdir()
            for filename in ("provenance.json", "walls.jsonl", "pairs.jsonl"):
                (folder/"vm"/filename).touch()
            with self.assertRaisesRegex(ValueError, "missing matched_w3"):
                diagnose(folder, folder/"residuals", selection="all")
            with self.assertRaisesRegex(ValueError, "missing matched_waves"):
                render(folder, folder, folder/"plots", selection="all")
            self.assertFalse((folder/"residuals").exists())
            self.assertFalse((folder/"plots").exists())

    def test_observation_counts(self):
        vm, i9 = Panel("vm"), Panel("i9")
        cases = [("vm", vm, 454, 404, 0, 36), ("primary", i9, 320, 160, 138, 160),
                 ("matched_w3", Panel("matched_w3"), 160, 80, 0, 80),
                 ("matched_waves", Panel("matched_waves"), 228, 186, 0, 36),
                 ("secondary", i9, 240, 160, 0, 160), ("qualification_chunks", i9, 144, 72, 0, 96)]
        with tempfile.TemporaryDirectory() as tmp:
            for group, panel, n, measured, missing, aa in cases:
                with self.subTest(group=group):
                    dest = Path(tmp)/group
                    info = simulate(panel, dest, group)
                    self.assertEqual((info["wall"]["n"], info["rank"]["n"], info["rank"]["missing"],
                                      info["aa"]["n"]), (n, measured, missing, aa))
                    self.assertEqual(info["aa"]["median_abs_pct"], 0)
                    self.assertEqual(sum(k["expected"] for k in info["rank_by_group"].values()), measured+missing)
                    self.assertEqual(info["rank"]["abstain"]+info["rank"]["called"], measured)
                    self.assertEqual(len((dest/"missing.jsonl").read_text().splitlines()), missing)
                    if group == "vm":
                        toprank = read(dest/"decisions.json")["stream_winners"]["top_by_policy"]
                        self.assertEqual(toprank["called"]["n"], 34)
                    if group == "primary":
                        q = info["rank_by_group"]["w6_stream_vs_w5_ht"]
                        self.assertEqual((q["expected"], q["status"], q["abstain"]), (18, "UNMEASURED", 0))
                        old, calls = rescore(records(dest/"walls.jsonl"), records(dest/"pairs.jsonl"))
                        result = panel_report(old, calls, "synthetic-cp11", missing)
                        self.assertEqual((result["wall"]["n"], result["rank"]["expected"]), (320, 298))
                        lines(Path(tmp)/"walls.jsonl", old)
                        walls(old, records(dest/"walls.jsonl"), Path(tmp)/"wall.svg")
                        self.assertEqual(len(ET.parse(Path(tmp)/"wall.svg").findall(".//{*}circle")), 42)
                        self.assertEqual([(c["key"], c["layout"], c["observed_ns"]) for c in old],
                                         [(c["key"], c["layout"], c["observed_ns"])
                                          for c in records(dest/"walls.jsonl")])
            dest = Path(tmp)/"residuals"
            diagnose(Path(tmp), dest)
            self.assertEqual(read(dest/"transfer.json")["all"]["vm_error_pct"]["n"], 160)
            self.assertEqual(read(dest/"hardware.json")["t20_vs_t10"]["all"]["n"], 80)
            self.assertEqual(read(dest/"primary.json")["bounds"]["all"]["n"], 192)
            # The original five-study selection must exclude the supplements.
            public = Path(tmp)/"published"
            diagnose(Path(tmp), public, selection="published")
            self.assertEqual(read(public/"transfer.json"), dict(status="UNMEASURED", n=0, requires="matched_w3"))
            self.assertFalse((public/"transfer.tsv").exists())
            self.assertEqual(read(public/"hardware.json"), read(dest/"hardware.json"))
            self.assertFalse((public/"matched_waves.json").exists())
            plot = Path(tmp)/"plots"
            render(Path(tmp), Path(tmp), plot, selection="published")
            self.assertEqual({p.name for p in plot.iterdir()}, {"walls.svg", "vm.svg"})
            for study, count in (("vm", 17), ("matched_waves", 6)):
                path = Path(tmp)/(study+".svg")
                deltas(records(Path(tmp)/study/"pairs.jsonl"), path, study == "matched_waves")
                self.assertEqual(len(ET.parse(path).findall(".//{*}circle")), 4+count*3*3)


if __name__ == "__main__":
    unittest.main()
