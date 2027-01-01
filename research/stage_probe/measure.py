"""Default is an untimed, counters-off exactness run. See README for review gates."""

import argparse
from datetime import datetime, UTC
import gzip
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from build import HERE, PIN, ROOT, build, need, scaling
from design import (
    EVENT_ORDER,
    EVENTS,
    NAME,
    arms,
    control,
    environment,
    placements,
    plan,
    validate_labels,
)
from intervals import read_trace, reduce_trace, switches
from protocol import check_health, check_machine

digest = scaling.digest


def dump(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")


def line(log, data):
    print(json.dumps(data, separators=(",", ":")), file=log, flush=True)


def command(work, gz, arm, check):
    track, t, _, profile = arm
    binary = "stock" if control(profile) else "observed"
    if track == "cli":
        return [work / (binary + "-cli"), "-p", str(t), gz]
    return [work / (binary + "-api"), gz, str(t), track, "check" if check else "sample"]


def reference(gz, raw):
    need(gz.stat().st_size == PIN["gzip_bytes"] and digest(gz) == PIN["gzip_sha256"], "gzip pin")
    with gzip.open(gz) as src, raw.open("xb") as out:
        shutil.copyfileobj(src, out)
    need(
        raw.stat().st_size == PIN["decoded_bytes"] and digest(raw) == PIN["decoded_sha256"],
        "reference pin",
    )


def parse(path, check, arm):
    if arm[0] == "cli" and control(arm[3]):
        need(not path.exists(), "unexpected stock CLI trace")
        return None
    parsed = read_trace(path.read_text(), check, PIN["decoded_bytes"], EVENTS.get(arm[3], {}))
    validate_labels(parsed, arm)
    return parsed


def exact(work, gz, raw, masks):
    with (work / "checks.jsonl").open("x") as log:
        for i, arm in enumerate(arms()):
            trace, actual = raw.parent / "check.trace", raw.parent / "actual"
            trace.unlink(missing_ok=True)
            cmd = command(work, gz, arm, True)
            if masks:
                cmd = ["taskset", "-c", ",".join(map(str, masks[arm[2]])), *cmd]
            with actual.open("wb") as output:
                result = subprocess.run(
                    cmd,
                    env=environment(arm[3], trace, True),
                    stdout=output,
                    stderr=subprocess.PIPE,
                    check=True,
                    timeout=60,
                )
            need(not result.stderr, f"warning {arm}: {result.stderr!r}")
            subprocess.run(["cmp", raw, actual], check=True)
            parsed = parse(trace, True, arm)
            ledger = reduce_trace(parsed, {}) if parsed else dict(stages={}, boundaries=0)
            stages = sorted(ledger["stages"])
            # cmp implies the digest of the already hashed reference, byte for byte.
            line(
                log,
                dict(
                    arm=arm,
                    sha256=PIN["decoded_sha256"],
                    labels=stages,
                    boundaries=ledger["boundaries"],
                ),
            )
            if i % 25 == 0:
                print("verified", i + 1, arm, flush=True)


def gate(work, head, approved):
    need(approved == head and not scaling.output("git", "status", "--porcelain"), "review or tree")
    ready = "refs/tags/ready/" + NAME
    refs = scaling.output(
        "git", "ls-remote", "--tags", "origin", ready, ready + "^{}", "refs/tags/hold/" + NAME
    )
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(
        tags.get(ready + "^{}", tags.get(ready)) == head and not any("/hold/" in k for k in tags),
        "no ready signal for this exact head, or held",
    )
    m = scaling.machine(work, False)
    check_machine(m, PIN)
    check_health([scaling.health()], preflight=True)
    fields = dict(
        s.strip().split(":", 1)
        for s in Path("/proc/cpuinfo").read_text().split("\n\n")[0].splitlines()
        if ":" in s
    )
    fields = {k.strip(): v.strip() for k, v in fields.items()}
    need(
        (fields["vendor_id"], fields["cpu family"], fields["model"])
        == ("GenuineIntel", "6", "165"),
        "wrong PMU model",
    )
    cores = {i: int((scaling.CPU / f"cpu{i}/topology/core_id").read_text()) for i in m["affinity"]}
    masks = placements(cores)
    m.update(
        core_map=cores,
        masks=masks,
        cpuinfo=fields,
        paranoid=Path("/proc/sys/kernel/perf_event_paranoid").read_text().strip(),
        perf=perf_version(),
    )
    return m


def perf_version():
    try:
        return scaling.output("perf", "--version")
    except (OSError, subprocess.CalledProcessError):
        return None


def lock_machine():
    import fcntl

    state = Path(os.environ.get("XDG_STATE_HOME", ""))
    if not state.is_absolute():
        state = Path.home() / ".local/state"
    path = state / "workstation/queue.lock"
    path.parent.mkdir(parents=True, exist_ok=True)
    handle = path.open("a")
    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    return handle


def perf_record(data, cmd):
    result = subprocess.run(
        [
            "perf",
            "record",
            "-q",
            "-a",
            "--clockid",
            "mono",
            "-m",
            "256",
            "-e",
            "sched:sched_switch",
            "-e",
            "sched:sched_wakeup",
            "-e",
            "sched:sched_wakeup_new",
            "-o",
            data,
            "--",
            *cmd,
        ],
        capture_output=True,
        text=True,
        timeout=90,
    )
    need(
        result.returncode == 0 and not result.stderr.strip(), f"perf record: {result.stderr[:500]}"
    )


def perf_read(data, tids):
    result = subprocess.run(
        [
            "perf",
            "script",
            "--ns",
            "--show-lost-events",
            "-F",
            "trace:cpu,time,event,trace",
            "-i",
            data,
        ],
        capture_output=True,
        text=True,
        timeout=60,
    )
    need(
        result.returncode == 0 and not result.stderr.strip(), "perf script failed or reported loss"
    )
    need("sched_switch:" in result.stdout, "no switches")
    return switches(result.stdout, tids)


def scheduler_probe(machine, tmp):
    if not machine["perf"]:
        return "perf unavailable"
    data = tmp / "probe.data"
    try:
        perf_record(data, ["true"])
        perf_read(data, [])
    except (OSError, ValueError, subprocess.TimeoutExpired) as err:
        return str(err)
    finally:
        data.unlink(missing_ok=True)
    return None


def sample(work, gz, arm, machine, tmp):
    track, _, placement, profile = arm
    trace, receipt, data = (tmp / name for name in ("trace", "child.json", "sched.data"))
    trace.unlink(missing_ok=True)
    receipt.unlink(missing_ok=True)
    env = environment(profile, trace, False)
    if track == "cli" and control(profile):
        env = {"LC_ALL": "C"}
    cmd = [
        sys.executable,
        HERE / "launch.py",
        receipt,
        json.dumps(env),
        json.dumps(machine["masks"][placement]),
        *command(work, gz, arm, False),
    ]
    if profile == "sched":
        perf_record(data, cmd)
    else:
        subprocess.run(cmd, check=True, timeout=90)
    row = json.loads(receipt.read_text())
    parsed = parse(trace, False, arm)
    if parsed:
        row["trace"] = trace.read_text()
        if profile == "sched":
            try:
                row["switches"] = perf_read(data, parsed[0])
            finally:
                data.unlink(missing_ok=True)
        reduce_trace(parsed, EVENTS.get(profile, {}), row.get("switches"), machine["core_map"])
    return row


def collect(work, gz, machine, tmp):
    unavailable = scheduler_probe(machine, tmp)
    dump(work / "scheduler.json", {"unavailable": unavailable})
    with (
        gzip.open(work / "samples.jsonl.gz", "xt", compresslevel=1) as log,
        (work / "health.jsonl").open("x") as stats,
    ):
        first = scaling.health()
        check_health([first], preflight=True)
        line(stats, first)
        for key in plan():
            if key[-1] == "sched" and unavailable:
                row = {"unavailable": unavailable}
            else:
                row = sample(work, gz, key[2:], machine, tmp)
            line(log, dict(key=key, **row))
            h = scaling.health()
            line(stats, h)
            check_health([h], preflight=True)
            need(
                all(h[k] == first[k] for k in ("throttles", "governors")), "machine health changed"
            )
    need(digest(gz) == PIN["gzip_sha256"], "gzip changed during collection")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("gzip", type=Path)
    parser.add_argument("work", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--dry", action="store_true")
    mode.add_argument("--reviewed-i9", metavar="APPROVED_SHA")
    args = parser.parse_args()
    work, archive, gz = (p.resolve() for p in (args.work, args.archive, args.gzip))
    os.chdir(ROOT)
    os.environ["LC_ALL"] = "C"
    work.mkdir(mode=0o700)
    head = scaling.output("git", "rev-parse", "HEAD")
    dry = args.reviewed_i9 is None
    lock = None if dry else lock_machine()
    machine = None if dry else gate(work, head, args.reviewed_i9)
    info = dict(
        schema="upigz-stage/v1",
        created=datetime.now(UTC).isoformat(),
        pin=PIN,
        head=head,
        dry=dry,
        machine=machine,
        events=EVENTS,
        event_order=EVENT_ORDER,
        build=build(archive, work),
    )
    dump(work / "identity.json", info)
    with tempfile.TemporaryDirectory(prefix="wd-check-") as tmp:
        raw = Path(tmp) / "expected"
        reference(gz, raw)
        exact(work, gz, raw, machine and machine["masks"])
        need(digest(gz) == PIN["gzip_sha256"], "input changed")
        if dry:
            print("DRY complete. No timings, counters or scheduler recording.")
        else:
            collect(work, gz, machine, Path(tmp))
    if lock:
        lock.close()
    (work / "SHA256SUMS").write_text(
        "".join(f"{digest(p)}  {p.name}\n" for p in sorted(work.iterdir()) if p.is_file())
    )


if __name__ == "__main__":
    main()
