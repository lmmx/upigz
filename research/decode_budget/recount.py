"""Check the pinned qualification archive and rederive all four decision statistics from raw time rows."""

import hashlib
import math
import json
import sys
import subprocess
import importlib.util
import tarfile
import statistics
import io
import tempfile
from pathlib import Path
from collections import defaultdict


def git(*args):
    """Read Git objects from the local clone."""
    return subprocess.check_output(["git", *args])


def blob(ref, name):
    """Read a file pinned to a specific commit."""
    return git("show", f"{ref}:{name}")


def h(b):
    """Hash the original bytes."""
    return hashlib.sha256(b).hexdigest()


def agree(a, b):
    """Compare all estimates with a tolerance for floating point rounding."""
    if isinstance(a, list):
        assert len(a) == len(b)
        for x, y in zip(a, b):
            agree(x, y)
    elif isinstance(a, float):
        assert math.isclose(a, b, rel_tol=1e-11, abs_tol=1e-11), (a, b)
    else:
        assert a == b, (a, b)


def ci(values):
    """Recompute geometric means and the wider of two correlated-sample intervals."""
    # Standard t values at each of the frozen block counts.
    t = {12: 2.2009851601, 16: 2.1314495456, 24: 2.0686576104, 32: 2.0395134464}
    assert len(values) in (48, 64)
    obs = [math.log(v) for v in values]
    center = math.fsum(obs) / len(obs)
    errors = []
    for stride in (2, 4):
        n = len(obs) // stride
        blocks = [math.fsum(obs[j : j + stride]) / stride for j in range(0, len(obs), stride)]
        errors.append(
            t[n] * math.sqrt(math.fsum((x - center) ** 2 for x in blocks) / (n * (n - 1)))
        )
    return [math.exp(center + q * max(errors)) for q in (0, -1, 1)]


