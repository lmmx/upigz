"""Plan a *new* attempt using only the failed run's 10-worker A/A contrasts.

Run from repo root with origin/evidence fetched. The experiment and the site
do not import this script or depend on NumPy or SciPy.
"""

import hashlib
import io
import json
import math
import subprocess
import tarfile

import numpy as np
from scipy.stats import chi2, nct, t

EVIDENCE = "09164f455d7880a4865bd590f11e313bb8847285"
DIGEST = "d4480327753d7044a060614be33d7e0d6ab1f1d74774125cb9ff9cd4df3804b3"
STAMP = "20261230T100124Z"
TRACKS = ("fresh", "cli", "stream")
LOW, HIGH = math.log(0.95), math.log(1.05)
STRESS = 1.5
TARGET = 0.99


def pilot():
    path = f"i9-release-0-1-0/{STAMP}.tar.gz"
    blob = subprocess.check_output(["git", "show", f"{EVIDENCE}:{path}"])
    if hashlib.sha256(blob).hexdigest() != DIGEST:
        raise ValueError("wrong pilot")
    times = {}
    with tarfile.open(fileobj=io.BytesIO(blob)) as archive:
        if archive.extractfile(f"{STAMP}/outcome.txt").read() != b"INVALID\n":
            raise ValueError("expected invalid v1 receipt")
        for line in archive.extractfile(f"{STAMP}/samples.jsonl"):
            r, track, arm, workers, ns = json.loads(line)
            if r and workers == 10 and arm in ("upigz", "duplicate"):
                key = (r, track, arm)
                if key in times or ns <= 0:
                    raise ValueError("duplicate or bad control")
                times[key] = ns
    if len(times) != 32 * 3 * 2:
        raise ValueError("wrong number of controls")
    logs = [
        [math.log(times[r, track, "upigz"] / times[r, track, "duplicate"]) for r in range(1, 33)]
        for track in TRACKS
    ]
    return np.array(logs).reshape(3, 16, 2).mean(axis=2)


def joint_lower_bound(blocks, batches):
    # Under iid normal mirror-block logs, either endpoint missing the gate
    # is a noncentral t tail. Sum the risks across sides, tracks and both
    # widths. This union bound requires no independence *between* tests.
    risk = 0.0
    for values, per_batch in zip(blocks, (1, 2, 4), strict=True):
        n = batches * per_batch
        mean, sd = values.mean(), STRESS * values.std(ddof=1)
        for df in sorted({n - 1, batches - 1}):
            for distance in (mean - LOW, HIGH - mean):
                risk += nct.cdf(t.ppf(0.975, df), df, math.sqrt(n) * distance / sd)
    return max(0.0, 1 - risk)


def circular_check(blocks, batches):
    # Draw aligned four-block windows with replacement to preserve nearby
    # shocks across contracts. Retain the signed means, restore sample SD
    # from the empirical population SD, then apply the same stress factor.
    rng = np.random.Generator(np.random.PCG64(123456))
    means = blocks.mean(axis=1, keepdims=True)
    stressed = means + STRESS * math.sqrt(16 / 15) * (blocks - means)
    phase = (np.arange(4) - np.arange(batches)[:, None]) % 4
    active = (phase == 0, phase % 2 == 1, phase >= 0)

    def width(values):
        n = values.shape[1]
        return t.ppf(0.975, n - 1) * values.std(axis=1, ddof=1) / math.sqrt(n)

    passed = 0
    for _ in range(100):
        indices = (rng.integers(16, size=(500, batches, 1)) + np.arange(4)) % 16
        ok = np.ones(500, dtype=bool)
        for track, mask in enumerate(active):
            values = stressed[track, indices[:, mask]]
            grouped = values.reshape(500, batches, -1).mean(axis=2)
            half = np.maximum(width(values), width(grouped))
            m = values.mean(axis=1)
            ok &= (m - half >= LOW) & (m + half <= HIGH)
        passed += int(ok.sum())
    return passed


def main():
    blocks = pilot()
    print("one-sided 95% SD factor under normality", round(math.sqrt(15 / chi2.ppf(0.05, 15)), 5))
    for name, values in zip(TRACKS, blocks, strict=True):
        print(f"{name:6} log mean {values.mean():+.8f}  SD {values.std(ddof=1):.8f}")

    # A multiple of four balances the positions of the less frequent tracks.
    for batches in range(4, 101, 4):
        bound = joint_lower_bound(blocks, batches)
        rows = 32 + batches * (2 * (11 + 2 * 11 + 4 * 10))
        # The v1 workstation log gives 179 s end to end for 1,056 launches
        # including warmup. Scaling even the fixed setup costs is a rough budget.
        print(f"{batches:2} batches  {bound:.5%}  {rows} rows  ~{rows * 179 / 1056 / 60:.1f} min")
        if bound >= TARGET:
            break
    else:
        raise ValueError("no design reaches the planning target")

    for name, values, weight in zip(TRACKS, blocks, (1, 2, 4), strict=True):
        n = batches * weight
        h = t.ppf(0.975, batches - 1) * STRESS * values.std(ddof=1) / math.sqrt(n)
        print(
            f"{name:6} {n} pairs  t {t.ppf(0.975, n - 1):.10f}  nominal stress factor {math.exp(h):.5f}"
        )
    print("circular sensitivity", circular_check(blocks, batches), "/ 50000")


if __name__ == "__main__":
    main()
