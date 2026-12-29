"""Read-only offline checks of the original pins, selected evidence and review fixtures."""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import BASE, SOURCE, ROOT, HERE, load, life, require
from readback import parse
from bindings import dry

LAB = HERE.parent
DATA = LAB / "data"
REVIEW = DATA / "review-v6"
PACKAGE = "research/fresh_next"
N23 = "579898aefe6eb04764160df9ba8efa4b79487b4e"
N26 = "a6a0cd47d907f11f2c270b36da2b3a0a7a2c7edb"
N33 = "51c7bb89292168890e7c543331db86d93356970a"
REG = "d1d46e00542d6317f378be326fa547619b507497b188675f95e5e0b03c46f80c"


def sha(b):
    """Return lowercase SHA-256 for exact content."""
    return hashlib.sha256(b).hexdigest()


def run(*args, cwd=LAB, raw=None):
    """Run only a local audit or summary command, failing on any nonzero status."""
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1", GIT_NO_LAZY_FETCH="1")
    for k in ("PYTHONOPTIMIZE", "PYTHONPATH", "PYTHONHOME"):
        env.pop(k, None)
    return subprocess.check_output(args, cwd=cwd, env=env, input=raw)


def py(*args):
    """Invoke an audit script in the lab with assertions enabled."""
    return run(sys.executable, "-B", *args)


def same(path, actual):
    """Require byte identity between a reproduced record and the retained artifact."""
    require(path.read_bytes() == actual, f"record drift {path.relative_to(LAB)}")


def original():
    """Recompute every registration object and confine changes to the research scope."""
    run(
        "git",
        "diff",
        "--exit-code",
        "--quiet",
        BASE,
        "--",
        ".",
        ":(exclude)research/fresh_next/**",
        ":(exclude)docs/journal/2026-12-29-fresh-next.md",
        cwd=ROOT,
    )
    header = parse((DATA / "spent.json").read_bytes())
    require(
        header["registration"] == BASE
        and header["status"] == "INVALID (MACHINERY)"
        and header["compared"] is False
        and header["retry"] is False
        and header["complete_marker"] is False,
        "original disposition",
    )
    for name, h in header["pins"].items():
        require(sha((ROOT / name).read_bytes()) == h, name)
    frozen = dict(
        line.split()
        for line in (ROOT / "bench/i9-pay-once.frozen").read_text().splitlines()
        if line and not line.startswith("#")
    )
    require(frozen["status"] == "frozen", "original registration")
    for role, name in (
        ("pay_once", "research/fresh_output_pay_once"),
        ("w3", "research/integration_candidate"),
        ("w5", "research/w5_candidate"),
        ("cargo", ".cargo"),
        ("toolchain", "rust-toolchain.toml"),
    ):
        require(run("git", "rev-parse", "HEAD:" + name).decode().strip() == frozen[role], role)
    machinery = run("bash", "../../bench/i9-pay-once-digest.sh").decode().strip()
    require(machinery == frozen["machinery"], "original machinery")
    msg = py("-I", "../fresh_output_pay_once/qualification/freeze_manifest.py", "--verify")
    require(b"ALL SHA-256 MATCH (9 frozen files)" in msg, "original freeze")
    return dict(commit=BASE, frozen=frozen, manifest_files=9, disposition=header["status"])


