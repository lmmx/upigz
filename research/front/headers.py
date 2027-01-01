"""Complete byte comparisons for cases outside the independent plain-header oracle."""
from pathlib import Path
import gzip
import hashlib
import json
import os
import subprocess
import shutil
import sys

from errors import ARMS, CASES, SEED, swap
from scope import DATA

CHECK = r'''
#[test]
fn header_bytes() {
    use std::fs;
    use std::path::PathBuf;
    let root=PathBuf::from(std::env::var("FIXTURES").unwrap());
    if std::env::var("GENERATE").unwrap()=="1" {
        let mut r=Rng(SEEDu64.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut list=String::new();
        for i in 0..CASES {
            GENERATOR
                fs::write(root.join(i.to_string()),&gz).unwrap();
                list.push_str(&format!("{i} {chunk}\n"));
            }
        }
        fs::write(root.join("list"),list).unwrap();
    }
    watchdog();
    let mut decoder=Decoder::new();
    let mut out=std::fs::File::create("headers.frame").unwrap();
    for line in fs::read_to_string(root.join("list")).unwrap().lines() {
        let (i,c)=line.split_once(' ').unwrap();
        let chunk=c.parse().unwrap();
        let gz=fs::read(root.join(i)).unwrap();
        for t in THREADS {
            for fresh in [true,false] {
                let answer=decode(fresh,&gz,t,chunk,&mut decoder);
                let (kind,desc,raw)=match answer {
                    Ok(bytes) => (1u8,format!("ok {} {:08x}",bytes.len(),crc32fast::hash(&bytes)),bytes),
                    Err(why) => {assert_ne!(why,"PANIC");(0,why.clone(),why.into_bytes())}
                };
                println!("UNSCORED\tcase {i}, {t} threads, chunk {chunk}, fresh {fresh}\t{desc}");
                out.write_all(&[kind]).unwrap();
                out.write_all(&(raw.len() as u64).to_le_bytes()).unwrap();
                out.write_all(&raw).unwrap();
            }
        }
    }
}
'''


def capture():
    s=Path(os.environ['S'])
    fixture=s/'header-fixtures'
    fixture.mkdir()
    orig=(s/'upigz-0.1.5/tests/parity.rs').read_text()
    i=orig.index('        let mut gz = Vec::new();',orig.index('fn random_input()'))
    j=orig.index('            continue; // (the oracle knows plain headers alone)',i)
    code=CHECK.replace('GENERATOR',orig[i:j]).replace('SEEDu64',str(SEED)+'u64').replace('CASES',str(CASES))
    src=swap(orig,'const THREADS: [usize; 6] = [1, 2, 3, 4, 10, 20];',
             'const THREADS: [usize; 7] = [1, 2, 3, 4, 10, 16, 20];')+code
    receipts={}
    for a in ARMS:
        root=s/('header-bytes-'+a)
        root.mkdir()
        arm=s/'upigz-0.1.5' if a=='base' else s/'grid'/a
        for name in ('Cargo.toml','Cargo.lock','README.md'):
            shutil.copy(arm/name,root)
        for name in ('src','tests'):
            shutil.copytree(arm/name,root/name)
        (root/'tests/parity.rs').write_text(src)
        out=subprocess.check_output(['cargo','test','--offline','--locked','--profile','checked',
                                     '--test','parity','header_bytes','--','--exact','--nocapture'],
                                    cwd=root,env={**os.environ,'RUSTFLAGS':'-C target-cpu=x86-64-v3',
                                                  'FIXTURES':str(fixture),'GENERATE':str(int(a=='base'))},
                                    text=True)
        rows=[r for r in out.splitlines() if r.startswith('UNSCORED\t')]
        assert 'test result: ok. 1 passed' in out
        assert rows == cases(a)
        frame=root/'headers.frame'
        if a!='base':
            subprocess.run(['cmp',s/'header-bytes-base/headers.frame',frame],check=True)
        with frame.open('rb') as f:
            receipts[a]=dict(calls=len(rows),bytes=frame.stat().st_size,sha256=hashlib.file_digest(f,'sha256').hexdigest())
    inputs=[]
    for line in (fixture/'list').read_text().splitlines():
        i,c=map(int,line.split())
        raw=(fixture/str(i)).read_bytes()
        inputs.append([i,c,len(raw),hashlib.sha256(raw).hexdigest()])
    (DATA/'header-receipts.json').write_text(json.dumps(dict(inputs=inputs,receipts=receipts),indent=2)+'\n')


def cases(a):
    data=gzip.decompress((DATA/f'errors-{a}.txt.gz').read_bytes()).decode()
    return [l for l in data.splitlines() if l.startswith('UNSCORED\t')]


def report():
    obj=json.loads((DATA/'header-receipts.json').read_text())
    assert len(obj['inputs'])==49
    for a in ARMS:
        rows=cases(a)
        assert len(rows)==686
        size=0
        for j,(idx,chunk,n,h) in enumerate(obj['inputs']):
            assert len(bytes.fromhex(h))==32 and n>0
            for row in rows[j*14:j*14+14]:
                _,key,desc=row.split('\t')
                assert key.startswith(f'case {idx}, ') and f'chunk {chunk}, ' in key
                size+=9+(int(desc.split()[1]) if desc.startswith('ok ') else len(desc.encode()))
        r=obj['receipts'][a]
        assert len(bytes.fromhex(r['sha256']))==32 and r['bytes']==size and r['calls']==len(rows)
        print(a,len(rows),size,r['sha256'])
    assert all(r==obj['receipts']['base'] for r in obj['receipts'].values())


if __name__=='__main__':
    assert __debug__
    if sys.argv[1:]==['collect']:
        capture()
    report()
