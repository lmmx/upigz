"""Replay exact hint-enabled executables, varying only child THP policy."""

from collections import defaultdict
import json, random, itertools, subprocess as sp, sys
from pathlib import Path
from statistics import geometric_mean as gm, median
from score import interval

sys.path.insert(0, "bench/qual_0_1_5")
from protocol import CORPORA

path = Path(__file__).parent / "data/cause.jsonl"


def sequence():
    """Each control uses the same host, file and executable within a pair."""
    rng = random.Random(909)
    cells = list(itertools.product(CORPORA, [4, 20], ["api", "history"], "DJ"))
    arms = [0, 1]
    for k in cells:
        for a in arms:
            yield k, -1, a
    for i in range(12):
        rng.shuffle(cells)
        for k in cells:
            rng.shuffle(arms)
            for a in arms + arms[::-1]:
                yield k, i, a


def launcher(lab):
    """Extend the repository launcher with child THP control and system time."""
    s = Path("bench/qual_0_1_4_v2/launch.c").read_text()
    s = s.replace("#include <errno.h>", "#include <errno.h>\n#include <sys/prctl.h>")
    s = s.replace(
        "if (argc < 4) return 2;",
        """if (argc < 5) return 2;
    long disabled = argv[1][0] == '1';
    if (prctl(PR_SET_THP_DISABLE, disabled, 0L, 0L, 0L) ||
        prctl(PR_GET_THP_DISABLE, 0L, 0L, 0L, 0L) != disabled) return 3;
    argv++;""",
    )
    s = s.replace(
        'printf("%d %lld %lld %ld %ld', 'printf("%d %lld %lld %ld %ld %lld %ld %ld'
    ).replace(
        "r.ru_maxrss, r.ru_minflt);",
        "r.ru_maxrss, r.ru_minflt, r.ru_stime.tv_sec * 1000000LL + r.ru_stime.tv_usec, r.ru_nvcsw, r.ru_nivcsw);",
    )
    (lab / "cause.c").write_text(s)
    sp.run(
        ["gcc", "-O2", "-Wall", "-Wextra", "-Werror", lab / "cause.c", "-o", lab / "cause"],
        check=True,
    )


def run():
    """Check exact bytes under both policies before measuring."""
    from screen import lab, root, digest

    launcher(lab)
    for name in CORPORA:
        assert digest(root / (name + ".raw")) == CORPORA[name]["decoded_sha256"]
        assert digest(root / (name + ".gz")) == CORPORA[name]["gzip_sha256"]
    with path.open("x") as log:
        for key, i, disabled in sequence():
            name, t, driver, layout = key
            binary = lab / f"hint-{layout}-{driver}"
            out = lab / "cause.out"
            err = lab / "cause.err"
            cmd = [
                lab / "cause",
                str(disabled),
                out if i < 0 else "/dev/null",
                err,
                binary,
                root / (name + ".gz"),
                str(t),
                "fresh",
                "check" if i < 0 else "sample",
            ]
            status, wall, cpu, rss, flt, system, nv, ni = map(
                int, sp.check_output(cmd, timeout=120).split()
            )
            assert status == 0
            if i < 0:
                sp.run(["cmp", out, root / (name + ".raw")], check=True)
                record = [digest(binary), CORPORA[name]["decoded_sha256"]]
            else:
                size, call, *rest = map(int, err.read_text().split())
                assert size == CORPORA[name]["decoded_bytes"]
                record = [call, wall, cpu, system, cpu - system, flt, nv, ni, rss, *rest]
            print(
                json.dumps([key, i, disabled, record], separators=(",", ":")), file=log, flush=True
            )


def score():
    """Ratios are THP permitted divided by THP disabled."""
    rows = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    builds = {}
    for (k, i, a), row in itertools.zip_longest(
        sequence(), map(json.loads, path.read_text().splitlines())
    ):
        assert row[:3] == [list(k), i, a]
        v = row[3]
        if i < 0:
            assert (
                builds.setdefault(k[2:], v[0]) == v[0] and v[1] == CORPORA[k[0]]["decoded_sha256"]
            )
        else:
            assert 0 < v[0] <= v[1] and v[2] == v[3] + v[4] and min(v) >= 0
            rows[k][i][a].append(v)
    print(
        "corpus n driver layout call lo hi life_cpu system user sys_off_ms sys_on_ms faults_off faults_on invol_off invol_on"
    )
    for k, groups in sorted(rows.items()):

        def effect(idx):
            return interval(
                [gm(x[idx] for x in g[0]) / gm(x[idx] for x in g[1]) for g in groups.values()]
            )

        def med(idx, arm):
            return median(x[idx] for g in groups.values() for x in g[arm])

        print(
            *k,
            *(
                f"{v:.4f}"
                for v in [
                    *effect(0),
                    effect(2)[0],
                    effect(3)[0],
                    effect(4)[0],
                    med(3, 1) / 1000,
                    med(3, 0) / 1000,
                    med(5, 1),
                    med(5, 0),
                    med(7, 1),
                    med(7, 0),
                ]
            ),
        )


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run()
    else:
        score()
