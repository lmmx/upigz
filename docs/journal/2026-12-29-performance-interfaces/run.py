"""Run from this directory. Read-only Git inputs. All build/input files under target."""
import gzip
import hashlib
import json
from pathlib import Path
import subprocess as sp

W1 = "7a77e458fc24cb21bac213dba9e67987d84cc883:research/probes/redecode_census/"
DATA = "9a76bfdeeed84de68fa05a8dd64de30a084acd74:"
root = Path("../../..").resolve()
tmp = root / "target/demand"
tmp.mkdir(parents=True, exist_ok=True)


def blob(name):
    return sp.check_output(["git", "show", name])


def check(data, digest):
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(digest)
    return data


pins = {
    "wd-256": "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13",
    "wd-64": "6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b",
    "source": "c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446",
    "binary": "5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96",
}
old = json.loads(check(blob(W1 + "data/census.json"),
                       "b092d289603892f3b70513bee349bbf8dca361477f3165f10283fbd04ec71cc8"))
for name, pin in pins.items():
    path = tmp / (name + ".gz")
    if not path.exists():
        if name == "wd-64":
            with (tmp / "wd-256").open("rb") as f:
                prefix = f.read(64 << 20)
            data = sp.check_output(["gzip", "-6", "-n", "-c"],
                                   input=prefix[:prefix.rindex(b"\n") + 1])
        else:
            data = blob(DATA + name + (".json.gz" if name.startswith("wd") else ".tar.gz"))
        path.write_bytes(check(data, pin))
    (tmp / name).write_bytes(gzip.decompress(check(path.read_bytes(), pin)))

# Keep an uninstrumented Spec for the fresh run. Record match events on a scratch
# copy only. Literal gaps (including stored payloads) come from the verified raw bytes.
spec = (root / "src/spec.rs").read_text()
hook = "let s = out.len() - dst;"
if spec.count(hook) != 1:
    raise ValueError("spec changed")
(tmp / "events.rs").write_text(spec.replace(hook, hook + """
            crate::EVENTS.with_borrow_mut(|v| v.push((out.len()-WINDOW, len, dst)));"""))
(tmp / "spec.rs").write_text(spec)
(tmp / "gz.rs").write_bytes(blob(W1 + "src/gz.rs"))
fast = check((root / "src/fast.rs").read_bytes(),
             hashlib.sha256(blob(W1 + "src/fast.rs")).hexdigest())
(tmp / "fast.rs").write_bytes(fast)
for path in Path(".").glob("*.rs"):
    (tmp / path.name).write_bytes(path.read_bytes())
sp.run(["rustc", "--edition=2021", "-O", "probe.rs"], cwd=tmp, check=True)
with (tmp / "spans.csv").open("w") as out:
    sp.run([tmp / "probe"], cwd=tmp, stdout=out, check=True)
rows = (tmp / "cells").read_text().splitlines()
expected = [f'{r["corpus"]} {r["chunk_bytes"]} {r["chunks_speculative"]} '
            f'{r["lz77"]["out_bytes"]} {r["finder"]["bits_scanned"]} '
            f'{r["finder"]["false_positives"]}' for r in old]
if rows != expected or sum(r["chunks_speculative"] for r in old) != 389:
    raise ValueError((rows, expected))
print("W1 replay matched 16 cells, 389 speculative chunks")
