"""Compare each actual dynamic search interval to the original, outside timing."""

import json
import sys
from pathlib import Path

import lab


def main():
    out = Path(sys.argv[1]).resolve()
    out.mkdir()
    meta = lab.sources(out, sys.argv[2], {})
    p = out / lab.CAND / "src/screen.rs"
    lab.replace(
        p,
        "pub(super) fn dynamic(",
        """pub(super) fn dynamic(dec: &mut Decoder, inp: &[u8], from: u64, to: u64) -> Option<u64> {
        use upigz_integration_candidate::lut_finder::{global_lut16_nib, lut_find_block_nibble};
        let got=checked(dec,inp,from,to);
        let want=lut_find_block_nibble(global_lut16_nib(),&mut Decoder::default(),inp,from,to);
        assert_eq!(got, want);
        eprintln!("{from},{to},{},{}",got.unwrap_or(u64::MAX),want.unwrap_or(u64::MAX));
        got
    }
    fn checked(""",
    )
    meta["D"] = lab.build(out, "D")
    meta["harness"] = lab.git("rev-parse", "HEAD")
    (out / "inputs.json").write_text(json.dumps(meta, indent=1) + "\n")
    cells = [c for c in lab.GUARD if c[1] == 20]
    lab.verify_inputs(cells)
    with (out / "intervals.jsonl").open("x") as f:
        for c in cells:
            r, err = lab.call(out / "D", "cand", c, check=True)
            visits = sorted([int(z) for z in row.split(",")] for row in err.splitlines())
            if not visits or any(a != b for _, _, a, b in visits):
                raise ValueError(c)
            print(json.dumps(dict(cell=c, preflight=r, intervals=visits)), file=f)
            print(*c, len(visits), sum(a == 2**64 - 1 for _, _, a, b in visits), "empty")


if __name__ == "__main__":
    main()
