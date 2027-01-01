"""Post-selection diagnostics only. Disable joining, then also omit paired stores."""
import os
from pathlib import Path
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor

from scope import DATA

s=Path(os.environ['S'])
p=Path(os.environ['P'])
here=DATA.parent
for a in ('joinoff','sparse'):
    folder=s/('mechanism-'+a)
    folder.mkdir()
    src=s/'grid/cursor'
    shutil.copytree(src/'src',folder/'src')
    for file in ('Cargo.toml','Cargo.lock','README.md'):
        shutil.copy(src/file,folder)
    tokens=folder/'src/decode/tokens.rs'
    text=tokens.read_text()
    key='join_literals(&mut self.lit);'
    assert text.count(key)==1
    if a=='joinoff':
        text=text.replace(key,'// Disable pairs, keeping the same emission path and threshold.')
    else:
        i=text.index('                // The first 32 prefixes')
        j=text.index('\n            }\n            if last',i)
        text=text[:i]+'                lit_run = self.body::<false>(&mut b,tok,ring,lit_run)?;'+text[j:]
    tokens.write_text(text)


def build(pair):
    l,a=pair
    flags='-C target-cpu=x86-64-v3'
    if l=='J':
        flags+=' -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp'
    folder=s/('mechanism-'+a)
    name='confirm-'+l+'-'+a
    subprocess.run(['bash',p/'stages.sh',folder,s/name,s/(name+'-probe')],check=True,
                   env={**os.environ,'RUSTFLAGS':flags})


with ThreadPoolExecutor(max_workers=3) as pool:
    list(pool.map(build,[(l,a) for l in ('D','J') for a in ('joinoff','sparse')]))
for a in ('joinoff','sparse'):
    subprocess.run(['bash',p/'build.sh',a,'D',s/('mechanism-'+a)],check=True)
for l in ('D','J'):
    with (DATA/f'ablation-{l}.log').open('x') as f:
        for c in ('wd-256','silesia'):
            for a in ('cursor','joinoff','sparse','sparse','joinoff','cursor'):
                print(a,c,file=f,flush=True)
                subprocess.run(['taskset','-c','2',s/f'confirm-{l}-{a}-probe',
                                s/f'corpus/{c}.gz',s/f'corpus/{c}.raw','3'],
                               stdout=subprocess.DEVNULL,stderr=f,check=True)
subprocess.run(['bash',here/'cache.sh','joinoff','sparse'],check=True)
