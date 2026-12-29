"""Synthetic protocol fixtures only. No hardware reads or dispatch."""

import json, sys
from pathlib import Path
from datetime import datetime, timezone, timedelta

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, load, life, expected, digest, require
from ledger import start, receipt, final_record
from progress import progress, publish
from judge import judge

T0 = datetime(2026, 1, 1, tzinfo=timezone.utc)


def stamp(seconds):
    return (T0 + timedelta(seconds=seconds)).strftime("%Y-%m-%dT%H:%M:%SZ")


def example():
    pl = load()
    env = dict(
        host="synthetic",
        kernel="fixture",
        machine="i9-10900K",
        microcode="fixture",
        rustc="fixture",
        cpus=list(range(20)),
        driver="fixture",
        governor="fixture",
        epp="fixture",
        turbo=True,
        quota="unlimited",
        thp="always [madvise] never",
        boot_id="fixture",
        executables={"D": "a" * 64, "J": "b" * 64},
        crossings={"D": 200, "J": 1},
        files={c["file"]: c["gz_sha256"] for c in pl["corpora"].values()},
    )
    exact = []
    for line in (HERE.parent / "data/dry/exactness.jsonl").read_text().splitlines():
        # Copy only verified descriptors, output identifiers and routing.
        row = json.loads(line)
        row.update(
            api_ms=[10.0 if row["arm"].startswith("ctrl") else 9.0],
            cpu_ms=[21.0],
            rss_kb=300000,
            minflt=[1000],
            nivcsw=[0],
            read_ms=1.0,
            drop_ms=0.3,
            drop_cpu_ms=0.3,
            drop_minflt=0,
        )
        exact.append(row)
    st = start(pl, stamp(0), "f" * 40, env, exact)
    warm = []
    for r in exact:
        s = dict(
            r, prespin_ms=100, mhz_before=4800, mhz_after=4800, package_c=65, wall=0.032, cpu=0.051
        )
        del s["sha256"]
        warm.append(s)
    lookup = {(r["panel"], r["arm"]): r for r in warm}
    events = {"started": st}
    receipts = []
    batches = []
    for i in range(pl["batches"]):
        samples = []
        for pid, r, f, t, a, pos in expected(pl, i):
            samples.append(dict(lookup[pid, a], round=r, file=f, threads=t, position=pos))
        b = dict(
            attempt=st["attempt"],
            registration=st["registration"],
            index=i,
            machine=env,
            active_started_at=stamp(600 * i),
            active_ended_at=stamp(600 * i + 500),
            effort_seconds=500,
            quiet_seconds=30,
            quiet=True,
            overran=False,
            outside=0.3,
            throttle_delta=0,
            warmup=warm,
            samples=samples,
        )
        rec = receipt(pl, st, receipts, b, digest(["synthetic", i])[:40])
        receipts.append(rec)
        batches.append(b)
        events[f"batch-{i:04}"] = rec
    events["evidence"] = final_record(st, receipts)
    return pl, env, exact, events, batches, T0 + timedelta(seconds=pl["batches"] * 600)


def prefix(events, n):
    return {
        "started": events["started"],
        **{k: v for k, v in events.items() if k.startswith("batch-") and v["index"] < n},
    }


def main(out):
    out.mkdir()
    p, m, e, ev, bs, now = example()
    st = ev["started"]
    for k, v in ev.items():
        publish(out / (k + ".json"), v)
    flight = progress(p, st, 1, 216, stamp(665), 65, ev["batch-0000"], "interrupted")
    publish(out / "interrupted-example.json", flight)
    summaries = {}
    for n in (0, 1, 10, p["batches"]):
        interim = judge(p, m, e, prefix(ev, n), bs[:n], now)
        require(set(interim) == {"progress"}, "partial comparison")
        summaries[str(n)] = interim["progress"]
    summaries["interrupted"] = judge(p, m, e, prefix(ev, 1), bs[:1], now, inflight=flight)[
        "progress"
    ]
    final = judge(p, m, e, ev, bs, now)
    require(all(v["decision"] == "ADVANCE" for v in final["decisions"].values()), "known answer")
    summaries["complete"] = final["progress"]
    publish(
        out / "fixture.json",
        dict(
            synthetic=True,
            progress=summaries,
            decisions=final["decisions"],
            grid_sha256=digest(bs),
            result_sha256=digest(final),
        ),
    )
    print(json.dumps(summaries, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
