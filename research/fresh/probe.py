"""Patch an ephemeral source tree only. Events emitted after worker join."""

import sys
from pathlib import Path

src = Path(sys.argv[1]) / "src/decode"
p = src / "fresh.rs"
s = p.read_text()


def sub(a, b):
    """Require an unambiguous insertion point."""
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)


sub(
    "const OOM_ERR:",
    """use std::time::Instant;
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
fn now() -> u64 { START.get_or_init(Instant::now).elapsed().as_nanos() as u64 }
static EVENTS: Mutex<Vec<(&str, u64,u64,u64,u64,u64)>> = Mutex::new(Vec::new());
fn event(k:&'static str, t:u64, id:u64, a:usize,b:usize) {
    let e=now();
    EVENTS.lock().unwrap().push((k,t,e,id,a as u64,b as u64));
}
thread_local! {pub(super) static CRC: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};}
const OOM_ERR:""",
)
sub(
    "let res = members(",
    """let start=now();
    let res = members(""",
)
sub(
    "let out = if let Some(out)",
    """event("find",start,0,s.len()-1,0);
            let out = if let Some(out)""",
)
sub("match try_alloc_zeroed(hint) {", "let a=now();match try_alloc_zeroed(hint) {")
sub("Some(buf) => buf,", 'Some(buf) => {event("alloc",a,0,hint,0);buf},')
sub(
    "let mut out = out_opt.unwrap_or_default();",
    """let mut out = out_opt.unwrap_or_default();
            event("total",start,0,o,0);
            for ev in EVENTS.lock().unwrap().iter() {eprintln!("EV {:?}",ev);}""",
)
sub("let len = chunk.tok.out_len;", "let t=now();let len = chunk.tok.out_len;")
sub("self.seq += 1;", 'event("commit",t,self.seq,len,0);self.seq += 1;')
sub("let worker = || {", 'let touch=std::env::var_os("TOUCH").is_some();let worker = || {')
sub(
    "st = cv.wait(st).unwrap();",
    'let wait=now();st = cv.wait(st).unwrap();event("wait",wait,0,0,0);',
)
sub("let phi_res = match phi_opt", "let t=now();let phi_res = match phi_opt")
sub(
    "let mut st = shared.lock().unwrap();\n                        let pending",
    """if let Ok(c)=&res {event("first",t,start,c.tok.lits.len(),c.tok.cmds.len());}
                        let mut st = shared.lock().unwrap();
                        let pending""",
)
sub(
    "let crc = replay(&r.tok, &r.window, r.hist, dst);",
    """if touch {
                                    let t=now();
                                    for b in dst.iter_mut().step_by(4096) { *b=std::hint::black_box(1); }
                                    event("touch",t,r.seq,len,0);
                                }
                                CRC.set(0);
                                let t=now();
                                let crc = replay(&r.tok, &r.window, r.hist, dst);
                                event("replay",t,r.seq,len,CRC.get());""",
)
sub("std::thread::scope(|sc| {", "let pool=now();std::thread::scope(|sc| {")
sub(
    "let st = shared.into_inner().unwrap();",
    """event("pool",pool,0,threads,0);
        let st = shared.into_inner().unwrap();
        event("storage",pool,0,st.toks.iter().map(|t|t.capacity_bytes()).sum(),st.phis.len()*65536+st.windows.len()*32768+st.p1s.len()*196608);""",
)
p.write_text(s)
p = src / "replay.rs"
s = p.read_text()
i = s.index("pub fn replay(")
j = s.index("Ok(h.finalize())", i)
a = s[i:j].replace(
    "h.update(&out[hashed..o]);",
    "{let t=std::time::Instant::now();h.update(&out[hashed..o]);super::fresh::CRC.set(super::fresh::CRC.get()+t.elapsed().as_nanos() as usize);}",
)
assert a.count("Instant::now") == 4
p.write_text(s[:i] + a + s[j:])
