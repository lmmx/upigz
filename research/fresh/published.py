"""Verify the original published curve using the unmodified repository reader."""

import json
import subprocess
import sys

sys.path.insert(0, "docs/scripts")
from release_scaling import protocol, replay


def blob(commit, path):
    """Read a single tracked object without checking out or running the bundle."""
    return subprocess.check_output(["git", "show", f"{commit}:{path}"])


series = json.loads(blob("36319fbcd16c8531236ad18d2784dff86f743d81", "bench/scaling/series.json"))
item = next(r for r in series["releases"] if r["version"] == "0.1.5")
assert item["source"] == "82faf6d60cc887c1d3dec695ffca30dd523f5ca1"
assert item["crate_sha256"] == "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197"
receipt = item["receipt"]
assert receipt["commit"] == "509f83c0db0d60f2dc3ce58edef5df95eaf90d29"
assert receipt["sha256"] == "21c9ea0877a3c813dae7d980a813c2040f530512a6d86c239281cca08a99cc77"
# The tag precedes its own physical release receipt, so append just this new pin.
assert {**protocol.SERIES, "releases": protocol.SERIES["releases"] + [item]} == series
protocol.SERIES["releases"].append(item)
results = replay("0.1.5", receipt, blob)
size = series["decoded_bytes"] / 1e6
print(receipt["commit"], receipt["bundle"], receipt["sha256"])
print("samples", len(list(protocol.plan())), "checks", len(list(protocol.arms())))
for name, track in results.items():
    print(name, "AA", *(f"{x:.7f}" for x in track["aa"]))
print("mode workers GBps lo hi ms")
for mode, track in results.items():
    for r in track["points"]:
        print(mode, r["threads"], *(f"{x:.7f}" for x in [*r["gbps"], size / r["gbps"][0]]))
        if mode == "fresh" and r["threads"] == 20:
            fresh = r["gbps"][0]
        if mode == "stream" and r["threads"] == 20:
            stream = r["gbps"][0]
print("target_ms fresh_to_target_ms fraction fresh_to_stream_ms stream_to_target_ms")
print(
    *(
        f"{x:.7f}"
        for x in [
            size / 11,
            size / fresh - size / 11,
            1 - fresh / 11,
            size / fresh - size / stream,
            size / stream - size / 11,
        ]
    )
)
