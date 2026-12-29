#!/usr/bin/env python3
"""Offline audit of local fresh-output evidence. No imports from the experiment.

python3 -I post_audit.py CONFIG.json > report.json
Pass --self-test to exercise only synthetic calculations. See AUDIT.md for schema.
"""
import ast
import csv
import hashlib
import io
import json
import math
import os
import random
import re
import statistics as stat
import subprocess
import sys
from collections import Counter, defaultdict
from functools import lru_cache
from pathlib import Path

REG = "d669270d4873a3ba7db249c6c55794c9358200c3"
BASE = "fb898e19659262cd5211a8b9c82a7a3371572540"
R1 = "b0d56bc9701ba4ae1527586b299419a5b52c37e6"
R3 = "9512db03fc2601b0cb02e5a8f816dfc0c5684592"
R6 = "d4c07dd01bb30a519fc29a7335cef94a02cb9931"
R7 = "9a104a61a77763d6d7cae96f609b344c7ec7bed0"
CTRL = "research/integration_candidate"
REPAIR = "research/m3a_repaired"
CHILD = "bench/physical_m3a/child"
PLAN = "bench/physical_m3a/plan.json"
D = "-C target-cpu=x86-64-v3"
FLAGS = {"D": D, "J": D + " -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"}
TARGET = [("heldout-docs", 10), ("heldout-docs", 20), ("binary", 20)]
GEOM = {"wd-256":1024, "wd-64":1024, "binary":256, "heldout-docs":1024, "source":64}
GUARD = [(f, t) for f in GEOM for t in ((4, 10, 20) if f.startswith("wd-") else (10, 20))]
CELLS = {"r7":TARGET + [("wd-64",20), ("source",20)],
         "r9":TARGET + [("heldout-docs",4), ("binary",4)],
         "r9b":[("binary",4), ("binary",10), ("binary",20)],
         "validate":GUARD, "extra":[("heldout-elf-l9",20), ("heldout-logs-l1",10),
                                    ("heldout-logs-l1",20), ("heldout-stored",20)],
         "small":[("small",4), ("small",20)]}
# The three short output fingerprints and the generated gzip digest below come from
# the reserved extra.json before selection. W5 owns the independent SHA-256 pins.
EXTRA_HASH = {"heldout-elf-l9":"5453330686076259", "heldout-logs-l1":"7bf8572b99120434",
              "heldout-stored":"69b42c779236495c"}
R7_PAIRS = {"overlap_standard":("join","step"), "overlap_screen":("prev","cand"),
            "screen_after_search":("cand","step"), "screen_overlap":("prev","join"),
            "R3_to_qualified":("join","ctrl"), "R6_to_qualified":("prev","ctrl"),
            "R7_to_qualified":("cand","ctrl"), "R6_to_base":("prev","base"),
            "R7_to_base":("cand","base"), "copy":("cand","same")}
HEADER = "file threads layout pair reverse position arm api_ms drop_ms cpu_ms faults rss_kib nivcsw hash bytes".split()


def check(test, reason):
    if not test:
        raise ValueError(str(reason))


def unique(entries):
    out = {}
    for key, val in entries:
        check(key not in out, ("duplicate JSON field", key))
        out[key] = val
    return out


def readjson(blob):
    return json.loads(blob, object_pairs_hook=unique)


def git(*args):
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0")
    return subprocess.check_output(["git", "-C", ROOT, *args], env=env)


@lru_cache(None)
def rev(ref):
    check(re.fullmatch("[0-9a-f]{7,40}", ref), ("use pinned local commits", ref))
    return git("rev-parse", "--verify", ref+"^{commit}").decode().strip()


@lru_cache(None)
def oid(ref, name):
    return git("rev-parse", "--verify", rev(ref)+":"+name).decode().strip()


def blob(ref, name):
    return git("cat-file", "blob", rev(ref)+":"+name)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def manifest(ev, directory):
    check(re.fullmatch("[A-Za-z0-9_.-]+", directory) and directory not in (".",".."), directory)
    manifest = blob(ev, directory+".sha256")
    files = {}
    for line in manifest.decode().splitlines():
        sha, name = line.split("  ./", 1)
        check(name not in files and ".." not in name.split("/"), name)
        data = blob(ev, directory+"/"+name)
        check(digest(data) == sha, ("digest mismatch", directory, name))
        files[name] = data
    listed = git("ls-tree","-r","--name-only",rev(ev)+":"+directory).decode().splitlines()
    check(set(listed) == set(files), ("unexpected manifest contents", directory))
    return files, digest(manifest)