def patches():
    """Apply every retained compressed patch in a disposable directory using its base."""
    checked = {}
    for experiment in (
        "packed",
        "compact",
        "lanes",
        "guard",
        "replay",
        "interior",
        "seed",
        "modern",
    ):
        (path,) = (DATA / experiment).glob("*.patch.gz")
        base = {"packed": N23, "modern": SOURCE}.get(experiment, N26)
        diff = gzip.decompress(path.read_bytes())
        files = [line[6:] for line in diff.decode().splitlines() if line.startswith("+++ b/")]
        require(
            files
            and all(
                n.startswith(PACKAGE + "/")
                and ".." not in Path(n).parts
                and (
                    n.endswith(".rs") or (experiment == "modern" and n == PACKAGE + "/overlaps.py")
                )
                for n in files
            ),
            "patch scope",
        )
        with TemporaryDirectory() as tmp:
            for name in files:
                f = Path(tmp) / name
                f.parent.mkdir(parents=True, exist_ok=True)
                f.write_bytes(run("git", "show", base + ":" + name))
            run("git", "apply", "--whitespace=error", "-", cwd=tmp, raw=diff)
            checked[experiment] = dict(
                base=base, files={n: sha((Path(tmp) / n).read_bytes()) for n in files}
            )
            if experiment in ("lanes", "seed"):
                ref = N33 if experiment == "lanes" else SOURCE
                for name in files:
                    require(
                        (Path(tmp) / name).read_bytes() == run("git", "show", ref + ":" + name),
                        "patch drift",
                    )
                checked[experiment]["matches"] = ref
    return checked


def screen():
    """Recompute the split audit, structural counts, resource tables and rejected arms."""
    run(
        "git",
        "diff",
        "--exit-code",
        "--quiet",
        SOURCE,
        "--",
        "src",
        "tests",
        ".cargo",
        "Cargo.toml",
        "Cargo.lock",
    )
    same(DATA / "cold/result.json", py("-I", "qualification/check_builds.py"))
    same(DATA / "rebuild/comparison.json", py("-I", "qualification/replicate.py"))
    chosen = DATA / "chosen"
    for suffix, script in (
        ("summary.txt", "selected"),
        ("comparisons.json", "comparisons"),
        ("routes.json", "routes"),
        ("report.md", "tables"),
        ("resources.txt", "summary"),
    ):
        same(chosen / suffix, py(script + ".py", "data/chosen"))
    for script, suffix in (("selected", "summary.txt"), ("comparisons", "comparisons.json")):
        same(DATA / "successor" / suffix, py(script + ".py", "data/successor"))
    same(DATA / "final/summary.txt", py("review_data.py"))
    require((DATA / "retention").is_dir(), "missing census")
    same(DATA / "retention/summary.txt", py("retention.py", "data/retention"))
    same(DATA / "modern/summary.json", py("modern.py"))
    same(DATA / "modern/native.txt", py("paired.py", "data/modern/lifetime"))
    pairs = sorted(DATA.glob("*/pairs/meta.json"))
    require(len(pairs) == 10, "paired arms")
    for pin in pairs:
        same(pin.parents[1] / "summary.txt", py("paired.py", pin.parent))
    work = sorted(DATA.glob("*/work.txt"))
    require(len(work) == 6, "matched arms")
    for summary in work:
        control = "compact/control" if summary.parent.name in ("compact", "lanes") else "lanes/cuts"
        same(summary, py("frontier.py", DATA / control, summary.parent / "cuts"))
    for cases in (DATA / "overlaps", chosen / "overlaps"):
        same(cases / "summary.json", py("-I", "overlaps.py", cases, "--verify"))
    pins = {
        name: h
        for h, name in (
            line.split() for line in (chosen / "binaries.sha256").read_text().splitlines()
        )
    }
    require(
        set(pins) == {"target/release/" + f for f in ("fresh_next", "cuts", "qual")}, "binary pins"
    )
    require(
        parse((chosen / "meta.json").read_bytes())["binary"] == pins["target/release/fresh_next"],
        "native pin",
    )
    for cut in (chosen / "cuts").glob("*.json"):
        require(parse(cut.read_bytes())["binary"] == pins["target/release/cuts"], "cut pin")
    for name, h in parse((chosen / "overlaps/meta.json").read_bytes())["binaries"].items():
        require(pins[name] == h, "overlap executable")
    for name in ("src", "tests"):
        tree = run("git", "rev-parse", SOURCE + ":" + PACKAGE + "/" + name).strip()
        require(tree in (chosen / "build.log").read_bytes().splitlines(), "build tree")
    wrap = (chosen / "wrap.log").read_text()
    require(
        wrap.count("out_bytes: 4294967419") == 2 and "test real_isize_wrap ... ok" in wrap, "wrap"
    )
    return dict(
        selected=SOURCE,
        binaries=pins,
        paired_screens=len(pairs),
        interval_replay=parse((DATA / "modern/summary.json").read_bytes())["checks"],
        matched_screens=len(work),
        overlaps=parse((chosen / "overlaps/summary.json").read_bytes()),
        generated=parse((chosen / "comparisons.json").read_bytes())["generated"],
    )


