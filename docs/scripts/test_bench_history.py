"""Unit tests for docs/scripts/figures.py and docs/scripts/bench_history.py."""

import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs" / "scripts"))

import bench_history  # noqa: E402
import figures  # noqa: E402


class TestFigures(unittest.TestCase):
    def test_results_json_exact_identity(self):
        built = figures.build()
        data = json.loads(built["docs/site/assets/data/results.json"])

        # Parallel thread sweep (unchecked)
        par = data["parallel"]
        self.assertEqual(par["source"], "runs/race-big4.txt")
        self.assertEqual(par["build"], "unchecked")
        self.assertEqual(par["arms"]["upigz-P4-1M"]["gbps"], 1.209)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["ratio"], 0.677)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["lo"], 0.616)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["hi"], 0.744)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["rounds"], 6)

        # Separate safe vs unchecked race
        safe = data["parallel_safe"]
        self.assertEqual(safe["source"], "runs/race-safe.txt")
        self.assertEqual(safe["arms"]["upigz-P4-safe"]["gbps"], 1.148)
        self.assertEqual(safe["arms"]["upigz-P4-safe"]["ratio"], 0.75)
        self.assertEqual(safe["arms"]["upigz-P4-unchecked"]["ratio"], 0.722)

        # zbMATH 10.77 GB single-member race
        zb = data["zbmath"]
        self.assertEqual(zb["source"], "runs/zbmath-race.txt")
        self.assertEqual(zb["bytes"], 10765271040)
        self.assertEqual(zb["arms"]["upigz-P4"]["build"], "safe")
        self.assertEqual(zb["arms"]["upigz-P4"]["gbps"], 1.487)
        self.assertEqual(zb["arms"]["upigz-P4"]["ratio"], 0.766)
        self.assertEqual(zb["arms"]["upigz-P4"]["ratio_vs_igzip"], [0.972, 0.951, 0.993])
        self.assertEqual(zb["arms"]["upigz-P4"]["cpu_s"], 26.1)
        self.assertEqual(zb["arms"]["upigz-P4"]["rss_mib"], 1882.3)
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["build"], "unchecked")
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["ratio"], 0.695)
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["ratio_vs_igzip"], [0.883, 0.859, 0.907])
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["cpu_s"], 23.4)
        self.assertEqual(zb["arms"]["igzip-1t"]["cpu_s"], 7.4)
        self.assertEqual(zb["arms"]["igzip-1t"]["rss_mib"], 13.4)
        self.assertEqual(zb["arms"]["rapidgzip-P4"]["cpu_s"], 33.7)
        self.assertEqual(zb["arms"]["rapidgzip-P4"]["rss_mib"], 596.2)

        # Single-thread round counts match raw files (round 0 dropped)
        self.assertEqual(data["single_thread"]["wikidata"]["arms"]["fast"]["rounds"], 11)
        self.assertEqual(
            data["single_thread_now"]["unchecked"]["wikidata"]["arms"]["fast"]["rounds"], 10
        )
        self.assertEqual(
            data["single_thread_now"]["release"]["wikidata"]["arms"]["fast"]["rounds"], 10
        )
        self.assertEqual(
            data["single_thread_now"]["unchecked"]["wikidata"]["arms"]["fast"]["ratio"], 1.0
        )

    def test_generated_files_up_to_date(self):
        for rel, content in figures.build().items():
            path = ROOT / rel
            self.assertTrue(path.exists(), f"missing {rel}")
            self.assertEqual(path.read_text(), content, f"stale {rel}")

    def test_parallel_svg_marks_unchecked(self):
        svg = figures.build()["docs/figures/parallel.svg"]
        self.assertIn("unchecked, 1 MiB", svg)
        self.assertIn("unchecked, 2 MiB", svg)