def pins():
    plan = readjson(blob(REG, PLAN))
    guard = [p for p in plan["panels"] if p["mode"] == "oneshot"]
    check([(p["corpus"],p["threads"]) for p in guard] == GUARD, "fresh guard order")
    for p in guard:
        tail = f':{p["threads"]}:{GEOM[p["corpus"]]}'
        check((p["route"],p["how"],p["cand"],p["ctrl"]) == (
            "guard","calloc_4k","m3a_repaired"+tail,"w3_m3a_lin_composed"+tail), p)
    mod = ast.parse(blob(BASE, "research/w5_candidate/scripts/w5_corpus.py"))
    corpus, = [ast.literal_eval(n.value) for n in mod.body if isinstance(n,ast.Assign)
               and getattr(n.targets[0],"id",None) == "CORPORA"]
    reserved = {}
    for key, fp in EXTRA_HASH.items():
        name, _, _, clen, compressed, size, decoded, _ = corpus[key]
        reserved[key] = dict(file=name, gz_bytes=clen, gz_sha256=compressed,
                             raw_bytes=size, raw_sha256=decoded, hash=fp)
    reserved["small"] = dict(plan["corpora"]["wd-64"], file="small.gz", gz_bytes=10780945,
        gz_sha256="381d3b913ad3a23c2662a2dbfcaab60521497d5bb600379bc6b6860509f50c0e")
    return plan["corpora"], reserved


def verify_local_data(cfg, regular, reserved):
    checked = {}
    for option, items in [("corpus", {k:regular[k] for k in GEOM}), ("extra_inputs", reserved)]:
        if not cfg.get(option):
            continue
        folder = Path(cfg[option])
        if option == "extra_inputs":
            check(readjson((folder/"extra.json").read_bytes()) == reserved, "changed reserved metadata")
        for key, pin in items.items():
            with (folder/pin["file"]).open("rb") as f:
                h = hashlib.file_digest(f, "sha256").hexdigest()
            check(h == pin["gz_sha256"], ("compressed input", key))
            checked[key] = h
    return checked


def schedule(cells, arms, n, seed):
    """Reconstruct the entire shuffled block order by offsets within full cycles."""
    rng = random.Random(seed)
    blocks = []
    width = len(arms)
    check(n >= 6 and n % width == 0, "unbalanced design")
    for cell in cells:
        for begin in range(0,n,width):
            perm = rng.sample(arms, width)
            for offset in range(width):
                seq = tuple(perm[(offset+pos+1) % width] for pos in range(width))
                blocks.extend((cell,layout,begin+offset,seq) for layout in ("D","J"))
    rng.shuffle(blocks)
    for cell,layout,pair,seq in blocks:
        for direction in (0,1):
            for pos,arm in enumerate(reversed(seq) if direction else seq):
                yield (*cell,layout,pair,direction,pos,arm)


@lru_cache(None)
def critical(df):
    """Invert the central Student probability via the analytic cosine integral recurrence."""
    check(df > 0, "empty t distribution")
    def area(angle):
        s, c = math.sin(angle), math.cos(angle)
        even, odd = angle, s
        for k in range(2, df):
            even, odd = odd, ((k-1)*even+s*c**(k-1))/k
        return even if df == 1 else odd
    lo, hi = 0., math.pi/2
    target = 0.95 * area(hi)
    for _ in range(58):
        mid = (lo+hi)/2
        if area(mid) < target:
            lo = mid
        else:
            hi = mid
    return math.sqrt(df)*math.tan((hi+lo)/2)


def ci(logs):
    n = len(logs)
    mean = math.fsum(logs)/n
    se = math.sqrt(math.fsum((x-mean)**2 for x in logs)/(n*(n-1)))
    delta = critical(n-1)*se
    return [math.exp(x) for x in (mean, mean-delta, mean+delta)]


