"""Regenerate the 65,280 byte member inputs with the official recipe and pins."""

import argparse
from pathlib import Path
import shutil

from screen import CORPORA, digest, need
from qual import PIN, SMALL, small_members


def prepare(work, gzip):
    """Use the local gzip only if its output agrees with the comparison's exact digest."""
    corpus = work / "corpus"
    for name, whole in SMALL.items():
        src = corpus / (whole + ".gz")
        raw = corpus / (whole + ".raw")
        dest = corpus / (name + ".gz")
        link = corpus / (name + ".raw")
        need(digest(src) == CORPORA[whole]["gzip_sha256"], src)
        need(digest(raw) == CORPORA[whole]["decoded_sha256"], raw)
        if not dest.exists():
            tmp = dest.with_suffix(".making")
            need(not tmp.exists(), tmp)
            small_members(src, tmp, gzip)
            need(digest(tmp) == PIN["small"][name], "check gzip -6 -n build")
            tmp.rename(dest)
        if not link.exists():
            link.hardlink_to(raw)
        need(digest(dest) == PIN["small"][name], dest)
        need(digest(link) == CORPORA[whole]["decoded_sha256"], link)
        print(name, dest.stat().st_size, digest(dest), digest(link))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("--gzip", default=shutil.which("gzip"))
    a = p.parse_args()
    prepare(a.work.resolve(), a.gzip)
