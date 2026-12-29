"""Verify the reviewed research tree and raw artifacts from a local Git checkout."""

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import stat
import subprocess
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import BASE, SOURCE, HERE, digest, life, load, require

LAB = HERE.parent
MANIFEST = HERE / "review_manifest.json"


def inventory():
    """Bind tracked paths and exact bytes. Ignore build outputs outside the Git index."""
    paths = subprocess.check_output(["git", "ls-files", "-z", "--", "."], cwd=LAB)
    files = {}
    groups = defaultdict(dict)
    code = {}
    for s in sorted(paths.decode().split("\0")):
        if not s or LAB / s == MANIFEST:
            continue
        path = LAB / s
        require(
            s not in files and stat.S_ISREG(path.lstat().st_mode), f"file type or conflict: {s}"
        )
        h = files[s] = hashlib.sha256(path.read_bytes()).hexdigest()
        parts = Path(s).parts
        if parts[0] == "data":
            group = "/".join(parts[:2]) if len(parts) > 2 else "data"
        else:
            group = parts[0] if len(parts) > 1 else "lab"
            code[s] = h
        groups[group][s] = h
    require("qualification/seal.py" in files and "data/chosen/raw.jsonl" in files, "index")
    plan = load()
    require(plan["dispatch"] is False, "dispatch disabled")
    return dict(
        scope="Git-indexed files relative to research/fresh_next except this manifest",
        algorithm="SHA-256 of compact sorted JSON mapping path to SHA-256 of file bytes",
        baseline=BASE,
        selected=SOURCE,
        registration=life.registration_digest(plan),
        dispatch=False,
        total_files=len(files),
        sha256=digest(files),
        groups={k: dict(files=len(v), sha256=digest(v)) for k, v in groups.items()},
        implementation=code,
    )


def main():
    """Compare with the checked-in review manifest, or print a proposed replacement."""
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--emit", action="store_true", help="write a proposed manifest to stdout")
    info = inventory()
    proposal = (json.dumps(info, sort_keys=True, indent=2) + "\n").encode()
    if ap.parse_args().emit:
        sys.stdout.buffer.write(proposal)
        return
    expected = MANIFEST.read_bytes()
    if expected != proposal:
        previous = json.loads(expected).get("groups", {})
        groups = info["groups"]
        changes = [
            k for k in sorted(set(groups) | set(previous)) if groups.get(k) != previous.get(k)
        ]
        raise SystemExit("review manifest mismatch: " + (", ".join(changes) or "metadata"))
    print("OK", info["total_files"], info["sha256"])


if __name__ == "__main__":
    main()
