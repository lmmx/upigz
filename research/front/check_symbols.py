"""Compare production pass one to the separate harness reference on every block start."""
import os
from pathlib import Path
import shutil
import subprocess

here = Path(__file__).resolve().parent
harness = here.parents[1]/'harness/src'
s = Path(os.environ['S'])
text = (harness/'fast.rs').read_text()
tables = text[text.index('pub const LB:'):text.index('#[cfg(feature = "census")]')]
assert 'fn build<' in tables and 'unsafe' not in tables
base = None
for name in ('base','cursor','cand'):
    src = s/'upigz-0.1.5' if name == 'base' else s/'grid'/name
    dst = s/('symbol-'+name)
    dst.mkdir()
    for item in ('Cargo.toml','Cargo.lock','README.md'):
        shutil.copy(src/item,dst)
    shutil.copytree(src/'src',dst/'src')
    shutil.copy(harness/'spec.rs',dst/'src')
    (dst/'src/fast.rs').write_text("pub type Err = &'static str;\n"+tables)
    with (dst/'src/lib.rs').open('a') as f:
        f.write('\n#[cfg(test)] mod fast;\n#[cfg(test)] mod spec;\n')
    mod = dst/'src/decode/tokens'
    mod.mkdir(exist_ok=True)
    shutil.copy(here/'check_symbols.rs',mod)
    with (dst/'src/decode/tokens.rs').open('a') as f:
        f.write('\n#[cfg(test)] mod check_symbols;\n')
    output = subprocess.check_output(['cargo','test','--locked','--offline','--lib',
                                      'speculative_symbols','--','--nocapture'],
                                     text=True,cwd=dst,env={**os.environ,'RUSTFLAGS':'-C target-cpu=x86-64-v3'})
    row, = (line for line in output.splitlines() if 'symbols cases=' in line)
    assert '1 passed; 0 failed' in output
    print(name, row, flush=True)
    base = base or row
    assert base == row
