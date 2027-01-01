"""Extract decision inputs from the January 1 public 0.1.6 score. No refit or new forecast."""

import hashlib
import json
import subprocess

REV = "820709aa9c52718638c5521ebaeb06d81240afa0"


def collect():
    """Keep exact shares, prices, exposure test and provenance for the two files."""
    exports = {}
    result = {"rev": REV, "sha256": {}}
    for what in ("prices", "exposure", "account", "score"):
        path = f"research/timing_model/published/{what}-0.1.6-vm.json"
        raw = subprocess.check_output(["git", "show", REV + ":" + path])
        exports[what] = json.loads(raw)
        result["sha256"][path] = hashlib.sha256(raw).hexdigest()
    p = exports["prices"]
    assert p["crate"] == exports["account"]["crate"] == "0.1.6"
    result["machine"] = p["machine"]
    result["prices"] = {k: v for k, v in p["prices"].items() if k.startswith(("pass1", "replay"))}
    result["heldout"] = exports["score"]["models"]["stages"]["all"]
    x = exports["exposure"]
    result["added_work"] = {k: x[k] for k in ("holds", "median_error", "even_split_error")}
    result["share_600"] = []
    for row in x["cells"]:
        if row["file"] in ("wd-256", "silesia") and row["workers"] == 4:
            result["share_600"].append(
                [row["file"], row["contract"], row["stage"], row["600000"]["seen_share"]]
            )
    result["columns"] = ["file", "call", "requested", "pass1_and_tables", "replay", "occupancy"]
    result["shares"] = []
    for r in exports["account"]["cells"]:
        if r["file"] in ("wd-256", "silesia") and r["workers"] in (4, 10, 20):
            w = r["wall"]
            result["shares"].append(
                [
                    r["file"],
                    r["contract"],
                    r["workers"],
                    round(w["huffman"] + w["tables"], 6),
                    w["replay"],
                    r["occupancy"],
                ]
            )
    return result


if __name__ == "__main__":
    print(json.dumps(collect(), indent=2))
