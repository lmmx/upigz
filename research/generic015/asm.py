"""Static counts in linked binaries, never dynamic event counts."""

import re
import subprocess
import sys


def inspect(path):
    symbols = subprocess.check_output(["nm", "-CS", path], text=True)
    for row in symbols.splitlines():
        if not re.search(r"(TokenDecoder|DirectScratch)>::body$|::replay::replay$", row):
            continue
        addr, size, _, name = row.split(maxsplit=3)
        start, length = int(addr, 16), int(size, 16)
        asm = subprocess.check_output(
            [
                "objdump",
                "-d",
                "-Mintel",
                "--no-show-raw-insn",
                f"--start-address={start}",
                f"--stop-address={start + length}",
                path,
            ],
            text=True,
        )

        def count(pattern):
            return sum(bool(re.search(pattern, line)) for line in asm.splitlines())

        print(
            path,
            name,
            length,
            count(r"\b(shr|shl)\s+\S+,cl$"),
            *(
                count(p)
                for p in [
                    "shrx ",
                    "shlx ",
                    "bzhi ",
                    r"\bxmm",
                    r"\bymm",
                    r"\bzmm",
                    r"\[rsp",
                    "<memmove@",
                    r"\bcall\s+r\w+$",
                ]
            ),
        )


print("binary function bytes CL shrx shlx bzhi xmm ymm zmm stack memmove_refs register_calls")
for path in sys.argv[1:]:
    inspect(path)