def contrast(data, x, y, pairs, metric):
    # Pair before averaging over layouts. No independent-row confidence intervals.
    by_layout = {}
    for layout in "DJ":
        by_layout[layout] = [math.fsum(
            math.log(data[layout,p,r,x][metric])-math.log(data[layout,p,r,y][metric])
            for r in (0,1))/2 for p in range(pairs)]
    by_layout["DJ"] = [(a+b)/2 for a,b in zip(by_layout["D"],by_layout["J"],strict=True)]
    return {name:ci(logs) for name,logs in by_layout.items()}


def compare(obj, archived, key, tol=0.00000501):
    if isinstance(obj, dict):
        check(isinstance(archived,dict) and obj.keys() == archived.keys(), ("keys",key))
        for label in obj:
            compare(obj[label], archived[label], key+"/"+label, tol)
    elif isinstance(obj, list):
        for i,(new,old) in enumerate(zip(obj, archived, strict=True)):
            compare(new, old, key+"/"+str(i), tol)
    else:
        check(isinstance(archived,(float,int)) and abs(obj-archived) <= tol,
              ("summary disagreement", key, obj, archived))


def stats(data, arms):
    report = {}
    for arm in arms:
        vals = [v for (_,_,_,a),v in data.items() if a == arm]
        report[arm] = {}
        for name in ("api_ms","incl","drop_ms","rss_kib","faults"):
            series = [v[name] for v in vals]
            report[arm][name] = [stat.median(series),stat.quantiles(series,n=20,method="inclusive")[-1],max(series)]
    return report


R9 = "9c6d4ec3d649fdc18e0a014a4c3a8142f31b526f"
INCUMBENT = "b6ef9ff42fe2456abc32b31414916062788bc654"
R9B_HARNESS = "d277db2c7375d906f9273562f7aff97ff02da50c"
FIXED = {"r7":(2907,35), "r9":(2909,40), "r9b":(2912,60),
         "validate":(2991,60), "extra":(2992,24), "small":(2993,12), "guard":(2994,80)}
EARLY = {"r7":R7,"r9":R9,"r9b":INCUMBENT}


def check_sources(path, required, aliases):
    # Check the original exported source snapshots against Git object IDs. Cargo
    # manifests of old arms are intentionally renamed, but decoder source is not.
    crates = [(REG,CTRL,path/CTRL),(required["cand"],REPAIR,path/REPAIR)]
    crates += [(required[key],REPAIR,path/"research"/key/REPAIR) for key in aliases]
    for commit,name,folder in crates:
        src = folder/"src"
        blobs = git("ls-tree","-r",rev(commit)+":"+name+"/src").decode().splitlines()
        tracked = {line.split("\t",1)[1]:line.split()[2] for line in blobs}
        check(set(tracked) == {str(f.relative_to(src)) for f in src.rglob("*") if f.is_file()}, ("source paths",src))
        for f,expected in tracked.items():
            b = (src/f).read_bytes()
            header = b"blob "+str(len(b)).encode()+b"\0"
            check(hashlib.sha1(header+b).hexdigest()==expected, ("changed source",src,f))
    child = (path/CHILD/"src/main.rs").read_text()
    if aliases:
        insert = re.search(r'let \(out, st\) = match arm.as_str\(\) \{.*?_ => d.fresh\(&padded, len\).unwrap\(\), \};', child, re.S)
        check(insert and set(re.findall(r'"([a-z]+)" => \{',insert[0])) == aliases, "wrong child routing")
        for key in aliases:
            call = f'"{key}" => {{ let (out, s) = local_{key}::decode_fresh(&padded, len, d.threads, d.chunk, local_{key}::Repairs::default()).unwrap();'
            check(call in insert[0], ("wrong alternative call",key))
        child = child.replace(insert[0],'let (out, st) = d.fresh(&padded, len).expect("decode, one shot");')
        child = re.sub(r'"cand" \| "same"(?: \| "[a-z]+")+ => cand,', '"cand" | "same" => cand,', child)
    check(child.encode()==blob(REG,CHILD+"/src/main.rs"),"unexpected changes to child timing or controls")


