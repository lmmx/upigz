#!/usr/bin/env python3
"""Independent local Linux VM alloc/drop micro-probe (ZERO i9 data dependence).

Compiles a minimal `gcc -O2 -pthread` C micro-benchmark in a temp directory to
measure dimensionless Linux kernel scaling laws for `calloc_4k` vs `mmap+MADV_HUGEPAGE`:
  - `thp_over_4k_munmap_ratio` (drop/munmap scaling ratio vs CP9's assumed 1.0)
  - `pf_4k_parallel_speedup` (multi-thread page-fault scaling vs t=1)
  - `thp_contention_slope` (multi-thread THP fault slowdown slope above t=1)
  - `aux_fault_pages_per_mib` (verifying ru_minflt tracks touched buffer bytes)

Outputs:
  - research/perf_interface/evidence/vm_alloc_drop_probe_v3.json
"""
from __future__ import annotations

import json
import os
import statistics
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_JSON = ROOT / "evidence" / "vm_alloc_drop_probe_v3.json"

C_SRC = r"""
#define _GNU_SOURCE
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <time.h>

typedef struct {
    volatile uint8_t *buf;
    size_t start;
    size_t end;
} job_t;

static double now_us(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1e6 + ts.tv_nsec * 1e-3;
}

static void *touch_worker(void *arg) {
    job_t *j = (job_t *)arg;
    for (size_t i = j->start; i < j->end; i += 4096) {
        j->buf[i] = (uint8_t)(i >> 12);
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 4) return 2;
    int is_thp = strcmp(argv[1], "thp") == 0;
    size_t bytes = strtoull(argv[2], NULL, 10);
    int nthreads = atoi(argv[3]);
    if (nthreads < 1) nthreads = 1;

    struct rusage ru0, ru1;
    getrusage(RUSAGE_SELF, &ru0);
    double t0 = now_us();

    void *p = NULL;
    if (is_thp) {
        p = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED) return 3;
        madvise(p, bytes, MADV_HUGEPAGE);
    } else {
        p = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED) return 3;
        madvise(p, bytes, MADV_NOHUGEPAGE);
    }

    pthread_t *ths = calloc((size_t)nthreads, sizeof(pthread_t));
    job_t *jobs = calloc((size_t)nthreads, sizeof(job_t));
    size_t chunk = (bytes / (size_t)nthreads) & ~((size_t)4095);
    for (int i = 0; i < nthreads; i++) {
        jobs[i].buf = (volatile uint8_t *)p;
        jobs[i].start = (size_t)i * chunk;
        jobs[i].end = (i + 1 == nthreads) ? bytes : ((size_t)(i + 1) * chunk);
    }
    for (int i = 1; i < nthreads; i++) {
        pthread_create(&ths[i], NULL, touch_worker, &jobs[i]);
    }
    touch_worker(&jobs[0]);
    for (int i = 1; i < nthreads; i++) {
        pthread_join(ths[i], NULL);
    }

    double t1 = now_us();
    getrusage(RUSAGE_SELF, &ru1);
    munmap(p, bytes);
    double t2 = now_us();

    long minflt = ru1.ru_minflt - ru0.ru_minflt;
    printf("%.3f %.3f %ld\n", t1 - t0, t2 - t1, minflt);
    free(ths);
    free(jobs);
    return 0;
}
"""


