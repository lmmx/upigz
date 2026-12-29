"""Local append-only progress primitives for a future locked adapter."""

import os, json, tempfile
from pathlib import Path
from grid import ARMS, require, life, digest, expected, warmups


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


class Cursor:
    """Six-call durability boundaries. Every instance starts from a sealed unit."""

    def __init__(self, plan, st, i, previous, opened):
        self.jobs = list(expected(plan, i))
        self.warm = list(warmups(plan, i))
        require(plan["progress"]["every_calls"] == len(ARMS), "progress interval")
        self.step = len(ARMS)
        self.opened = life.ts(opened)
        require(st["registration"] == life.registration_digest(plan), "registration drift")
        require(self.opened and self.opened >= life.ts(st["started_at"]), "bad opening")
        if i:
            require(
                previous["run"] == life.batch_id(st["attempt"], i - 1)
                and previous["next_batch"] == i
                and previous["registration"] == st["registration"]
                and self.opened >= life.ts(previous["archived_at"]),
                "stale predecessor",
            )
        else:
            require(
                digest(previous) == digest(st) and opened == st["started_at"],
                "unbilled preparation",
            )
        self.identity = dict(
            attempt=st["attempt"],
            registration=st["registration"],
            batch=i,
            run=life.batch_id(st["attempt"], i),
            prior_receipt=digest(previous),
            planned=len(self.jobs),
            warmups=len(self.warm),
            resumable=False,
        )
        self.last = None

    def advance(self, phase, warm, done, at):
        """Return the next record to publish, fail closed on skips or rewinds."""
        stamp = life.ts(at)
        require(stamp and stamp >= self.opened, "progress time")
        require(
            type(warm) is int
            and 0 <= warm <= len(self.warm)
            and type(done) is int
            and 0 <= done <= len(self.jobs),
            "invalid cursor",
        )
        require(not done or warm == len(self.warm), "timed before warmup")
        pos = warm + done
        prev = self.last
        if prev is None:
            require(phase == "opened" and pos == 0 and stamp == self.opened, "missing opening")
        else:
            require(prev["phase"] not in ("interrupted", "awaiting-archive"), "terminal cursor")
            require(stamp >= life.ts(prev["at"]), "progress rewind")
            step = pos - prev["warmed"] - prev["completed"]
            if phase == "interrupted":
                require(0 <= step <= self.step, "missing round before interruption")
            else:
                want = (
                    "warming"
                    if not done
                    else "running"
                    if done < len(self.jobs)
                    else "awaiting-archive"
                )
                require(phase == want and step == self.step, "missing or duplicate progress")
        record = dict(
            **self.identity,
            phase=phase,
            at=at,
            sequence=prev["sequence"] + 1 if prev else 0,
            previous=digest(prev) if prev else None,
            elapsed_seconds=int((stamp - self.opened).total_seconds()),
            warmed=warm,
            completed=done,
            last=self.jobs[done - 1] if done else self.warm[warm - 1] if warm else None,
            pending=self.warm[warm]
            if warm < len(self.warm)
            else self.jobs[done]
            if done < len(self.jobs)
            else None,
        )
        self.last = record
        return record


def verify_trace(plan, st, i, previous, trace, until, *, bundle=None):
    """Replay every cursor transition and enforce elapsed time through each observed round."""
    require(type(trace) is list and trace, "opening missing")
    cursor = Cursor(plan, st, i, previous, trace[0]["at"])
    earliest = 0.0
    seen = 0
    if bundle is not None:
        require(bundle["active_started_at"] == trace[0]["at"], "opening time")
        rows = bundle["warmup"] + bundle["samples"]
        earliest = sum(p["seconds"] for p in bundle["quiet_probes"])
    for got in trace:
        want = cursor.advance(got["phase"], got["warmed"], got["completed"], got["at"])
        require(digest(got) == digest(want) and life.ts(got["at"]) <= until, "progress drift")
        if bundle is not None:
            end = got["warmed"] + got["completed"]
            # A long setup or earlier pause cannot pay for impossibly close
            # later markers. UTC receipts have one-second resolution.
            earliest += sum(r["wall"] + r["prespin_ms"] / 1000 for r in rows[seen:end])
            require(
                not end or earliest <= got["elapsed_seconds"] + 1,
                "progress earlier than work",
            )
            earliest = max(earliest, got["elapsed_seconds"])
            seen = end
    if bundle is not None:
        require(cursor.last["phase"] == "awaiting-archive", "unsealed progress")
    return cursor.last
