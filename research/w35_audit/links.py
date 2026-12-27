"""Check the matrix against source locations and optionally regenerate links."""
import re
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
matrix = here / "COVERAGE.md"
source = matrix.read_text()
pattern = r"\[?`([A-Z]\w*)\.([\w.]+)`]?(?:\([^)]*\.lean#L\d+\))?"
names = set()


def link(match):
    module, name = match.groups()
    path = "Frontier.lean" if module == "W35Audit" else f"../../lean/Upigz/{module}.lean"
    lines = (here / path).read_text().splitlines()
    [number] = [i for i, line in enumerate(lines, 1)
                if re.match(r"^theorem " + re.escape(name) + r"(?:\s|$)", line)]
    key = f"{module}.{name}"
    names.add(key if module == "W35Audit" else "Upigz." + key)
    return f"[`{key}`]({path}#L{number})"


result = re.sub(pattern, link, source)
if "--write" in sys.argv:
    matrix.write_text(result)
elif result != source:
    sys.exit("Stale links. Inspect changes, then regenerate with --write.")
if "--lean" in sys.argv:
    for key in sorted(names):
        print("#check", key)
        print("#print axioms", key)
else:
    print(f"{len(names)} distinct theorem links")
