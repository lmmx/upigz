"""Build pinned trees in target/owned, with identical drivers in each layout."""
import hashlib
from pathlib import Path
import subprocess as sp
import os
import sys

here = Path(__file__).resolve().parent
out = Path("target/owned").resolve()
base = "82faf6d60cc887c1d3dec695ffca30dd523f5ca1"
driver = Path("bench/qual_0_1_4_v2")


def replace(src, key, replacement):
    assert src.count(key) == 1, key
    return src.replace(key, replacement)


def diagnostic(src):
    # Only for cost attribution. The caller supplies ground truth in oracle mode.
    src += """
thread_local! {
    pub(crate) static READY: std::cell::Cell<Option<Vec<u8>>> = const {std::cell::Cell::new(None)};
}
"""
    src = replace(src, "match try_alloc_zeroed(hint) {", """let t = std::time::Instant::now();
                    let supplied = READY.with(|v| v.take());
                    let buf = supplied.or_else(|| try_alloc_zeroed(hint));
                    eprintln!("alloc {} {} {}", t.elapsed().as_nanos(), hint, buf.as_ref().map_or(0, Vec::len));
                    match buf {""")
    src = replace(src, "if out.try_reserve(spill_total).is_err()", """let cap0 = out.capacity();
        let ptr = out.as_ptr();
        let t = std::time::Instant::now();
        if out.try_reserve(spill_total).is_err()""")
    src = replace(src, "for buf in spills.into_values() {", """let grow = t.elapsed().as_nanos();
        let mut copy = 0;
        let mut free = 0;
        let count = spills.len();
        for buf in spills.into_values() {
            let t = std::time::Instant::now();""")
    src = replace(src, "*o += buf.len();\n        }", """*o += buf.len();
            copy += t.elapsed().as_nanos();
            let t = std::time::Instant::now();
            drop(buf);
            free += t.elapsed().as_nanos();
        }
        eprintln!("stitch {count} {spill_total} {cap0} {} {} {grow} {copy} {free}",
            out.capacity(), (out.as_ptr() != ptr) as u8);""")
    return src


def build(tag, layout):
    tree = out / tag
    tree.mkdir(parents=True, exist_ok=True)
    files = sp.check_output(["git", "archive", base, "src", "Cargo.toml", "Cargo.lock"])
    sp.run(["tar", "xf", "-", "-C", tree], input=files, check=True)
    src = tree / "src/decode/fresh.rs"
    lib = tree / "src/lib.rs"
    main = (driver / "driver.rs").read_text()
    if tag in ("overlap", "toggle"):
        sp.run(["patch", "-s", "-p1", "-i", here / "overlap.patch"], cwd=tree, check=True)
        assert sp.check_output(["git", "hash-object", src], text=True).strip() == "36b62df3bc72b00300f8f3668c8762c061fddf5e"
        if tag == "toggle":
            src.write_text(replace(src.read_text(), "self.assembly = Some(a);",
                'if std::env::var_os("OVERLAP").is_some() { self.assembly = Some(a); }'))
    if tag in ("diag", "account"):
        src.write_text(diagnostic(src.read_text()))
        mod = tree / "src/decode/mod.rs"
        mod.write_text(replace(mod.read_text(), "mod fresh;", "pub(crate) mod fresh;"))
        lib.write_text(lib.read_text() + """
/// Research-only provision of a known-size destination.
pub fn provide(v: Vec<u8>) { decode::fresh::READY.with(|s| s.set(Some(v))) }
""")
        main = replace(main, "let mut stdout =", """
    if args.len() > 5 {
        let n = args[5].parse::<usize>().unwrap();
        let t = Instant::now();
        let mut buf = vec![0u8; n + 323];
        let alloc = t.elapsed().as_nanos();
        if args[4] == "resident" {
            for p in buf.chunks_mut(4096) { p[0] = 1; }
            *buf.last_mut().unwrap() = 1;
            std::hint::black_box(&mut buf);
        }
        upigz::provide(buf);
        eprintln!("prep {} {}", alloc, t.elapsed().as_nanos());
    }
    let mut stdout =""")
    # Reuse the release caller and its exact call-window rusage instrumentation.
    main = replace(main, "let check = args[4]", "let check = std::env::var_os(\"CHECK\").is_some() || args[4]")
    main = replace(main, "let output = decoder.decode(&input).unwrap();", """
            let output = match decoder.decode(&input) {
                Ok(v) => v,
                Err(e) => { eprintln!("ERROR {e:?}"); std::process::exit(2); }
            };""")
    main = replace(main, "drop(output);", """let cap = output.capacity();
            drop(output);""")
    main = replace(main, "let drop_ns = start.elapsed().as_nanos() as u64;", """let drop_ns = start.elapsed().as_nanos() as u64;
            eprintln!("capacity {cap}");""")
    main = replace(main, "if !check {", """for row in std::fs::read_to_string("/proc/self/status").unwrap().lines() {
        if row.starts_with("VmPeak:") || row.starts_with("VmHWM:") {
            eprintln!("{}", row.split_whitespace().take(2).collect::<Vec<_>>().join(" "));
        }
    }
    if !check {""")
    caller = tree / "driver.rs"
    caller.write_text(main)
    flags = ["-C", "target-cpu=x86-64-v3"]
    if layout == "J":
        flags += ["-C", "llvm-args=-x86-align-branch-boundary=32",
                  "-C", "llvm-args=-x86-align-branch=jcc+fused+jmp"]
    name = tag + layout
    deps = out / ("cargo-" + name) / "release/deps"
    sp.run(["cargo", "build", "--locked", "--lib", "--release", "--manifest-path", tree / "Cargo.toml",
            "--target-dir", deps.parents[1]], check=True, env=dict(os.environ, RUSTFLAGS=" ".join(flags)))
    exe = out / name
    obj = out / "metrics.o"
    if tag == "account":
        obj = out / "account.o"
        sp.run(["gcc", "-O2", "-march=x86-64-v3", "-I", driver, "-c", here / "account.c",
                "-o", obj], check=True)
    sp.run(["rustc", "--edition=2021", "-O", *flags, "-C", "lto=fat", "-C", "codegen-units=1",
            "-L", f"dependency={deps}", "--extern", f"upigz={deps.parent}/libupigz.rlib",
            "-C", f"link-arg={obj}", caller, "-o", exe], check=True)
    print(name, hashlib.sha256(exe.read_bytes()).hexdigest(), flush=True)


out.mkdir(parents=True, exist_ok=True)
sp.run(["gcc", "-O2", "-march=x86-64-v3", "-c", driver / "proc_metrics.c",
        "-o", out / "metrics.o"], check=True)
for name in sys.argv[1:]:
    assert name[-1] in "DJ" and name[:-1] in ("stock", "diag", "overlap", "toggle", "account")
    build(name[:-1], name[-1])
