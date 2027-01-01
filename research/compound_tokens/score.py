"""Replay and audit a screen. Each ratio compares simultaneous arms in mirrored rounds."""
import argparse
import gzip
import json
import math
from pathlib import Path
import statistics as st
import subprocess
import sys

from screen import COLS, ROOT, order, need, GRIDS

sys.path.insert(0, str(ROOT / "research/resource_model/scripts"))
from bench_stream import t_crit


def interval(top, bottom):
    """Each independent observation is a shuffle and its reversal."""
    logs = [math.log(x/y) for x,y in zip(top,bottom,strict=True)]
    pairs = [(a+b)/2 for a,b in zip(logs[::2],logs[1::2],strict=True)]
    delta = t_crit(len(pairs)-1) * st.stdev(pairs)/math.sqrt(len(pairs))
    center = st.mean(pairs)
    return [round(math.exp(x),6) for x in (center,center-delta,center+delta)]


def replay(path, ref="base", partial=False, verify=True):
    opener = gzip.open if path.suffix==".gz" else open
    with opener(path,"rt") as f:
        lines = [json.loads(line) for line in f]
    h = lines[0]
    keys = [tuple(k) for k in h["keys"]]
    need(h["cols"]==COLS and h["pairs"]>=2 and ref in h["arms"],"schema")
    need(len(set(keys))==len(keys), "repeated cells")
    names = [a for a in h["arms"] if a!="dup"]
    need(list(h["ids"])==names and h["ids"]["base"][0]=="8e0b991e24758fcd5c908270e6d4a004c84fb09d","identities")
    if verify:
        for rev, tree in h["ids"].values():
            want = subprocess.check_output(["git","rev-parse",rev+":src"],cwd=ROOT,text=True).strip()
            need(tree==want,rev)
    i = 1
    for k in keys:
        for arm in names:
            need(lines[i]==["exact",list(k),arm],"missing exact output check")
            i+=1
    result = []
    for k in keys:
        rows = {a:[] for a in h["arms"]}
        if partial and len(lines) < i + 2*len(rows)*h["pairs"]:
            break
        for r in range(h["pairs"]):
            for n in order(h["seed"],k,h["arms"],r):
                event = lines[i]
                i += 1
                need(event[:4]==["sample",list(k),r,n],"wrong cell, round or order")
                row = event[4]
                need(len(row)==len(COLS) and all(type(x) is int and x>=0 for x in row),"metrics")
                need(0<row[0]<=row[7]<=row[4] and row[1]>0 and row[2]>0,"clocks")
                rows[n].append(row)
        costs = {n:dict(zip(COLS,zip(*v))) for n,v in rows.items()}
        for n in h["arms"]:
            if n==ref:
                continue
            a,b = costs[n],costs[ref]
            result.append(dict(key=k,ref=ref,arm=n,pairs=h["pairs"],
                ms=[round(st.geometric_mean(x["wall_ns"])*1e-6,3) for x in (b,a)],
                cpu_ms=[round(st.geometric_mean(x["cpu_ns"])*1e-6,3) for x in (b,a)],
                rss_mib=[round(st.median(x["rss_kib"])/1024,3) for x in (b,a)],
                ratios={col:interval(a[col],b[col]) for col in COLS if min(*a[col],*b[col])>0}))
    if not partial:
        need(len(lines)==i+1 and lines[i]["end"]>h["start"],"incomplete or extra samples")
    return result


def pretty(v):
    return f"{v[0]:.4f} [{v[1]:.4f}, {v[2]:.4f}]"


def show(results):
    print("| File | Call | T | Layout | Arm / ref | Wall ms (ref → arm) | Wall ratio [95%] | CPU ratio [95%] | Life ratio | Peak MiB | Peak ratio | Faults ratio |")
    print("|---|---|---:|---|---|---:|---|---|---:|---:|---:|---:|")
    for x in results:
        r = x["ratios"]
        print("| "+" | ".join([*map(str,x["key"]),x["arm"]+" / "+x["ref"],
          " → ".join(map(str,x["ms"])),pretty(r["wall_ns"]),pretty(r["cpu_ns"]),
          f'{r["process_ns"][0]:.4f}'," → ".join(map(str,x["rss_mib"])),
          f'{r["rss_kib"][0]:.4f}',f'{r["faults"][0]:.4f}'])+" |")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path",type=Path)
    p.add_argument("--ref",default="base")
    p.add_argument("--partial",action="store_true")
    p.add_argument("--json",action="store_true")
    p.add_argument("--grid",choices=GRIDS)
    a = p.parse_args()
    data = replay(a.path,a.ref,a.partial)
    if a.grid:
        need({x["key"] for x in data}=={(*k,l) for k in GRIDS[a.grid] for l in "dj"},"wrong grid")
    if a.json:
        print(json.dumps(data))
    else:
        show(data)
