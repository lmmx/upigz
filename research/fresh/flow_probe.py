"""Expand probe.py in a disposable 0.1.5 tree to cover both pipelines."""

from pathlib import Path
import sys

src = Path(sys.argv[1]) / "src/decode"


def replace(a, b, n=1):
    """Refuse to instrument ambiguous sites."""
    global s
    assert s.count(a) == n, (a, s.count(a), n)
    s = s.replace(a, b)


def live(stream):
    """Sample every live-count transition under the original state lock."""
    for field, label in [("toks", "tokens"), ("outs", "outputs")]:
        if not stream and field == "outs":
            continue
        for change in ["+=", "-="]:
            stmt = f"st.{field}_in_flight {change} 1;"
            assert stmt in s
            replace(stmt, stmt + f'event("{label}",now(),0,st.{field}_in_flight,0);', s.count(stmt))


p = src / "fresh.rs"
s = p.read_text()
for decl in ["fn now()", "fn event(", "static EVENTS:"]:
    replace(decl, "pub(super) " + decl)
live(False)
replace(
    "st.drain_crcs();",
    'let z=now();st.drain_crcs();event("combine",z,st.crc_done,st.crcs.len(),0);',
    2,
)
p.write_text(s)

p = src / "stream.rs"
s = p.read_text()
replace(
    "use std::collections::VecDeque;",
    """use std::collections::VecDeque;
use super::fresh::{now, event, EVENTS, CRC};
thread_local! {pub(super) static SINK: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};}""",
)
replace("let res = members(", "let start=now();let res = members(")
replace("|s, carry, stats| {", '|s, carry, stats| { event("find",start,0,s.len()-1,0);')
replace(
    "    res\n}",
    """    event("total",start,0,0,0);
    for ev in EVENTS.lock().unwrap().iter() {eprintln!("EV {:?}",ev);}
    res
}""",
)
replace("let spare = self.windows.pop();", "let t=now();let spare = self.windows.pop();")
replace("self.seq += 1;", 'event("commit",t,self.seq,0,0);self.seq+=1;')
replace("let phi_res = match phi_opt", "let t=now();let phi_res=match phi_opt")
replace(
    "let mut st = shared.lock().unwrap();\n                    // (it is no longer",
    """if let Ok(c)=&res {event("first",t,start,c.tok.lits.len(),c.tok.cmds.len());}
                    let mut st = shared.lock().unwrap();
                    // (it is no longer""",
)
replace(
    "let prepared = if out.len()",
    "let prep=now();let grow=out.capacity()<len;let prepared=if out.len()",
)
replace(
    "let crc = match prepared {",
    """event("prep",prep,r.seq,len,if grow {out.capacity()} else {0});
                    CRC.set(0);
                    let t=now();
                    let crc = match prepared {""",
)
replace(
    "let mut st = shared.lock().unwrap();\n                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);",
    """event("replay",t,r.seq,len,CRC.get());
                    let mut st = shared.lock().unwrap();
                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);""",
    2,
)
replace(
    "let wrote = sink.write_all(&job.out[..job.len]);",
    'let t=now();let wrote = sink.write_all(&job.out[..job.len]);event("write",t,job.seq,job.len,0);',
)
replace("let crc = replay_to_sink(", "CRC.set(0);SINK.set(0);let t=now();let crc=replay_to_sink(")
replace(
    'head_buf, sink);\n                    event("replay",t,r.seq,len,CRC.get());',
    """head_buf, sink);
                    event("head",t,r.seq,len,CRC.get());
                    event("striped",now(),r.seq,SINK.get(),0);""",
)
for task, length in [("job", "job.len"), ("r", "len")]:
    marker = f"st.carry.checksum({task + '.' if task == 'job' else ''}crc, {length});"
    replace(marker, "let z=now();" + marker + f'event("combine",z,{task}.seq,0,0);')
replace(
    "            st = cv.wait(st).unwrap();\n        }",
    '            let w=now();st=cv.wait(st).unwrap();event("wait",w,0,0,0);\n        }',
)
replace(
    "                    st = cv.wait(st).unwrap();",
    '                    let w=now();st=cv.wait(st).unwrap();event("cwait",w,0,0,0);',
)
replace("    std::thread::scope(|sc| {", "    let pool=now();std::thread::scope(|sc| {")
replace(
    "let mut st = shared.into_inner().unwrap();",
    """event("pool",pool,0,threads,0);
    let mut st = shared.into_inner().unwrap();
    event("storage",pool,0,st.toks.iter().map(|t|t.capacity_bytes()).sum(),st.phis.len()*65536+st.windows.len()*32768+st.p1s.len()*196608);
    event("buffers",pool,st.outs.len() as u64,st.outs.iter().map(|v|v.capacity()).sum(),head_buf.capacity());""",
)
live(True)
p.write_text(s)

p = src / "replay.rs"
s = p.read_text()
for data in ["chunk", "tail"]:
    stmt = f"h.update({data});"
    replace(
        stmt,
        "{let t=std::time::Instant::now();"
        + stmt
        + "super::fresh::CRC.set(super::fresh::CRC.get()+t.elapsed().as_nanos() as usize);}",
    )
    stmt = f'sink.write_all({data}).map_err(|_| "sink write failed")?;'
    replace(
        stmt,
        "{let t=std::time::Instant::now();"
        + stmt
        + "super::stream::SINK.set(super::stream::SINK.get()+t.elapsed().as_nanos() as usize);}",
    )
p.write_text(s)
