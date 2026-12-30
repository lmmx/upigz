"""Build the public series solely from registered releases and reviewed receipts."""

import hashlib
import io
import json
import re
import sys
import tarfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "bench"))
from scaling import protocol as v1  # noqa: E402
from scaling.protocol import need  # noqa: E402

REPO = "https://github.com/lmmx/upigz"


def replay(version, receipt, read):
    """Recompute the plotted cells. Never trust a summary or scan for a winning run."""
    p = v1.pin(version)
    path = receipt["bundle"]
    prefix = "i9-release-" + version.replace(".", "-")
    need(re.fullmatch(rf"{prefix}/[0-9]{{8}}T[0-9]{{6}}Z\.tar\.gz", path), "wrong recipe")
    for k in ("head", "commit"):
        need(re.fullmatch("[a-f0-9]{40}", receipt[k]), f"invalid {k}")
    blob = read(receipt["commit"], path)
    sha = hashlib.sha256(blob).hexdigest()
    need(sha == receipt["sha256"], "wrong evidence digest")
    name = Path(path).name
    sidecar = read(receipt["commit"], path + ".sha256")
    need(sidecar == f"{sha}  {name}\n".encode(), "bad sidecar")
    root = name.removesuffix(".tar.gz") + "/"
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
        files = {}
        for f in tar:
            need(f.isfile() and f.name.startswith(root) and f.size < 50 << 20, "bad bundle entry")
            key = f.name[len(root) :]
            need(key not in files and "/" not in key, "duplicate or nested entry")
            files[key] = tar.extractfile(f).read()
    need(files["outcome.txt"] == b"VALID\n" and "DRY-RUN.txt" not in files, "not evidence")
    for name in ("console.log", "toolchain.txt", "build.txt", "lscpu.txt", *v1.BINS):
        need(files[name], f"missing {name}")
    v1.check_flags(json.loads(files["compile_commands.json"]))
    manifest = "".join(f"{hashlib.sha256(files[n]).hexdigest()}  {n}\n" for n in v1.MANIFEST)
    need(files["SHA256SUMS"] == manifest.encode(), "bad inner manifest")
    identity = json.loads(files["identity.json"])
    need(
        identity["dry"] is False and identity["head"] == receipt["head"] and identity["pin"] == p,
        "source or protocol mismatch",
    )
    v1.check_machine(identity["machine"], p)

    def records(name):
        return [json.loads(line) for line in files[name].splitlines()]

    need(records("checks.jsonl") == [[*a, p["decoded_sha256"]] for a in v1.arms()], "bad checks")
    v1.check_health(records("health.jsonl"))
    tracks = v1.score(records("samples.jsonl"))
    need(json.loads(files["report.json"]) == tracks, "summary does not replay")
    return tracks


def build(read):
    releases = []
    table = [
        "| Published crate | Date | Source | Physical i9 evidence |",
        "|---|---|---|---|",
    ]
    previous = None
    for item in v1.SERIES["releases"]:
        version, src, receipt = item["version"], item["source"], item["receipt"]
        need(re.fullmatch(r"\d+\.\d+\.\d+", version), "invalid version")
        current = tuple(map(int, version.split(".")))
        need(current > previous if previous else version == "0.1.0", "wrong release sequence")
        previous = current
        need(
            re.fullmatch("[0-9a-f]{40}", src)
            and re.fullmatch("[0-9a-f]{64}", item["crate_sha256"]),
            "missing publication identity",
        )
        tracks = None
        status = "Awaiting verified measurements"
        if receipt is not None:
            tracks = replay(version, receipt, read)
            status = f"[Verified bundle]({REPO}/blob/{receipt['commit']}/{receipt['bundle']})"
        releases.append({**item, "tracks": tracks})
        table.append(
            f"| [{version}](https://crates.io/crates/upigz/{version}) | {item['date']} "
            f"| [`{src[:8]}`]({REPO}/commit/{src}) | {status} |"
        )
    need(releases, "empty release series")
    return {**v1.SERIES, "releases": releases}, "\n".join(table) + "\n"
