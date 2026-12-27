#!/usr/bin/env python3
"""Unit, dimensional, conservation, monotonicity, and calibration tests for model.py."""

from __future__ import annotations

import dataclasses
import json
import math
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import model  # noqa: E402


class TestDimensionalAndConservation(unittest.TestCase):
    def test_stage_sums_and_dimensions(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        for c_name, corpus in model.CORPORA.items():
            for m_name, mode in model.MEMORY_MODES.items():
                for s_id, strat in model.STRATEGIES.items():
                    for t in (1, 10):
                        if not strat.parallel and t != 1:
                            continue
                        p = model.evaluate(i9, corpus, mode, strat, t)
                        st = p.stages
                        expected_work = (
                            st.finder_cyc + st.hdr_build_cyc + st.huff_decode_cyc
                            + st.lz77_copy_cyc + st.repr_construct_cyc
                            + st.window_transfer_cyc + st.pass2_cyc
                            + st.crc_combine_cyc + st.isize_check_cyc
                            + st.alloc_zero_cyc + st.page_fault_cyc
                            + st.drop_munmap_cyc + st.sink_cpu_cyc
                        )
                        self.assertAlmostEqual(st.total_work_cyc, expected_work, places=9,
                                               msg=f"{c_name}/{m_name}/{s_id}/t={t}")
                        self.assertAlmostEqual(p.cpu_cyc_per_b, st.total_work_cyc, places=9)
                        expected_dram = st.dram_input_b + st.dram_aux_b + st.dram_output_b + st.dram_sink_b
                        self.assertAlmostEqual(st.total_dram_b, expected_dram, places=9)
                        self.assertAlmostEqual(p.dram_b_per_b, expected_dram, places=9)
                        self.assertAlmostEqual(p.ns_per_b, 1.0 / p.gbs_central, places=9)
                        self.assertGreater(p.gbs_central, 0.0)
                        self.assertLessEqual(p.gbs_low, p.gbs_central + 1e-9)
                        self.assertLessEqual(p.gbs_central, p.gbs_high + 1e-9)
                        ghz = i9.ghz_at(t)
                        self.assertAlmostEqual(
                            p.wall_cpu_ratio,
                            st.total_work_cyc / (ghz * p.ns_per_b),
                            places=7,
                        )
                        # Non-negativity of all stages
                        for val in (
                            st.finder_cyc, st.hdr_build_cyc, st.huff_decode_cyc,
                            st.lz77_copy_cyc, st.repr_construct_cyc, st.window_transfer_cyc,
                            st.pass2_cyc, st.crc_combine_cyc, st.isize_check_cyc,
                            st.alloc_zero_cyc, st.page_fault_cyc, st.drop_munmap_cyc,
                            st.sink_cpu_cyc, st.dram_input_b, st.dram_aux_b,
                            st.dram_output_b, st.dram_sink_b,
                        ):
                            self.assertGreaterEqual(val, 0.0, msg=f"negative stage in {s_id}")

    def test_drop_included_strictly_charges_munmap(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        for s_id in ("libdeflate_1t", "M0_safe", "M1_unchecked", "M2_bitmap_sparse", "M3_tokens"):
            t = 1 if not model.STRATEGIES[s_id].parallel else 10
            call_only = model.evaluate(i9, c, model.MEMORY_MODES["fresh_4k_call_only"], model.STRATEGIES[s_id], t)
            drop_inc = model.evaluate(i9, c, model.MEMORY_MODES["fresh_4k_drop_included"], model.STRATEGIES[s_id], t)
            self.assertEqual(call_only.stages.drop_munmap_cyc, 0.0)
            self.assertGreater(drop_inc.stages.drop_munmap_cyc, 0.0)
            self.assertLessEqual(drop_inc.gbs_central, call_only.gbs_central)
            self.assertGreater(drop_inc.cpu_cyc_per_b, call_only.cpu_cyc_per_b)

    def test_main_rs_531_defect_strictly_worse(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        s = dataclasses.replace(model.STRATEGIES["M0_safe"], parallel=False)
        clean = model.evaluate(i9, c, model.MEMORY_MODES["fresh_4k_call_only"], s, 1)
        defect = model.evaluate(i9, c, model.MEMORY_MODES["fresh_4k_main_rs_531"], s, 1)
        self.assertGreater(defect.stages.page_fault_cyc, clean.stages.page_fault_cyc * 1.9)
        self.assertGreater(defect.dram_b_per_b, clean.dram_b_per_b + 1.0)
        self.assertLess(defect.gbs_central, clean.gbs_central)


class TestMonotonicityAndPhysics(unittest.TestCase):
    def test_thread_scaling_monotonic_up_to_physical_cores(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        m = model.MEMORY_MODES["streaming_reused"]
        for s_id in ("M0_repaired_branchless", "M1_unchecked", "M3_tokens", "M3c_jump_phi"):
            prev_cpu = 0.0
            for t in (1, 4, 8, 10):
                p = model.evaluate(i9, c, m, model.STRATEGIES[s_id], t)
                self.assertGreater(p.gbs_cpu_bound, prev_cpu, msg=f"{s_id} t={t}")
                prev_cpu = p.gbs_cpu_bound

    def test_slower_kernel_never_improves_cpu_ceiling(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        m = model.MEMORY_MODES["streaming_reused"]
        fast = dataclasses.replace(model.STRATEGIES["M3_tokens"], kernel_vs_libdef=0.85)
        slow = dataclasses.replace(model.STRATEGIES["M3_tokens"], kernel_vs_libdef=1.25)
        self.assertGreater(
            model.evaluate(i9, c, m, fast, 10).gbs_cpu_bound,
            model.evaluate(i9, c, m, slow, 10).gbs_cpu_bound,
        )

    def test_higher_marker_frac_increases_m0_and_m2_pass2(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        m = model.MEMORY_MODES["streaming_reused"]
        c_low = dataclasses.replace(model.CORPORA["wikidata_6"], marker_frac=0.05)
        c_high = dataclasses.replace(model.CORPORA["wikidata_6"], marker_frac=0.50)
        for s_id in ("M0_safe", "M2_bitmap_sparse"):
            p_low = model.evaluate(i9, c_low, m, model.STRATEGIES[s_id], 10)
            p_high = model.evaluate(i9, c_high, m, model.STRATEGIES[s_id], 10)
            self.assertGreater(p_high.stages.pass2_cyc, p_low.stages.pass2_cyc)

    def test_thp_reduces_page_fault_cpu_vs_4k(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        p4k = model.evaluate(i9, c, model.MEMORY_MODES["fresh_4k_call_only"], model.STRATEGIES["M1_unchecked"], 10)
        pthp = model.evaluate(i9, c, model.MEMORY_MODES["fresh_thp_2m"], model.STRATEGIES["M1_unchecked"], 10)
        self.assertLess(pthp.stages.page_fault_cyc, p4k.stages.page_fault_cyc)
        # Kernel still zeroes 2 MiB pages, so DRAM output >= 1.0 B/B
        self.assertGreaterEqual(pthp.stages.dram_output_b, 1.0)

    def test_m0_variants_hit_same_ddr4_wall(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        m = model.MEMORY_MODES["fresh_4k_call_only"]
        p0 = model.evaluate(i9, c, m, model.STRATEGIES["M0_unchecked"], 10)
        p0r = model.evaluate(i9, c, m, model.STRATEGIES["M0_repaired_branchless"], 10)
        p5 = model.evaluate(i9, c, m, model.STRATEGIES["M5_kernel_m0"], 10)
        p6 = model.evaluate(i9, c, m, model.STRATEGIES["M6_finder_m0"], 10)
        self.assertEqual(p0.bottleneck, "dram")
        self.assertEqual(p0r.bottleneck, "dram")
        self.assertEqual(p5.bottleneck, "dram")
        self.assertEqual(p6.bottleneck, "dram")
        self.assertGreater(p0r.gbs_cpu_bound, p0.gbs_cpu_bound)
        self.assertAlmostEqual(p0.gbs_central, p5.gbs_central, places=2)
        self.assertAlmostEqual(p0.gbs_central, p6.gbs_central, places=2)

    def test_m1_slashes_aux_dram_and_m3_pays_constructor(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        m = model.MEMORY_MODES["fresh_4k_call_only"]
        p0 = model.evaluate(i9, c, m, model.STRATEGIES["M0_unchecked"], 10)
        p1 = model.evaluate(i9, c, m, model.STRATEGIES["M1_unchecked"], 10)
        p3 = model.evaluate(i9, c, m, model.STRATEGIES["M3_tokens"], 10)
        self.assertLess(p1.stages.dram_aux_b, 0.2)
        self.assertLess(p1.dram_b_per_b, p0.dram_b_per_b * 0.4)
        # Constructor-first rule: M3a-lin must explicitly charge fused RingLinear u16 copies + token emit
        self.assertGreater(p3.stages.repr_construct_cyc, 0.5)
        # Ring must fit inside i9-10900K's 256 KiB L2 cache (<= 192 KiB)!
        self.assertLessEqual(model.STRATEGIES["M1_unchecked"].ring_bytes, 192 * 1024)
        self.assertLessEqual(model.STRATEGIES["M3_tokens"].ring_bytes, 192 * 1024)

    def test_m2_dram_and_stopped_status(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        m = model.MEMORY_MODES["streaming_reused"]
        # With sparse-direct's actual u16 marker_idx (2*m B/B + 0.125 bitmap), M2a beats M0
        # on DRAM up to m=0.75, and exceeds M0's 4.0 B/B aux at m=1.0!
        for mf in (0.0, 0.25, 0.50, 0.75):
            c = dataclasses.replace(model.CORPORA["wikidata_6"], marker_frac=mf)
            p0 = model.evaluate(i9, c, m, model.STRATEGIES["M0_unchecked"], 10)
            p2 = model.evaluate(i9, c, m, model.STRATEGIES["M2_bitmap_sparse"], 10)
            self.assertLess(p2.dram_b_per_b, p0.dram_b_per_b)
        c100 = dataclasses.replace(model.CORPORA["wikidata_6"], marker_frac=1.0)
        self.assertGreater(
            model.evaluate(i9, c100, m, model.STRATEGIES["M2_bitmap_sparse"], 10).dram_b_per_b,
            model.evaluate(i9, c100, m, model.STRATEGIES["M0_unchecked"], 10).dram_b_per_b,
        )
        for sid in ("M2_bitmap_sparse", "M2b_dead_switch", "M2c_span_log", "M2b_M5_M6"):
            self.assertEqual(model.STRATEGIES[sid].status, "STOPPED")

    def test_m3c_parameterized_by_backward_reachability(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        m = model.MEMORY_MODES["streaming_reused"]
        c_low = dataclasses.replace(
            model.CORPORA["wikidata_6"],
            backward_reach_byte_frac=0.02,
            backward_reach_tok_frac=0.015,
        )
        c_high = dataclasses.replace(
            model.CORPORA["wikidata_6"],
            backward_reach_byte_frac=0.35,
            backward_reach_tok_frac=0.30,
        )
        p_low = model.evaluate(i9, c_low, m, model.STRATEGIES["M3c_jump_phi"], 10)
        p_high = model.evaluate(i9, c_high, m, model.STRATEGIES["M3c_jump_phi"], 10)
        self.assertGreater(p_high.stages.repr_construct_cyc, p_low.stages.repr_construct_cyc)

    def test_target_budgets_3_5_vs_8_10(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        b5 = model.derive_target_budget(i9, c, 5.0, model.MEMORY_MODES["fresh_4k_call_only"], 10)
        b10_4k = model.derive_target_budget(i9, c, 10.0, model.MEMORY_MODES["fresh_4k_call_only"], 10)
        b10_thp = model.derive_target_budget(i9, c, 10.0, model.MEMORY_MODES["fresh_thp_2m"], 10)
        self.assertTrue(all(b5["pf_lock_feasible_opt_mid_pess"]))
        self.assertFalse(b10_4k["pf_lock_feasible_opt_mid_pess"][2])  # fails under pessimistic lock contention
        self.assertTrue(all(b10_thp["pf_lock_feasible_opt_mid_pess"]))
        self.assertFalse(b10_4k["feasible_under_m0_dram"])
        self.assertLess(b10_4k["decode_cpu_cyc_budget"], b10_thp["decode_cpu_cyc_budget"])


class TestCalibrationAndCLI(unittest.TestCase):
    def test_baseline_reproduction_all_pass(self) -> None:
        rows = model.validate_against_repo()
        self.assertGreaterEqual(len(rows), 15)
        misses = [r for r in rows if not r["ok"]]
        self.assertEqual(misses, [], msg=f"Validation misses: {misses}")

    def test_apply_census_plugin(self) -> None:
        orig = model.CORPORA["zbmath"]
        updated = orig.apply_census({"marker_frac": 0.41, "symbols_per_byte": 0.14, "markers_die": True, "marker_death_mib": 1.2})
        self.assertEqual(orig.marker_frac, 0.22)  # original immutable
        self.assertEqual(updated.marker_frac, 0.41)
        self.assertEqual(updated.symbols_per_byte, 0.14)
        self.assertTrue(updated.markers_die)
        self.assertIn("PARAMETRIC_CENSUS", updated.provenance)

    def test_census_list_format_loader(self) -> None:
        sample = [
            {"corpus": "wd-256", "chunk_bytes": 1048576, "chunks_speculative": 38, "comp_bytes": 100, "raw_bytes": 670,
             "lz77": {"symbols_per_byte": 0.1195}, "markers": {"density": 0.413, "dead_before_phi_frac": 0.0},
             "backward_reachability": {"reachable_byte_frac_pooled": 0.0292, "reachable_token_frac_pooled": 0.0170}},
            {"corpus": "source", "chunk_bytes": 524288, "chunks_speculative": 0},
            {"corpus": "source", "chunk_bytes": 262144, "chunks_speculative": 1, "comp_bytes": 387871, "raw_bytes": 1423360,
             "lz77": {"symbols_per_byte": 0.1201}, "markers": {"density": 0.2618, "dead_before_phi_frac": 0.0},
             "backward_reachability": {"reachable_byte_frac_pooled": 0.1412, "reachable_token_frac_pooled": 0.1771}},
        ]
        wd_entry = model.load_census_entry(sample, "wikidata_6")
        wd = model.CORPORA["wikidata_6"].apply_census(wd_entry)
        self.assertAlmostEqual(wd.symbols_per_byte, 0.1195, places=4)
        self.assertAlmostEqual(wd.backward_reach_byte_frac, 0.0292, places=4)
        src_entry = model.load_census_entry(sample, "source_6")
        src = model.CORPORA["source_6"].apply_census(src_entry)
        self.assertAlmostEqual(src.comp_ratio, 1423360 / 387871, places=3)
        self.assertAlmostEqual(src.backward_reach_tok_frac, 0.1771, places=4)

    def test_cli_subcommands_and_export(self) -> None:
        script = str(HERE / "model.py")
        for args in (
            ["summary"],
            ["ceilings"],
            ["breakeven"],
            ["budgets"],
            ["validate"],
        ):
            r = subprocess.run([sys.executable, script, *args], capture_output=True, text=True, check=True)
            self.assertGreater(len(r.stdout.strip()), 50)
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "pred.json"
            subprocess.run([sys.executable, script, "export", "--out", str(out)], check=True, capture_output=True)
            data = json.loads(out.read_text())
            self.assertEqual(data["schema"], "upigz-cost-model/v1")
            self.assertIn("ceilings_i9_10900k", data)
            self.assertIn("target_budgets_wikidata_i9_10t", data)
            self.assertIn("breakeven_fresh_4k_10t", data)
            self.assertTrue(all(r["ok"] for r in data["validation"]))


    def test_wave3_composed_and_stopped_preserved(self) -> None:
        i9 = model.HOSTS["i9_10900k"]
        c = model.CORPORA["wikidata_6"]
        w2 = model.evaluate(i9, c, model.MEMORY_MODES["streaming_reused"], model.STRATEGIES["M3a_lin_w2_safe"], 10)
        w3 = model.evaluate(i9, c, model.MEMORY_MODES["streaming_reused"], model.STRATEGIES["M3a_lin_w3_composed"], 10)
        self.assertGreater(w3.gbs_central, w2.gbs_central)
        self.assertLessEqual(model.STRATEGIES["M3a_lin_w3_composed"].ring_bytes, 192 * 1024)
        payload = model.build_export_payload()
        self.assertEqual(payload["wave3_integration_commit"], "ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d")
        self.assertEqual(len(payload["stopped_mechanisms"]), 8)
        unc = payload["i9_4k_fault_lock_uncertainty"]
        self.assertLess(unc["ceiling_4k_pess_gbs"], unc["ceiling_4k_mid_gbs"])
        self.assertLess(unc["ceiling_4k_mid_gbs"], unc["ceiling_4k_opt_gbs"])
        for stopped_id in ("M2_bitmap_sparse", "M2b_dead_switch", "M2c_span_log", "M3c_jump_phi", "M4_monoid_tree"):
            self.assertEqual(model.STRATEGIES[stopped_id].status, "STOPPED")


if __name__ == "__main__":
    unittest.main(verbosity=2)
