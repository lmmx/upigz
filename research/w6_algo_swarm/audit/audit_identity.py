#!/usr/bin/env python3
"""Independent binary identity, source-freeze, unsafe-audit, and worktree check
for frozen W6 dual-IR commit c90c559.
"""
import json
import os
import re
import subprocess
import time

REPO = "/home/antigravity/lmmx/upigz"
HERE = os.path.dirname(os.path.abspath(__file__))
CRATE = f"{REPO}/research/w6_algo_swarm/w6_candidate"
ORIG_BIN = f"{CRATE}/target/release/upigz_w6_candidate"
EXPECTED_ORIG_SHA = "884ce67641d22bcab842c9af681a9364a6ab00319fbd4a393cc526ded365e941"
REBUILD_WT = "/home/antigravity/wt/audit-c90c559"

V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"
ALL_UNSEEN = [
    ("val2-pylib-10",           f"{V2}/val2-pylib-10.tar.gz",           262144),
    ("val2-docs-12",            f"{V2}/val2-docs-12.tar.gz",            262144),
    ("val2-jsonl-16",           f"{V2}/val2-jsonl-16.json.gz",          262144),
    ("val2-fast-l1-10",         f"{V2}/val2-fast-l1-10.tar.gz",         262144),
    ("val2-dense-l9-10",        f"{V2}/val2-dense-l9-10.json.gz",       262144),
    ("val2-stored-6",           f"{V2}/val2-stored-6.gz",               262144),
    ("val2-mixed-stored-dyn-6", f"{V2}/val2-mixed-stored-dyn-6.gz",     262144),
    ("val2-multimember-large",  f"{V2}/val2-multimember-large.gz",      262144),
    ("val2-short-bypass-1500k", f"{V2}/val2-short-bypass-1500k.tar.gz", 262144),
    ("val2-tiny-48k",           f"{V2}/val2-tiny-48k.json.gz",          262144),
    ("val2-sub32k-16k",         f"{V2}/val2-sub32k-16k.json.gz",        262144),
    ("val2-large-48m",          f"{V2}/val2-large-48m.json.gz",         1048576),
    ("val2-bin-elf-10",         f"{V2}/val2-bin-elf-10.tar.gz",         1048576),
    ("heldout-docs",            f"{V1}/heldout-docs.tar.gz",            1048576),
    ("heldout-elf-l9",          f"{V1}/heldout-elf-l9.tar.gz",          1048576),
    ("w3_binary",               f"{V1}/w3_binary.tar.gz",               262144),
    ("w3_source",               f"{V1}/w3_source.tar.gz",               262144),
]

REF_WTS = [
    ("ref-w3",      "/home/antigravity/wt/ref-w3",      "ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d"),
    ("ref-w5-cc8d", "/home/antigravity/wt/ref-w5-cc8d", "cc8d264347bedfdbda8453a08cd823c16d9fecdf"),
    ("ref-payonce", "/home/antigravity/wt/ref-payonce", "3eeefa0"),
    ("ref-w6disc",  "/home/antigravity/wt/ref-w6disc",  "08209bd"),
]


def sh(cmd, cwd=None):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)


def sha256_file(path):
    return sh(["sha256sum", path]).stdout.split()[0]


def nm_syms(bin_path):
    r = sh(["nm", "--size-sort", "--defined-only", "-f", "posix", bin_path])
    syms = {}
    for line in r.stdout.splitlines():
        parts = line.split()
        if len(parts) >= 4 and parts[1] in ("T", "t") and "upigz_w6_candidate" in parts[0]:
            syms[parts[0]] = int(parts[3], 16)
    return syms


def strip_rust_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r"//.*", "", text)
    return text


