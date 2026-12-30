"""Build the public series solely from registered releases and reviewed receipts."""

import hashlib
import io
import json
import re
import sys
import tarfile
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "bench"))
from scaling import protocol  # noqa: E402
from scaling.protocol import need  # noqa: E402

REPO = "https://github.com/lmmx/upigz"


def version_key(version):
    need(re.fullmatch(r"\d+\.\d+\.\d+", version), "invalid version")
    key = tuple(map(int, version.split(".")))
    need(".".join(map(str, key)) == version, "noncanonical version")
    return key


def published_tags(git):
    """Release.yml tags the checked crate after publication, then rebuilds the site.

    A tag can supply a pending row before there is a scaling registration. Its release
    decision and qualification bundles are never direct measurements of the crate.
    """
    refs = git("for-each-ref", "refs/tags/v*", "--format=%(refname) %(creatordate:short)")
    for line in refs.splitlines():
        tag, date = line.split()
        match = re.fullmatch(r"refs/tags/v(\d+\.\d+\.\d+)", tag)
        if not match or version_key(match[1]) < (0, 1, 0):
            continue
        version = match[1]
        src = git("rev-parse", f"{tag}^{{commit}}").strip()
        record = tomllib.loads(git("show", f"{src}:bench/releases/{version}.toml"))
        package = tomllib.loads(git("show", f"{src}:Cargo.toml"))["package"]
        need(
            record["version"] == version == package["version"]
            and record["qualified"] is True
            and package["name"] == "upigz",
            f"wrong release record for {tag}",
        )
        for path in ("src", "Cargo.toml", "Cargo.lock"):
            need(
                git("rev-parse", f"{src}:{path}").strip() == record["source"][path],
                f"unqualified {path} for {tag}",
            )
        yield version, src, date


def replay(version, receipt, read):
    """Recompute the plotted cells. Never trust a summary or scan for a winning run."""
    p = protocol.pin(version)
    path = receipt["bundle"]
    prefix = protocol.recipe(version).removeprefix("bench-")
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
    for name in ("console.log", "toolchain.txt", "build.txt", "lscpu.txt", *protocol.BINS):
        need(files[name], f"missing {name}")
    protocol.check_flags(json.loads(files["compile_commands.json"]))
    manifest = "".join(f"{hashlib.sha256(files[n]).hexdigest()}  {n}\n" for n in protocol.MANIFEST)
    need(files["SHA256SUMS"] == manifest.encode(), "bad inner manifest")
    identity = json.loads(files["identity.json"])
    need(
        identity["dry"] is False and identity["head"] == receipt["head"] and identity["pin"] == p,
        "source or protocol mismatch",
    )
    protocol.check_machine(identity["machine"], p)
    need(
        files["commits.txt"] == f"head {receipt['head']}\ncrate {p['source']}\n".encode(),
        "wrong head or crate",
    )
    expected_inputs = "".join(
        f"{p[k]}  {k}\n" for k in ("crate_sha256", "lib_sha256", "gzip_sha256", "decoded_sha256")
    )
    need(files["inputs.txt"] == expected_inputs.encode(), "wrong input hashes")

    def records(name):
        return [json.loads(line) for line in files[name].splitlines()]

    need(
        records("checks.jsonl") == [[*a, p["decoded_sha256"]] for a in protocol.arms()],
        "bad checks",
    )
    protocol.check_health(records("health.jsonl"))
    tracks = protocol.score(records("samples.jsonl"))
    need(json.loads(files["report.json"]) == tracks, "summary does not replay")
    return tracks


def build(read, tags=(), *, exclusions=None):
    releases = []
    table = [
        "| Published crate | Date | Source | Physical i9 evidence |",
        "|---|---|---|---|",
    ]
    pinned = {}
    previous = None
    for item in protocol.SERIES["releases"]:
        need(
            set(item) == {"version", "source", "date", "crate_sha256", "receipt"},
            "a release cannot override the series protocol",
        )
        version = item["version"]
        current = version_key(version)
        need(current > previous if previous else version == "0.1.0", "wrong release sequence")
        previous = current
        need(
            re.fullmatch("[0-9a-f]{40}", item["source"])
            and re.fullmatch("[0-9a-f]{64}", item["crate_sha256"]),
            "missing publication identity",
        )
        pinned[version] = item
    need(pinned, "empty release series")
    for version, src, date in tags:
        if version in pinned:
            need(pinned[version]["source"] == src, f"v{version} differs from the published crate")
        else:
            pinned[version] = dict(
                version=version, source=src, date=date, crate_sha256=None, receipt=None
            )
    for version in sorted(pinned, key=version_key):
        item = pinned[version]
        src, receipt = item["source"], item["receipt"]
        tracks = None
        status = "Awaiting verified measurements"
        if item["crate_sha256"] is None:
            status = "Published · awaiting archive pin"
        elif receipt is not None:
            tracks = replay(version, receipt, read)
            status = f"[Verified bundle]({REPO}/blob/{receipt['commit']}/{receipt['bundle']})"
        elif exclusion := (exclusions or {}).get((version, src)):
            # An exclusion explains the gap. It can never supply a chart point.
            item = {**item, "exclusion": exclusion}
            status = f"[Invalid · control check failed]({exclusion['url']})"
        releases.append({**item, "tracks": tracks})
        table.append(
            f"| [{version}](https://crates.io/crates/upigz/{version}) | {item['date']} "
            f"| [`{src[:8]}`]({REPO}/commit/{src}) | {status} |"
        )
    return {**protocol.SERIES, "releases": releases}, "\n".join(table) + "\n"
