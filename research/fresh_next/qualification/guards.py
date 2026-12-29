"""Fresh prospective check of the criteria posted with N46. No physical data."""

import json
import math
from pathlib import Path
import sys

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from risk import bounds, inputs, models
from grid import require, life
from judge import interval

RUNS, STEP, SEED = 8000, 200, 2026122947
RATIOS = [1.01, 1.02, 1.03, 1.05, 1.10]
LIMIT = 1.05
ALPHA = 0.05
MODEL_NAMES = ("full", "through_060", "through_070")


def summarise(x, key, stat, audit):
    """Count A/A first. Apply formal loss and noninferiority separately to both metrics."""
    aa = x[0] - x[1]
    _, l, h = bounds(aa)
    _, bl, bh = bounds(aa, ALPHA / 104)
    ok = ((l >= math.log(0.95)) & (h <= math.log(1.05)) & (bl <= 0) & (bh >= 0)).all(axis=(1, 2, 3))
    stat["aa_pass"] += int(ok.sum())
    if not ok.any():
        return
    ab = x[0, ok] - x[2, ok]
    # Primary gain retains the existing rule. Both metrics must advance.
    pd = ab[:, :, key, 0, :]
    pj = ab[:, :, key, 1, :]
    _, _, up = bounds((pd + pj) / 2)
    needed = np.maximum.reduce([pd.mean(axis=-1), pj.mean(axis=-1), up]).max(axis=(1, 2))
    # Each transfer must satisfy both the D and the pooled guard.
    td = ab[:, :, ~key, 0, :]
    tp = ab[:, :, ~key].mean(axis=3)
    require(td.shape[1:3] == (2, 16) and tp.shape == td.shape, "guard family")
    nominal = np.stack([bounds(a)[1] for a in (td, tp)], axis=-1)
    upper = np.stack([bounds(a)[2] for a in (td, tp)], axis=-1)
    loss = np.stack([bounds(a, 2 * ALPHA / 64)[1] for a in (td, tp)], axis=-1)
    if audit:
        for side, a in enumerate((td, tp)):
            for m in range(2):
                for k in range(16):
                    row = list(a[0, m, k])
                    expected = [
                        interval(row)[1],
                        interval(row)[2],
                        interval(row, 2 * ALPHA / 64)[1],
                    ]
                    got = np.exp([v[0, m, k, side] for v in (nominal, upper, loss)])
                    require(np.allclose(got, expected, rtol=1e-12, atol=0), "score mismatch")
    any_loss = (loss > 0).any(axis=(1, 2, 3))
    any_uncertain = (upper >= math.log(LIMIT)).any(axis=(1, 2, 3))
    clear = ~(any_loss | any_uncertain)
    stat["neutral_nominal"] += int((nominal > 0).any(axis=(1, 2, 3)).sum())
    stat["neutral_loss"] += int(any_loss.sum())
    stat["neutral_uncertain_only"] += int((~any_loss & any_uncertain).sum())
    for ratio in (1.0, 0.98, 0.95, 0.90):
        stat["joint_advance"][str(ratio)] += int((clear & (needed < -math.log(ratio))).sum())
    # Each entry represents a different experiment: one affected transfer
    # on one metric, all other transfers neutral. D alone halves the pooled
    # log shift. Positive shifts can only remove already eligible trials.
    eligible = clear & (needed < -math.log(0.95))
    for side, factor in (("D", [1.0, 0.5]), ("both", [1.0, 1.0])):
        for ratio in RATIOS:
            effect = np.array(factor) * math.log(ratio)
            flagged = (loss + effect > 0).any(axis=-1)
            blocked = flagged | (upper + effect >= math.log(LIMIT)).any(axis=-1)
            would_advance = eligible[:, None, None] & ~blocked
            counts = stat["individual"][side][str(ratio)]
            counts["loss"] += flagged.sum(axis=0)
            counts["block"] += blocked.sum(axis=0)
            counts["advance"] += would_advance.sum(axis=0)


def simulate(reps, sd, primary, rho):
    """Use one common stream across designs. Preserve every count by panel and metric."""
    rng = np.random.default_rng(SEED)
    scale = sd * np.sqrt(0.02 + 0.98 / reps)
    results = dict(
        metric_correlation=rho,
        aa_pass=0,
        neutral_nominal=0,
        neutral_loss=0,
        neutral_uncertain_only=0,
        joint_advance={str(r): 0 for r in (1.0, 0.98, 0.95, 0.90)},
        individual={
            side: {
                str(r): {
                    field: np.zeros((2, 16), dtype=np.int64)
                    for field in ("loss", "block", "advance")
                }
                for r in RATIOS
            }
            for side in ("D", "both")
        },
    )
    for i in range(0, RUNS, STEP):
        x = rng.normal(size=(3, STEP, 2, 26, 2, 24))
        x[:, :, 1] = rho * x[:, :, 0] + math.sqrt(1 - rho * rho) * x[:, :, 1]
        x *= scale[None, None, None, :, None, None]
        summarise(x, primary, results, i == 0)
    worst = {}
    for side, cases in results["individual"].items():
        worst[side] = {}
        for ratio, fields in cases.items():
            worst[side][ratio] = dict(
                least_flags=int(fields["loss"].min()),
                least_blocks=int(fields["block"].min()),
                most_advances=int(fields["advance"].max()),
            )
            for field, v in fields.items():
                fields[field] = v.tolist()
    n = results["aa_pass"]
    results["worst"] = worst
    results["checks"] = dict(
        precision=10 * n >= 9 * RUNS,
        neutral=20 * results["neutral_loss"] <= n,
        joint=5 * results["joint_advance"]["0.95"] >= 4 * n,
        protection=all(20 * grid["1.05"]["least_blocks"] >= 19 * n for grid in worst.values()),
    )
    return results


def design(plan, prior):
    """Implement the three prespecified choices. Select on planning criteria alone."""
    _, full, cost, sd, primary = next(models(plan, prior))
    variants = []
    for label, thresh in zip(MODEL_NAMES, (0, 0.06, 0.07), strict=True):
        reps = np.where((~primary) & (sd <= thresh), full // 2, full)
        minutes = cost * (reps + 1) / (full + 1)
        require(
            (reps % 6 == 0).all() and (reps[primary] == full[primary]).all(), "position balance"
        )
        probes = [simulate(reps, sd, primary, rho) for rho in (0.5, 0.95)]
        variants.append(
            dict(
                name=label,
                rounds=reps.tolist(),
                minutes=minutes.tolist(),
                projected_minutes=float(minutes.sum()),
                per_batch=int(6 * reps.sum()),
                passes=all(all(t["checks"].values()) for t in probes),
                probes=probes,
            )
        )
    good = [v for v in variants if v["passes"]]
    return dict(
        synthetic=True,
        registration_tested=life.registration_digest(plan),
        seed=SEED,
        numpy=np.__version__,
        runs=RUNS,
        shared_fraction=0.02,
        counts="absolute, conditional on A/A except aa_pass",
        one_sided_alpha=ALPHA,
        tests=64,
        upper_limit=LIMIT,
        axes=[
            ["api", "drop_inc"],
            [p["id"] for p, k in zip(plan["panels"], primary, strict=True) if not k],
        ],
        variants=variants,
        selected=min(good, key=lambda v: v["projected_minutes"])["name"] if good else None,
    )


if __name__ == "__main__":
    print(json.dumps(design(*inputs()), indent=2, allow_nan=False))
