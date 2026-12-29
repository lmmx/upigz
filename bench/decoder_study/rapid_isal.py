"""Build rapidgzip's *private* ISA-L fork from its sdist's x86 source lists."""

import ast
import subprocess
from pathlib import Path

sources = {}
for node in ast.parse(Path("setup.py").read_text()).body:
    if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
        key = node.targets[0].id
        if key in ("isal_sources", "isal_sources_by_architecture") and isinstance(
            node.value, (ast.List, ast.Dict)
        ):
            sources[key] = ast.literal_eval(node.value)
files = sources["isal_sources"] + sources["isal_sources_by_architecture"]["x86_64"]
root = Path("src/external/isa-l")
includes = ["-I" + str(root / d) + "/" for d in ("include", "igzip", "crc", ".")]
objects = []
for i, file in enumerate(sorted(set(files))):
    obj = f"private{i}.o"
    cmd = (
        ["nasm", "-f", "elf64"]
        if file.endswith(".asm")
        else ["gcc", "-O3", "-march=x86-64-v3", "-c"]
    )
    subprocess.run([*cmd, *includes, root / file, "-o", obj], check=True)
    objects.append(obj)
subprocess.run(["ar", "rcs", "private.a", *objects], check=True)
