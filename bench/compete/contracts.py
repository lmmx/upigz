"""Where upigz 0.1.0 stands among gzip decoders: the arms, the orders and the reading of a run.

One-off. It shares nothing with the release history (bench/scaling), whose baseline stays
libdeflate 1.25. Registered in docs/journal/2026-12-30-compete-0.1.0/.
"""

import hashlib
import json
import math
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent
PINS = json.loads((HERE / "pins.json").read_text())
FILES = PINS["files"]
CONTRACTS = ("cli", "fresh", "stream")

# Commands that verify CRC-32 and ISIZE. {t} is the requested number of workers.
PARALLEL_CLI = {
    "upigz": "upigz -p {t} {f}",
    "rapidgzip": "rapidgzip -P {t} --verify -dc {f}",
    "rapidgzip-rust": "rapidgzip-rust -P {t} -dc {f}",
    "gzippy": "gzippy -p {t} -dc {f}",
    "gzfast-marker": "gzfast --marker-path -t {t} -dc {f}",
    "riptide": "riptide -P {t} {f}",
}
SERIAL_CLI = {
    "libdeflate": "libdeflate-gzip -dc {f}",
    "isa-l": "igzip -dc {f}",
    "gzip": "gzip -dc {f}",
    "pigz": "pigz -p 1 -dc {f}",
    "gzfast": "gzfast -t 1 -dc {f}",
    "rust-djinn": "rust-djinn -d {f}",
    "lean-zip": "lean-zip-cat {f} check",
}
# pigz inflates on one thread, but by default reads, writes and checks on up to three others. Its
# worker count is not a decoding count, so it has one row of its own, never a scaling curve.
HELPED_CLI = {"pigz-helpers": "pigz -dc {f}"}
PARALLEL_API = ("upigz", "rapidgzip", "rapidgzip-rust", "gzippy")
SERIAL_API = {
    "fresh": ("libdeflate", "isa-l", "zlib-ng", "zlib-rs", "zune-inflate", "rust-djinn"),
    "stream": ("isa-l", "zlib-ng", "zlib-rs"),
}
# The weaker check, only ever beside the same program's verified row.
UNVERIFIED = {"rapidgzip": "rapidgzip -P {t} --no-verify -dc {f}"}
# The same sources without -march=x86-64-v3, as they ship: both pick kernels at run time. Run once, on
# the VM, to choose which build of each goes to the i9.
BUILDS = {
    "rapidgzip-generic": "rapidgzip-generic -P {t} --verify -dc {f}",
    "gzippy-generic": "gzippy-generic -p {t} -dc {f}",
}
SIDE = {"unverified": UNVERIFIED, "builds": BUILDS}
# The proofs behind rust-djinn fix its output limit at 1 GiB.
GIB_LIMIT = {"rust-djinn"}


def need(ok, why):
    if not ok:
        raise ValueError(why)


def arms(contract, file, threads, roster=None):
    """Every (contract, arm, workers) of one contract. `duplicate` is upigz again, for the A/A: at 10
    workers where they are in the grid (the i9's core count, as in bench/scaling), else at the most.
    A `roster` ({contract: [arm]}) keeps only its own arms.
    """
    large = FILES[file]["decoded_bytes"] > 1 << 30
    if contract == "cli":
        parallel, serial = PARALLEL_CLI, [*SERIAL_CLI, *HELPED_CLI]
    elif contract in SIDE:
        parallel, serial = SIDE[contract], []
    else:
        parallel, serial = PARALLEL_API, SERIAL_API[contract]
    out = [(contract, a, t) for a in parallel for t in threads]
    out += [(contract, a, 1) for a in serial if not (large and a in GIB_LIMIT)]
    if contract in CONTRACTS:
        out.append((contract, "duplicate", 10 if 10 in threads else threads[-1]))
    return [
        a for a in out if not roster or a[1] in (*roster.get(contract, ()), "upigz", "duplicate")
    ]


def command(bins, path, arm, checking=False):
    contract, name, t = arm
    name = "upigz" if name == "duplicate" else name
    if contract == "cli" or contract in SIDE:
        table = SIDE.get(contract) or {**PARALLEL_CLI, **SERIAL_CLI, **HELPED_CLI}
        prog, *rest = table[name].split()
        return [str(bins / prog), *(str(path) if a == "{f}" else a.format(t=t) for a in rest)]
    mode = "check" if checking else "time"
    return [str(bins / f"api-{name}"), str(path), str(t), contract, mode]


def order(tag, block, active):
    """A fixed shuffle. Each block runs it forwards, then backwards: a mirrored pair of rounds."""
    return sorted(active, key=lambda a: hashlib.sha256(f"{tag}/{block}/{a}".encode()).digest())


def rounds(tag, active, pairs):
    """(round, arm) in running order. Round 0 warms up and is never scored."""
    for a in order(tag, 0, active):
        yield 0, a
    for b in range(1, pairs + 1):
        shuffled = order(tag, b, active)
        yield from ((2 * b - 1, a) for a in shuffled)
        yield from ((2 * b, a) for a in reversed(shuffled))


def t_quantile(p, df):
    """Student's t by bisection on a Simpson integral of its density (no SciPy on the i9)."""
    c = math.exp(math.lgamma((df + 1) / 2) - math.lgamma(df / 2)) / math.sqrt(df * math.pi)

    def cdf(x, n=2000):
        h = x / n
        f = [c * (1 + (i * h) ** 2 / df) ** (-(df + 1) / 2) for i in range(n + 1)]
        return 0.5 + h / 3 * (f[0] + f[-1] + 4 * sum(f[1:-1:2]) + 2 * sum(f[2:-1:2]))

    lo, hi = 0.0, 200.0
    for _ in range(60):
        mid = (lo + hi) / 2
        lo, hi = (mid, hi) if cdf(mid) < p else (lo, mid)
    return hi


def half_width(values, comparisons):
    n = len(values)
    return t_quantile(1 - 0.025 / comparisons, n - 1) * statistics.stdev(values) / math.sqrt(n)


def interval(ratios, comparisons=1, batch=1):
    """Geometric mean and a 95% interval, simultaneous over `comparisons` (Bonferroni).

    `ratios` are in round order. The two rounds of a mirrored pair are averaged first, so a drift
    across the pair cancels, and the pairs are the sample. With `batch`, the means of that many
    consecutive pairs are a second sample, and the wider of the two half-widths is used, as in
    bench/scaling: it guards against slow drift.
    """
    logs = [math.log(r) for r in ratios]
    need(len(logs) >= 4 and len(logs) % 2 == 0, "incomplete pairs")
    pairs = [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2])]
    need(len(pairs) % batch == 0, "incomplete batch")
    m = statistics.mean(pairs)
    batches = [statistics.mean(pairs[i : i + batch]) for i in range(0, len(pairs), batch)]
    half = max(half_width(x, comparisons) for x in ([pairs, batches] if batch > 1 else [pairs]))
    return [math.exp(x) for x in (m, m - half, m + half)]


def aa_holds(ratio):
    return ratio[1] >= 0.95 and ratio[2] <= 1.05


def verdict(ratio):
    """upigz's throughput over a rival's. The 5% margin is the A/A gate's, fixed before the data."""
    m, lo, hi = ratio
    if lo > 1 and m >= 1.05:
        return "ahead"
    if hi < 1 and m <= 1 / 1.05:
        return "behind"
    if lo >= 1 / 1.05 and hi <= 1.05:
        return "level"
    return "unresolved"
