"""Read only. Reconstruct the historical context without running archived binaries."""

import collections
import csv
import gzip
import hashlib
import io
import json
import statistics
import subprocess
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EVIDENCE = "9d39529146403dd95ab99f9babcebeff8c23f098"
BASE = "f20085fb36548b2eea1a71e66838c68d4dc462b2"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def external():
    snapshot = "d669270d4873a3ba7db249c6c55794c9358200c3"
    results = "00ceb5ed5925921f3330d391d07e225b7eb6d5fe"
    head = "979f81f38970157dcb88e7cc4975870a527dc46e"
    print(
        f"\nSeparate wd-256 VM summaries at {snapshot}, output to /dev/null. Sequential arm groups. W3 median of 5 and W5 CP4 median of 3 after one warm-up. The original W3 stream CLI uses a sliding compressed input window.\n"
    )
    print("| file | arm | median ms | GB/s |\n|---|---|---:|---:|")
    w3 = git("show", f"{snapshot}:research/integration_candidate/data/cli_baselines.csv")
    w5 = git("show", f"{snapshot}:research/w5_candidate/data/cp4_cli.json")
    for r in csv.DictReader(w3.decode().splitlines()):
        print(f"| cli_baselines.csv | {r['tool']} | {r['wall_ms_med']} | {r['gbs']} |")
    for arm, r in json.loads(w5)["corpora"]["wd-256"].items():
        print(f"| cp4_cli.json | {arm} | {r['wall_ms_med']} | {r['gbs']} |")
    meta = json.loads(git("show", f"{results}:runs/{head}.json"))
    print(
        f"\nSeparate [CI run]({meta['run']}) on {meta['machine']['cpu']}, raw/{head}.jsonl at {results}, decoded GB/s over mean wall time.\n"
    )
    print(", ".join(f"{k} {v}" for k, v in meta["toolchain"].items()) + "\n")
    print("| arm | requested | n | GB/s |\n|---|---:|---:|---:|")
    rows = collections.defaultdict(dict)
    for line in git("show", f"{results}:raw/{head}.jsonl").splitlines():
        r = json.loads(line)
        key = r["arm"], r["threads"]
        if r["err"] or r["out"] != 268385295 or r["round"] in rows[key]:
            raise ValueError(key)
        rows[key][r["round"]] = r["wall"]
    for (arm, t), samples in sorted(rows.items()):
        if set(samples) != set(range(1, 11)):
            raise ValueError(arm)
        print(f"| {arm} | {t} | 10 | {0.268385295 / statistics.mean(samples.values()):.3f} |")


def recover():
    print("# Historical receipts\n")
    print(
        "VM logs at",
        BASE,
        "• decimal GB/s from decoded bytes / mean wall time, excluding round zero.\n",
    )
    print("| log | arm | n | GB/s |\n|---|---|---:|---:|")
    for name in [
        "race-big4",
        "race-safe",
        "zbmath-race",
        "sota-wikidata.json",
        "sota-binary.tar",
        "sota-source.tar",
    ]:
        groups = collections.defaultdict(list)
        for line in git("show", f"{BASE}:runs/{name}.txt").decode().splitlines():
            i, arm, ns, size, *_ = line.split()
            if int(i):
                groups[arm].append(int(ns) / int(size))
        for arm, rows in sorted(groups.items()):
            print(f"| {name} | {arm} | {len(rows)} | {1 / statistics.mean(rows):.3f} |")
    external()
    print(
        "\nPhysical archives at",
        EVIDENCE,
        "• SHA-256 checked against that tree and internal run sums where present.\n",
    )
    for path in git("ls-tree", "-r", "--name-only", EVIDENCE).decode().splitlines():
        if not path.endswith(".tar.gz"):
            continue
        data = git("show", f"{EVIDENCE}:{path}")
        digest = hashlib.sha256(data).hexdigest()
        if digest != git("show", f"{EVIDENCE}:{path}.sha256").decode().split()[0]:
            raise ValueError(path)
        with tarfile.open(fileobj=io.BytesIO(gzip.decompress(data))) as t:
            prefix = Path(path).name.split(".")[0] + "/"

            def read(name):
                return t.extractfile(prefix + name).read()

            count = 0
            if prefix + "run/SHA256SUMS" in t.getnames():
                for line in read("run/SHA256SUMS").decode().splitlines():
                    sha, f = line.split()
                    if hashlib.sha256(read("run/" + f.removeprefix("./"))).hexdigest() != sha:
                        raise ValueError(f)
                    count += 1
            print(
                f"- {path} `{digest}` ({count} inner checks)",
                read("outcome.txt").decode().strip()[:160],
            )
            if path.startswith("i9-race/"):
                if b"isa-l/igzip_lib.h: No such file" not in read("console.log"):
                    raise ValueError(path)
            if path.startswith(("i9-m3a/", "i9-physical/", "i9-w6/")):
                cells = collections.defaultdict(list)
                for line in read("run/samples.jsonl").splitlines():
                    r = json.loads(line)
                    if r["termination"] != "success":
                        raise ValueError(path)
                    if r["file"] == "wd-256.json.gz" and r["threads"] in (10, 20):
                        cells[r["panel"], r["arm"]].append(statistics.mean(r["api_ms"]))
                for (panel, arm), times in sorted(cells.items()):
                    print(
                        f"  - {panel} / {arm} • {len(times)} children • {268.385295 / statistics.mean(times):.3f} GB/s"
                    )


if __name__ == "__main__":
    recover()
