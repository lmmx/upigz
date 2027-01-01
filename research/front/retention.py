"""Boundary witness for a failed parse followed by the unmodified pool admission test."""
import os
from pathlib import Path
import shutil
import subprocess

s=Path(os.environ['S'])
# Two complete code trees. Thirty literals, EOB, length 257 at five
# bits, and an empty distance alphabet. Zero literals followed by EOB
# are valid. A length after the same literal sequence is invalid.
case='''
#[test]
fn failed_admission() {
    let mut decoder = TokenDecoder::new();
    let mut ring = RingLinear::new();
    let mut pool = Vec::with_capacity(1);
    let mut tok = TokenStream::default();
    let mut lens = [0u8; 258];
    lens[..30].fill(5);
    lens[256..].fill(5);
    build_opt(&mut decoder.lit[..], &lens, LB, BUILDER, Allow::OneBit).unwrap();
    build_opt(&mut decoder.dist[..], &[0], DB, dist_entry, Allow::OneBitOrNone).unwrap();
    JOIN
    let mut boundary=0;
    for valid in [true, false] {
        let n:usize = if valid { 4_500_000 } else { boundary-1 };
        let mut bytes=vec![0u8;(5*n+5).div_ceil(8)+64];
        let bits = if valid {15u8} else {31u8};
        for k in 0..5 {
            bytes[(5*n+k)/8] |= ((bits>>k)&1) << ((5*n+k)%8);
        }
        let mut b=Bits::at(&bytes,0).unwrap();
        tok.clear();
        ring.reset();
        let result = decoder.BODY(&mut b,&mut tok,&mut ring,0);
        if valid {
            tok.pending_lit_run=result.unwrap();
            tok.finalize_cmds().unwrap();
            assert_eq!(tok.lits.len(),n);
            boundary=tok.capacity_bytes()/4;
            assert_eq!(tok.capacity_bytes()%4,0);
            assert!(tok.capacity_bytes() > 4<<20 && boundary < n);
        } else {
            assert_eq!(result, Err("invalid distance code"));
            assert_eq!(tok.capacity_bytes(),boundary*4);
            assert_eq!(ring.buf.len(),3*WINDOW);
        }
        let used=tok.lits.len();
        let cap=tok.capacity_bytes();
        return_tok(&mut pool,tok,20,256<<10);
        println!("retention valid={valid} literal_count={n} vector_length={used} total_capacity={cap} retained={}",pool.len());
        if !valid {break;}
        tok=pool.pop().unwrap();
    }
}
'''
for arm in ('base','cursor','cand'):
    src=s/'upigz-0.1.5' if arm=='base' else s/'grid'/arm
    work=s/('retain-'+arm)
    work.mkdir()
    for item in ('Cargo.toml','Cargo.lock','README.md'):
        shutil.copy(src/item,work)
    shutil.copytree(src/'src',work/'src')
    dec=work/'src/decode'
    original=(dec/'stream.rs').read_text()
    start=original.index('fn return_tok(')
    admission=original[start:original.index('#[inline]',start)]
    extra=case.replace('BUILDER','lit_entry' if arm=='base' else 'token_entry')
    extra=extra.replace('JOIN','' if arm=='base' else 'join_literals(&mut decoder.lit);')
    extra=extra.replace('BODY','body' if arm=='base' else 'body::<true>')
    with (dec/'tokens.rs').open('a') as f:
        f.write('\n#[cfg(test)]\n'+admission+extra)
    log=subprocess.check_output(['cargo','test','--offline','--locked','--lib','failed_admission',
                                 '--','--nocapture'],cwd=work,text=True,
                                env={**os.environ,'RUSTFLAGS':'-C target-cpu=x86-64-v3'})
    lines=[line for line in log.splitlines() if line.startswith('retention ')]
    assert len(lines)==2 and '1 passed; 0 failed' in log
    for row in lines:
        print(arm,row,flush=True)
