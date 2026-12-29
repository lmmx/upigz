"""Prospective sensitivity of the draft decision gates. No observed costs or execution."""

import json
import math
from pathlib import Path
import sys

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, life, old, require
from judge import interval

RUNS = 8000
STEP = 200
SEED = 2026122946
SCENARIOS = (
    ("null", 1.0, 1.0, 1.0),
    ("primary_2pct", 0.98, 1.0, 1.0),
    ("primary_5pct", 0.95, 1.0, 1.0),
    ("primary_10pct", 0.90, 1.0, 1.0),
    ("all_5pct", 0.95, 0.95, 0.95),
    ("docs_loss_5pct", 0.95, 1.0, 1.05),
    ("docs_loss_10pct", 0.95, 1.0, 1.10),
)


def bounds(x, alpha=0.05):
    """Return log-space estimates with the scorer's batch critical value."""
    n = x.shape[-1]
    mid = x.mean(axis=-1)
    half = old.score.t_at(n - 1, alpha) * x.std(axis=-1, ddof=1) / math.sqrt(n)
    return mid, mid - half, mid + half


def models(plan, prior):
    """Alternative costs use the same pre-interruption planning inputs."""
    require(prior["prior"] == "269128ff8ae104b124a3a3f95a8ef0bd325a778e", "wrong planning data")
    d = plan["decision"]
    key = np.array(
        [
            p["corpus"] in d["primary_files"] and p["threads"] in d["primary_threads"]
            for p in plan["panels"]
        ]
    )
    require(int(key.sum()) == 10 and plan["batches"] == 24, "primary grid")
    for r, p in zip(prior["cells"], plan["panels"], strict=True):
        require(r["panel"] == p["id"] and r["rounds"] == 6 * p["cycles"], "round multiplier")
    sd = np.array([r["sd"] for r in prior["cells"]])
    cost = np.array([r["seconds"] for r in prior["cells"]])
    rounds = np.array([r["rounds"] for r in prior["cells"]])
    for label, reps in [
        ("draft5", rounds),
        ("half_transfer_rounds", np.where(key, rounds, rounds // 2)),
        ("primary_only", np.where(key, rounds, 0)),
    ]:
        minutes = np.where(reps > 0, cost * (reps + 1) / (rounds + 1), 0) * plan["batches"] / 60
        yield label, reps, minutes, sd, key


def summarise(aa, ab, key, docs, totals, audit):
    """Evaluate the A/A family before the artificial A/B decision counts."""
    nmetrics, panels, layouts = aa.shape[1:4]
    family = panels * layouts * nmetrics
    _, lo, hi = bounds(aa)
    _, blo, bhi = bounds(aa, 0.05 / family)
    gate = ((lo >= np.log(0.95)) & (hi <= np.log(1.05)) & (blo <= 0) & (bhi >= 0)).all(
        axis=(1, 2, 3)
    )
    totals["aa_pass"] += int(gate.sum())
    if not gate.any():
        return
    # Rows, metrics, panels, layouts, batches. Equal D/J weights within a batch.
    z = ab[gate]
    d, dl, _ = bounds(z[:, :, :, 0, :])
    j, _, _ = bounds(z[:, :, :, 1, :])
    pooled = z.mean(axis=3)
    _, pl, pu = bounds(pooled)
    transfer_checks = int((~key).sum()) * nmetrics * 2
    if transfer_checks:
        _, adjdl, _ = bounds(z[:, :, :, 0, :], 0.05 / transfer_checks)
        _, adjpl, _ = bounds(pooled, 0.05 / transfer_checks)
    if audit:
        for k in range(panels):
            for sample in (z[0, 0, k, 0], z[0, 1, k, 1], pooled[0, 1, k]):
                vector = np.exp(bounds(sample))
                require(
                    np.allclose(vector, interval(list(sample)), rtol=1e-12, atol=0),
                    "interval crosscheck",
                )
    for name, primary, other, sentinel in SCENARIOS:
        if not docs.any() and other != sentinel:
            continue
        shift = np.log(np.where(key, primary, np.where(docs, sentinel, other)))
        gain = (d + shift < 0) & (j + shift < 0) & (pu + shift < 0)
        loss = (dl + shift > 0) | (pl + shift > 0)
        if audit:
            for k in range(panels):
                x = z[0, 0, k] + shift[k]
                sample = dict(
                    D=interval(list(x[0])),
                    J=interval(list(x[1])),
                    pooled=interval(list(x.mean(axis=0))),
                )
                require(
                    gain[0, 0, k] == old.score.faster(sample)
                    and loss[0, 0, k] == old.score.slower(sample),
                    "decision crosscheck",
                )
        g = gain[:, :, key]
        outcomes = {
            "both_all_primary_gain": g.all(axis=(1, 2)),
            "either_any_transfer_loss": loss[:, :, ~key].any(axis=(1, 2)),
            "either_docs_loss": loss[:, :, docs].any(axis=(1, 2)),
            "both_advance": g.all(axis=(1, 2)) & ~loss.any(axis=(1, 2)),
            "either_any_primary_gain": g.any(axis=(1, 2)),
        }
        if transfer_checks:
            # Counterfactual only. Keep all draft outcomes above.
            flagged = (adjdl + shift > 0) | (adjpl + shift > 0)
            outcomes.update(
                any_adjusted_transfer_flag=flagged[:, :, ~key].any(axis=(1, 2)),
                any_adjusted_docs_flag=flagged[:, :, docs].any(axis=(1, 2)),
                both_advance_if_adjusted=g.all(axis=(1, 2))
                & ~loss[:, :, key].any(axis=(1, 2))
                & ~flagged[:, :, ~key].any(axis=(1, 2)),
            )
        tally = totals["scenarios"].setdefault(name, {})
        for kind, rows in outcomes.items():
            tally[kind] = tally.get(kind, 0) + int(rows.sum())


def inputs():
    """Keep this critique bound to the historical draft 5 even after revision."""
    where = HERE.parent / "data/decision"
    plan = json.loads((where / "plan-v5.json").read_bytes())
    require(
        life.registration_digest(plan)
        == "a703aa754665a9dc9cd2afe0abd098701915ee6e2a8fbf3c02395854c46b997c",
        "planning identity",
    )
    return plan, json.loads((where / "power-v5.json").read_bytes())


def main():
    """Run the same synthetic experiments at two metric correlations and three designs."""
    plan, prior = inputs()
    docs = np.array([p["corpus"] == "heldout-docs" and p["threads"] == 10 for p in plan["panels"]])
    require(docs.sum() == 1, "sentinel")
    output = dict(
        synthetic=True,
        seed=SEED,
        runs=RUNS,
        prior=prior["prior"],
        numpy=np.__version__,
        registration=life.registration_digest(plan),
        shared_fraction=0.02,
        ratios={k: dict(primary=p, transfer=t, docs10=s) for k, p, t, s in SCENARIOS},
        counts="absolute, A/B outcomes only on A/A-passing trials",
        models=[],
    )
    configs = list(models(plan, prior))
    for label, reps, minutes, sd, key in configs:
        used = reps > 0
        spec = dict(
            design=label,
            rounds=reps.tolist(),
            minutes=minutes.tolist(),
            total_minutes=float(minutes.sum()),
            experiments=[],
        )
        for rho in [0.95, 0.5] if label == "draft5" else [0.95]:
            totals = dict(metric_correlation=rho, aa_pass=0, scenarios={})
            rng = np.random.default_rng(SEED)
            # Unit-variance normal log shocks per arm. A/A and A/B share A,
            # giving paired errors with correlation 1/2. Scale to batch means.
            scale = sd[used] * np.sqrt(0.02 + 0.98 / reps[used])
            for i in range(0, RUNS, STEP):
                x = rng.normal(size=(3, STEP, 2, len(key), 2, plan["batches"]))[:, :, :, used, :, :]
                x[:, :, 1] = rho * x[:, :, 0] + math.sqrt(1 - rho * rho) * x[:, :, 1]
                x *= scale[None, None, None, :, None, None]
                summarise(x[0] - x[1], x[0] - x[2], key[used], docs[used], totals, i == 0)
            spec["experiments"].append(totals)
        output["models"].append(spec)
    print(json.dumps(output, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
