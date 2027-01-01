"""Inventory historical count columns and reconcile old scores, without repricing."""
import json

from audit import BUDGET, HERE, pm, read
from model import predict
from score import metrics, load

E = HERE.parent / "evidence"


def disposition(field):
    if field in "workload policy strategy pair split threads".split():
        return "scope"
    if field in ("compressed_bytes", "decoded_bytes", "members", "stored_bytes", "literals",
                 "matches", "match_bytes", "mat_b", "out", "out_len", "eof_isize_hint",
                 "isize_matches_total") or field.startswith(("blocks_", "mat_")):
        return "semantic, require identical input and recount"
    if field in ("total_symbols", "syms", "cmds", "cmds_count", "lits", "lits_bytes"):
        return "check definitions, EOB and stored literals separately"
    if field.startswith(("sched_", "byte_", "threads_spawned", "worker_threads", "clone_")):
        return "replace schedule"
    if field.startswith(("sink_", "crc_", "small_writes", "rewind_", "first_write")):
        return "policy and sink specific"
    if field.startswith(("poisoned_", "fits_")):
        return "witness or assumption"
    if field.startswith(("finder", "header_", "chunk", "fp_", "stretch", "goon_", "interval",
                         "seq", "comp", "another_member", "lut_", "entered_")):
        return "partition or search specific, retrace"
    return "implementation, allocation or traffic estimate excluded"


def inventory(versions):
    out = {}
    for path in sorted(E.glob("*model_0_1_*.json")):
        version = path.stem[-5:].replace("_", ".")
        data = read(path)
        fields = {k for row in data for k in row if k != "chunks"}
        subfields = {k for row in data for r in row.get("chunks", []) for k in r}
        out[path.name] = dict(version=version, src=versions[version]["src"], rows=len(data),
                              variants=sorted({r.get("strategy", r.get("policy", "base")) for r in data}),
                              columns={k: disposition(k) for k in sorted(fields)},
                              chunk_columns={k: disposition(k) for k in sorted(subfields)})
    return out


def old_scores():
    points = pm.release_curves()["0.1.3"]["tracks"]["fresh"]
    old = read(E / "fresh_forecasts_frozen.json")["i9_10900k_wd256_forecast"]["curve"]
    rows = []
    for x, y in zip(old, points, strict=True):
        pm.need(x["threads"] == y["threads"], "wrong curve")
        rows.append(dict(predicted=[268.385295 / x["F1_direct_carve_gbs"]],
                         observed=[268.385295 / y["gbps"][0]], t=y["threads"]))
    out = {"fresh_013_time": metrics(rows)["work"],
           "fresh_013_time_to10": metrics([r for r in rows if r["t"] <= 10])["work"]}
    for stem, suffix, name in (("decode", "", "stream_015_time_ratio"),
                               ("stream", "", "unreleased_rss_ratio"),
                               ("stream", "_v2", "stream_014_rss_ratio")):
        def cells(kind):
            return {(r["workload"], r["threads"]): r for r in
                    read(E / f"{stem}_i9_{kind}_cells{suffix}.json")["cells"]}
        predicted, observed = cells("forecast"), cells("observed")
        pm.need(predicted.keys() == observed.keys(), name)
        rows = [dict(predicted=[p["predicted"]], observed=[observed[k]["measured"],
                                                         *observed[k]["ci95"]])
                for k, p in predicted.items()]
        out[name] = metrics(rows, True)["work"]
    return out


def hindcast(f, audit, work):
    """Undo the probe's three reductions at 100% transfer, using the frozen scheduler."""
    out = []
    for name, diagnostic in read(BUDGET / "exposure.json").items():
        ratios = diagnostic["ratios"]
        for t in (10, 20):
            m = f["i9_transfer"][f"stream/{t}"]
            x, p = work[name], f["prices"]["v3"]
            final = predict(x, t, "stream", p, machine=m)
            weights = [s / r for s, r in zip((.765, .006, .229), ratios[:3])]
            q = p | {k: p[k] * sum(weights) for k in ("parallel", "stored")}
            old = predict(x, t, "stream", q, machine=m,
                          shares=tuple(v/sum(weights) for v in weights[:2]))
            actual = {k: next(cell[4] for cell in a["cells"] if cell[:3] == [name, "stream", t])
                      for k, a in audit["paired"].items()}
            out.append(dict(file=name, workers=t, retrospective_ratio=final/old, measured=actual))
    return out


if __name__ == "__main__":
    a = read(HERE / "audit.json")
    print(json.dumps(dict(counts=inventory(a["versions"]), previous=old_scores(),
                          retrospective_transfer=hindcast(load(), a, read(HERE / "work.json"))),
                     indent=2))
