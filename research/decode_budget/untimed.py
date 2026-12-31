"""Local un-timed version of the two public correctness helpers. Does not create a queue entry."""

from pathlib import Path
import sys, json, shutil

work = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(work / "reg/bench/qual_0_1_5"))
import run

head = sys.argv[2]
out = work / sys.argv[3]
cache = out / "cache"
build = out / "tmp"
for d in [out, cache, build]:
    d.mkdir()
for data in ["upigz-0.1.4.crate"]:
    shutil.copyfile(work / data, cache / data)
assert run.digest(cache / data) == run.BASELINE["crate_sha256"]
corpora = {}
for name, spec in run.CORPORA.items():
    p = work / "corpus" / (name + ".gz")
    assert p.stat().st_size == spec["gzip_bytes"] and run.digest(p) == spec["gzip_sha256"]
    corpora[name] = p
pin = {
    "candidate_source": {
        p: run.output("git", "rev-parse", head + ":" + p, cwd=run.ROOT)
        for p in ("Cargo.toml", "Cargo.lock", "src")
    }
}
(out / "context.json").write_text(
    json.dumps(
        dict(
            note="VM correctness only. No timing or physical qualification.",
            head=head,
            **pin,
            driver_ref=run.output("git", "rev-parse", "HEAD", cwd=run.ROOT),
        ),
        indent=2,
    )
    + "\n"
)
run.prepare_binaries(out, build, cache, head, pin)
checked = run.exact_checks(out, corpora, build)
assert checked == 68
print(f"{checked} exact outputs, untimed")
