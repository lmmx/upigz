"""Follow the body-level retention finding through whole dynamic blocks.

Full unmodified TokenDecoder::start, with return_tok extracted from stream.rs.
This checks an intermediate pool decision. There is no simulated scheduler here.
"""
import csv
import os
from pathlib import Path
import shutil
import subprocess
import sys
import zlib

from scope import DATA


def make_block(count, good):
    # Last, dynamic, 258 literal/length codes, one absent distance symbol.
    # The precode is complete. Its two 1-bit codewords specify widths 0 and 5.
    bits = []
    def put(v, n):
        assert v < 1 << n
        bits.extend((v >> i) & 1 for i in range(n))
    put(5, 3)
    put(1, 5)
    put(0, 5)
    put(6, 4)
    for sym in (16,17,18,0,8,7,9,6,10,5):
        put(int(sym in (0,5)),3)
    for sym in range(258):
        put(int(sym < 30 or sym >= 256),1)
    put(0, 1)
    end = len(bits)+5*count
    arr = bytearray((end+5+7)//8)
    for i,b in enumerate(bits):
        arr[i//8] |= b << (i%8)
    # The last five bits encode EOB or length 257 instead.
    for i in range(5):
        arr[(end+i)//8] |= (((15 if good else 31)>>i)&1)<<((end+i)%8)
    if good:
        assert zlib.decompress(arr,-15) == bytes(count)
    else:
        try:
            zlib.decompress(arr,-15)
        except zlib.error as err:
            assert 'invalid distance code' in str(err)
        else:
            raise AssertionError('expected bad block')
    return arr


PROBE = r'''
#[test]
fn checked_admission() {
    let mut dec=TokenDecoder::new();
    let mut ring=RingLinear::new();
    let mut phi=[0u16;WINDOW];
    let mut pool=Vec::with_capacity(1);
    for delta in [-4097isize,-1,0,1] {
        for offset in 0..8u64 {
            let mut tok = TokenStream::default();
            for (step,filename) in ["warm".to_string(),delta.to_string(),"recover".to_string()].iter().enumerate() {
                let bytes=std::fs::read(filename).unwrap();
                let mut shifted=vec![0u8;bytes.len()+65];
                for (i,v) in bytes.iter().enumerate() {
                    let x=u16::from(*v)<<offset;
                    shifted[i] |= x as u8;
                    shifted[i+1] |= (x>>8) as u8;
                }
                let status=dec.start(&shifted,offset,offset+(bytes.len() as u64)*8,&mut tok,&mut ring,&mut phi);
                if step==1 {
                    assert_eq!(status,Err("invalid distance code"));
                    assert_eq!(tok.capacity_bytes(),8544256);
                    assert!(tok.cmds.is_empty());
                    let count=tok.capacity_bytes()/4;
                    let used=tok.lits.len();
                    let cap=tok.capacity_bytes();
                    return_tok(&mut pool,tok,20,256<<10);
                    println!("admission {delta},{offset},{},{used},{cap},{}",count.checked_add_signed(delta).unwrap(),pool.len());
                    tok=pool.pop().unwrap_or_default();
                } else {
                    status.unwrap();
                    assert!(tok.finished && tok.blocks==1);
                    tok.finalize_cmds().unwrap();
                    assert_eq!(tok.out_len,if step==0 {4500000} else {19});
                    assert_eq!(tok.lits.len(),tok.out_len);
                    assert!(tok.lits.iter().all(|&x| x==0));
                    if step==0 {
                        assert_eq!(tok.capacity_bytes(),8544256);
                        return_tok(&mut pool,tok,20,256<<10);
                        tok=pool.pop().unwrap();
                    }
                }
            }
        }
    }
}
'''

ARMS = ('base','cursor','cand')
DELTAS = (-4097,-1,0,1)


def capture():
    root=Path(os.environ['S'])
    for a in ARMS:
        src = root/'upigz-0.1.5' if a=='base' else root/'grid'/a
        dest = root/('admission-'+a)
        dest.mkdir()
        for name in ('Cargo.toml','Cargo.lock','README.md'):
            shutil.copy(src/name,dest)
        shutil.copytree(src/'src',dest/'src')
        (dest/'warm').write_bytes(make_block(4500000,True))
        (dest/'recover').write_bytes(make_block(19,True))
        for d in DELTAS:
            (dest/str(d)).write_bytes(make_block(8544256//4+d,False))
        dec=dest/'src/decode'
        text=(dec/'stream.rs').read_text()
        start=text.index('fn return_tok(')
        with (dec/'tokens.rs').open('a') as f:
            f.write('\n#[cfg(test)]\n'+text[start:text.index('#[inline]',start)]+PROBE)
        result=subprocess.check_output(['cargo','test','--offline','--locked','--lib',
                                        'checked_admission','--','--nocapture'],cwd=dest,
                                       env={**os.environ,'RUSTFLAGS':'-C target-cpu=x86-64-v3'},text=True)
        lines=[r.split()[1] for r in result.splitlines() if r.startswith('admission ')]
        assert len(lines)==32 and 'test result: ok. 1 passed' in result
        (DATA/f'admission-{a}.csv').write_text('delta,offset,count,used,cap,admitted\n'+'\n'.join(lines)+'\n')


def report():
    for a in ARMS:
        with (DATA/f'admission-{a}.csv').open() as f:
            rows=list(csv.DictReader(f))
        assert len(rows)==32
        for i,d in enumerate(DELTAS):
            ans=[]
            for k,row in enumerate(rows[8*i:8*i+8]):
                delta,offset,n,u,c,b=map(int,row.values())
                assert (delta,offset,n,c)==(d,k,2136064+d,8544256)
                assert n<=u<=n+4096 and b==int(4*u>=c)
                ans.append((u,b))
            print(a,d,'min_max_length',min(ans)[0],max(ans)[0],'admitted',sum(t[1] for t in ans))


if __name__=='__main__':
    assert __debug__
    if sys.argv[1:]==['collect']:
        capture()
    report()
