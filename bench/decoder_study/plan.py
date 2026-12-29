"""The matrix and order depend only on the named profile, never on timings."""

import hashlib
from inputs import PINS

SEED = "upigz-gzip-1"
MODES = ("fresh", "stream", "reuse", "cli")
BUDGETS = {"local": (1, 4), "i9": (1, 4, 10, 20)}


def rounds(profile, cell):
    return 48 if profile == "i9" and cell == PRIMARY else 6


PRIMARY = ("wd-256", 10, "reuse")


def arms(mode, cpus):
    names = ["repaired", "duplicate", "w3", "m1", "rapidgzip", "rapidgzip-512"]
    if cpus >= 10 and mode != "fresh":
        names.append("w3-256")
    if cpus == 1:
        names.append("w5-direct")
        if mode == "fresh":
            names.append("w3-direct")
        if mode == "cli":
            names += ["igzip", "libdeflate-gunzip", "gzip", "pigz"]
        else:
            names += ["isal", "zlib-ng", "zlib"]
            if mode == "fresh":
                names.append("libdeflate")
    elif mode == "cli":
        names.append("pigz")
    return names


def command(arm, mode, cpus, path, raw):
    """Relative to target/bin. No precomputed offsets or index import."""
    if arm == "duplicate":
        arm = "repaired"
    t = str(cpus)
    if arm == "w3-256":
        return ["upigz-study", "w3", mode, t, "256", path, str(raw)]
    if arm in ("w3", "repaired", "m1", "w3-direct", "w5-direct"):
        k = 256 if arm == "repaired" and mode != "fresh" and cpus >= 10 else 1024
        return ["upigz-study", arm, mode, t, str(k), path, str(raw)]
    if arm.startswith("rapidgzip"):
        small = arm.endswith("-512")
        if mode != "cli":
            return ["parallel", "rapidgzip", mode, t, "512" if small else "4096", path, str(raw)]
        extra = ["--chunk-size", "512"] if small else []
        return ["rapidgzip", "-P", t, "--verify", *extra, "-dc", path]
    if mode != "cli":
        return ["serial", arm, mode, "1", "0", path, str(raw)]
    if arm == "pigz":
        return [arm, "-p", t, "-dc", path]
    return [arm, "-c" if arm == "libdeflate-gunzip" else "-dc", path]


def panels(profile):
    for name in PINS:
        for cpus in BUDGETS[profile]:
            if profile == "i9" and name != "wd-256" and cpus == 4:
                continue
            for mode in MODES:
                yield name, cpus, mode


def schedule(profile):
    def key(item):
        return hashlib.sha256(f"{SEED}/{profile}/{cycle}/{item}".encode()).digest()

    for cycle in range(rounds(profile, PRIMARY) // 2):
        for rev in (0, 1):
            active = panels(profile) if profile == "local" or cycle in (3, 11, 19) else [PRIMARY]
            for cell in sorted(active, key=key, reverse=bool(rev)):
                name, cpus, mode = cell
                order = sorted(arms(mode, cpus), key=lambda a: key((*cell, a)), reverse=bool(rev))
                for position, arm in enumerate(order):
                    yield dict(
                        round=2 * cycle + rev,
                        corpus=name,
                        cpus=cpus,
                        mode=mode,
                        position=position,
                        arm=arm,
                    )
