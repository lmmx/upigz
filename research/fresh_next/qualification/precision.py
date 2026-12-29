"""Design sensitivity using only pre-interruption W3-based planning priors."""

import sys, json
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import numpy as np
from grid import HERE, load, old, require


def simulate(batches=None):
    """Simulate the joint copy gate and project occupancy using only the W3 planning prior."""
    p = load()
    orig = json.loads(
        (HERE.parents[1] / "fresh_output_pay_once/qualification/plan_frozen.json").read_text()
    )
    require(orig["anchor_receipt"].startswith("269128ff"), "wrong prior")
    rows = []
    for cell in p["panels"]:
        ref = next(
            r
            for r in orig["panels"]
            if r["corpus"] == cell["corpus"]
            and r["threads"] == cell["threads"]
            and (cell["route"] == "predecessor" or cell["ctrl"] == r["ctrl"])
        )
        n = cell["cycles"] * 6
        rows.append(
            dict(
                panel=cell["id"],
                sd=ref["planned_sd"],
                rounds=n,
                seconds=(n + 1) * 60 * ref["est_minutes"] / ref["rounds"],
            )
        )
    batches = batches or p["batches"]
    sd = np.repeat([r["sd"] for r in rows], 4)
    reps = np.repeat([r["rounds"] for r in rows], 4)
    alpha = old.score.t_at(batches - 1, 0.05 / len(sd))
    critical = old.score.t_at(batches - 1)
    simulations = []
    for scale, correlation, drift in [
        (1, 0, 0),
        (1, 0.02, 0),
        (1, 0.05, 0),
        (1.25, 0, 0),
        (1, 0.02, 0.01),
    ]:
        rng = np.random.default_rng(p["seed"])
        passes = precise = bias = 0
        for _ in range(40):
            # Paired log-ratio variance, including a shared within-batch component.
            sigma = np.sqrt(2) * scale * sd * np.sqrt(correlation + (1 - correlation) / reps)
            x = rng.normal(size=(100, len(sd), batches)) * sigma[None, :, None] + drift
            mean = x.mean(axis=-1)
            se = x.std(axis=-1, ddof=1) / np.sqrt(batches)
            good = (
                (mean - critical * se >= np.log(0.95)) & (mean + critical * se <= np.log(1.05))
            ).all(axis=1)
            bad = (np.abs(mean) > alpha * se).any(axis=1)
            precise += int(good.sum())
            bias += int(bad.sum())
            passes += int((good & ~bad).sum())
        simulations.append(
            dict(
                scale=scale,
                shared_fraction=correlation,
                drift=drift,
                runs=4000,
                precise=precise,
                bias=bias,
                pass_all=passes,
            )
        )
    seconds = sum(x["seconds"] for x in rows)
    return dict(
        prior=orig["anchor_receipt"],
        numpy=np.__version__,
        seed=p["seed"],
        batches=batches,
        projected_batch=seconds,
        projected_active=batches * seconds,
        headroom=p["budget_seconds"] - seconds * batches,
        cells=rows,
        scenarios=simulations,
    )


if __name__ == "__main__":
    print(json.dumps(simulate(), indent=2))
