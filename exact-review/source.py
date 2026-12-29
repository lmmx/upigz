"""Read-only independent identity checks at the proposal commit. Run from the source repository."""
from hashlib import sha256
from pathlib import Path
import json
import os
import shlex
import subprocess
import sys

HEAD = '2e34f3b698b51b689b2b57a8cd5640e6f633b26a'
SELECTED = 'd7a5afcce620a784a946c14179aed18adc0e7c2d'
EVIDENCE = '1dd0a125639c184459ca615798906c190205ffcb'
FIRST = 'fb898e19659262cd5211a8b9c82a7a3371572540'
ORIGINAL = 'd669270d4873a3ba7db249c6c55794c9358200c3'
CONTROL = '8214dcd680ab678a146ca40c05cb01e6cdfd2cc3'
NEW_TREE = '6eb2fae867d988a789d8b24e1c513c0de40215a6'
MACHINERY = '630b0a4659598b819eac603abcbb8711ca27a43e0caba0b060416e6a34de2654'
PLAN_SHA = '24a045b8fa617ed29214e54e62b193480bc19348dc56a5799e8e3f8216a3cf92'
REGISTER = 'docs/journal/2026-12-29-m3a-fresh-qualification.md'
CORE = ['bench/physical', 'bench/physical_w5', 'bench/physical_m3a']
MATERIAL = [*CORE, 'bench/physical_fresh', 'bench/fresh_followup/fresh.py', 'bench/bundle.sh',
            'bench/qual_corpus.py', 'bench/ci_corpus.py', 'research/w5_candidate/scripts/w5_corpus.py',
            '.just/i9-m3a-fresh.just', 'Justfile', REGISTER]
PIN = 'bench/i9-m3a-fresh.frozen'
PLAN = 'bench/physical_fresh/plan.json'
ORIG_PLAN = 'bench/physical_m3a/plan.json'
TIMED = ('upigz_integration_candidate', 'upigz_m3a_repaired', 'child')
os.environ['GIT_OPTIONAL_LOCKS'] = '0'
if not __debug__:
    raise RuntimeError('Use Python without -O')

def digest(raw):
    return sha256(raw).hexdigest()

def git(*args):
    return subprocess.check_output(['git', '--no-optional-locks', *args])

def blob(rev, path):
    return git('cat-file', 'blob', f'{rev}:{path}')

def oid(rev, path):
    return git('rev-parse', f'{rev}:{path}').decode().strip()

def check_build(log, layout):
    # Independently inspect the exact form emitted by Cargo in these receipts.
    seen = set()
    linker = set()
    compilers = set()
    for line in log.splitlines():
        if ' --crate-name ' not in line:
            continue
        argv = shlex.split(line.split('`')[1])
        name = argv[argv.index('--crate-name') + 1]
        if name not in TIMED:
            continue
        assert name not in seen
        seen.add(name)
        compilers.add(argv[0])
        assert not any(x.startswith('--codegen') or (x.startswith('-C') and x != '-C') for x in argv)
        switches = [argv[i+1] for i, token in enumerate(argv) if token == '-C']
        switches = [x for x in switches if not x.startswith(('extra-filename=', 'metadata='))]
        base = ['debuginfo=line-tables-only', 'opt-level=3', 'target-cpu=x86-64-v3', 'codegen-units=1']
        if name == 'child':
            base.append('lto=fat')
            deps = [argv[i+1].split('=')[0] for i,t in enumerate(argv) if t == '--extern']
            assert sorted(deps) == sorted(TIMED[:2])
        else:
            base.append('linker-plugin-lto')
        if layout == 'J':
            base.extend(['llvm-args=-x86-align-branch-boundary=32','llvm-args=-x86-align-branch=fused+jcc+jmp'])
        if 'linker=clang' in switches:
            base.append('linker=clang')
        assert sorted(base) == sorted(switches), (name,switches)
        linker.add('clang' if 'linker=clang' in switches else 'default')
    assert seen == set(TIMED) and len(linker) == len(compilers) == 1
    compiler = compilers.pop()
    assert compiler.endswith('/1.99.1-x86_64-unknown-linux-gnu/bin/rustc')
    return compiler, linker.pop()

