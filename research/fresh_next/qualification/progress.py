"""Local append-only progress primitives for a future locked adapter."""

import os, json, tempfile
from pathlib import Path
from grid import require, life, digest, expected


def publish(path, record):
    """Commit once, even after restart. The parent must already exist."""
    path = Path(path)
    fd, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(record, f, sort_keys=True, allow_nan=False)
            f.write("\n")
            f.flush()
            os.fsync(f.fileno())
        os.link(name, path)
        directory = os.open(path.parent, os.O_DIRECTORY | os.O_RDONLY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        os.unlink(name)


def progress(plan, st, i, done, at, elapsed, previous, phase):
    jobs = list(expected(plan, i))
    require(type(done) is int and 0 <= done <= len(jobs), "invalid cursor")
    require(phase in ("opened", "running", "interrupted", "awaiting-archive"), "progress phase")
    require(life.ts(at) and type(elapsed) is int and elapsed >= 0, "invalid progress clock")
    require(st["registration"] == life.registration_digest(plan), "registration drift")
    if phase == "opened":
        require(done == 0, "open mid-batch")
    if phase == "awaiting-archive":
        require(done == len(jobs), "incomplete batch")
    return dict(
        attempt=st["attempt"],
        registration=st["registration"],
        batch=i,
        run=life.batch_id(st["attempt"], i),
        phase=phase,
        at=at,
        elapsed_seconds=elapsed,
        planned=len(jobs),
        completed=done,
        last=jobs[done - 1] if done else None,
        pending=jobs[done] if done < len(jobs) else None,
        prior_receipt=digest(previous),
        resumable=False,
    )