def verify_r7_prose(report):
    # Reconcile the three-decimal narrative as well as the stored JSON summaries.
    note = blob("863f2ee","bench/fresh_climb/LOG.md").decode().split("## R7.")[1].split("## R8.")[0]
    rows = [line for line in note.splitlines() if re.match(r"^\| (docs|binary|source|wd-64) ",line)]
    for (name,t),line in zip(CELLS["r7"],rows,strict=True):
        label = f"{name}/{t}"
        check(line.startswith("| "+name.removeprefix("heldout-")+f" {t}T |"),"R7 cell label")
        obs = report["cells"][label]["api_ms"]
        want = [obs["overlap_standard"]["DJ"][0],*obs["overlap_screen"]["DJ"],
                obs["overlap_screen"]["D"][0],obs["overlap_screen"]["J"][0],
                *(obs[x]["DJ"][0] for x in ("screen_after_search","screen_overlap","R6_to_qualified","copy"))]
        compare(want,[float(x) for x in re.findall(r"\d+\.\d+",line)],label+"/prose",0.000506)
    release = [report["cells"][f"{name}/{t}"]["incl"]["overlap_screen"]["DJ"][0] for name,t in TARGET]
    compare(release,[0.945,0.954,0.948],"R7 release prose",0.000506)
    check((report["timed"],report["preflight"]) == (4900,70),"R7 process counts")


def verify_metadata(cfg, kind, spec, m, files, reserved, cells, prior):
    seed,count = FIXED[kind]
    check((spec.get("seed",seed),spec.get("pairs",count))==(seed,count),("fixed design",kind))
    cand = EARLY[kind] if kind in EARLY else rev(cfg["selected"])
    default_harness = R9B_HARNESS if kind=="r9b" else cand
    harness = rev(spec.get("harness",default_harness))
    if kind=="guard":
        check(prior and prior["summary_sha256"] == m["validation_sha256"],"unbound diagnostic")
        check(m["cand"]==prior["source"] and all(m["builds"][l]!=prior["builds"][l] for l in "DJ"),
              "guard source or binary identity")
    else:
        check("validation_sha256" not in m,"unexpected guard metadata")
    if kind not in EARLY:
        for item in ("src","Cargo.toml"):
            name = REPAIR+"/"+item
            check(oid(cand,name)==oid(cfg["decoder"],name), ("selected decoder drift",name))
    control = oid(REG,CTRL)
    required = dict(cand=cand,same=cand,ctrl=control)
    if kind != "validate":
        required["base"] = BASE
    if kind == "small":
        del required["ctrl"]
    if kind == "r7":
        required.update(prev=R6, step=R1, join=R3)
    if kind == "r9":
        required["prev"] = INCUMBENT
    if kind == "r9b":
        required["prev"] = R9
    check(m["harness"] == harness and (m["pairs"],m["seed"]) == (count,seed), ("provenance",kind))
    check(m["arms"] == list(required) and all(m[k] == v for k,v in required.items()), ("arms",kind))
    check(m["cells"] == list(map(list,cells)), ("cells",kind))
    check(m.get("extra_inputs") == (reserved if kind in ("small","extra") else None), "input pins")
    check(m["flags"] == FLAGS and m["quota"] == "400000 100000" and m["affinity"] == list(range(4)), "execution environment")
    check(m["rustc"].startswith("rustc 1.99.1 (58cf8f9c3 ") and "8573C" in m["machine"], "compiler or machine")
    check(sorted(m["builds"]) == ["D","J"] and len(set(m["builds"].values())) == 2, "layout hashes")
    for ref in (cand, harness):
        for path in (CTRL, CHILD, PLAN, ".cargo", "rust-toolchain.toml"):
            check(oid(ref,path) == oid(REG,path), ("source drift",ref,path))
    # These are the audited pre- and post-4T measurement routines.
    for script in ("lab.py","measure.py","extra.py"):
        name = "bench/fresh_climb/"+script
        check(oid(harness,name)==oid({"r7":R7,"r9":R9}.get(kind,R9B_HARNESS),name), ("changed harness, review",name))
    aliases = set(required)-{"cand","same","ctrl"}
    for layout, expected in FLAGS.items():
        build = files[layout+".build"].decode()
        command, = [line for line in build.splitlines() if "--crate-name child " in line]
        check(set(re.findall(r"--extern local_([a-z]+)=",command)) == aliases, "linked alternatives")
        check("Finished `release`" in build and "--extern upigz_integration_candidate=" in command
              and "--extern upigz_m3a_repaired=" in command and "-C lto=fat" in command
              and command.rstrip("`").endswith(expected), ("build command",layout))
        check(re.fullmatch("[a-f0-9]{64}", m["builds"][layout]), "bad executable hash")
        if cfg.get("buildroot"):
            path = Path(cfg["buildroot"])/spec.get("builddir",spec.get("dir",kind))
            check(digest((path/layout).read_bytes()) == m["builds"][layout], ("changed executable",kind,layout))
            if layout == "D":
                check_sources(path,required,aliases)
            if kind == "validate":
                for f in ("Cargo.toml","Cargo.lock","src/main.rs"):
                    check((path/CHILD/f).read_bytes()==blob(REG,CHILD+"/"+f), ("modified guard child",f))
    return list(required), seed, count


