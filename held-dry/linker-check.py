"""Validate the recorded build commands only. Supply #34 and the fb898e1 local dry record directories."""
import shlex
import sys
from pathlib import Path
sys.path.insert(0, str(Path("bench/physical_fresh").resolve()))
import qualification as q

for clang, directory in zip([True, False], sys.argv[1:], strict=True):
    d = Path(directory)
    for x in "DJ":
        text = (d / f"build-{x}.txt").read_text()
        line = next(u for u in text.splitlines() if "--crate-name child" in u)
        compiler = shlex.split(line.strip().removeprefix("Running `").removesuffix("`"))[0]
        assert compiler.endswith("/1.99.1-x86_64-unknown-linux-gnu/bin/rustc")
        assert q.check_build(text, x, compiler) == clang
        print(d.name, x, "Clang" if clang else "default linker", "OK")
