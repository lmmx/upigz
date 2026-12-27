import copy
import os
from pathlib import Path
import subprocess
import unittest

from .calibrate import LAYOUTS, load_data, read_machine
from .inputs import EVIDENCE, ROOT, TRAIN, VALIDATION, guard, manifest, read
from .observe import Probe, scan_costs
from .overlap import BLOCK, occurrences


class IdentityTests(unittest.TestCase):
    def test_block_overlap_at_any_training_offset(self):
        chunk = bytes(range(256))*(BLOCK//256)
        changed = chunk[:100]+b"X"+chunk[101:]  # different bytes between all filter anchors
        self.assertNotEqual(chunk, changed)
        targets = [("eval", chunk+bytes(BLOCK)+chunk+b"trailing"), ("short", b"hello")]
        inputs = [("hit", b"a"*27+chunk+chunk), ("miss", changed), ("pad", bytes(BLOCK)),
                  ("first", chunk), ("short", chunk[:-1])]
        result = occurrences(targets, inputs)
        self.assertEqual(result["evaluation"]["eval"], dict(full_blocks=3, nonzero=2, trailing_bytes=8))
        for k, count in (("hit", 2), ("miss", 0), ("pad", 0), ("first", 2), ("short", 0)):
            self.assertEqual(result["matches"][k], dict(eval=count, short=0))

    def test_split_is_pinned(self):
        m = manifest()
        self.assertEqual((len(m), len(guard(m)), len(VALIDATION)), (25, 11, 6))
        self.assertFalse({"cal_wd-2", "cg_wd-16"} & set(guard(m)))
        with self.assertRaises(ValueError):
            guard({**m, "alias": m["cal5-fast"]})
        for field in ("filename", "raw_sha256", "gz_sha256"):
            for source in ("wd-64", "source", "test5-events", "cal5-long"):
                data = copy.deepcopy(m)
                data["cal5-index"][field] = m[source][field]
                with self.assertRaises(ValueError, msg=f"{source}/{field}"):
                    guard(data)
        for suffix in ("", "_v2", "_v3"):
            old = read(ROOT / f"corpus_split{suffix}.json")["corpora"]
            for item in old.values():
                if item["split"] == "calibration":
                    continue
                for field in ("filename", "raw_sha256", "gz_sha256"):
                    data = copy.deepcopy(m)
                    data["cal5-index"][field] = item[field]
                    with self.assertRaises(ValueError):
                        guard(data)

    def test_no_unknown_variants(self):
        for field, value in [("split", "validation"), ("raw_sha256", "a"*64),
                             ("filename", "../x"), ("gz_bytes", 0)]:
            m = manifest()
            m[next(iter(TRAIN))][field] = value
            with self.assertRaises(ValueError):
                guard(m)

    def test_dynamic_and_stored(self):
        end = 8 << 20
        got = [scan_costs(k, 0, end, 8*46000, 0) for k in ("w3", "w5", "w6")]
        self.assertEqual([x["dynamic"] for x in got], [1 << 20, 16384, 0])
        self.assertEqual([x["probe"] for x in got], [46000]*3)
        self.assertEqual(scan_costs("w5", 0, end, 80, 2)["probe"], 0)
        self.assertEqual(scan_costs("w6", 0, end, 80, 2)["probe"], 65544)
        self.assertEqual(scan_costs("w3", 0, 800, 0, -1)["dynamic"], 100)
        self.assertEqual(scan_costs("w6", 0, 800, 0, -1)["probe"], 100)
        with self.assertRaises(ValueError):
            scan_costs("w3", 0, end, end+8, 2)


class EvidenceTests(unittest.TestCase):
    def test_component_only(self):
        rows = list(load_data(EVIDENCE / "calibration/service.jsonl"))
        seen = set()
        for r in rows:
            o = r["observation"]
            self.assertEqual(set(r), {"observation", "ns"})
            self.assertEqual(set(r["ns"]), set(LAYOUTS))
            self.assertEqual(o["raw"], sum(c["raw"] for c in o["chunks"]))
            seen.add((o["corpus"], o["route"], o["cb"]))
            for a, b in zip(o["chunks"], o["chunks"][1:]):
                self.assertEqual(a["end"], b["start"])
            for c in o["chunks"]:
                self.assertEqual(c["raw"], c["full"]["raw"])
                if o["route"] == "w3":
                    self.assertGreaterEqual(c["m0_init"], 2*(c["raw"] + 32768))
                for key in ("ht5", "f5", "ht6"):
                    if key in c:
                        self.assertEqual(c[key]["raw"] + c[key]["tail"], c["raw"])
            for layout in r["ns"].values():
                for per_job in layout.values():
                    for stage, x in per_job.items():
                        self.assertNotIn(stage, ("throughput", "call", "api", "wall"))
                        self.assertEqual(len(x), 9)
                        self.assertGreater(min(x), 0)
        self.assertEqual(len(seen), len(rows))
        self.assertEqual(len(seen), 89)
        self.assertEqual({t[0] for t in seen}, set(guard(manifest())))

    def test_paired_and_pages(self):
        pairs = list(load_data(EVIDENCE / "calibration/twins.jsonl"))
        self.assertEqual(len(pairs), 72)
        for p in pairs:
            self.assertNotEqual(*p["cpus"])
            self.assertEqual(p["ns"][0].keys(), p["ns"][1].keys())
            for i in p["ns"][0]:
                self.assertEqual(p["ns"][0][i].keys(), p["ns"][1][i].keys())
        m = read_machine(EVIDENCE / "calibration/machine.tsv")
        self.assertEqual(len(m["clock", 1, 1]), 9)
        for size in (2, 16, 96):
            base = m["base", size, 1]
            thp = m["thp", size, 1]
            self.assertEqual(len(base), len(thp))
            self.assertTrue(all(v[-1] >= size*256 for v in base))
            self.assertTrue(all(v[-1] <= size//2 + 2 for v in thp))


@unittest.skipUnless(os.environ.get("CFAR_PROBES") and os.environ.get("CFAR_CORPORA"),
                     "set CFAR_PROBES and CFAR_CORPORA for integration")
class ProbeTests(unittest.TestCase):
    def test_before_timing_and_after(self):
        p = Probe(Path(os.environ["CFAR_PROBES"]), Path(os.environ["CFAR_CORPORA"]), "cal5-stored")
        obs, nothing = p.observe("w3", 262144)
        self.assertEqual(len(nothing), 0)
        self.assertEqual(sum(s["squash"] for s in obs["scans"]), 2)
        out, times = p.observe("w3", 262144, reps=1)
        self.assertEqual(obs, out)
        self.assertIn("m3_p1", times[0])

    def test_forbid_timing_unseen(self):
        p = Probe(Path(os.environ["CFAR_PROBES"]), Path(os.environ["CFAR_CORPORA"]), "test5-dictionary")
        with self.assertRaisesRegex(ValueError, "outside calibration"):
            p.observe("w3", 65536, reps=1)
        with p.command("w3", 65536) as cmd:
            # A direct binary invocation with the Python check bypassed must also fail closed.
            cmd[-2] = "1"
            result = subprocess.run(cmd, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("refuse timing outside calibration", result.stderr)
            self.assertEqual(result.stdout, "")


if __name__ == "__main__":
    unittest.main()
