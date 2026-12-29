"""The i9 qualification screen's four corpora, fetched, cached and checked.

  python3 bench/qual_corpus.py fetch OUT_DIR [KEY ...]   fetch what is missing or wrong, then check
  python3 bench/qual_corpus.py check DIR [KEY ...]       check only (run it before publishing)

KEY is wd-256, wd-64, source or binary (default: all four). wd-256, source and binary come from
this repository's `bench-data` branch, where the CI benchmark keeps its corpus. If the branch has
no wd-256, bench/ci_corpus.py rebuilds it from the dated dump. wd-64 is wd-256's first 64 MiB cut
back to its last newline, `gzip -6 -n`. source and binary can't be rebuilt: without the published
files this refuses, and names them.

Every file is checked by the size and SHA-256 of its compressed and of its decoded bytes, the
pins of research/QUALIFICATION-PLAN.md section 3. A cached file that fails is fetched again.
"""

import gzip
import hashlib
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
BRANCH = "bench-data"
# key: file name, compressed bytes and SHA-256, decoded bytes and SHA-256
CORPORA = {
    "wd-256": (
        "wd-256.json.gz",
        40095641,
        "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13",
        268385295,
        "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
    ),
    "wd-64": (
        "wd-64.json.gz",
        10152896,
        "6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b",
        67098931,
        "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
    ),
    "source": (
        "source.tar.gz",
        387871,
        "c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446",
        1423360,
        "273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d",
    ),
    "binary": (
        "binary.tar.gz",
        4914340,
        "5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96",
        17428480,
        "bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6",
    ),
}


def digest(f):
    n, h = 0, hashlib.sha256()
    for b in iter(lambda: f.read(1 << 20), b""):
        n += len(b)
        h.update(b)
    return n, h.hexdigest()


def problem(path, pins):
    """Why the file at path is not the pinned one, or None."""
    if not os.path.isfile(path):
        return "missing"
    with open(path, "rb") as f:
        got = digest(f)
    if got != pins[1:3]:
        return f"compressed {got[0]} bytes, sha256 {got[1]}; pinned {pins[1]}, {pins[2]}"
    with gzip.open(path) as f:
        got = digest(f)
    if got != pins[3:5]:
        return f"decoded {got[0]} bytes, sha256 {got[1]}; pinned {pins[3]}, {pins[4]}"
    return None


def published(name, tmp):
    """Write origin's bench-data copy of name to tmp; False if the branch doesn't hold it."""
    ref = f"refs/remotes/origin/{BRANCH}"
    git = ["git", "-C", HERE]
    subprocess.run([*git, "fetch", "-q", "origin", f"+refs/heads/{BRANCH}:{ref}"], check=True)
    if subprocess.run([*git, "cat-file", "-e", f"{ref}:{name}"], stderr=subprocess.DEVNULL).returncode:
        return False
    with open(tmp, "wb") as f:
        subprocess.run([*git, "cat-file", "blob", f"{ref}:{name}"], stdout=f, check=True)
    return True


def make_wd64(out, tmp):
    with gzip.open(os.path.join(out, CORPORA["wd-256"][0])) as f:
        head = f.read(64 << 20)
    with open(tmp, "wb") as f:
        subprocess.run(["gzip", "-6", "-n", "-c"], input=head[: head.rfind(b"\n") + 1], stdout=f, check=True)


def fetch(out, key):
    name = CORPORA[key][0]
    path = os.path.join(out, name)
    tmp = path + ".tmp"
    if key == "wd-64":
        ensure(out, "wd-256")
        make_wd64(out, tmp)
    elif not published(name, tmp):
        if key != "wd-256":
            sys.exit(f"qual_corpus: {name} is not on origin's {BRANCH} branch, and can't be rebuilt")
        if os.path.exists(path):
            os.remove(path)  # (ci_corpus.py keeps a .gz it finds)
        subprocess.run([sys.executable, "-I", os.path.join(HERE, "ci_corpus.py"), "build", out], check=True)
        return
    os.replace(tmp, path)


def ensure(out, key):
    path = os.path.join(out, CORPORA[key][0])
    if problem(path, CORPORA[key]) is None:
        return "cached"
    fetch(out, key)
    wrong = problem(path, CORPORA[key])
    if wrong:
        sys.exit(f"qual_corpus: the fetched {path} is not the pinned file: {wrong}")
    return "fetched"


def main(argv):
    if len(argv) < 2 or argv[0] not in ("fetch", "check") or not set(argv[2:]) <= set(CORPORA):
        sys.exit(__doc__)
    out, keys, bad = argv[1], argv[2:] or list(CORPORA), 0
    if argv[0] == "fetch":
        os.makedirs(out, exist_ok=True)
    for key in keys:
        if argv[0] == "fetch":
            state = ensure(out, key)
        else:
            state = problem(os.path.join(out, CORPORA[key][0]), CORPORA[key])
            bad += state is not None
        print(f"{key}: {state or 'OK'}", flush=True)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
