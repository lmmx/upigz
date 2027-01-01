"""Measure where a preloaded history could let the existing replay loop serve a worker prefix."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from exposure import change, ROOT
from screen import CORPORA, need, digest

NAMES = """
prefix_cmds prefix_bytes with_history_bytes from_window
full_chunks full_prefix_cmds full_prefix_bytes initial_runs initial_cmds initial_bytes
useful_restarts restart_cmds restart_bytes eligible_direct ordinary_extra early_break end_window
seed_copy_bytes return_copy_bytes single_run_full actual_output_count prefix_only
""".split()

OBSERVE = r"""
    {
        let mut v=[0u64;22];
        let eligible=hist==WINDOW && len>=2*WINDOW+replay::LIN_OUT_MARGIN;
        let mut o=0usize;
        let mut lp=0usize;
        let mut still=true;
        let mut in_run=false;
        let mut seen_command=false;
        v[4]=eligible as u64;
        for &cmd in &tok.cmds {
            if o>=WINDOW{break;}
            let only=cmd>=replay::LIT_ONLY_TAG;
            let n=if only {(cmd&replay::MAX_LIT_ONLY)as usize} else {(cmd>>23) as usize};
            let l=if only {0} else {((cmd>>15)&255)as usize+3};
            let d=((cmd&32767)+1)as usize;
            v[0]+=1;v[21]+=only as u64;
            v[1]+=(n+l)as u64;
            if hist==WINDOW {v[2]+=(n+l)as u64;}
            if !only && d>o+n {v[3]+=1;}
            if eligible{
                v[5]+=1;
                v[6]+=(n+l)as u64;
                let ok=!only && n<=32 && lp+32<=tok.lits.len();
                if !seen_command && ok {v[7]+=1;}
                if ok {
                    if still {v[8]+=1;v[9]+=(n+l)as u64;}
                    if !in_run {v[10]+=1;}
                    v[11]+=1;v[12]+=(n+l)as u64;
                    if d<=o+n{v[13]+=1;}
                }else{
                    still=false;
                    v[14]+=1;
                }
                seen_command=true;
                in_run=ok;
            }
            lp+=n;
            o+=n+l;
        }
        if eligible {
            v[15]=(!still)as u64;
            v[16]=(o>=WINDOW)as u64;
            v[17]=WINDOW as u64;
            v[18]=o as u64;
            v[19]=(still&&o>=WINDOW)as u64;
        }
        v[20]=len as u64;
        eprintln!("initial {v:?}");
    }
"""


def measure(work, arm, root):
    """Collect command counts with the real window and lengths, after verifying every stage."""
    shutil.copytree(work / "artifacts" / arm, root, dirs_exist_ok=True)
    src = root / "src"
    dec = src / "decode"
    stages = dec / "stages.rs"
    shutil.copy(ROOT / "research/decode_budget/stages.rs", stages)
    for path, extra in [
        (src / "lib.rs", "pub use decode::stages::stages;"),
        (dec / "mod.rs", "pub mod stages;"),
    ]:
        with path.open("a") as f:
            print("\n" + extra, file=f)
    (src / "main.rs").write_text("//! Private counts.\nfn main(){upigz::stages()}\n")
    marker = "                for &cmd in &tok.cmds {"
    change(stages, marker, OBSERVE + marker)
    env = {**os.environ, "RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--offline"], cwd=root, env=env, check=True
    )
    result = {"ids": (work / "bin" / (arm + ".id")).read_text().split()}
    for name, spec in CORPORA.items():
        gz = work / "corpus" / (name + ".gz")
        raw = work / "corpus" / (name + ".raw")
        need(digest(gz) == spec["gzip_sha256"] and digest(raw) == spec["decoded_sha256"], name)
        proc = subprocess.run(
            [root / "target/release/upigz", gz, raw, "0"],
            capture_output=True,
            text=True,
            check=True,
        )
        lines = proc.stderr.splitlines()
        rows = [json.loads(s.removeprefix("initial ")) for s in lines[:-1]]
        need(lines[-1].startswith(f"exact {spec['decoded_bytes']} bytes, {len(rows)} chunks"), name)
        r = dict(zip(NAMES, map(sum, zip(*rows, strict=True)), strict=True))
        need(r["actual_output_count"] == spec["decoded_bytes"], name)
        need(
            r["initial_cmds"] <= r["restart_cmds"] <= r["full_prefix_cmds"] <= r["prefix_cmds"],
            name,
        )
        need(r["full_chunks"] == r["end_window"] == r["single_run_full"] + r["early_break"], name)
        result[name] = r
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm")
    args = p.parse_args()
    with tempfile.TemporaryDirectory(dir=args.work) as tmp:
        measure(args.work.resolve(), args.arm, Path(tmp))
