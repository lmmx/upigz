"""The successor research grid. No scheduler, lock, dispatch or network."""

import json, sys, hashlib, math
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(ROOT / "bench/physical_pay_once"))
import experiment_lifecycle as life
import pay_once as old

panels = old.panels
coop = panels.coop_measure
ARMS = panels.ARMS
BASE = "6e1f79a0c23e72ea34e0b40fd2d18a73cfb61a96"
SOURCE = "dcee5fd8ca43ff7ae0cde6ef472a18a648b40b25"
RECIPE = "bench-fresh-next-rd"


def require(ok, why):
    """Refuse ambiguous or incomplete evidence even when assertions are disabled."""
    if not ok:
        raise ValueError(why)


def digest(x):
    """Hash canonical compact JSON for an internal receipt or payload."""
    return hashlib.sha256(
        json.dumps(x, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
    ).hexdigest()


def make():
    """Project the frozen panel definitions into the separate research design."""
    original = Path(old.PLAN).read_bytes()
    require(hashlib.sha256(original).hexdigest() == old.PLAN_SHA256, "#37 plan")
    src = json.loads(original)
    cells = []
    for row in src["panels"]:
        p = dict(row, cand=row["cand"].replace("pay_once_fresh", "next"))
        p.pop("batches")
        # One six-round cycle on transfers with W3 planning SD <= 0.07.
        # These fixed identities are also checked against the planning sweep.
        key = p["corpus"], p["threads"]
        if key == ("binary", 20):
            p["cycles"] = 4
        elif (p["corpus"] in ("wd-64", "wd-256") and p["threads"] in (10, 20)) or key in (
            ("mm-10x-wd", 10),
            ("mm-lead2b-wd64", 10),
        ):
            p["cycles"] = 2
        else:
            p["cycles"] = 1
        cells.append(p)
        if (
            p["corpus"] in ("wd-64", "wd-256")
            and p["threads"] in (10, 20)
            and p["ctrl"].endswith(":1024")
        ):
            cells.append(dict(p, ctrl=row["cand"], route="predecessor"))
    for i, p in enumerate(cells):
        p["id"] = f"p{i:02}"
        p["eff"] = old.EFFECTIVE[p["corpus"]][p["threads"]]
        if p["corpus"] in ("wd-64", "wd-256", "mm-lead2b-wd64") and p["threads"] >= 8:
            p["eff"] = (160 if p["threads"] >= 12 else 192) * 1024
    plan = dict(
        schema=2,
        investigation="fresh--contiguous",
        purpose="comparative-development",
        recipe=RECIPE,
        roles=dict(candidate=SOURCE, baseline=BASE),
        batches=24,
        rounds_per_batch=6,
        panel_rounds="rounds_per_batch times panel.cycles",
        timed_per_batch=1476,
        markers_per_batch=273,
        warmups=1,
        batch_seconds=900,
        budget_seconds=14400,
        investigation_budget_seconds=14400,
        wait_seconds=1800,
        prespin_ms=100,
        seed=2026122907,
        original_sha256=old.PLAN_SHA256,
        corpora=src["corpora"],
        panels=cells,
        arms=ARMS,
        policy="research-only-v6",
        progress=dict(
            every_calls=6,
            resumable="verified-archive-only",
            before_setup=True,
            current_witness=True,
            charge_archive=True,
        ),
        warmup_order="panel-schedule-then-rotate-reverse-by-batch",
        input_identity="filename-and-gzip-sha256-from-locked-input-set",
        dispatch=False,
        runtime=dict(
            rustc="1.99.1",
            cpu="x86-64-v3",
            min_mhz=4000,
            max_c_exclusive=95,
            max_quiet_total=1.5,
            max_quiet_core=0.5,
            quiet_probe_seconds=2,
            max_outside=1.0,
            max_high_share=0.10,
            high_threshold=2.0,
        ),
        decision=dict(
            aa=[0.95, 1.05],
            aa_bias_family=0.05,
            ci_level=0.95,
            primary_files=["wd-64", "wd-256"],
            primary_threads=[10, 20],
            unit="batch",
            controls="separate",
            transfer=dict(
                layouts=["D", "pooled"],
                one_sided_family=0.05,
                comparisons=64,
                upper_limit=1.05,
                upper_confidence=0.975,
                nominal_warnings=True,
            ),
            adoption=False,
        ),
    )
    require(
        6 * sum(p["cycles"] for p in cells) * len(ARMS) == plan["timed_per_batch"], "process count"
    )
    require(not life.validate_registration(plan), "lifecycle")
    require(
        len(cells) == 26 and len({(p["corpus"], p["threads"], p["ctrl"]) for p in cells}) == 26,
        "panel IDs",
    )
    return plan


def load():
    """Require the recorded plan to match the deterministic projection."""
    plan = json.loads((HERE / "plan.json").read_text())
    require(digest(plan) == digest(make()), "unregistered plan")
    return plan


def panel_plan(plan, p):
    """Build an upstream measurement grid for one comparison including its own control."""
    m = panels.measure_plan(plan, dict(p, batches=plan["batches"]))
    m["rounds_per_batch"] = plan["rounds_per_batch"] * p["cycles"]
    return m


def schedule(plan, i):
    """Determine panel order, reversing the entire permutation in the paired unit."""
    require(type(i) is int and 0 <= i < plan["batches"], "batch index")
    # Adjacent pairs invert panel position. Inside each cell the upstream
    # rotate/reverse cycles already balance every process position.
    order = sorted(plan["panels"], key=lambda p: digest([plan["seed"], i // 2, p["id"]]))
    return order if i % 2 == 0 else order[::-1]


def warmups(plan, i):
    """Emit one warmup for each arm, balancing its position across batches."""
    order = coop.arm_order(i, len(ARMS))
    for p in schedule(plan, i):
        for k in order:
            yield (p["id"], ARMS[k])


def expected(plan, i):
    """Emit every global timed position in execution order."""
    for p in schedule(plan, i):
        m = panel_plan(plan, p)
        for cell in coop.expected_cells(m, coop.batch_rounds(m, i)):
            yield (p["id"], *cell)


def positive(v):
    """Accept a finite, positive JSON number and reject booleans."""
    return type(v) in (int, float) and math.isfinite(v) and v > 0


def check_row(plan, p, arm, r, exact=False):
    """Check one invocation against the exact descriptor, file, route and process gates."""
    c = plan["corpora"][p["corpus"]]
    require(r["file"] == c["file"] and r["input_sha256"] == c["gz_sha256"], "input identity")
    want = p["ctrl"] if arm.startswith("ctrl") else p["cand"]
    name, t, cb = want.split(":")
    require(
        type(r["threads_actual"]) is int
        and type(r["chunk_requested"]) is int
        and r["decoder"] == name
        and r["threads_actual"] == int(t)
        and r["chunk_requested"] == int(cb) * 1024,
        "wrong descriptor",
    )
    require(
        all(
            type(r[k]) is list and len(r[k]) == 1 for k in ("api_ms", "cpu_ms", "minflt", "nivcsw")
        ),
        "missing process counters",
    )
    require(type(r["nivcsw"][0]) is int and r["nivcsw"][0] >= 0, "context switches")
    require(positive(r["read_ms"]) and r["err"] == "", "read/child status")
    old.verify_process(p, r, c)
    require(
        type(r["out_bytes"]) is int
        and positive(r["api_ms"][0])
        and positive(r["cpu_ms"][0])
        and positive(r["drop_ms"]),
        "call counters",
    )
    require(
        type(r["drop_minflt"]) is int
        and r["drop_minflt"] >= 0
        and (
            positive(r["drop_cpu_ms"])
            or type(r["drop_cpu_ms"]) in (float, int)
            and r["drop_cpu_ms"] == 0
        ),
        "release counters",
    )
    if exact:
        require(r["sha256"] == c["raw_sha256"], "SHA-256")
    if name in ("next", "pay_once_fresh"):
        require(type(r["fp_recoveries"]) is int and r["fp_recoveries"] >= 0, "recoveries")
        want_eff = p["eff"] if name == "next" else old.EFFECTIVE[p["corpus"]][p["threads"]]
        require(type(r["eff_cb"]) is int and r["eff_cb"] == want_eff, "effective chunk")
        # Delegate all remaining telemetry checks to the unchanged adapter.
        proxy = dict(r, eff_cb=old.EFFECTIVE[p["corpus"]][p["threads"]])
        why = old.misrouted(p, "cand-D", proxy)
        require(why is None, why)
    else:
        require(r["path"] == name, "wrong control")
    if not exact:
        for field in ["wall", "cpu", "mhz_before", "mhz_after", "package_c"]:
            require(positive(r[field]), field)
        require(
            min(r["mhz_before"], r["mhz_after"]) >= plan["runtime"]["min_mhz"]
            and r["package_c"] < plan["runtime"]["max_c_exclusive"],
            "environment",
        )
        require(
            type(r["prespin_ms"]) is int and r["prespin_ms"] == plan["prespin_ms"],
            "missing pre-spin",
        )
        require(
            1000 * r["wall"] >= r["api_ms"][0] + r["drop_ms"] + r["read_ms"],
            "child shorter than clocks",
        )
        require(
            1000 * r["cpu"] + 1 >= r["cpu_ms"][0] + r["drop_cpu_ms"],
            "child CPU shorter than clocks",
        )
        require("sha256" not in r, "timed SHA-256")
        require(type(r["others_s"]) in (float, int) and math.isfinite(r["others_s"]), "outside CPU")
        require(
            type(r["busy_s"]) in (float, int) and math.isfinite(r["busy_s"]) and r["busy_s"] >= 0,
            "system busy time",
        )
        require(abs(r["busy_s"] - r["cpu"] - r["others_s"]) <= 1e-6, "outside CPU subtraction")
        require(r["cpu"] <= 20 * r["wall"] + 0.001, "child CPU impossible")
