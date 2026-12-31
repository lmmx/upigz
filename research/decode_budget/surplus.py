"""Validate every fast match and poison all dead stores in the actual candidate."""

import shutil
import subprocess
from pathlib import Path
import sys


HERE = Path(__file__).resolve().parent


def main(src, scratch, corpus, dest):
    """Compile an instrumented copy of the candidate and verify both corpora."""
    source = scratch / "instrumented"
    source.mkdir(parents=True)
    shutil.copytree(src / "src", source / "src")
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy(src / name, source)
    decoder = source / "src/decode"
    shutil.copy(HERE / "surplus.rs", decoder)
    with (decoder / "mod.rs").open("a") as out:
        out.write("\nmod surplus;\n")
    for lane, (file, buf, dist, ty) in enumerate(
        [
            ("tokens", "buf", "dst", "u16, 16"),
            ("replay", "out", "dist", "u8, 32"),
            ("replay", "buf", "dist", "u8, 32"),
        ]
    ):
        path = decoder / (file + ".rs")
        text = path.read_text()
        site = f"copy_groups::<{ty}>({buf}, o, len, {dist});"
        assert text.count(site) == 1
        poison = f"super::surplus::poison({buf}, o, len, {dist}, {lane});"
        path.write_text(text.replace(site, site + "\n" + poison))
    # Build an isolated copy of the byte-for-byte and CRC checks, with no timing rounds.
    src_probe = (HERE / "stages.rs").read_text()
    src_probe = src_probe.replace('println!("round,chunk,', 'eprintln!("round,chunk,')
    src_probe = src_probe.rstrip().removesuffix("}") + "    super::surplus::report();\n}\n"
    (source / "stages.rs").write_text(src_probe)
    shutil.copy(HERE / "stages.sh", source)
    build = (
        (source / "stages.sh")
        .read_text()
        .replace('"$root/research/decode_budget/stages.rs"', '"$(dirname "$0")/stages.rs"')
    )
    (source / "stages.sh").write_text(build)
    binary = scratch / "probe"
    subprocess.run(["bash", source / "stages.sh", source, scratch / "build", binary], check=True)
    for f in ("wd-256", "silesia"):
        with (dest / f"{f}-surplus.csv").open("x") as out:
            subprocess.run(
                [binary, corpus / (f + ".gz"), corpus / (f + ".raw"), "0"], stdout=out, check=True
            )


if __name__ == "__main__":
    main(*(Path(p).resolve() for p in sys.argv[1:]))