def preflights(data, cells, arms, pin):
    expected = [(c,l,a) for c in cells for l in "DJ" for a in arms]
    routes = {}
    for (cell,layout,arm), line in zip(expected,data.splitlines(),strict=True):
        r = readjson(line)
        key = cell[0]
        ref = pin[key]
        check((tuple(r["cell"]),r["layout"],r["arm"]) == (cell,layout,arm), "preflight order")
        check((r["sha256"],r["out_bytes"],r["hash"]) == (ref["raw_sha256"],ref["raw_bytes"],ref["hash"]), "preflight output")
        check(r["warm_ms"] == [] and len(r["api_ms"]) == 1 and r["api_ms"][0]>0, "not a fresh call")
        check(r["path"] == ("w3_m3a_lin_composed" if arm=="ctrl" else "m3a_repaired"), "unexpected decoder")
        if arm != "ctrl":
            route = [r["chunks_kept"],r["stretches"],r["fp_recoveries"]]
            check(all(type(x) is int and x>=0 for x in route), "bad census")
            check(route == ([1027,1027,0] if key=="small" else routes.setdefault(key,route)), ("route drift",key,route))
            check(key=="small" or (route[0]>=2 and route[1]==1), ("guard route",key,route))
            routes[key] = route
    return routes


def prices(data, cells, arms, seed, pairs, pin):
    records = defaultdict(dict)
    positions = Counter()
    reader = csv.reader(io.StringIO(data.decode()),strict=True)
    check(next(reader) == HEADER, "price schema")
    for row, job in zip(reader,schedule(cells,arms,pairs,seed),strict=True):
        key,t,layout,pair,direction,pos,arm = job
        check(len(row) == len(HEADER) and row[:7] == list(map(str,job)), ("schedule",reader.line_num,job))
        check(row[-2:] == [pin[key]["hash"],str(pin[key]["raw_bytes"])], ("price output",reader.line_num))
        times = dict(zip(HEADER[7:-2],map(float,row[7:-2]),strict=True))
        check(all(math.isfinite(x) for x in times.values()), "invalid reading")
        check(all(times[k]>0 for k in ("api_ms","drop_ms","rss_kib","faults")), "nonpositive reading")
        times["incl"] = times["api_ms"] + times["drop_ms"]
        idx = (layout,pair,direction,arm)
        block = records[key,t]
        check(idx not in block, "duplicate measurement")
        block[idx] = times
        positions[key,t,layout,direction,pos,arm] += 1
    check(len(positions) == len(cells)*4*len(arms)**2 and set(positions.values()) == {pairs//len(arms)}, "unbalanced positions")
    return records


def audit(cfg, kind, spec, regular, reserved, prior=None):
    if kind=="guard":
        check(prior and prior["diagnostic_cells"], "diagnostic requested without flagged confirmation")
        cells = prior["diagnostic_cells"]
    else:
        cells = CELLS[kind]
    files, manifest_sha = manifest(cfg["evidence"],spec.get("dir",kind))
    m = readjson(files["inputs.json"])
    arms, seed, pairs = verify_metadata(cfg,kind,spec,m,files,reserved,cells,prior)
    pin = dict(regular,**reserved)
    routes = preflights(files["preflight.jsonl"],cells,arms,pin)
    if kind == "r9":
        check(routes == {"heldout-docs":[14,1,3],"binary":[19,1,0]},"R9 routes")
    if kind == "r9b":
        check(routes == {"binary":[19,1,0]}, "binary geometry changed")
    records = prices(files["samples.csv"],cells,arms,seed,pairs,pin)
    summary = readjson(files["summary.json"])
    inter = readjson(files["interaction.json"]) if kind == "r7" else {}
    required = {f"{key}/{t}" for key,t in cells}
    check(summary.keys() == required and (not inter or inter.keys() == required), "summary cells")
    report = {"summary_sha256":digest(files["summary.json"]), "manifest_sha256":manifest_sha, "source":m["cand"],"harness":m["harness"],
              "builds":m["builds"], "seed":seed, "pairs":pairs, "arms":arms,
              "timed":sum(map(len,records.values())), "preflight":len(cells)*2*len(arms),
              "kept_stretches_recoveries":routes, "cells":{}, "copy_outside":{}}
    check(report["timed"] == 4*pairs*len(cells)*len(arms), "process count")
    # Signed getrusage differences are diagnostic only and never censor wall measurements.
    report["negative_diagnostics"] = {name:sum(row[name]<0 for block in records.values() for row in block.values())
                                      for name in ("cpu_ms","nivcsw")}
    comp = {"cand/"+arm:("cand",arm) for arm in arms[1:]}
    comp.update({"same/"+arm:("same",arm) for arm in arms[2:]})
    if kind == "r7":
        comp.update(R7_PAIRS)
    elif kind == "r9":
        comp.update(continuation=("prev","cand"),continuation_twin=("prev","same"),
                    continuation_qualified=("prev","ctrl"),continuation_base=("prev","base"))
    elif kind == "r9b":
        comp.update(continuation=("cand","prev"),continuation_twin=("same","prev"),
                    continuation_qualified=("cand","ctrl"),continuation_base=("cand","base"),
                    ablated_qualified=("prev","ctrl"))
    for (key,t),data in records.items():
        label = f"{key}/{t}"
        numbers = stats(data,arms)
        ref = summary[label]
        check(set(ref["ratios"]) == set(arms[1:]), "summary arms")
        compare(numbers,ref["stats"],label+"/tails",0.0000501)
        tab = report["cells"][label] = {"stats":numbers}
        for arm in arms[1:]:
            compare(numbers["cand"]["rss_kib"][0]/numbers[arm]["rss_kib"][0],
                    ref["ratios"][arm]["rss"],label+"/rss",1e-10)
        for metric in ("api_ms","incl"):
            vals = tab[metric] = {name:contrast(data,*xy,pairs,metric) for name,xy in comp.items()}
            for arm in arms[1:]:
                compare(vals["cand/"+arm],ref["ratios"][arm][metric],label+"/"+metric+"/"+arm)
            if kind == "r7":
                compare({k:vals[k] for k in R7_PAIRS},inter[label][metric],label+"/"+metric)
            for group,(center,lo,hi) in vals["cand/same"].items():
                key2 = metric+"/"+group
                misses = report["copy_outside"].setdefault(key2,[])
                if lo<0.95 or hi>1.05:
                    misses.append(label)
    if kind == "r7":
        verify_r7_prose(report)
    if kind in ("r9","r9b"):
        report["continuation_adverse"] = []
        for label,cell in report["cells"].items():
            for metric in ("api_ms","incl"):
                group = cell[metric]["continuation"]
                if min(group["D"][0],group["J"][0],group["DJ"][1])>1:
                    report["continuation_adverse"].append(label+"/"+metric)
    if kind=="validate":
        triggers(report,summary,regular)
    if kind=="guard":
        report["validation_sha256"] = m["validation_sha256"]
        report["repeated_points"] = repeats(prior,report,regular)
    return report


def risk_reasons(primary, ratio):
    """Apply the fixed local follow-up predicates, with strict comparisons."""
    limit = 1.03 if primary else 1.05
    why = {}
    if ratio["rss"] > 1.10:
        why["median_RSS"] = ratio["rss"]
    for metric in ("api_ms","incl"):
        for group,index in (("D",0 if primary else 2),("J",0),("DJ",2)):
            v = ratio[metric][group][index]
            if v > limit:
                why["/".join((metric,group,"upper" if index else "point"))] = v
    return why


def guard_ratio(cell, rounded):
    # RSS is a ratio of the median peaks across the two layouts, not a paired CI.
    rss = cell["stats"]
    out = {"rss":rss["cand"]["rss_kib"][0] / rss["ctrl"]["rss_kib"][0]}
    for metric in ("api_ms","incl"):
        series = cell[metric]["cand/ctrl"]
        out[metric] = ({g:[round(v,5) for v in seq] for g,seq in series.items()}
                       if rounded else series)
    return out


def triggers(report,summary,regular):
    # The runner uses summary.json. Preserve that exact rule while independently
    # comparing raw recomputations and reporting sensitivity to display precision.
    reasons = {}
    cells = []
    precision = {}
    for key,t in GUARD:
        label = f"{key}/{t}"
        primary = regular[key]["primary"]
        check(primary == key.startswith("wd-"),("class drift",key))
        why = risk_reasons(primary,summary[label]["ratios"]["ctrl"])
        rounded = risk_reasons(primary,guard_ratio(report["cells"][label],True))
        check(why.keys()==rounded.keys(),("cannot replicate guard trigger",label))
        exact = risk_reasons(primary,guard_ratio(report["cells"][label],False))
        if why.keys()!=exact.keys():
            precision[label]={"archived":why, "full_precision":exact}
        if why:
            reasons[label] = why
            cells.append((key,t))
    report.update(diagnostic_cells=cells,diagnostic_reasons=reasons,precision_sensitive=precision)


def repeats(validation,diagnostic,regular):
    # Keep both sets of estimates. Report any adverse points, including layout
    # changes, and identify same-metric, same-layout recurrences separately.
    result = {}
    for key,t in validation["diagnostic_cells"]:
        label = f"{key}/{t}"
        limit = 1.03 if regular[key]["primary"] else 1.05
        checks = []
        for experiment in (validation,diagnostic):
            ratios = guard_ratio(experiment["cells"][label],False)
            bad = {m+"/"+g:ratios[m][g][0] for m in ("api_ms","incl") for g in ("D","J","DJ")
                   if ratios[m][g][0]>limit}
            if ratios["rss"]>1.10:
                bad["median_RSS"] = ratios["rss"]
            checks.append(bad)
        a,b = checks
        result[label] = {"validation":a,"guard":b,"same_readout":sorted(a.keys()&b.keys()),
                         "any_time_point_both":all(bool(x.keys()-{"median_RSS"}) for x in checks)}
    return result


def selftest():
    for df, ref in ((1,12.706204736),(2,4.30265273),(34,2.032244509),(39,2.022690912)):
        check(abs(critical(df)-ref) < 1e-7,"critical value")
    # Deterministic synthetic ratio. The API and inclusive metrics must diverge.
    data = {(l,p,r,a):{"api_ms":x,"incl":x+2} for l in "DJ" for p in range(6)
            for r in (0,1) for a,x in (("c",1),("d",2))}
    for metric, expected in (("api_ms",0.5),("incl",0.75)):
        compare(contrast(data,"c","d",6,metric),{g:[expected]*3 for g in ("D","J","DJ")},"synthetic",1e-12)
    cells,arms = [("test",4)],["cand","same","ctrl"]
    csvfile = io.StringIO()
    w = csv.writer(csvfile)
    w.writerow(HEADER)
    for job in schedule(cells,arms,6,17):
        w.writerow([*job,1,2,3,4,5,6,"1234",2048])
    raw = csvfile.getvalue().encode()
    def parse(body):
        return prices(body,cells,arms,17,6,{"test":{"hash":"1234","raw_bytes":2048}})
    check(len(parse(raw)[cells[0]]) == 72, "synthetic schedule count")
    for corrupt in (raw[:-15],raw.replace(b"1234",b"9999",1),raw.replace(b"cand,",b"same,",1)):
        try:
            parse(corrupt)
        except ValueError:
            continue
        raise ValueError("damaged schedule accepted")
    # Local risk thresholds are asymmetric in D/J and do not trigger on equality.
    ratio = {"rss":1.10, **{m:{g:[1.03,.9,1.03] for g in ("D","J","DJ")} for m in ("api_ms","incl")}}
    check(not risk_reasons(True,ratio),"strict threshold")
    ratio["incl"]["J"][2] = 1.12
    ratio["api_ms"]["D"][2] = 1.05001
    check(not risk_reasons(True,ratio) and list(risk_reasons(False,ratio))==["api_ms/D/upper"],"layout selection")
    ratio["api_ms"]["D"][2] = 1.05
    ratio["incl"]["J"][0] = 1.05
    check(not risk_reasons(False,ratio) and list(risk_reasons(True,ratio))==["incl/J/point"],"class or metric drift")
    ratio["rss"] = 1.1001
    ratio["api_ms"]["DJ"][2] = 1.05001
    check(list(risk_reasons(False,ratio))==["median_RSS","api_ms/DJ/upper"],"RSS or pooled")
    synthetic = {"cells":{}}
    regular = {k:{"primary":k.startswith("wd-")} for k in GEOM}
    for k,t in reversed(GUARD):
        table = {m:{"cand/ctrl":{g:[1,.97,1.01] for g in ("D","J","DJ")}} for m in ("api_ms","incl")}
        table["stats"] = {a:{"rss_kib":[100]} for a in ("cand","ctrl")}
        synthetic["cells"][f"{k}/{t}"] = table
    synthetic["cells"]["wd-256/20"]["incl"]["cand/ctrl"]["DJ"][2] = 1.030001
    synthetic["cells"]["wd-64/10"]["api_ms"]["cand/ctrl"]["D"] = [1.04,1,1.08]
    synthetic["cells"]["binary/20"]["stats"]["cand"]["rss_kib"] = [111]
    synthetic["cells"]["source/20"]["incl"]["cand/ctrl"]["D"][2] = 1.06
    fixture = {k:{"ratios":{"ctrl":guard_ratio(tab,True)}} for k,tab in synthetic["cells"].items()}
    triggers(synthetic,fixture,regular)
    check(synthetic["diagnostic_cells"]==[("wd-64",10),("binary",20),("source",20)],"grid order")
    check(list(synthetic["precision_sensitive"])==["wd-256/20"],"trigger rounding")
    repeated = repeats(synthetic,synthetic,regular)
    check(repeated["wd-64/10"]["same_readout"]==["api_ms/D"] and not repeated["binary/20"]["any_time_point_both"]
          and not repeated["source/20"]["same_readout"], "recurrence handling")
    print("Synthetic t, metric, order, corruption, trigger, rounding and recurrence checks passed.")


def main(cfg):
    global ROOT
    ROOT = cfg.get("repo","/workspace/upigz")
    regular,reserved = pins()
    ans = {"registration":REG, "evidence":rev(cfg["evidence"]),
           "compressed_checked":verify_local_data(cfg,regular,reserved),
           "executables_checked":bool(cfg.get("buildroot")), "rounds":{}}
    seen = {}
    seeds = set()
    specs = cfg["rounds"]
    check(specs.keys()<=FIXED.keys(),"unexpected round")
    if not cfg.get("partial",False):
        check((FIXED.keys()-{"guard"})<=specs.keys(),"incomplete frozen confirmation audit")
    for kind in FIXED:
        if kind not in specs:
            continue
        result = audit(cfg,kind,specs[kind],regular,reserved,ans["rounds"].get("validate"))
        check(result["seed"] not in seeds, "repeated seed")
        seeds.add(result["seed"])
        for key,route in result["kept_stretches_recoveries"].items():
            check(seen.setdefault(key,route) == route, ("cross-round route",key))
        ans["rounds"][kind] = result
    check(bool(seeds),"empty audit")
    if "validate" in ans["rounds"]:
        check(bool(ans["rounds"]["validate"]["diagnostic_cells"]) == ("guard" in specs),
              "missing required or present untriggered guard")
        ans["selected"] = rev(cfg["selected"])
        ans["decoder"] = rev(cfg["decoder"])
    ans["timed"] = sum(r["timed"] for r in ans["rounds"].values())
    ans["preflight"] = sum(r["preflight"] for r in ans["rounds"].values())
    ans["partial"] = bool(cfg.get("partial",False))
    print(json.dumps(ans, sort_keys=True, indent=1, allow_nan=False))


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        selftest()
    else:
        main(readjson(Path(sys.argv[1]).read_bytes()))
