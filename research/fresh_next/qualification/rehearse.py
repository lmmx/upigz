"""Synthetic protocol fixtures only. No hardware reads or dispatch."""

import gzip, json, sys
from pathlib import Path
from datetime import datetime, timezone, timedelta

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, load, life, expected, digest, require, warmups
from ledger import start, check_setup, checked_receipt, final_record, witness
from progress import Cursor, publish
from judge import judge

T0 = datetime(2026, 1, 1, tzinfo=timezone.utc)


def stamp(seconds):
    """Map a simulated offset to a synthetic UTC timestamp."""
    return (T0 + timedelta(seconds=seconds)).strftime("%Y-%m-%dT%H:%M:%SZ")


def trace(pl, st, i, previous, *, interrupted=None):
    # Artificial UTC times. One invented second per six processes.
    """Emit a deterministic sequence of complete or interrupted progress events."""
    offset = 600 * i
    cursor = Cursor(pl, st, i, previous, stamp(offset))
    out = [cursor.advance("opened", 0, 0, stamp(offset))]
    for warm in range(6, len(cursor.warm) + 1, 6):
        out.append(cursor.advance("warming", warm, 0, stamp(offset + 40 + warm // 6)))
    for done in range(6, len(cursor.jobs) + 1, 6):
        phase = "awaiting-archive" if done == len(cursor.jobs) else "running"
        at = stamp(offset + 40 + (len(cursor.warm) + done) // 6)
        if interrupted is not None and done >= interrupted:
            out.append(cursor.advance("interrupted", len(cursor.warm), interrupted, at))
            break
        out.append(cursor.advance(phase, len(cursor.warm), done, at))
    return out


def example(preflight=None):
    """Assemble artificial costs and a self-consistent receipt chain."""
    pl = load()
    env = dict(
        host="synthetic",
        kernel="fixture",
        machine="i9-10900K",
        microcode="fixture",
        rustc=pl["runtime"]["rustc"],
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
        branches={"D": 500, "J": 500},
        files={c["file"]: c["gz_sha256"] for c in pl["corpora"].values()},
    )
    exact = []
    directory = preflight or (HERE.parent / "data/dry")
    for line in (directory / "exactness.jsonl").read_text().splitlines():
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
    st = start(pl, stamp(0), "f" * 40)
    setup = check_setup(pl, st, env, exact)
    warm = []
    for r in exact:
        s = dict(
            r,
            prespin_ms=100,
            mhz_before=4800,
            mhz_after=4800,
            package_c=65,
            wall=0.032,
            cpu=0.051,
            others_s=0.0096,
            busy_s=0.0606,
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
            machine_after=env,
            setup=digest(setup),
            copies={a: env["executables"][a[-1]] for a in pl["arms"]},
            completeness=life.completeness_record(
                st["attempt"], st["registration"], i, pl["batches"]
            ),
            progress=trace(pl, st, i, receipts[-1] if i else st),
            active_started_at=stamp(600 * i),
            active_ended_at=stamp(600 * i + 500),
            effort_seconds=500,
            quiet_seconds=30,
            quiet_probes=[dict(seconds=2, total=1.6, peak=0.7)] * 14
            + [dict(seconds=2, total=0.3, peak=0.1)],
            quiet=True,
            overran=False,
            outside=0.3,
            throttle_delta=0,
            warmup=[lookup[pair] for pair in warmups(pl, i)],
            samples=samples,
        )
        rec, _ = checked_receipt(
            pl, st, setup, receipts, b, digest(["synthetic", i])[:40], stamp(600 * i + 520)
        )
        receipts.append(rec)
        batches.append(b)
        events[f"batch-{i:04}"] = rec
    events["evidence"] = final_record(st, receipts)
    return pl, env, exact, events, batches, T0 + timedelta(seconds=pl["batches"] * 600)


def prefix(events, n):
    """Take only the first n sealed batches and the started receipt."""
    return {
        "started": events["started"],
        **{k: v for k, v in events.items() if k.startswith("batch-") and v["index"] < n},
    }


def main(out, preflight=None):
    """Export the synthetic archive, witness and expected observations."""
    out.mkdir()
    p, m, e, ev, bs, now = example(preflight)
    st = ev["started"]
    for k, v in ev.items():
        publish(out / (k + ".json"), v)
    flight = trace(p, st, 1, ev["batch-0000"], interrupted=215)
    # Preserve the whole fixture, including every round marker, in a portable format.
    payload = dict(machine=m, preflight=e, events=ev, bundles=bs, inflight=None)
    with (out / "archive.json.gz").open("xb") as f:
        f.write(
            gzip.compress(
                json.dumps(
                    payload, sort_keys=True, separators=(",", ":"), allow_nan=False
                ).encode(),
                mtime=0,
            )
        )
    publish(
        out / "witness.json",
        dict(synthetic=True, sha256=witness(ev, None), at=stamp(p["batches"] * 600)),
    )
    publish(out / "interrupted-example.json", flight)
    summaries = {}
    for n in (0, 1, 10, p["batches"]):
        part = prefix(ev, n)
        interim = judge(p, m, e, part, bs[:n], now, trusted=witness(part, None), inflight=None)
        require(set(interim) == {"progress"}, "partial comparison")
        summaries[str(n)] = interim["progress"]
    summaries["interrupted"] = judge(
        p, m, e, prefix(ev, 1), bs[:1], now, trusted=witness(prefix(ev, 1), flight), inflight=flight
    )["progress"]
    final = judge(p, m, e, ev, bs, now, trusted=witness(ev, None), inflight=None)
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
    main(*map(Path, sys.argv[1:]))
