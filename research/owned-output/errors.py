"""Compare Debug representations of public errors on valid prefixes and bad suffixes."""
import json
from pathlib import Path
import subprocess
from run import root, workers


def flip(buf, k):
    b = bytearray(buf)
    b[k] ^= 1
    return bytes(b)


def main():
    long = (root / "wd32.gz").read_bytes()
    short = (root / "tiny.gz").read_bytes()[len((root / "wd96.gz").read_bytes()):]
    assert short[:3] == b"\x1f\x8b\x08"
    before = b"\x1f\x8b\x08" + bytes(7) + bytes.fromhex("030200") + bytes(4) + (3).to_bytes(4, "little")
    cases = {
        "first_crc": flip(long, -8) + short,
        "first_size": flip(long, -4) + short,
        "last_crc": long + flip(short, -8),
        "last_size": long + flip(short, -4),
        "second_header": long + flip(short, 0),
        "distance": long + before,
        "trailer": long + short[:-3],
        "trailing": long + short + bytes(8),
        "header": long + short[:6],
        "body": long[:len(long)//2] + bytes(8),
        "empty_input": b"",
        "reserved": long + short[:3] + bytes([32]) + short[4:],
    }
    for case, raw in cases.items():
        path = root / "bad.gz"
        path.write_bytes(raw)
        for layout in "DJ":
            for w in workers:
                errors = []
                for arm in ["stock", "overlap"]:
                    p = subprocess.run([root / (arm + layout), path, str(w), "fresh", "check"],
                                       timeout=30, capture_output=True)
                    assert p.returncode == 2 and not p.stdout, (case, arm, w, p.returncode)
                    errors.append(p.stderr.decode().strip())
                print(json.dumps(dict(case=case, layout=layout, w=w, stock=errors[0],
                                      overlap=errors[1])), flush=True)
                assert errors[0] == errors[1] and errors[0].startswith("ERROR Invalid(")


if __name__ == "__main__":
    main()
