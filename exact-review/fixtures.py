"""Offline checks of the held scorer, its fixtures and a resealed temporary copy of the archive."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
sys.path.insert(0,str(Path(__file__).resolve().parent))
from dry import unpack
from source import HEAD, git, digest, TIMED

MODULE=Path('bench/physical_fresh').resolve()
sys.path.insert(0,str(MODULE))
import qualification as reg
import test_receipt

def expect_fail(label, function, contains):
    try:
        function()
    except (ValueError, FileNotFoundError, KeyError) as exc:
        assert contains in str(exc),(label,repr(exc))
        print('rejected',label,str(exc)[:100])
        return
    raise AssertionError('accepted '+label)

def synthetic():
    # Only synthetic records. Force each outcome, including a J-only adverse
    # secondary whose pooled and D points remain permitted.
    orig=test_receipt.fixture()
    import copy
    def adjusted(case):
        d=copy.deepcopy(orig)
        for r in d['samples']:
            r['api_ms']=[10.0]
            r['drop_ms']=.1
            if not r['arm'].startswith(('cand-','same-')):
                continue
            if 'source-20-' in r['panel']:
                if case in ('late_release','aa_first','late_beats_stop'):
                    r['drop_ms']=.9
                if case=='aa_first' and r['arm']=='cand-J':
                    r['api_ms']=[11.]
                if case=='j_alone' and r['arm'].endswith('J'):
                    r['api_ms']=[10.8]
                if case=='pooled' and r['arm'].endswith('J'):
                    r['api_ms']=[11.1]
            if 'wd-64-20-' in r['panel'] and case in ('stop','late_beats_stop'):
                r['api_ms']=[10.2 if (r['round']//6)%2 else 10.4]
        return d
    for k,want in [('neutral','PASS'),('j_alone','PASS'),('pooled','LOSS'),('stop','STOP'),
                   ('late_release','LOSS'),('late_beats_stop','LOSS'),('aa_first','INVALID')]:
        r=reg.judge(**adjusted(k))
        verdict=r['decisions']['guard oneshot']['verdict']
        assert verdict==want,(k,verdict)
        print('synthetic',k,verdict)
    for k,num in [('just_under_share',8),('over_share',9)]:
        d=copy.deepcopy(orig)
        for r in d['samples'][:num*144]:
            r['others_s']=r['wall']*2.1
        res=reg.judge(**d)
        verdict=res['decisions']['guard oneshot']['verdict']
        assert verdict==('INVALID' if num==9 else 'PASS')
        print('synthetic',k,num,'of 83 above two CPUs',verdict)
    for lo,hi,want in [(.95,1.05,True),(.9499999,1.05,False),(.95,1.0500001,False)]:
        assert reg.m3a.score.inside([1.,lo,hi]) is want
    print('A/A endpoints inclusive')

def main(archive,expected,old_dir):
    assert git('rev-parse','HEAD').decode().strip()==HEAD
    expect_fail('held identity',lambda:reg.identity(False),'HOLD')
    assert reg.identity(True)['head']==HEAD
    for layout in 'DJ':
        log=(old_dir/f'build-{layout}.txt').read_text()
        compiler=re.search(r'Running `(\S+rustc) --crate-name child ',log)[1]
        assert reg.check_build(log,layout,compiler) is True
        print('historical #34 clang log accepted by new gate',layout)
    for suite in ('test_receipt.py','test_wrapper.py'):
        print('running synthetic suite',suite,flush=True)
        subprocess.run([sys.executable,'-IB',str(MODULE/suite),'-v'],check=True)
    synthetic()
    with tempfile.TemporaryDirectory() as td:
        root=unpack(archive,expected,Path(td))
        hashfile=root/'SHA256SUMS'
        expected_manifest='5c3fd5a9996ec2f883224a3cc08ed2a9c8dd53d34cbbf4e9c12ba6948d1db57a'
        assert digest(hashfile.read_bytes())==expected_manifest
        print('manifest',expected_manifest)
        print('replay exactly as documented, except disabling bytecode',flush=True)
        subprocess.run([sys.executable,'-IB',str(MODULE/'qualification.py'),'replay',str(root),'--dry'],check=True)
        expect_fail('dry supplied as full receipt',lambda:reg.replay(root,False),'foreign plan')
        def alter(name,change,expected_reason):
            path=root/name
            saved=path.read_bytes()
            checksum=hashfile.read_bytes()
            try:
                path.write_text(change(saved.decode()))
                assert saved!=path.read_bytes()
                expect_fail(name+' with stale checksums',lambda:reg.replay(root,True),'digest mismatch')
                hashfile.write_text(reg.files(root))
                expect_fail(name+' resealed',lambda:reg.replay(root,True),expected_reason)
            finally:
                path.write_bytes(saved)
                hashfile.write_bytes(checksum)
        alter('exit-status.txt',lambda _:'124\n','timed-out attempt')
        alter('attempt.json',lambda x:x.replace(HEAD,'f'*40),'wrong source')
        alter('machine.json',lambda x:json.dumps(dict(json.loads(x),host='another-host')),'regime changed')
        alter('build-D.txt',lambda x:x.replace('codegen-units=1 ','codegen-units=16 '),'wrong D flags')
        alter('run/complete.txt',lambda _: '','missing completion')
        alter('run/batches.jsonl',lambda x:'\n'.join(x.splitlines()[::-1])+'\n','wrong batch sequence')
        alter('report.md',lambda x:x+'altered','score mismatch')
        print('all changes confined to a temporary archive copy')
    print('Held refusal, synthetic checks, dry replay and negative checks MATCH')
if __name__=='__main__':
    main(Path(sys.argv[1]),sys.argv[2],Path(sys.argv[3]))