def protocol(plan, pins):
    """Verify the current plan, D/J rows, role pins and final progress snapshot."""
    require(
        life.registration_digest(plan) == REG
        and not plan["dispatch"]
        and plan["roles"] == dict(candidate=SOURCE, baseline=BASE),
        "draft identity",
    )
    previous = "50c7d4e791c9fcb204207d86dd32ba6860a21401"
    for before, after in (
        ("data/receipts", "data/receipts-v5"),
        ("data/dry", "data/dry-v5"),
        ("qualification/plan.json", "data/decision/plan-v5.json"),
        ("qualification/PROTOCOL.md", "data/decision/protocol-v5.md"),
        ("data/power.json", "data/decision/power-v5.json"),
    ):
        names = (
            run("git", "ls-tree", "--name-only", "-r", previous, "--", before).decode().splitlines()
        )
        require(names, "missing historical draft")
        for name in names:
            same(
                LAB / name.replace(before, after, 1),
                run("git", "show", previous + ":" + PACKAGE + "/" + name),
            )
    selection = parse((DATA / "decision/guards.json").read_bytes())
    chosen = min(
        (x for x in selection["variants"] if x["passes"]), key=lambda x: x["projected_minutes"]
    )
    power = parse((DATA / "power.json").read_bytes())
    require(
        chosen["name"] == selection["selected"] == "through_070"
        and chosen["rounds"]
        == [p["cycles"] * 6 for p in plan["panels"]]
        == [r["rounds"] for r in power["cells"]]
        and abs(chosen["projected_minutes"] * 60 - power["projected_active"]) < 1e-7,
        "planning projection",
    )
    layout, rows = dry(plan, DATA / "dry")
    require(layout["builds"]["D"] == pins["target/release/qual"], "layout build")
    original = parse(
        (ROOT / "research/fresh_output_pay_once/qualification/plan_frozen.json").read_bytes()
    )
    inputs = parse((DATA / "dry/inputs.json").read_bytes())
    require(set(inputs) == set(original["corpora"]) == set(plan["corpora"]), "corpus list")
    for key, rec in inputs.items():
        require(
            set(rec) == {"file", "gz_bytes", "gz_sha256", "raw_bytes", "raw_sha256"}
            and all(original["corpora"][key][k] == v for k, v in rec.items()),
            "input pin " + key,
        )
    fixture = parse((DATA / "receipts/fixture.json").read_bytes())
    drill = [parse(x) for x in (REVIEW / "drill.jsonl").read_bytes().splitlines()]
    require(
        len(drill) == 12
        and all("verified_result" not in r for r in drill[:-1])
        and drill[-1]["verified_result"] == fixture["result_sha256"]
        and drill[-1]["markers"] == 6552
        and drill[-1]["completed_processes"] == 35424
        and drill[-1]["completed_warmups"] == 3744,
        "final visibility",
    )
    views = parse((REVIEW / "upstream.json").read_bytes())
    require(views["aggregate_registration"] == REG and len(views["views"]) == 26, "upstream")
    require(
        sum(v["recovered"] for v in views["views"]) == 282
        and all(v["byte_identical"] for v in views["views"])
        and sum(v["verified_samples"] for v in views["views"]) == 35424,
        "restart",
    )
    return dict(
        registration=REG,
        preflights=len(rows),
        layout=layout,
        dispatch=False,
        result=fixture["result_sha256"],
        synthetic=True,
        markers=drill[-1]["markers"],
        warmups=drill[-1]["completed_warmups"],
        timed=drill[-1]["completed_processes"],
        v5_preserved=True,
        projected_minutes=chosen["projected_minutes"],
    )


