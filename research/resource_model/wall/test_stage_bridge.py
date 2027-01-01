"""Contract check with synthetic stock triples. No physical evidence."""
import unittest

from stage_bridge import inspect, BOUNDARY, FLAGS, pin


def fixture():
    p = pin()
    scopes, obs, paired, tracks = {}, {}, {}, {}
    for c, boundary in BOUNDARY.items():
        tracks[c] = []
        for t in p["threads"]:
            point = [1., .99, 1.01]
            tracks[c].append(dict(threads=t, gbps=point))
            base = f"{c}/{t}/all/"
            for profile in ("stock", "clock"):
                scopes[base+profile] = dict(machine=p["cpu"], corpus="wd-256", route=c, workers=t,
                    placement="all", trace_identity=profile, build=FLAGS, decoder_commit=p["source"],
                    timing_boundary=boundary, measurement_identity="fixture")
            obs[base+"stock"] = dict(gbps=point)
            obs[base+"clock"] = dict(mean_per_call={}, wall_partition_ns={})
            paired[base+"duplicate"] = dict(aa_ok=True, vs_stock=dict(ratio=point))
            paired[base+"clock"] = dict(vs_stock=dict(ratio=[1., .97, 1.06]))
    identity = dict(schema="upigz-stage/v1", dry=False, pin=p, build=dict(flags=FLAGS))
    return dict(schema="perf-model-readout/v1", scopes=scopes, provenance=dict(missing_coverage=[]),
                project=dict(current_commit=p["source"], inputs_digest="fixture"),
                machine_observations=dict(stage_measurements=obs),
                extensions=dict(diagnostic_only=True, aa_ok=True, identity=identity,
                                paired=paired, calibration_tracks=tracks))


class ProbeContract(unittest.TestCase):
    def test_stock_only(self):
        report = inspect(fixture())
        self.assertEqual(len(report["stock"]), 15)
        self.assertEqual(report["stock"]["wd-256/v3/stream/4"]["stock_ms"][0], 268.385295)
        self.assertFalse(report["probes"]["wd-256/v3/stream/4"]["within_band"])

    def test_refuse_drift_controls_and_dry(self):
        for how in ("pin", "scope", "control", "missing", "dry"):
            d = fixture()
            ext = d["extensions"]
            if how == "pin":
                ext["identity"]["pin"]["crate_sha256"] = "changed"
            if how == "scope":
                d["scopes"]["streaming/1/all/stock"]["timing_boundary"] = "through flush"
            if how == "control":
                ext["paired"]["cli/10/all/duplicate"]["vs_stock"]["ratio"] = [1., .90, 1.02]
            if how == "missing":
                ext["calibration_tracks"]["cli"].pop()
            if how == "dry":
                ext["identity"]["dry"] = True
            with self.assertRaises(ValueError):
                inspect(d)
