"""Sensitivity of wall time to one 10% service reduction, holding other prices fixed."""
import json
from itertools import product
from inputs import HERE, CORPORA
from measure import CONTRACTS, WORKERS, key
from model import predict
from score import load

CUTS = ("tokens", "replay", "commit", "buffers", "fresh", "command", "direct", "join")


def leads(f, work):
    result = {}
    for name, c, t in product(CORPORA, CONTRACTS, WORKERS):
        x = work[name]
        target = key((name, "v3", c, t))
        p = f["prices"]["v3"]
        prices = f["i9_transfer"][key((c, t))]
        effects = {}
        for cut in CUTS:
            changes = []
            for steal, shares in product((True, False), ((.765, .006), (.65, .01), (.85, .005))):
                args = dict(machine=prices, steal=steal, shares=shares)
                baseline = predict(x, t, c, p, **args)
                altered = predict(x, t, c, p, cut=cut, **args)
                changes.append(baseline - altered)
            if any(changes):
                effects[cut] = [changes[0], min(changes), max(changes)]
        result[target] = dict(baseline_ms=f["i9_scenario_ms"][target][0],
                              ranked=sorted(effects.items(), key=lambda item: -item[1][0]))
    return result


if __name__ == "__main__":
    print(json.dumps(leads(load(), json.loads((HERE / "work.json").read_text())), indent=2))
