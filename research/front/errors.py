"""Checked differential on all 3,000 seeded files, with the original miniz oracle retained."""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from scope import DATA

ARMS = ('base','cursor','cand')
SEED = 8129
CASES = 3000
THREADS = (1,2,3,4,10,16,20)


def swap(s, old, new):
    assert s.count(old)==1
    return s.replace(old,new)


def check(arm):
    src = s/'upigz-0.1.5' if arm == 'base' else s/'grid'/arm
    scratch = s/('parity-'+arm)
    scratch.mkdir()
    for item in ('Cargo.toml','Cargo.lock','README.md'):
        shutil.copy(src/item,scratch)
    for folder in ('src','tests'):
        shutil.copytree(src/folder,scratch/folder)
    path = scratch/'tests/parity.rs'
    test = path.read_text()
    assert test == (s/'upigz-0.1.5/tests/parity.rs').read_text()
    test = swap(test,'const THREADS: [usize; 6] = [1, 2, 3, 4, 10, 20];',
                'const THREADS: [usize; 7] = [1, 2, 3, 4, 10, 16, 20];')
    old = 'assert!(e != "PANIC", "{at}: a panic, not an error")'
    test = swap(test,old,'{ '+old+'; println!("INVALID\\t{at}\\t{e}"); }')
    old = 'continue; // (the oracle knows plain headers alone)'
    # The original miniz harness cannot adjudicate flagged headers. Compare
    # these directly with the release and identify them separately.
    test = swap(test,old,r'''
            for t in THREADS {
                for fresh in [true, false] {
                    let got = decode(fresh,&gz,t,chunk,&mut decoder);
                    let outcome = match got {
                        Ok(bytes) => format!("ok {} {:08x}",bytes.len(),crc32fast::hash(&bytes)),
                        Err(why) => {assert_ne!(why,"PANIC");why},
                    };
                    println!("UNSCORED\tcase {i}, {t} threads, chunk {chunk}, fresh {fresh}\t{outcome}");
                }
            }
            continue;''')
    path.write_text(test)
    log = subprocess.check_output(['cargo','test','--offline','--locked','--profile','checked',
                                   '--test','parity','random_input','--','--exact','--nocapture'],
                                  env={**os.environ,'RUSTFLAGS':'-C target-cpu=x86-64-v3',
                                       'UPIGZ_CASES':str(CASES),'UPIGZ_SEED':str(SEED)},
                                  cwd=scratch,text=True,timeout=900)
    (scratch/'output.log').write_text(log)
    assert 'test result: ok. 1 passed' in log
    oracle, = [line for line in log.splitlines() if line.endswith(' refused')]
    rows = [line for line in log.splitlines() if line.startswith(('INVALID\t','UNSCORED\t'))]
    (DATA/f'errors-{arm}.txt.gz').write_bytes(gzip.compress(('\n'.join([oracle,*rows])+'\n').encode(),mtime=0))


def report():
    result = dict(seed=SEED,generated=CASES,threads=THREADS)
    reference = None
    prior = json.loads((DATA/'errors-cursor.json').read_text())
    for name in ARMS:
        oracle, *rows = gzip.decompress((DATA/f'errors-{name}.txt.gz').read_bytes()).decode().splitlines()
        assert oracle == prior['oracle']
        refused = [r for r in rows if r.startswith('INVALID\t')]
        skipped = [r for r in rows if r.startswith('UNSCORED\t')]
        assert len(refused) == 1908*14 and len(skipped) == 49*14
        assert len(rows)==len(refused)+len(skipped)
        assert all(sum(f', {n} threads,' in r for r in rows)==(1908+49)*2 for n in THREADS)
        previous = '\n'.join(r for r in refused if ', 16 threads,' not in r)+'\n'
        ref = reference or rows
        result[name] = dict(oracle=oracle,exact_valid_calls=1043*14,refusals=len(refused),
                            header_calls=len(skipped),unscored_accepted=sum('\tok ' in r for r in skipped),
                            invalid_histogram=Counter(r.split('\t')[-1] for r in refused),
                            prior_seed_matches=hashlib.sha256(previous.encode()).hexdigest()==prior['transcript_sha256'],
                            changes=[[a,b] for a,b in zip(ref,rows,strict=True) if a != b])
        reference = ref
    return result


if __name__ == '__main__':
    assert __debug__
    if sys.argv[1:] == ['collect']:
        s = Path(os.environ['S'])
        with ThreadPoolExecutor(max_workers=3) as workers:
            list(workers.map(check,ARMS))
    print(json.dumps(report(),indent=2))
