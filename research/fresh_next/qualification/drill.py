"""Local disk restart drill. Operates only on the retained synthetic fixture."""

import gzip
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, require, load, life, digest
from progress import publish, Cursor
from ledger import check_setup, checked_receipt, final_record, witness
from readback import parse
from rehearse import stamp
from judge import judge

EXAMPLE = HERE.parent / "data/receipts"
PLAN = load()


def read(path):
    """Read an individual receipt with strict JSON decoding."""
    return parse(path.read_bytes())


def sequence(folder, prefix, n):
    """Require an exact numbered prefix with no missing or extra record."""
    paths = sorted(folder.glob(prefix + "*.json"))
    require(
        [f.name for f in paths] == [f"{prefix}{i:04}.json" for i in range(n)],
        "missing or extra file",
    )
    return [read(f) for f in paths]


def capture(root, now):
    """Model a read under exclusive custody of the latest journal, separate from payloads."""
    journal = root / "authority"
    archive = root / "archive"
    events = {p.stem: read(p) for p in (journal / "events").glob("*.json")}
    st = events["started"]
    require(st["pin"] == "f" * 40 and st["lane"] == "exploratory", "synthetic only")
    n = sum(k.startswith("batch-") for k in events)
    require(
        set(events) <= set(["started", "evidence"] + [f"batch-{i:04}" for i in range(n)]),
        "noncontiguous log",
    )
    setup = archive / "setup.json"
    if not setup.exists():
        require(n == 0 and len(events) == 1, "missing setup")
        return dict(
            state="recovery-required",
            detail="spent start without setup",
            next_batch=None,
            batches_done=0,
        )
    params = read(setup)
    env, exact = params["machine"], params["preflight"]
    require(env["host"] == "synthetic", "artificial input only")
    files = list((journal / "markers").iterdir())
    require(
        len(files) in (n, n + 1) and all(p.is_dir() for p in files),
        "missing or extra marker directory",
    )
    require(
        sorted(p.name for p in files) == [f"{i:04}" for i in range(len(files))],
        "marker directory order",
    )
    traces = []
    for i in range(len(files)):
        folder = journal / "markers" / f"{i:04}"
        size = len(list(folder.iterdir()))
        require(size, "unresolved opening")
        traces.append(sequence(folder, "mark-", size))
    flight = traces[-1] if len(files) > n else None
    trusted = witness(events, flight)
    # A verified but unreceipted bundle never advances the read cursor.
    count = len(list(archive.glob("batch-*.json")))
    require(count == n or (flight and count == n + 1), "orphan archive")
    bundles = sequence(archive, "batch-", count)
    for b, t in zip(bundles, traces):
        require(digest(t) == digest(b["progress"]), "marker drift")
    verdict = judge(
        PLAN, env, exact, events, bundles[:n], life.ts(now), trusted=trusted, inflight=flight
    )
    status = verdict["progress"]
    if status["state"] == "complete":
        require(
            digest(verdict) == read(EXAMPLE / "fixture.json")["result_sha256"], "readback drift"
        )
        status = dict(status, verified_result=digest(verdict))
    else:
        require(set(verdict) == {"progress"}, "interim results")
    return dict(status, witness=trusted, archives=count, markers=sum(map(len, traces)))


def observe(root, scenario, now, state, expected):
    # Deliberately no in-memory state, CLI arguments carry only the path and clock.
    """Start a new process and verify that only the expected boundary can advance."""
    raw = subprocess.check_output([sys.executable, "-I", __file__, "read", root, stamp(now)])
    rec = parse(raw)
    require((rec["state"], rec["next_batch"]) == (state, expected), scenario)
    print(
        json.dumps(
            dict(synthetic=True, scenario=scenario, observed=stamp(now), **rec), sort_keys=True
        ),
        flush=True,
    )


def marks(root, i, trace):
    """Store one durable create-once file per synthetic progress event."""
    folder = root / "authority" / "markers" / f"{i:04}"
    folder.mkdir()
    for m in trace:
        publish(folder / f"mark-{m['sequence']:04}.json", m)


def main():
    """Exercise isolated interruption snapshots and replay final publication from disk."""
    x = parse(gzip.decompress((EXAMPLE / "archive.json.gz").read_bytes()))
    ev = x["events"]
    st = ev["started"]
    env, preflight = x["machine"], x["preflight"]
    require(env["host"] == "synthetic" and st["pin"] == "f" * 40, "synthetic input required")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "clean"
        ledger = root / "authority" / "events"
        archive = root / "archive"
        ledger.mkdir(parents=True)
        (ledger.parent / "markers").mkdir()
        archive.mkdir()
        publish(ledger / "started.json", st)
        copy = Path(tmp) / "no-setup"
        shutil.copytree(root, copy)
        observe(copy, "spent-before-setup", 0, "recovery-required", None)
        # All interruption examples are isolated snapshots. No interrupted
        # measurement advances. Only intact publication is recoverable.
        setup = check_setup(PLAN, st, env, preflight)
        publish(archive / "setup.json", dict(machine=env, preflight=preflight))
        prior = []
        for i, b in enumerate(x["bundles"]):
            name = f"batch-{i:04}"
            rec = ev[name]
            cur = Cursor(PLAN, st, i, prior[-1] if i else st, b["active_started_at"])
            trace = [
                cur.advance(m["phase"], m["warmed"], m["completed"], m["at"]) for m in b["progress"]
            ]
            require(digest(trace) == digest(b["progress"]), "reconstructed trace")
            if i == 0:
                for label, stop in (("open", 1), ("warmup", 5)):
                    copy = Path(tmp) / label
                    shutil.copytree(root, copy)
                    marks(copy, 0, trace[:stop])
                    observe(copy, label, 50, "recovery-required", None)
            if i == 1:
                copy = Path(tmp) / "interrupted"
                shutil.copytree(root, copy)
                marks(copy, i, read(EXAMPLE / "interrupted-example.json"))
                observe(copy, "in-round-interruption", 720, "recovery-required", None)
            marks(root, i, trace)
            if i == 1:
                copy = Path(tmp) / "before-archive"
                shutil.copytree(root, copy)
                observe(copy, "before-archive", 1010, "recovery-required", None)
            publish(archive / (name + ".json"), b)
            if i == 1:
                observe(root, "archived-unpublished", 1110, "recovery-required", None)
            # Resolve publication entirely from the stored bytes.
            unit = read(archive / (name + ".json"))
            prior = sequence(ledger, "batch-", i)
            got, _ = checked_receipt(
                PLAN, st, setup, prior, unit, rec["evidence_commit"], rec["archived_at"]
            )
            require(digest(got) == digest(rec), "publication recovery")
            publish(ledger / (name + ".json"), got)
            prior.append(got)
            if i in (0, 1, 11, 22):
                observe(root, "after-receipt", 600 * i + 530, "yielded", i + 1)
        observe(root, "before-final", 14370, "recovery-required", None)
        publish(ledger / "evidence.json", final_record(st, sequence(ledger, "batch-", 24)))
        observe(root, "final", 14400, "complete", None)


if __name__ == "__main__":
    if len(sys.argv) == 1:
        main()
    else:
        require(len(sys.argv) == 4 and sys.argv[1] == "read", "unexpected arguments")
        print(json.dumps(capture(Path(sys.argv[2]), sys.argv[3])))