def deep():
    """Rebuild the synthetic archive and exercise process-boundary and adversarial checks."""
    same(DATA / "decision/guards.json", py("-I", "qualification/guards.py"))
    same(DATA / "decision/risk.json", py("-I", "qualification/risk.py"))
    same(DATA / "power.json", py("-I", "qualification/precision.py"))
    same(REVIEW / "cross-check.json", py("-I", "qualification/bindings.py"))
    with TemporaryDirectory() as tmp:
        output = Path(tmp) / "receipts"
        py("-I", "qualification/rehearse.py", output)
        reference = DATA / "receipts"
        require(
            {p.name for p in output.iterdir()} == {p.name for p in reference.iterdir()},
            "fixture names",
        )
        for p in output.iterdir():
            if p.name.endswith(".gz"):
                require(
                    gzip.decompress(p.read_bytes())
                    == gzip.decompress((reference / p.name).read_bytes()),
                    "fixture content",
                )
            else:
                same(reference / p.name, p.read_bytes())
    same(REVIEW / "drill.jsonl", py("-I", "qualification/drill.py"))
    py("-I", "qualification/test_review.py")
    return dict(
        precision=True,
        guard_selection=True,
        witness_substitution=True,
        rehearsal=True,
        review_suite=True,
        drill=True,
    )


def main():
    """Audit from a full local checkout, with optional access to offline dependencies."""
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument(
        "--deep", action="store_true", help="replay synthetic fixtures and planning simulation"
    )
    ap.add_argument("--mibz2", type=Path, help="local checkout containing cb1d3f1b")
    ap.add_argument(
        "--evidence", type=Path, help="local checkout containing b506ddfc, SHA and names only"
    )
    ap.add_argument("--corpus", type=Path, help="local eight-file corpus directory")
    ap.add_argument(
        "--binaries",
        action="store_true",
        help="require byte identity with this checkout's retained binary hashes",
    )
    args = ap.parse_args()
    run(sys.executable, "-I", "qualification/seal.py")
    pl = load()
    out = dict(original=original(), screen=screen(), patches=patches())
    out["protocol"] = protocol(pl, out["screen"]["binaries"])
    if args.evidence:
        same(DATA / "spent.json", py("-I", "check37.py", args.evidence.resolve()))
        out["original_archive"] = "SHA-256 and inventory only"
    if args.corpus:
        for r in parse((DATA / "dry/inputs.json").read_bytes()).values():
            gz = (args.corpus / r["file"]).read_bytes()
            require(len(gz) == r["gz_bytes"] and sha(gz) == r["gz_sha256"], "gzip content")
            raw = gzip.decompress(gz)
            require(
                len(raw) == r["raw_bytes"] and sha(raw) == r["raw_sha256"], "uncompressed content"
            )
            del raw, gz
        out["corpus"] = True
    if args.binaries:
        run("sha256sum", "--check", "data/chosen/binaries.sha256")
        for name, h in out["protocol"]["layout"]["builds"].items():
            require(
                sha((LAB / "target/preflight" / name).read_bytes()) == h, "preflight executable"
            )
        out["built"] = True
    if args.mibz2:
        same(REVIEW / "upstream.json", py("-I", "qualification/upstream.py", args.mibz2.resolve()))
        out["upstream_recovery"] = True
    if args.deep:
        out["synthetic_checks"] = deep()
    print(json.dumps(out, indent=2))


if __name__ == "__main__":
    main()
