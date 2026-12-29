"""Selected code only. Whole outputs and paths vs corrected baseline, no timing."""

import json
import subprocess
import sys
from pathlib import Path

import extra
import lab


def main():
    out = Path(sys.argv[1]).resolve()
    out.mkdir()
    extra_dir = Path(sys.argv[3]).resolve()
    meta = lab.sources(out, sys.argv[2], {"base": lab.BASE})
    src = out / lab.CHILD / "src/main.rs"
    src.write_text((lab.HERE / "parity.rs").read_text())
    meta.update(D=lab.build(out, "D"), harness=lab.git("rev-parse", "HEAD"))
    (out / "inputs.json").write_text(json.dumps(meta, indent=1) + "\n")
    extra.include(json.loads((extra_dir / "extra.json").read_text()))
    raw = out / "decoded"
    for key in ["wd-64", "wd-256", "binary", "heldout-docs", "source", *extra.SIZES]:
        pin = lab.PLAN["corpora"][key]
        gz = (extra_dir if key in extra.SIZES else lab.GZ) / pin["file"]
        if lab.sha(gz) != pin["gz_sha256"]:
            raise ValueError(gz)
        with raw.open("wb") as f:
            subprocess.run(["gzip", "-dc", gz], stdout=f, check=True)
        if raw.stat().st_size != pin["raw_bytes"] or lab.sha(raw) != pin["raw_sha256"]:
            raise ValueError(key)
        print(key, pin["raw_sha256"], flush=True)
        chunk = extra.SIZES.get(key, {"source": 64, "binary": 256}.get(key, 1024))
        subprocess.run(
            [out / "D", gz, raw, str(chunk), "1027" if key == "small" else "1"],
            check=True,
            timeout=120,
        )


if __name__ == "__main__":
    main()