def confirm(root, ref, bundle, sha, reviewed):
    """Check file identities, exactness, host, sample counts and decision statistics."""

    def obj(name):
        return json.loads((root / name).read_text())

    def rows(name):
        return [json.loads(line) for line in (root / name).read_text().splitlines()]

    meta = obj("identity.json")
    assert meta["dry"] is False
    pin = meta["pin"]
    head = meta["head"]
    is_new = meta["baseline"]["version"] == "0.1.4"
    folder = "bench/qual_0_1_5" if is_new else "bench/qual_0_1_4_v2"
    files_hash = "bench/i9-qual-0.1.5.frozen" if is_new else "bench/i9-qual-0.1.4-v2.frozen"
    frozen = {}
    for line in blob(head, files_hash).decode().splitlines():
        digest, path = line.split()
        assert h(blob(head, path)) == digest
        frozen[path] = digest
    assert (
        folder + "/protocol.py" in frozen
        and folder + "/run.py" in frozen
        and folder + "/pin.json" in frozen
    )
    assert json.loads(blob(head, folder + "/pin.json")) == pin
    for path in ("src", "Cargo.toml", "Cargo.lock"):
        for commit in (pin["candidate_commit"], head):
            assert (
                git("rev-parse", commit + ":" + path).decode().strip()
                == pin["candidate_source"][path]
            )
    # Import the locally reviewed module only if byte-identical to the frozen scorer.
    modfile = reviewed / folder / "protocol.py"
    assert h(modfile.read_bytes()) == frozen[folder + "/protocol.py"]
    spec = importlib.util.spec_from_file_location("frozen", modfile)
    protocol = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(protocol)
    assert protocol.BASELINE == meta["baseline"]
    assert pin["baseline_crate_sha256"] == protocol.BASELINE["crate_sha256"]
    assert pin["baseline_vcs"] == protocol.BASELINE["source"]
    if is_new:
        assert (
            pin["baseline_crate_sha256"]
            == "3cd7e839685e195d6ec2f31073d9511a1b0611f4f63b76ebf412e81fa5279107"
        )
        assert pin["baseline_vcs"] == "60b9bd0daeb3bf150b7c112d695e2f9827177b10"
    assert (root / "commits.txt").read_text().split() == ["head", head, "base", pin["baseline_vcs"]]
    assert "rustc 1.99.1" in (root / "build.txt").read_text()
    m = {}
    for line in (root / "SHA256SUMS").read_text().splitlines():
        digest, name = line.split()
        assert (
            name in protocol.MANIFEST and name not in m and h((root / name).read_bytes()) == digest
        )
        m[name] = digest
    assert set(m) == set(protocol.MANIFEST)
    programs = {k: v for k, v in m.items() if k.startswith("upigz-") or k == "launch"}
    assert len(programs) == 7
    inputs = {n: d for d, n in map(str.split, (root / "inputs.txt").read_text().splitlines())}
    assert inputs.pop(pin["baseline_crate"]) == pin["baseline_crate_sha256"]
    for corpus, s in protocol.CORPORA.items():
        for ext, kind in ((".gz", "gzip"), (".decoded", "decoded")):
            assert inputs.pop(corpus + ext) == s[kind + "_sha256"]
    assert not inputs
    checks = [
        [
            f,
            c,
            a,
            t,
            True,
            protocol.CORPORA[f]["decoded_bytes"],
            protocol.CORPORA[f]["decoded_sha256"],
        ]
        for f, c, ts, _, _, _ in protocol.STEPS
        for a in ("base", "cand")
        for t in ts
    ]
    assert rows("checks.jsonl") == checks and len(checks) == 68
    protocol.check_machine(meta["machine"])
    health = rows("health.jsonl")
    protocol.check_health(health)
    raw = rows("samples.jsonl")
    assert len(raw) == 4300 and len(health) == 4301
    report = protocol.score(raw)
    assert (
        report == obj("report.json")
        and report["verdict"] == (root / "outcome.txt").read_text().strip()
    )
    status = dict(
        archive=bundle,
        ref=ref,
        sha256=sha,
        head=head,
        pinned=pin,
        verdict=report["verdict"],
        temp_C=[f(r["temp_mc"] for r in health) / 1e3 for f in (min, max)],
        governors=health[0]["governors"],
        health=len(health),
        machine=meta["machine"],
        checks=len(checks),
        timings=len(raw),
        manifest_files=len(m),
        programs=programs,
        freeze_files=len(frozen),
    )
    if not report["valid"]:
        return status
    samples = defaultdict(list)
    for f, c, r, a, t, *metrics in raw:
        if r:
            samples[f, c, t, a].append(metrics)
    cells = []
    for step, group in report["cells"].items():
        f, c = step.split(":")
        size = protocol.CORPORA[f]["decoded_bytes"]

        def read(threads, arm, col=0):
            return [r[col] for r in samples[f, c, threads, arm]]

        def rat(x, y):
            return ci([a / b for a, b in zip(x, y, strict=True)])

        aa = rat(read(10, "base"), read(10, "dup"))
        agree(aa, report["aa"][step]["aa"])
        assert 0.95 <= aa[1] <= aa[2] <= 1.05
        for row in group:
            t = row["threads"]
            b, q = read(t, "base"), read(t, "cand")
            wall = rat(q, b)
            peak = statistics.median(read(t, "cand", 3)) / statistics.median(read(t, "base", 3))
            qb = ci([size / x for x in b])
            qq = ci([size / x for x in q])
            agree(wall, row["ratio"])
            agree(peak, row["rss_ratio"])
            agree(qb, row["base_gbps"])
            agree(qq, row["cand_gbps"])
            cpu = rat(read(t, "cand", 2), read(t, "base", 2))
            agree(cpu, row["cpu_ratio"])
            cell = dict(
                corpus=f,
                contract=c,
                t=t,
                wall=wall,
                base=qb,
                cand=qq,
                elapsed_ms=[size / qb[0] / 1e6, size / qq[0] / 1e6],
                cpu=cpu,
                busy=[sum(read(t, a, 2)) / sum(read(t, a)) for a in ("base", "cand")],
                peak=peak,
                peak_mib=[statistics.median(read(t, a, 3)) / 1024 for a in ("base", "cand")],
            )
            if c in ("stream", "fresh"):
                # drop_ns already includes call_ns. This phase sum is a diagnostic only.
                inclusive = [
                    [sum(x[i] for i in [1, 8, 10]) for x in samples[f, c, t, a]]
                    for a in ("cand", "base")
                ]
                cell["incl_load_drop_teardown"] = rat(*inclusive)
            cells.append(cell)
    assert len(cells) == 34
    primary = [z for z in cells if z["corpus"] == "wd-256" and z["contract"] != "cli-jcc"]
    second = [z for z in cells if z["corpus"] == "silesia" and z["contract"] != "cli-jcc"]
    assert len(primary) == len(second) == 13
    focus = next(z for z in primary if z["contract"] == "stream" and z["t"] == 20)
    if is_new:
        checks2 = {
            "primary_stream_gain": focus["wall"][2] < 1,
            "primary_no_loss": all(x["wall"][1] <= 1 and x["wall"][0] <= 1.03 for x in primary),
            "secondary_bounded": all(x["wall"][0] <= 1.05 for x in second),
            "memory_bound": all(x["peak"] <= 1.10 for x in cells),
        }
        assert checks2 == {k: x["ok"] for k, x in report["gates"].items()}
        assert all(checks2.values()) == report["adopted"]
        assert (focus["cand"][1] >= 10) == report["target"].startswith("MET beyond noise")
        status.update(target=report["target"])
    status.update(focus=focus, aa=report["aa"], gates=report["gates"], cells=cells)
    return status


def main():
    """Verify the digest and replay one receipt against a reviewed local checkout."""
    if not __debug__:
        sys.exit("Enable assertions to check qualification")
    ref, bundle, sha, reviewed = sys.argv[1:]
    data = blob(ref, bundle)
    assert sha == h(data) == blob(ref, bundle + ".sha256").decode().split()[0]
    with tempfile.TemporaryDirectory() as scratch:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
            tar.extractall(scratch, filter="data")
        root = Path(scratch) / Path(bundle).name.removesuffix(".tar.gz")
        print(json.dumps(confirm(root, ref, bundle, sha, Path(reviewed)), indent=2))


if __name__ == "__main__":
    main()
