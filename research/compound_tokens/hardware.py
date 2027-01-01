"""Read the model owner's i9 #100 evidence without fitting a model or executing bundle contents."""

from hashlib import sha256
from io import BytesIO
import json
import lzma
import statistics
import subprocess
import tarfile
from screen import ROOT, need

REV = "9556c9575aa17106b22d9a4fe50745b8d74df15c"
NAME = "20270101T164228Z"
SHA = "3857f8a9c9450cb0af26a294c9f78a7a538d819c9f667341cbbbc8e6db205b7c"
HEAD = "e710914af2aaa3020d746892030401289ca70a5b"


def read():
    """Use the frozen rule's own shares, classification and exposure. Stage IDs are 2 and 4."""
    b = subprocess.check_output(["git", "show", f"{REV}:i9-timing/{NAME}.tar.gz"], cwd=ROOT)
    need(sha256(b).hexdigest() == SHA, "archive")
    with tarfile.open(fileobj=BytesIO(b), mode="r:gz") as t:

        def raw(f):
            return t.extractfile(NAME + "/" + f).read()

        def get(f):
            return json.loads(raw(f + ".json"))

        need(raw("commits.txt").decode().strip() == "head " + HEAD, "head")
        need(raw("outcome.txt").strip() == b"SCORED: stage model better", "outcome")
        score = get("score")
        need(sha256(raw("forecast.json")).hexdigest() == score["forecast_sha256"], "forecast")
        account = get("account")
        causes = get("causes")
        counters = json.loads(lzma.decompress(raw("counters.json.xz")))
        x = get("exposure")
        controls = get("same-twice")
    need(account["crate"] == "0.1.6" and not counters["soft"] and x["holds"], "design")
    need(
        list(counters["groups"]["branches"]) == ["branches", "branch_misses", "recovery_cycles"],
        "pmu",
    )
    result = dict(
        evidence=REV,
        sha256=SHA,
        head=HEAD,
        machine=account["machine"],
        score=score["models"]["stages"]["all"],
        added_work_ape=x["median_error"],
        same_twice_outside_5=controls["outside_5_percent"],
        cursor=causes["cursor"],
        sharing=causes["sharing"],
        columns="file contract workers stage plain_ms wall_share half_saving observed_added_share_600 branch_bound bad_slots memory_stalls store_stalls median_branch_misses median_cycles recovery_cycles".split(),
        rows=[],
    )
    for cell in account["cells"]:
        key = [cell["file"], cell["contract"], cell["workers"]]
        f, c, n = key
        if f not in ("wd-256", "silesia") or c not in ("stream", "fresh") or n not in (4, 10, 20):
            continue
        label = "/".join(map(str, key))
        for stage, idx in [("pass1", "2"), ("replay", "4")]:
            a = cell["wall"]
            part = a["tables"] + a["huffman"] if idx == "2" else a[stage]
            r = causes["bound"][label][stage]
            rates = causes["rates"][label][stage]
            samples = [row[-1][idx] for row in counters["workers"] if row[:4] == [*key, "branches"]]
            need(len(samples) == 3, "branch rounds")
            rawcounts = [statistics.median(s[j] for s in samples) for j in (6, 2, 7)]
            (dose,) = [
                v["600000"]["seen_share"]
                for v in x["cells"]
                if [v["file"], v["contract"], v["workers"], v["stage"]] == [*key, stage]
            ]
            half = cell["halved"]["huffman" if stage == "pass1" else stage]
            result["rows"].append(
                [
                    *key,
                    stage,
                    cell["plain_ns"] / 1e6,
                    round(part, 6),
                    half,
                    round(dose, 6),
                    r["branch_bound"],
                    *[
                        round(z, 6)
                        for z in [r["bad_speculation"], r["memory"], rates["stalls_stores"]]
                    ],
                    *rawcounts,
                ]
            )
    need(len(result["rows"]) == 24, "grid")
    return result


if __name__ == "__main__":
    print(json.dumps(read(), indent=2))
