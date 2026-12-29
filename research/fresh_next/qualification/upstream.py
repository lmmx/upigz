"""Local transport drill using only a synthetic archive and pinned mibz2 readers.

Never calls step, fetch, run, prepare, measure, publish or submit. All
transport objects are local to a temporary Git repository without a remote.
"""

import gzip
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, coop, life, require, make, panel_plan, digest
from ledger import replay
from readback import parse

UPSTREAM = "cb1d3f1beb1ce35c269798c526f4488a40e6f488"
DRIVER = "4774c42b548144ab8c246b0bf281547657233995730aae073893edca9f0d8800"
EXAMPLE = HERE.parent / "data/receipts"


def git(repo, *args):
    """Run a local Git command in the disposable fixture or pinned source checkout."""
    return subprocess.check_output(["git", "-C", repo, *args])


def driver_from_git(repo, scratch):
    """Check exact upstream hashes and import the verified driver in isolation."""
    import hashlib

    require(
        not os.environ.get("WORKSTATION_HOUSING_STAGING")
        and not os.environ.get("COOP_MEASURE_MODULE"),
        "offline fixture only",
    )
    pins = {}
    for path, local in (
        ("bench/cooperative.py", None),
        ("bench/coop_measure.py", coop),
        ("frontier/tools/experiment_lifecycle.py", life),
    ):
        source = git(repo, "show", UPSTREAM + ":" + path)
        pins[path] = hashlib.sha256(source).hexdigest()
        target = scratch / path
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_bytes(source)
        if local is not None:
            require(Path(local.__file__).read_bytes() == source, "upstream drift")
    require(pins["bench/cooperative.py"] == DRIVER, "driver hash")
    spec = importlib.util.spec_from_file_location(
        "offline_cooperative", scratch / "bench/cooperative.py"
    )
    driver = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(driver)
    return driver, pins


def bundle(root, path, names):
    """Put an artificial payload in the tar layout expected by the upstream reader."""
    with tarfile.open(path, "w:gz", compresslevel=1) as tf:
        for n in names:
            tf.add(root / n, arcname="artificial/" + n)


def encoded(x):
    """Serialize a synthetic record consistently for round-trip comparison."""
    return json.dumps(x, sort_keys=True, allow_nan=False, separators=(",", ":")).encode()


def refusal(fn, expect):
    """Check that the upstream verifier refuses the intended broken case."""
    try:
        fn()
    except ValueError as e:
        require(expect in str(e), str(e))
        return str(e)
    raise ValueError("accepted negative control " + expect)


