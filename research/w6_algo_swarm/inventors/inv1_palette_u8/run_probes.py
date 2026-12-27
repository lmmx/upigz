#!/usr/bin/env python3
import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
BIN = str(ROOT / "pdac_sim" / "target" / "release" / "probe_xlate")
N = 4 * 1024 * 1024  # 4 MiB


def cg(mode: str, n: int = N) -> dict[str, int]:
    with tempfile.TemporaryDirectory() as td:
        out = Path(td) / "cg.out"
        subprocess.run(
            [
                "valgrind",
                "--tool=cachegrind",
                "--I1=32768,8,64",
                "--D1=32768,8,64",
                "--LL=20971520,20,64",
                "--cache-sim=yes",
                "--branch-sim=yes",
                f"--cachegrind-out-file={out}",
                BIN,
                mode,
                str(n),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )
        for line in out.read_text().splitlines():
            if line.startswith("summary:"):
                nums = [int(x) for x in line.split()[1:]]
                keys = [
                    "Ir", "I1mr", "ILmr",
                    "Dr", "D1mr", "DLmr",
                    "Dw", "D1mw", "DLmw",
                    "Bc", "Bcm", "Bi", "Bim",
                ]
                return dict(zip(keys, nums))
    raise RuntimeError(f"no summary for {mode}")


def main() -> None:
    print("=== NATIVE WALL-CLOCK THROUGHPUT (x86-64-v3, 4 MiB x 64 iters) ===")
    native_out = subprocess.check_output([BIN, "bench", str(N)], text=True)
    print(native_out.strip())

    base = cg("noop")
    modes_bytes = [
        "crc_only",
        "k4_eqor",
        "k8_eqor",
        "k16_eqor",
        "k16_eqor_copy",
        "k24_eqor",
        "k32_eqor",
        "scalar256_u1",
        "scalar256_copy_u1",
        "scalar256_u8",
        "scalar256_copy_u8",
        "fused16k_crc_k8",
        "fused16k_crc_k16",
        "fused16k_crc_k16_copy",
        "fused16k_crc_s256_u1",
        "fused16k_crc_s256_copy_u1",
    ]
    print(f"\n=== ISOLATED SAFE-RUST CACHEGRIND PROBE (N={N // 1048576} MiB, x86-64-v3, minus noop) ===")
    results: dict = {
        "n_bytes": N,
        "native_bench": native_out.strip().splitlines(),
        "byte_kernels": {},
        "event_kernels": {},
    }
    for m in modes_bytes:
        r = cg(m)
        d = {k: max(0, r[k] - base[k]) for k in r}
        results["byte_kernels"][m] = {
            "delta": d,
            "ir_per_byte": round(d["Ir"] / N, 4),
            "dr_per_byte": round(d["Dr"] / N, 4),
            "dw_per_byte": round(d["Dw"] / N, 4),
        }
        print(
            f"{m:26} | Ir/B={d['Ir']/N:6.3f} | Dr/B={d['Dr']/N:5.3f} Dw/B={d['Dw']/N:5.3f} "
            f"| D1mr={d['D1mr']:7d} D1mw={d['D1mw']:7d} | DLmr={d['DLmr']:6d} DLmw={d['DLmw']:6d} | Bcm={d['Bcm']:5d}"
        )

    base_s = cg("noop", 4096)
    event_modes = [
        ("probe_win_fail", 100),
        ("probe_win_hit64", 100),
        ("probe_win_k0", 100),
        ("patch_lit", 1000),
        ("remap_32k_vec", 200),
        ("extract_phi", 100),
    ]
    print("\n=== PER-EVENT NOVEL PRIMITIVES (Ir per single call) ===")
    for m, reps in event_modes:
        r = cg(m, 4096)
        d = {k: max(0, r[k] - base_s[k]) for k in r}
        results["event_kernels"][m] = {
            "reps": reps,
            "per_call": {k: round(d[k] / reps, 2) for k in d},
        }
        print(
            f"{m:18} | Ir/call={d['Ir']/reps:9.1f} | D1mr/call={d['D1mr']/reps:6.1f} "
            f"D1mw/call={d['D1mw']/reps:6.1f} | Bcm/call={d['Bcm']/reps:5.1f}"
        )

    (ROOT / "probe_xlate_cg.json").write_text(json.dumps(results, indent=2) + "\n")
    print(f"\nWrote {ROOT / 'probe_xlate_cg.json'}")


if __name__ == "__main__":
    main()
