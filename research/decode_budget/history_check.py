"""Read the published scaling evidence, rederive every point from mirrored raw rounds and check the signed-off version."""

from collections import defaultdict
import subprocess
import hashlib
import io
import json
import math
from pathlib import Path
import sys
import tarfile

HERE = Path(__file__).resolve().parent
PINS = {
    "0.1.4": (
        "60b9bd0daeb3bf150b7c112d695e2f9827177b10",
        "3cd7e839685e195d6ec2f31073d9511a1b0611f4f63b76ebf412e81fa5279107",
    ),
    "0.1.5": (
        "82faf6d60cc887c1d3dec695ffca30dd523f5ca1",
        "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197",
    ),
}


# The release run's own frozen checkout predates the attachment of this receipt.
RELEASE = dict(
    head="bc22f3622fc168cf8e7f092427e03078575892bc",
    commit="509f83c0db0d60f2dc3ce58edef5df95eaf90d29",
    bundle="i9-release-0-1-5-v2/20261231T203633Z.tar.gz",
    sha256="21c9ea0877a3c813dae7d980a813c2040f530512a6d86c239281cca08a99cc77",
)


def read(commit, path):
    """Use the local clone, never a moving URL or a selected subset of rounds."""
    return subprocess.check_output(["git", "show", f"{commit}:{path}"], cwd=HERE)


def geo95(values):
    """Use the wider Student interval over paired log means and consecutive batches."""
    t = {56: 2.0040447833, 112: 1.9815667571, 224: 1.9706589609}
    assert len(values) in (112, 224, 448)
    logs = [math.log(v) for v in values]
    m = math.fsum(logs) / len(logs)
    widths = []
    for n in sorted({56, len(values) // 2}):
        w = len(values) // n
        y = [math.fsum(logs[i : i + w]) / w for i in range(0, len(logs), w)]
        assert len(y) == n
        widths.append(t[n] * math.sqrt(math.fsum((v - m) ** 2 for v in y) / (n * (n - 1))))
    return [math.exp(m + i * max(widths)) for i in (0, -1, 1)]


def check(values, ref):
    """Verify all three fields independently of the shared reader."""
    ours = geo95(values)
    for x, y in zip(ours, ref, strict=True):
        assert math.isclose(x, y, rel_tol=1e-11)
    return ours


def verify(version, scaling, reviewed):
    """Verify the exact registered archive and recalculate all three curves."""
    p = scaling.protocol
    pin = p.pin(version)
    (r,) = [v for v in p.SERIES["releases"] if v["version"] == version]
    receipt = r["receipt"]
    if version == "0.1.5":
        assert receipt is None or receipt == RELEASE
        receipt = RELEASE
    else:
        assert receipt["commit"] == "b38620ebf2d6312435fe17b1f7ac02f3ea9e723d"
    assert pin["version"] == version
    assert (pin["source"], pin["crate_sha256"]) == PINS[version]
    for tag in ["v", "py-"]:
        actual = subprocess.check_output(
            ["git", "rev-parse", f"{tag}{version}^{{commit}}"], cwd=HERE, text=True
        )
        assert actual.strip() == pin["source"]
    assert pin["gzip_sha256"] == "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13"
    assert (
        pin["decoded_sha256"] == "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868"
    )
    assert pin["decoded_bytes"] == 268385295 and pin["gzip_bytes"] == 40095641
    assert pin["threads"] == [1, 2, 4, 6, 8, 10, 12, 16, 20]
    assert pin["rust"] == "1.99.1"
    head = receipt["head"]
    freeze = read(head, f"bench/i9-release-{version}-v2.frozen").decode()
    paths = {}
    for line in freeze.splitlines():
        sha, name = line.split()
        assert hashlib.sha256(read(head, name)).hexdigest() == sha
        assert name not in paths
        paths[name] = sha
    for f in [
        "bench/scaling/protocol.py",
        "bench/scaling/run.py",
        "bench/scaling/build.sh",
        "bench/scaling/driver.rs",
        "bench/scaling/driver.c",
        "bench/bundle.sh",
        ".cargo/config.toml",
        "rust-toolchain.toml",
        "docs/scripts/release_scaling.py",
    ]:
        assert hashlib.sha256((reviewed / f).read_bytes()).hexdigest() == paths[f]
    assert len(paths) == 13

    def recipe_body(commit):
        recipe = read(commit, ".just/bench.just")
        return recipe.split(b"_i9-release VERSION DRY:", 1)[1].split(b"\n\n", 1)[0]

    assert recipe_body(head) == recipe_body(RELEASE["head"])
    previous = json.loads(read(head, "bench/scaling/series.json"))
    (item,) = [x for x in previous.pop("releases") if x["version"] == version]
    assert item.pop("receipt") is None
    assert previous | item == pin
    verified = scaling.replay(version, receipt, read)

    def rows(n):
        member = prefix + "/" + n + ".jsonl"
        return [json.loads(line) for line in tar.extractfile(member)]

    data = read(receipt["commit"], receipt["bundle"])
    prefix = Path(receipt["bundle"]).name.removesuffix(".tar.gz")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        raw = rows("samples")
        health = rows("health")
        checks = rows("checks")
        identity = json.load(tar.extractfile(prefix + "/identity.json"))
    assert (len(raw), len(health), len(checks)) == (8208, 8209, 32)
    elapsed = defaultdict(list)
    for idx, track, arm, t, ns in raw:
        if idx:
            elapsed[track, arm, t].append(ns)
    tracks = {}
    for name, series in verified.items():

        def times(t, arm="upigz"):
            return elapsed[name, arm, t]

        def throughput(ns):
            return [pin["decoded_bytes"] / x for x in ns]

        def ratios(a, b):
            return [x / y for x, y in zip(a, b, strict=True)]

        aa = check(ratios(times(10), times(10, "duplicate")), series["aa"])
        assert 0.95 <= aa[1] <= aa[2] <= 1.05
        baseline = times(1, "libdeflate")
        assert bool(baseline) == (name != "stream")
        if baseline:
            check(throughput(baseline), series["baseline"])
        cells = {}
        for point in series["points"]:
            t = point["threads"]
            ns = times(t)
            gb = check(throughput(ns), point["gbps"])
            if baseline:
                check(ratios(baseline, ns), point["relative"])
            else:
                assert point["relative"] is None
            cells[t] = dict(samples=len(ns), gbps=gb, ms=pin["decoded_bytes"] / gb[0] / 1e6)
        assert list(cells) == pin["threads"]
        tracks[name] = dict(aa=aa, points=cells)
    return dict(
        receipt=receipt,
        identity=identity,
        tracks=tracks,
        freeze=len(paths),
        timings=len(raw),
        health=len(health),
        checks=len(checks),
        temp_C=[f(x["temp_mc"] for x in health) / 1000 for f in [min, max]],
        governors=health[0]["governors"],
    )


def main():
    """Use the reviewed version of the History scorer with the two official release pins."""
    if not __debug__:
        sys.exit("Enable assertions for History verification")
    reviewed = Path(sys.argv[1]).resolve()
    anchor = "6c75134e61914845b2ec67beafe997afaa8ad880"
    for filename in ("docs/scripts/release_scaling.py", "bench/scaling/protocol.py"):
        assert (reviewed / filename).read_bytes() == read(anchor, filename)
    sys.path.insert(0, str(reviewed / "docs/scripts"))
    import release_scaling

    results = {v: verify(v, release_scaling, reviewed) for v in PINS}
    a, b = results.values()
    assert a["identity"]["machine"] == b["identity"]["machine"]
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
