"""Retention guard from 7f82fe840565a7aa9e2a8179a0d0d5b1a891d4e7:research/front/admission.py.

Exercise the actual private return_tok in stream.rs in a disposable build.
"""

import zlib


def make_block(count, good):
    """Construct an independent 5-bit dynamic block with or without a valid EOB."""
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
    for sym in (16, 17, 18, 0, 8, 7, 9, 6, 10, 5):
        put(int(sym in (0, 5)), 3)
    for sym in range(258):
        put(int(sym < 30 or sym >= 256), 1)
    put(0, 1)
    end = len(bits) + 5 * count
    arr = bytearray((end + 5 + 7) // 8)
    for i, b in enumerate(bits):
        arr[i // 8] |= b << (i % 8)
    # The last five bits encode EOB or length 257 instead.
    for i in range(5):
        arr[(end + i) // 8] |= (((15 if good else 31) >> i) & 1) << ((end + i) % 8)
    if good:
        assert zlib.decompress(arr, -15) == bytes(count)
    else:
        try:
            zlib.decompress(arr + bytes(8), -15)
        except zlib.error as err:
            assert "invalid distance code" in str(err)
        else:
            raise AssertionError("expected bad block")
    return arr


PROBE = r"""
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
"""