def main(old_dir):
    assert git('rev-parse','HEAD').decode().strip() == HEAD
    pin = json.loads(blob(HEAD,PIN))
    objects = {'research/m3a_repaired':NEW_TREE,'research/integration_candidate':CONTROL,
               '.cargo':'1854a3f087a94d3d653b4b6e5c832e899b262079',
               'rust-toolchain.toml':'2531363066597da03db142233145f41d1ce1d143'}
    assert pin == dict(status='held',objects=objects,machinery=MACHINERY,plan=PLAN_SHA)
    assert {p:oid(HEAD,p) for p in objects} == {p:oid(SELECTED,p) for p in objects} == objects
    for p in [*CORE, *list(objects)[1:], 'research/m3a_repaired/src/stream.rs',
              'research/m3a_repaired/src/tokens.rs', 'research/m3a_repaired/src/tables.rs']:
        assert oid(ORIGINAL,p)==oid(HEAD,p)
        print('unchanged from #34',p,oid(HEAD,p))
    assert oid(FIRST,'bench/fresh_followup/fresh.py')==oid(HEAD,'bench/fresh_followup/fresh.py')
    assert oid(HEAD,'research/m3a_repaired/src')=='c600d131c4ad12ec85a5d9c7c858bc4aa054c2e0'
    print('held proposal',HEAD,'selected',SELECTED,'crate',NEW_TREE)
    names = sorted(git('ls-tree','-r','--name-only',HEAD,'--',*MATERIAL).decode().splitlines())
    assert len(names)==44
    inputs = ''.join(f'{digest(blob(HEAD,p))}  {p}\n' for p in names)
    assert digest(inputs.encode())==MACHINERY
    print('pinned materials',len(names),MACHINERY)
    old=json.loads(blob(ORIGINAL,ORIG_PLAN))
    full=json.loads(blob(HEAD,PLAN))
    rounds=[72,144,120,72,216,264,96,336,72,216,192,192]
    group=[dict(p,batches=n//24) for p,n in zip([p for p in old['panels'] if p['mode']=='oneshot'],rounds,strict=True)]
    corpus={p['corpus']:old['corpora'][p['corpus']] for p in group}
    assert full==dict(old,panels=group,corpora=corpus,registration=REGISTER,
                     question='Does the selected fresh decoder with all repairs meet the same-chunk guard against qualified M3a?',
                     budget_seconds=3600,wait_seconds=900,seed=341228)
    assert digest(blob(HEAD,PLAN))==PLAN_SHA
    draft=dict(full,registration='docs/journal/2026-12-28-m3a-fresh-registration.md',
               question='Does corrected fresh output meet the proposed repair margin against qualified M3a?')
    assert digest((json.dumps(draft, indent=1)+'\n').encode())=='8743514ea79234034d353da0aae7f3532b63e2e118789107d17aec696359eaa0'
    assert full['prespin_ms']==100 and full['rounds_per_batch']==24
    count=sum(p['batches'] for p in group)
    assert count==83 and sum(rounds)==1992
    print('fresh plan',PLAN_SHA,'same panels as #34, same grid as draft')
    print('panels',len(group),'batches',count,'rounds',sum(rounds),'measured',sum(rounds)*6,
          'discarded',count*6,'preflights',len(group)*6,'A/A',len(group)*4,
          'caps',full['budget_seconds'],full['wait_seconds'])
    print('fresh child tree',oid(HEAD,'bench/physical_m3a/child'))
    for layout,expected in [('D','f43e7652b885fc2538a2151c4f48604e46f25e52a81d609ddb17b79260bdef08'),
                            ('J','3201f377feae7a42c44a1cde25e7ed6215218b63b979b7e5567ff7dec205c7b6')]:
        log=(old_dir/f'build-{layout}.txt').read_bytes()
        assert digest(log)==expected
        compiler,linker=check_build(log.decode(),layout)
        assert linker=='clang'
        print('#34 historical compiler flags',layout,expected,linker,Path(compiler).parent.parent.name)
    print('Source and plan MATCH')

if __name__=='__main__':
    main(Path(sys.argv[1]))