def exercise(mod, pl, p, subgrid, events, work, interruption):
    # The upstream driver offers one uniform measure grid, so exercise
    # each cell separately. These are synthetic, non-dispatchable views.
    """Project one panel and exercise restart recovery without any remote."""
    view = dict(pl, panels=[p], **panel_plan(pl, p))
    view["recipe"] = "synthetic-" + p["id"]
    mod.validate(view)
    require(not coop.validate_measure(view), "measure projection")
    plan_path = work / "plan.json"
    plan_path.write_bytes(encoded(view))
    pin = events["started"]["pin"]
    identity = mod.host_identity(view, pin)
    reg = identity["registration"]
    require(reg == life.registration_digest(view), "registration dialect")
    attempt = view["recipe"] + "/20260101T000000Z-" + pin[:12]
    repo = work / "transport"
    repo.mkdir()
    git(repo, "init", "-q")
    require(git(repo, "remote") == b"", "fixture must have no remote")
    mod.GIT_CWD = repo
    receipts = repo / "receipts" / attempt
    receipts.mkdir(parents=True)
    (receipts / "started.json").write_bytes(
        encoded(dict(pin=pin, registration=reg, started_at=events["started"]["started_at"]))
    )
    initial = work / "local"
    initial.mkdir()
    saved = []
    for i, r in enumerate(subgrid):
        name = f"batch-{i:04}"
        mark = mod.completeness(attempt, reg, i, pl["batches"])
        require(
            mark == life.completeness_record(attempt, reg, i, pl["batches"]), "completeness dialect"
        )
        item = events[name]
        row = dict(
            r,
            identity=identity,
            active_started_at=item["active_started_at"],
            active_ended_at=item["active_ended_at"],
        )
        rec = mod.batch_receipt(row, view, attempt, item["occupancy_seconds"])
        for k, value in rec.items():
            if k not in ("attempt", "registration"):
                require(value == item[k], "receipt field " + k)
        raw = encoded(row)
        saved.append(raw)
        if i >= interruption:
            continue
        parts = [name + ".json", name + ".sha256", "completeness.json"]
        (initial / parts[0]).write_bytes(raw)
        (initial / parts[1]).write_text(mod.digest(raw))
        (initial / parts[2]).write_bytes(encoded(mark))
        archive = repo / (name + ".tar.gz")
        bundle(initial, archive, parts)
        (receipts / (name + ".json")).write_bytes(
            encoded(dict(rec, bundle=archive.name, sha256=mod.digest(archive.read_bytes())))
        )

    # Create a local tree only. No branch, commit, tag, remote, fetch or push.
    def snapshot():
        git(repo, "add", "--all")
        return git(repo, "write-tree").decode().strip()

    ref = snapshot()
    state = work / "restart" / "state"
    original = work / "local"
    original.rename(work / "unavailable")
    require(not state.exists() and not original.exists(), "unexpected state")

    def recover():
        return mod.recover(plan_path, state, pin, attempt, ref=ref, fetch=False)

    require(recover() == interruption, "progress count")
    require(
        parse((state.parent / "resumable").read_bytes()) == {"pin": pin, "next": interruption},
        "wrong boundary",
    )
    require(
        all((state / f"batch-{i:04}.json").read_bytes() == saved[i] for i in range(interruption)),
        "not byte identical",
    )
    partial = mod.records(state, view, identity)
    require(
        sum(r["effort_seconds"] for r in partial)
        == sum(r["effort_seconds"] for r in subgrid[:interruption]),
        "lost effort",
    )
    negatives = {}
    if p["id"] == "p01":
        negatives["partial_final"] = refusal(
            lambda: mod.verify(state, view, identity), "incomplete grid"
        )
        (state / "inflight").write_text("open")
        negatives["open"] = refusal(recover, "interrupted")
        (state / "inflight").unlink()
        first = state / "batch-0000.json"
        first.write_bytes(saved[0] + b" ")
        negatives["local_drift"] = refusal(recover, "disagrees")
        first.write_bytes(saved[0])
        last = repo / f"batch-{interruption - 1:04}.tar.gz"
        last.write_bytes(last.read_bytes() + b"changed")
        healthy = ref
        ref = snapshot()
        negatives["archive_drift"] = refusal(recover, "receipt digest")
        ref = healthy
        require(recover() == interruption, "repeat recovery changed the boundary")
    for i in range(interruption, len(saved)):
        target = state / f"batch-{i:04}"
        target.with_suffix(".json").write_bytes(saved[i])
        target.with_suffix(".sha256").write_text(mod.digest(saved[i]))
    require(len(mod.verify(state, view, identity)) == len(saved), "incomplete view")
    (state / "completeness.json").write_bytes(
        encoded(mod.completeness(attempt, reg, len(saved) - 1, len(saved)))
    )
    final = work / "final.tar.gz"
    bundle(state, final, [x.name for x in state.iterdir()])
    outcome = mod.verify_bundle(final)
    require(outcome == dict(batches=len(saved), registration=reg, roles=pl["roles"]), "wrong final")
    return dict(
        panel=p["id"],
        projection=reg,
        recovered=interruption,
        byte_identical=True,
        retained_effort=sum(r["effort_seconds"] for r in partial),
        charged_with_archival=events[f"batch-{interruption - 1:04}"]["total_seconds"],
        final_batches=outcome["batches"],
        verified_samples=sum(len(r["samples"]) for r in subgrid),
        refusals=negatives,
    )


def main(repo):
    """Verify all synthetic panel projections using the original cooperative readers."""
    pl = make()
    x = parse(gzip.decompress((EXAMPLE / "archive.json.gz").read_bytes()))
    w = parse((EXAMPLE / "witness.json").read_bytes())
    require(
        w["synthetic"] is True and x["machine"]["host"] == "synthetic", "synthetic fixture only"
    )
    status, grid = replay(
        pl,
        x["machine"],
        x["preflight"],
        x["events"],
        x["bundles"],
        life.ts(w["at"]),
        trusted=w["sha256"],
        inflight=x["inflight"],
    )
    require(status["state"] == "complete", "bad aggregate")
    with tempfile.TemporaryDirectory() as tmp:
        mod, pins = driver_from_git(repo, Path(tmp))
        require(mod.registration_digest(pl) == life.registration_digest(pl), "aggregate identity")
        views = []
        for i, p in enumerate(pl["panels"]):
            with tempfile.TemporaryDirectory(dir=tmp) as work:
                views.append(
                    exercise(mod, pl, p, grid[p["id"]], x["events"], Path(work), 1 + i % 23)
                )
    require(sum(v["verified_samples"] for v in views) == 35424, "missing projection")
    print(
        json.dumps(
            dict(
                upstream=UPSTREAM,
                pins=pins,
                synthetic=True,
                aggregate_registration=life.registration_digest(pl),
                fixture_sha256=digest(x),
                views=views,
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