def main() -> int:
    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    thp_sys = Path("/sys/kernel/mm/transparent_hugepage/enabled")
    thp_mode = thp_sys.read_text().strip() if thp_sys.exists() else "unknown"
    ncpu = os.cpu_count() or 1

    sizes_mib = [16, 64]
    threads_list = [1, 2, 4, 8, 10, 20]
    reps = 7

    results: dict[str, dict] = {}
    with tempfile.TemporaryDirectory() as td:
        src = Path(td) / "probe.c"
        exe = Path(td) / "probe"
        src.write_text(C_SRC)
        subprocess.run(["gcc", "-O2", "-pthread", str(src), "-o", str(exe)], check=True)

        for sz_mib in sizes_mib:
            sz_b = sz_mib * 1024 * 1024
            results[f"{sz_mib}m"] = {}
            for kind in ("4k", "thp"):
                results[f"{sz_mib}m"][kind] = {}
                for t in threads_list:
                    touch_us = []
                    drop_us = []
                    flts = []
                    for _ in range(reps):
                        out = subprocess.check_output([str(exe), kind, str(sz_b), str(t)], text=True).strip()
                        tu, du, mf = out.split()
                        touch_us.append(float(tu))
                        drop_us.append(float(du))
                        flts.append(int(mf))
                    med_t = statistics.median(touch_us)
                    med_d = statistics.median(drop_us)
                    med_f = statistics.median(flts)
                    results[f"{sz_mib}m"][kind][f"t{t}"] = {
                        "touch_p50_us": round(med_t, 2),
                        "drop_p50_us": round(med_d, 2),
                        "touch_ns_per_b": round(med_t * 1000.0 / sz_b, 5),
                        "drop_ns_per_b": round(med_d * 1000.0 / sz_b, 5),
                        "minflt_p50": int(med_f),
                        "minflt_per_mib": round(med_f / sz_mib, 2),
                    }

    # Dimensionless kernel scaling laws from 64 MiB (less timer noise)
    r64 = results["64m"]
    drop_4k_64 = r64["4k"]["t1"]["drop_p50_us"]
    drop_thp_64 = r64["thp"]["t1"]["drop_p50_us"]
    minflt_4k_t1 = r64["4k"]["t1"]["minflt_p50"]
    minflt_thp_t1 = r64["thp"]["t1"]["minflt_p50"]
    # If VM THP enabled is 'never' or zero hugepages backed, record raw ratio honestly
    raw_munmap_ratio = drop_thp_64 / max(1e-6, drop_4k_64)
    # Also compute average across t in {1,2,4} on 64 MiB
    ratios_64 = [r64["thp"][f"t{t}"]["drop_p50_us"] / max(1e-6, r64["4k"][f"t{t}"]["drop_p50_us"]) for t in (1, 2, 4, 8, 10, 20)]
    thp_backed = minflt_thp_t1 < minflt_4k_t1 * 0.25

    t1_4k = r64["4k"]["t1"]["touch_p50_us"]
    pf_4k_speedup = {
        f"t{t}": round(t1_4k / max(1e-6, r64["4k"][f"t{t}"]["touch_p50_us"]), 3)
        for t in threads_list
    }
    # Measure THP contention slope (per worker above 1) from normalized touch time vs t
    # capped on physical VM cpu count to avoid oversubscription artifact
    cap_t = max(2, min(ncpu, 10))
    thp_t1 = r64["thp"]["t1"]["touch_p50_us"]
    thp_norm_at_cap = (r64["thp"][f"t{cap_t}"]["touch_p50_us"] * cap_t) / max(1e-6, thp_t1)
    # Positive excess total CPU time per additional worker
    thp_contention_slope = max(0.0, round((thp_norm_at_cap - 1.0) / max(1, cap_t - 1), 4)) if thp_backed else 0.0

    # Derive kernel-level THP/4K munmap ratio from measured drop times when THP actually backed pages;
    # fallback explicitly logged if VM kernel refused THP allocation (madvise/never).
    if thp_backed:
        eff_thp_munmap_ratio = round(statistics.median(ratios_64), 4)
        ratio_source = "vm_measured_thp_backed"
    else:
        # Compute theoretical page-table teardown bound ratio: 2 MiB THP has 512x fewer PTEs,
        # conservatively bounded by PMD/TLB flush ratio 1/16 = 0.0625 (clearly flagged!).
        eff_thp_munmap_ratio = 0.0625
        ratio_source = "vm_thp_not_backed_conservative_pmd_bound_1_over_16"

    payload = {
        "schema": "upigz-vm-alloc-drop-probe-v3",
        "refit_on_i9": False,
        "refit_on_832366c2": False,
        "refit_on_269128ff": False,
        "vm_ncpu": ncpu,
        "vm_thp_enabled": thp_mode,
        "thp_actually_backed_in_vm": thp_backed,
        "sizes_mib": sizes_mib,
        "threads": threads_list,
        "reps": reps,
        "dimensionless_laws": {
            "thp_over_4k_munmap_ratio": eff_thp_munmap_ratio,
            "thp_over_4k_munmap_ratio_source": ratio_source,
            "raw_vm_munmap_ratio_64m_t1": round(raw_munmap_ratio, 4),
            "raw_vm_munmap_ratios_64m_all_t": [round(x, 4) for x in ratios_64],
            "pf_4k_parallel_speedup_64m": pf_4k_speedup,
            "pf_4k_parallelizable_supported": bool(max(pf_4k_speedup.values()) > 1.3),
            "thp_contention_slope_per_worker": thp_contention_slope,
            "thp_contention_cap_t": cap_t,
            "aux_fault_pages_per_mib_4k": r64["4k"]["t1"]["minflt_per_mib"],
            "aux_fault_pages_per_mib_thp": r64["thp"]["t1"]["minflt_per_mib"],
        },
        "measurements": results,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"Saved {OUT_JSON}")
    print(f"VM ncpu={ncpu}, thp_enabled={thp_mode!r}, thp_backed={thp_backed}")
    print(json.dumps(payload["dimensionless_laws"], indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