class TestBenchHistory(unittest.TestCase):
    def test_empty_store_and_pending_i9(self):
        data, latest = bench_history.build(
            lambda _path: None, "HEAD", evidence_ref=None, evidence_store=Path("/nonexistent")
        )
        self.assertIsNone(latest)
        self.assertEqual(data["commits"], [])
        self.assertEqual(data["links"], [])
        self.assertEqual(data["build"], "safe")
        self.assertEqual(data["i9_qualification"]["status"], "pending")
        self.assertEqual(data["i9_qualification"]["runs"], [])
        self.assertEqual(data["i9_qualification"]["attempts"][0]["outcome"], "REFUSED")

    def test_cli_output_boundary(self):
        prototype = bench_history.cli_modes("2913d1e31452ff4471a8ce8ff3c0fb7b14e4d847")
        self.assertIn("fresh whole-output", prototype["1"])
        self.assertIn("bounded streaming", prototype["4"])
        released = bench_history.cli_modes("51a749245555a530501068bec645f311b0f9a322")
        self.assertEqual(set(released.values()), {"CLI end-to-end, bounded streaming"})

    def test_bench_results_before_0_1_0(self):
        results = "00ceb5ed5925921f3330d391d07e225b7eb6d5fe"
        for master, gaps in (
            ("bdfa97f594c98aa3edd065754a7d59212e36d71f", []),
            # #45 changed the decoder, and these results are from before its link
            ("51a749245555a530501068bec645f311b0f9a322", [45]),
        ):
            data, latest = bench_history.build(
                bench_history.reader(None, results),
                master,
                evidence_ref=None,
                evidence_store=Path("/nonexistent"),
            )
            self.assertIsNotNone(latest)
            self.assertEqual(len(data["commits"]), 13)
            self.assertEqual(len(data["links"]), 13)
            self.assertEqual([g["pr"] for g in data["gaps"]], gaps)
            self.assertEqual(data["default_cpu"], "EPYC 9V74")

    def test_real_bench_results_ref(self):
        # The live history grows with every merge, so its counts are checked below, on fixed commits.
        data, latest = bench_history.build(
            bench_history.reader(None, "origin/bench-results"),
            "origin/master",
            evidence_ref="origin/evidence",
        )
        self.assertIsNotNone(latest)
        self.assertGreaterEqual(len(data["commits"]), 13)
        self.assertGreaterEqual(len(data["links"]), 13)
        self.assertEqual(data["default_cpu"], "EPYC 9V74")

        iq = data["i9_qualification"]
        self.assertEqual(iq["status"], "verified")
        self.assertEqual([r["pr"] for r in iq["runs"]], [24, 30, 33, 34])
        self.assertEqual(iq["pending"], [])
        self.assertTrue(all("version" in r and "link" in r for r in data["releases"]))
        self.assertEqual(iq["runs"][0]["id"], "i9-qual-overnight/20261227T013206Z")
        self.assertEqual(
            [(a["id"], a["outcome"]) for a in iq["attempts"]],
            [
                ("i9-race/20261122T160855Z", "REFUSED"),
                ("i9-qual/20261227T002842Z", "INVALID"),
                ("i9-qual-overnight/20261227T013206Z", "VALID_PASS"),
                ("i9-physical/20261227T055836Z", "VALID"),
                ("i9-w6/20261227T123656Z", "VALID"),
                ("i9-m3a/20261228T083714Z", "VALID"),
                ("i9-pay-once/20261228T102458Z", "INVALID (MACHINERY)"),
                ("i9-independent/20261229T003531Z", "INVALID (quality)"),
                ("i9-w5/20261229T103444Z", "INVALID (MACHINERY)"),
                ("i9-decoder-study/20261229T153852Z", "INVALID"),
                ("i9-m3a-fresh/20261229T203214Z", "INVALID (A/A)"),
                ("i9-release-0-1-0/20261230T100124Z", "INVALID (A/A)"),
            ],
        )
        # R6's report prints ratios and a verdict it would have had: neither is a result.
        by_pr = {a["pr"]: a for a in iq["attempts"] if a.get("pr")}
        fresh = by_pr[44]
        self.assertIn("5/48 intervals", fresh["reason"])
        self.assertNotIn("LOSS", json.dumps(fresh))
        self.assertNotIn(44, {s["pr"] for s in iq["overview"]["series"]})
        excluded = by_pr[51]
        self.assertEqual(excluded["release"], "0.1.0")
        self.assertEqual(excluded["source"], "51a749245555a530501068bec645f311b0f9a322")
        self.assertIn("10-worker streaming", excluded["reason"])
        self.assertIn(excluded["head"], excluded["registration_url"])
        self.assertIn("0.1.0-result.md", excluded["journal_url"])
        self.assertNotIn("tracks", excluded)
        self.assertNotIn(51, {s["pr"] for s in iq["overview"]["series"]})
        # Even a matching head, evidence revision, archive and sidecar cannot
        # promote an INVALID workstation attempt to a release measurement.
        receipt = {
            "head": excluded["head"],
            "commit": excluded["evidence_commit"],
            "bundle": excluded["id"] + ".tar.gz",
            "sha256": excluded["sha256"],
        }
        with self.assertRaisesRegex(ValueError, "wrong recipe"):
            bench_history.release_scaling.replay(
                excluded["release"],
                receipt,
                lambda commit, path: bench_history._read_bytes(None, commit, path),
            )
        # Even relabelling the old archive under the v2 recipe cannot turn an
        # invalid outcome into data. Read the real bytes and original sidecar.
        renamed = receipt["bundle"].replace("0-1-0/", "0-1-0-v2/")
        with self.assertRaisesRegex(ValueError, "not evidence"):
            bench_history.release_scaling.replay(
                excluded["release"],
                {**receipt, "bundle": renamed},
                lambda commit, path: bench_history._read_bytes(
                    None, commit, path.replace("0-1-0-v2/", "0-1-0/")
                ),
            )
        self.assertEqual(
            iq["attempts"][0]["evidence_commit"], "66172b7e6474f88fcaad254f0eb663a89d81fdcb"
        )
        self.assertEqual(
            iq["attempts"][1]["evidence_commit"], "3a53669aa42ea799c36e15e253e53deb7fa20e55"
        )
        self.assertEqual(
            iq["attempts"][2]["evidence_commit"], "832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba"
        )
        self.assertEqual(
            iq["attempts"][2]["sha256"],
            "4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907",
        )
        self.assertEqual(iq["latest"], "i9-m3a/20261228T083714Z")
        m3a = iq["runs"][-1]
        self.assertEqual(m3a["candidate"], "f5514a396b074a06e1acfd4d7acbabce458b1f3e")
        self.assertEqual(m3a["control"], "8214dcd680ab678a146ca40c05cb01e6cdfd2cc3")
        self.assertEqual(m3a["head"], "d669270d4873a3ba7db249c6c55794c9358200c3")
        self.assertEqual(m3a["evidence_commit"], "ffc25ed83aec3ddd7ed8aa650c88646e71bf08d8")
        self.assertIn("2026-12-28-i9-m3a-repaired-result.md", m3a["journal_url"])
        self.assertEqual(
            m3a["decisions"],
            {
                "chunk10 stream": "PASS",
                "chunk20 stream": "PASS",
                "guard stream": "PASS",
                "guard oneshot": "LOSS",
            },
        )
        stream, call, drop = m3a["tracks"]
        wd = stream["workloads"]["wd-256"]
        chunks, guard = wd["backings"]
        self.assertEqual(set(wd["comparisons"][chunks]), {"10", "20"})
        self.assertEqual(set(wd["comparisons"][guard]), {"4", "10", "20"})
        self.assertEqual(
            [round(s["points"][0]["gbps"], 2) for s in wd["series"] if s["backing"] == chunks],
            [8.61, 6.62],
        )
        for track in (call, drop):
            work = track["workloads"]["heldout-docs"]
            cells = work["comparisons"][work["backings"][0]]
            self.assertEqual(cells["10"]["verdict"], "LOSS")
            if track is call:
                self.assertEqual([round(c["ratio"][0], 3) for c in cells.values()], [1.099, 1.081])
        pay_once, calibration, w5, study = (by_pr[pr] for pr in (37, 39, 32, 41))
        self.assertIn("61/167", pay_once["reason"])
        self.assertIn("9 stability", calibration["reason"])
        self.assertIn("146/176", w5["reason"])
        self.assertIn("before its first decode", study["reason"])
        self.assertEqual([a["pr"] for a in (pay_once, calibration, w5, study)], [37, 39, 32, 41])
        for a in (pay_once, calibration, w5, study):
            self.assertNotIn("tracks", a)
            self.assertNotIn("calibration", a)
            self.assertNotIn("paired", a)
            self.assertNotIn("decisions", a)
            self.assertIn(a["head"], a["registration_url"])
            self.assertIn(a["evidence_commit"], a["bundle_url"])
        self.assertEqual(list(iq["runs"][1]["decisions"].values()), ["PASS"] * 5)
        self.assertEqual(
            iq["runs"][2]["decisions"],
            {
                "stream stream": "LOSS",
                "single stream": "LOSS",
                "guard oneshot": "LOSS",
                "stored oneshot": "INVALID",
            },
        )

        # Verify PR #16 and #21 exact paired log ratios
        by_pr = {link["pr"]: i for i, link in enumerate(data["links"])}
        idx16 = by_pr[16]
        idx21 = by_pr[21]
        self.assertAlmostEqual(data["changes"]["wikidata|1"]["wall"][idx16][0], 0.045016, places=5)
        self.assertAlmostEqual(data["changes"]["wikidata|4"]["wall"][idx16][0], 0.061871, places=5)
        self.assertAlmostEqual(data["changes"]["wikidata|1"]["wall"][idx21][0], -0.153972, places=5)
        self.assertAlmostEqual(data["changes"]["wikidata|1"]["rss"][idx21][0], 1.430585, places=5)

        alt = bench_history.alternatives_data(latest, data)
        self.assertIsNotNone(alt)
        assert alt is not None
        self.assertEqual(alt["build"], "safe")
        self.assertTrue(alt["parallel"]["upigz"])
        self.assertTrue(alt["parallel"]["rapidgzip"])
        for st in ("igzip", "libdeflate", "pigz", "gzip"):
            self.assertFalse(alt["parallel"][st])

    def test_all_80_overnight_cells_match_raw_evidence(self):
        import io
        import subprocess
        import tarfile

        iq = bench_history.i9_qualification(evidence_ref="origin/evidence")
        if iq["status"] != "verified":
            self.skipTest("origin/evidence not available in this checkout")
        run = iq["runs"][0]
        raw = subprocess.check_output(
            [
                "git",
                "-C",
                str(ROOT),
                "show",
                "origin/evidence:i9-qual-overnight/20261227T013206Z.tar.gz",
            ]
        )
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as tf:
            rj = json.loads(tf.extractfile("20261227T013206Z/run/report.json").read().decode())
            ss = json.loads(
                tf.extractfile("20261227T013206Z/run/summary_stream.json").read().decode()
            )
            sf = json.loads(
                tf.extractfile("20261227T013206Z/run/summary_fresh.json").read().decode()
            )

        self.assertEqual(run["validity"]["aa_pass"], 80)
        self.assertEqual(run["validity"]["aa_total"], 80)
        self.assertEqual(run["validity"]["adversarial_pass"], 545)
        self.assertEqual(run["limitations"]["variability"]["all_count"], 8)
        self.assertEqual(run["limitations"]["variability"]["late_count"], 4)
        self.assertEqual(run["limitations"]["madv_hugepage_over_1_5x"], ["source 4T", "wd-256 20T"])

        fig_map = {
            (f["track"], f["alloc_mode"], f["metric"], f["corpus"], int(f["threads"])): f
            for f in rj["figures"]
        }
        comp_map = {}
        aa_map = {}
        for s in (ss, sf):
            for c in s["comparisons"]:
                comp_map[
                    (c["track"], c["alloc_mode"], c["metric"], c["corpus"], int(c["threads"]))
                ] = c
            for a in s["aa_results"]:
                aa_map[
                    (a["track"], a["alloc_mode"], a["metric"], a["corpus"], int(a["threads"]))
                ] = a

        checked = 0
        for track in run["tracks"]:
            for corpus, wl in track["workloads"].items():
                for backing in wl["backings"]:
                    for tn_str, comp_entry in wl["comparisons"][backing].items():
                        key = (track["raw_track"], backing, track["timing"], corpus, int(tn_str))
                        raw_c = comp_map[key]
                        raw_a = aa_map[key]
                        self.assertAlmostEqual(comp_entry["m3a_vs_m0"][0], raw_c["gm"], places=3)
                        self.assertAlmostEqual(
                            comp_entry["m3a_vs_m0"][1], raw_c["ci_low"], places=3
                        )
                        self.assertAlmostEqual(
                            comp_entry["m3a_vs_m0"][2], raw_c["ci_high"], places=3
                        )
                        self.assertAlmostEqual(comp_entry["aa"][0], raw_a["gm"], places=3)
                        raw_f = fig_map[key]
                        for sr in wl["series"]:
                            if sr["backing"] != backing:
                                continue
                            pt = next(
                                p for p in sr["points"] if p["requested_threads"] == int(tn_str)
                            )
                            self.assertAlmostEqual(
                                pt["gbps"], raw_f["arms"][sr["arm"]]["gb_s"], places=3
                            )
                        checked += 1
        self.assertEqual(checked, 80)

    def test_two_layout_receipts(self):
        import io
        import subprocess
        import tarfile

        iq = bench_history.i9_qualification()
        for run in iq["runs"][1:]:
            raw = subprocess.check_output(
                ["git", "show", "origin/evidence:" + run["bundle_path"]], cwd=ROOT
            )
            with tarfile.open(fileobj=io.BytesIO(raw)) as tar:
                folder = run["id"].split("/")[1] + "/run/"
                report = json.load(tar.extractfile(folder + "report.json"))
                plan = json.load(tar.extractfile(folder + "plan.json"))
            cells = report["cells"]
            self.assertEqual(run["outcome"], report["outcome"])
            self.assertEqual(len(cells), {30: 80, 33: 116, 34: 44}[run["pr"]])
            invalid = {i for i, c in enumerate(cells) if c.get("route") == "stored"}
            self.assertEqual(invalid, set(run["invalid_cell_indices"]))
            seen = []
            for track in run["tracks"]:
                for corpus, work in track["workloads"].items():
                    for s in work["series"]:
                        side = "cand" if s["role"] == "candidate" else "ctrl"
                        for p in s["points"]:
                            t = p["requested_threads"]
                            pair = work["comparisons"][s["backing"]][str(t)]
                            i = pair["index"]
                            c = cells[i]
                            seen.append((i, side))
                            self.assertEqual(c["corpus"], corpus)
                            self.assertEqual(c["threads"], t)
                            self.assertEqual(c["metric"], track["timing"])
                            self.assertEqual(c["mode"] == "stream", track["id"] == "stream")
                            self.assertEqual(pair["ratio"], c["ab"]["pooled"])
                            self.assertEqual(p["gbps"], c["gb_s"][side])
                            size = plan["corpora"][corpus]["raw_bytes"]
                            self.assertAlmostEqual(
                                p["gbps"], size / 1e6 / c["spread"][side]["mean"], places=12
                            )
                            if run["pr"] in (33, 34):
                                self.assertEqual(p["spec"], c[side])
                                self.assertEqual(pair["decision"], c["route"] + " " + c["mode"])
                                self.assertEqual(
                                    pair["verdict"], run["decisions"][pair["decision"]]
                                )
                                self.assertEqual(pair["aa"], c["aa"]["pooled"])
                                self.assertEqual(pair["aa_pass"], c["aa_pass"])
                                self.assertEqual(p["n"], c["spread"][side]["n"])
                                self.assertEqual(p["variable"], side == "cand" and c["variable"])
                            elif c["mode"] == "oneshot":
                                self.assertEqual(s["backing"], c["how"])
            self.assertCountEqual(
                seen,
                [
                    (i, side)
                    for i in range(len(cells))
                    if i not in invalid
                    for side in ("cand", "ctrl")
                ],
            )
            with tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp, run["bundle_path"])
                path.parent.mkdir()
                path.write_bytes(raw)
                for sidecar in (None, "malformed", "0" * 64):
                    if sidecar:
                        Path(str(path) + ".sha256").write_text(sidecar)
                    rejected = bench_history.i9_qualification(None, Path(tmp))
                    self.assertFalse(rejected["runs"])
                    self.assertTrue(rejected["pending"])

    def test_overview_holds_every_measurement_and_separates_boundaries(self):
        iq = bench_history.i9_qualification()
        o = iq["overview"]
        self.assertEqual(o["threads"], [1, 4, 10, 20])
        # Every plotted figure of every experiment is there once, unchanged.
        want = sorted(
            (r["id"], corpus, p["gbps"], p["mean_ms"], p["n"])
            for r in iq["runs"]
            for t in r["tracks"]
            for corpus, w in t["workloads"].items()
            for s in w["series"]
            for p in s["points"]
        )
        got = sorted(
            (s["run"], s["corpus"], p["gbps"], p["mean_ms"], p["n"])
            for s in o["series"]
            for p in s["points"]
        )
        self.assertEqual(got, want)
        self.assertEqual(len(got), 728)
        for s in o["series"]:
            threads = [p["threads"] for p in s["points"]]
            self.assertEqual(threads, sorted(set(threads)))
            self.assertEqual(s["pages"] == "reused", s["timing"] == "stream")
            # Only the overnight run decoded repeatedly in one process.
            if s["timing"] != "stream":
                self.assertEqual(s["timing"].startswith("warm"), s["pr"] == 24)
            if s["decoder"] == "W5 one-thread":
                self.assertEqual(threads, [1])
        wd = [s for s in o["series"] if (s["timing"], s["corpus"]) == ("stream", "wd-256")]
        self.assertEqual({s["pr"] for s in wd}, {24, 30, 33, 34})
        self.assertEqual(len(wd), 18)

        def at10(decoder, kib):
            return [
                round(p["gbps"], 2)
                for s in wd
                if (s["decoder"], s["chunk_kib"]) == (decoder, kib)
                for p in s["points"]
                if p["threads"] == 10
            ]

        self.assertEqual(at10("M3a", 1024), [6.57, 6.61, 6.62, 6.62, 6.62])
        self.assertEqual(at10("Repaired M3a", 256), [8.61])

    def test_overview_refuses_a_corpus_that_changed(self):
        runs = bench_history.i9_qualification()["runs"]
        runs[-1]["tracks"][0]["workloads"]["wd-256"]["gz_sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            bench_history.i9_overview(runs)

    def test_unverified_m3a_keeps_pending_and_previous_latest(self):
        import subprocess

        def archive(stem):
            return subprocess.check_output(
                ["git", "show", f"origin/evidence:{stem}.tar.gz"], cwd=ROOT
            )

        with tempfile.TemporaryDirectory() as tmp:
            store = Path(tmp)

            def write(stem, raw):
                path = store / (stem + ".tar.gz")
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(raw)
                sidecar = Path(str(path) + ".sha256")
                sidecar.write_text(f"{hashlib.sha256(raw).hexdigest()}  {path.name}\n")
                return sidecar

            previous = "i9-w6/20261227T123656Z"
            raw = archive(previous)
            write(previous, raw)
            # A genuine, self-consistent receipt at the wrong path cannot clear #34.
            write(bench_history.M3A, raw)
            iq = bench_history.i9_qualification(None, store)
            self.assertEqual(iq["latest"], previous)
            self.assertEqual([a["id"] for a in iq["attempts"]], [previous])
            self.assertIn("#34", iq["pending"][0]["id"])

            raw = archive(bench_history.M3A)
            write("i9-m3a/20261228T083715Z", raw)
            sidecar = write(bench_history.M3A, raw)
            digest = hashlib.sha256(raw).hexdigest()
            self.assertEqual(
                bench_history._parse_evidence_tarball(
                    raw + b"tampered", bench_history.M3A + ".tar.gz", expected_sha256=digest
                ),
                (None, None),
            )
            self.assertEqual(
                bench_history._parse_evidence_tarball(
                    raw,
                    bench_history.M3A + ".tar.gz",
                    expected_sha256=digest,
                    evidence_commit="0" * 40,
                ),
                (None, None),
            )
            sidecar.write_text(f"{digest}  wrong.tar.gz")
            iq = bench_history.i9_qualification(None, store)
            self.assertEqual(iq["latest"], previous)
            self.assertTrue(iq["pending"])
            write(bench_history.M3A, raw)
            iq = bench_history.i9_qualification(None, store)
            self.assertEqual(iq["latest"], bench_history.M3A)
            self.assertFalse(iq["pending"])

    def test_manifest_requires_every_file_and_correct_digest(self):
        files = {f"run/{p}": b"ok" for p in ("report.json", "outcome.txt", "complete.txt")}
        digest = hashlib.sha256(b"ok").hexdigest()
        files["run/SHA256SUMS"] = "".join(
            f"{digest}  ./{Path(path).name}\n" for path in files
        ).encode()
        self.assertTrue(bench_history._verified_manifest(files.__getitem__, files))
        files["run/report.json"] = b"altered"
        self.assertFalse(bench_history._verified_manifest(files.__getitem__, files))
        files["run/report.json"] = b"ok"
        files["run/unlisted"] = b"extra"
        self.assertFalse(bench_history._verified_manifest(files.__getitem__, files))

    def test_tampered_sha256_sidecar_rejected(self):
        import subprocess

        raw = subprocess.check_output(
            [
                "git",
                "-C",
                str(ROOT),
                "show",
                "origin/evidence:i9-qual-overnight/20261227T013206Z.tar.gz",
            ]
        )
        attempt, run = bench_history._parse_evidence_tarball(
            raw,
            "i9-qual-overnight/20261227T013206Z.tar.gz",
            expected_sha256="0" * 64,
        )
        self.assertIsNone(attempt)
        self.assertIsNone(run)

    def test_i9_qualification_strict_gate(self):
        good = {
            "id": "i9-qual-test",
            "host_class": "physical_i9",
            "valid": True,
            "kind": "qualification",
            "tracks": [],
        }
        bad_invalid = {
            "id": "i9-invalid",
            "host_class": "physical_i9",
            "valid": False,
            "kind": "qualification",
        }
        bad_cloud = {
            "id": "cloud-vm-dryrun",
            "host_class": "cloud_vm",
            "valid": True,
            "kind": "qualification",
        }
        bad_forecast = {
            "id": "w5-model",
            "host_class": "physical_i9",
            "valid": True,
            "kind": "model_forecast",
        }
        self.assertTrue(bench_history.is_verified_physical_i9_run(good))
        self.assertFalse(bench_history.is_verified_physical_i9_run(bad_invalid))
        self.assertFalse(bench_history.is_verified_physical_i9_run(bad_cloud))
        self.assertFalse(bench_history.is_verified_physical_i9_run(bad_forecast))

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            for name, obj in [
                ("good.json", good),
                ("invalid.json", bad_invalid),
                ("cloud.json", bad_cloud),
                ("forecast.json", bad_forecast),
            ]:
                (td / name).write_text(json.dumps(obj))
            iq = bench_history.i9_qualification(evidence_ref=None, evidence_store=td)
            # Even a self-declared valid JSON file is not a verified receipt.
            self.assertEqual(iq["status"], "pending")
            self.assertEqual(iq["runs"], [])


if __name__ == "__main__":
    unittest.main()
