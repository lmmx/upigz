"""Generate and seal all v5 prices and predictions in a new directory, from committed evidence."""
from __future__ import annotations

import argparse
from pathlib import Path

import numpy
import scipy

from .design import STUDIES, experiment, physical
from .forecast import predict, precision
from .frozen import SCHEMA, inputs, products, verify
from .geometry import features
from .inputs import PIN, read, write
from .machine import machines, probes
from .observe import need
from .services import CAL, fit
from .transfer import prices, transfer_omissions


def freeze(path: Path):
    before = inputs()
    path.mkdir(parents=True)
    hot = fit(CAL)
    raw = probes()
    vm, i9 = machines(raw)
    trace = read(CAL/"trace.json")
    need(trace["kernel_sha256"] == read(CAL/"calibration.json")["build"]["binaries"]["default"]["sha256"],
         "trace kernel and calibration differ")
    transfer = prices(trace, vm, i9)
    folds = transfer_omissions(trace, vm, i9, transfer)
    need(len(folds) == 3 and folds.keys() <= set(hot["calibration"]), "unexpected trace omissions")
    write(path/"services.json", precision(hot))
    write(path/"machines.json", precision(dict(vm=vm, i9=i9, probes=raw)))
    write(path/"transfer.json", precision(transfer))
    write(path/"transfer_omissions.json", precision(folds))
    obs = features()
    for name in (*STUDIES, "i9"):
        grid, target = (physical(), i9) if name == "i9" else (experiment(name), vm)
        summary = predict(path/name, grid, target, hot, transfer, obs, folds)
        print(name, summary["cells"], summary["directions"], flush=True)
    need(before == inputs(), "inputs changed during repricing")
    seal = dict(schema=SCHEMA, source_pin=PIN, calibration=hot["calibration"],
                versions={"numpy": numpy.__version__, "scipy": scipy.__version__},
                inputs=before, products=products(path))
    write(path/"seal.json", seal)
    print("seal", verify(path))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    freeze(p.parse_args().directory)
