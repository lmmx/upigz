"""Record anonymous mappings and remaps >=1 MiB in one checked, untimed run."""
from pathlib import Path
import json
import re
import subprocess as sp
import tempfile

root = Path("target/owned")
for case in ("wd256", "tiny", "empty", "growth"):
    for tag in ("stockD", "overlapD"):
        with tempfile.TemporaryDirectory(dir=root) as d:
            prefix = Path(d) / "log"
            result = Path(d) / "decoded"
            with result.open("wb") as f:
                p = sp.run(["strace", "-qq", "-ff", "-e", "trace=mmap,mremap,munmap",
                            "-o", prefix, root / tag, root / (case + ".gz"), "4", "fresh", "check"],
                           stdout=f, stderr=sp.PIPE, text=True, check=True)
            sp.run(["cmp", result, root / case], check=True)
            meta = {k.rstrip(":"): int(v) for k, v in (r.split() for r in p.stderr.splitlines())}
            events = []
            for idx, log in enumerate(sorted(Path(d).glob("log.*"))):
                for line in log.read_text().splitlines():
                    match = re.fullmatch(r"(mmap|mremap|munmap)\((.+)\)\s+= (.+)", line)
                    if not match:
                        continue
                    op, args, ret = match.groups()
                    args = args.split(", ")
                    if op == "mmap" and "MAP_ANONYMOUS" not in args[3]:
                        continue
                    sizes = [int(args[1])]
                    if op == "mremap":
                        sizes.append(int(args[2]))
                    if max(sizes) >= 1 << 20:
                        # Keep sizes and motion, omit process addresses.
                        events.append([idx, op, sizes, ret.startswith("-1"),
                                       op == "mremap" and args[0] != ret,
                                       op == "mmap" and "PROT_WRITE" in args[2]])
            print(json.dumps(dict(case=case, exe=tag, events=events, **meta)), flush=True)