def main():
    res = {}

    # 1. Diff checks
    d_w6 = sh(["git", "diff", "c90c559", "--", "research/w6_algo_swarm/w6_candidate"], cwd=REPO)
    d_w6_log = sh(["git", "log", "--oneline", "c90c559..HEAD", "--", "research/w6_algo_swarm/w6_candidate"], cwd=REPO)
    d_split = sh(["git", "diff", "6b02c4e", "--", "research/perf_interface/corpus_split_v2.json"], cwd=REPO)
    res["git_diff_w6_candidate_empty"] = (d_w6.stdout.strip() == "" and d_w6_log.stdout.strip() == "")
    res["git_diff_corpus_split_v2_empty"] = (d_split.stdout.strip() == "")

    # 2. In-place cargo build --release (no recompilation expected)
    sha_before = sha256_file(ORIG_BIN)
    r_inc = sh(["cargo", "build", "--release"], cwd=CRATE)
    sha_after = sha256_file(ORIG_BIN)
    recompiled = "Compiling " in r_inc.stderr
    res["orig_bin_sha_before"] = sha_before
    res["orig_bin_sha_after"] = sha_after
    res["orig_bin_matches_expected"] = (sha_before == EXPECTED_ORIG_SHA and sha_after == EXPECTED_ORIG_SHA)
    res["inplace_recompiled"] = recompiled
    res["inplace_build_stderr_tail"] = r_inc.stderr.strip().splitlines()[-5:]

    # 3. Scan source for #![forbid(unsafe_code)] and unsafe keyword
    forbid_files = {}
    unsafe_hits = []
    for root, _, files in os.walk(f"{CRATE}/src"):
        for fn in sorted(files):
            if not fn.endswith(".rs"):
                continue
            fp = os.path.join(root, fn)
            rel = os.path.relpath(fp, CRATE)
            txt = open(fp).read()
            if fn in ("lib.rs", "main.rs"):
                forbid_files[rel] = "#![forbid(unsafe_code)]" in txt
            clean = strip_rust_comments(txt)
            # Remove literal attribute forbid(unsafe_code)
            clean_no_attr = clean.replace("forbid(unsafe_code)", "")
            for m in re.finditer(r"\bunsafe\b", clean_no_attr):
                line_no = clean_no_attr[:m.start()].count("\n") + 1
                unsafe_hits.append(f"{rel}:{line_no}")
    res["forbid_unsafe_code"] = forbid_files
    res["unsafe_keyword_hits"] = unsafe_hits

    # 4. Reference worktrees clean at expected SHAs
    wt_status = {}
    for name, path, exp in REF_WTS:
        head = sh(["git", "-C", path, "rev-parse", "HEAD"]).stdout.strip()
        st = sh(["git", "-C", path, "status", "--short"]).stdout.strip()
        wt_status[name] = {
            "head": head,
            "matches_expected": head.startswith(exp),
            "clean": (st == ""),
            "status_lines": st.splitlines()[:10] if st else [],
        }
    res["ref_worktrees"] = wt_status

    # 5. Fresh rebuild of c90c559 in /home/antigravity/wt/audit-c90c559
    if os.path.exists(REBUILD_WT):
        sh(["git", "worktree", "remove", "--force", REBUILD_WT], cwd=REPO)
    r_add = sh(["git", "worktree", "add", "--detach", REBUILD_WT, "c90c559"], cwd=REPO)
    if r_add.returncode != 0:
        raise RuntimeError(f"worktree add failed: {r_add.stderr}")
    reb_crate = f"{REBUILD_WT}/research/w6_algo_swarm/w6_candidate"
    reb_bin = f"{reb_crate}/target/release/upigz_w6_candidate"
    t0 = time.time()
    r_reb = sh(["cargo", "build", "--release"], cwd=reb_crate)
    reb_sec = round(time.time() - t0, 2)
    if r_reb.returncode != 0:
        raise RuntimeError(f"rebuild failed: {r_reb.stderr[-500:]}")
    reb_sha = sha256_file(reb_bin)

    orig_syms = nm_syms(ORIG_BIN)
    reb_syms = nm_syms(reb_bin)
    sym_keys_equal = (set(orig_syms.keys()) == set(reb_syms.keys()))
    sym_size_diffs = [
        {"sym": k, "orig": orig_syms.get(k), "reb": reb_syms.get(k)}
        for k in sorted(set(orig_syms.keys()) | set(reb_syms.keys()))
        if orig_syms.get(k) != reb_syms.get(k)
    ]

    # Compare verify SHA-256 outputs on all 17 unseen corpora (w6_candidate, t=4)
    parity_diffs = []
    for cname, cpath, cb in ALL_UNSEEN:
        o = sh([ORIG_BIN, "verify", "w6_candidate", cpath, str(cb), "4"])
        n = sh([reb_bin, "verify", "w6_candidate", cpath, str(cb), "4"])
        if o.returncode != 0 or n.returncode != 0:
            parity_diffs.append({"corpus": cname, "orig_rc": o.returncode, "reb_rc": n.returncode})
            continue
        oh = [t for t in o.stdout.split() if t.startswith("sha256=")][0]
        nh = [t for t in n.stdout.split() if t.startswith("sha256=")][0]
        if oh != nh:
            parity_diffs.append({"corpus": cname, "orig": oh, "reb": nh})

    sh(["git", "worktree", "remove", "--force", REBUILD_WT], cwd=REPO)

    res["fresh_rebuild"] = {
        "commit": "c90c559",
        "build_sec": reb_sec,
        "rebuilt_bin_sha256": reb_sha,
        "byte_identical_binary": (reb_sha == sha_before),
        "orig_sym_count": len(orig_syms),
        "rebuilt_sym_count": len(reb_syms),
        "symbol_names_equal": sym_keys_equal,
        "symbol_size_diffs_count": len(sym_size_diffs),
        "symbol_size_diffs_sample": sym_size_diffs[:10],
        "unseen_17_verify_match": (len(parity_diffs) == 0),
        "unseen_17_verify_diffs": parity_diffs,
    }
    res["toolchain"] = {
        "rustc": sh(["rustc", "--version"]).stdout.strip(),
        "cargo": sh(["cargo", "--version"]).stdout.strip(),
        "valgrind": sh(["valgrind", "--version"]).stdout.strip(),
    }

    with open(f"{HERE}/identity.json", "w") as f:
        json.dump(res, f, indent=2)
    print(json.dumps({
        "diff_w6_empty": res["git_diff_w6_candidate_empty"],
        "diff_split_empty": res["git_diff_corpus_split_v2_empty"],
        "orig_matches": res["orig_bin_matches_expected"],
        "inplace_recompiled": res["inplace_recompiled"],
        "forbid_unsafe": res["forbid_unsafe_code"],
        "unsafe_hits": len(res["unsafe_keyword_hits"]),
        "byte_identical_rebuild": res["fresh_rebuild"]["byte_identical_binary"],
        "sym_size_diffs": res["fresh_rebuild"]["symbol_size_diffs_count"],
        "unseen_17_match": res["fresh_rebuild"]["unseen_17_verify_match"],
    }, indent=2))


if __name__ == "__main__":
    main()
