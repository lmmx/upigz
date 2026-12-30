"""Recompute the three control intervals from the pinned receipt, without the scorer."""

import hashlib
import io
import json
import math
import subprocess
import tarfile

HEAD = "37c2b57525b73422aea9e03d32c63f8026dab7ac"
COMMIT = "09164f455d7880a4865bd590f11e313bb8847285"
SHA256 = "d4480327753d7044a060614be33d7e0d6ab1f1d74774125cb9ff9cd4df3804b3"
STAMP = "20261230T100124Z"
PATH = f"i9-release-0-1-0/{STAMP}.tar.gz"


def read(path):
    return subprocess.check_output(["git", "show", f"{COMMIT}:{path}"])


def interval(times, track):
    # One observation per pair of reversed rounds. Round zero was warmup.
    blocks = []
    for start in range(1, 33, 2):
        logs = [
            math.log(times[r, track, "upigz", 10]) - math.log(times[r, track, "duplicate", 10])
            for r in (start, start + 1)
        ]
        blocks.append(sum(logs) / 2)
    mean = math.fsum(blocks) / 16
    se = math.sqrt(math.fsum((x - mean) ** 2 for x in blocks) / (16 * 15))
    half = 2.13145 * se
    return math.exp(mean), math.exp(mean - half), math.exp(mean + half)


def main():
    blob = read(PATH)
    if hashlib.sha256(blob).hexdigest() != SHA256 or read(PATH + ".sha256") != (
        f"{SHA256}  {STAMP}.tar.gz\n".encode()
    ):
        raise ValueError("wrong bundle or sidecar")
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
        identity = json.load(archive.extractfile(f"{STAMP}/identity.json"))
        outcome = archive.extractfile(f"{STAMP}/outcome.txt").read()
        if identity["head"] != HEAD or identity["dry"] is not False or outcome != b"INVALID\n":
            raise ValueError("wrong attempt")
        rows = [json.loads(line) for line in archive.extractfile(f"{STAMP}/samples.jsonl")]
    times = {(r, track, arm, n): ns for r, track, arm, n, ns in rows}
    if len(rows) != 33 * 32 or len(times) != len(rows):
        raise ValueError("missing or duplicate samples")
    failed = []
    for track in ("fresh", "cli", "stream"):
        ratio, low, high = interval(times, track)
        print(f"{track:6} {ratio:.6f} [{low:.6f}, {high:.6f}]")
        if low < 0.95 or high > 1.05:
            failed.append(track)
    if failed != ["stream"]:
        raise ValueError(f"control failures differ from the receipt: {failed}")
    print("INVALID (A/A) for all three contracts")


if __name__ == "__main__":
    main()
