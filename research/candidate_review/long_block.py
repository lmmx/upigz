import sys,os,gzip,base64,random
sys.path.insert(0,'/root/w/py')
import zlib,struct
random.seed(1)
def member(body,raw): return b'\x1f\x8b\x08\0\0\0\0\0\0\xff'+body+struct.pack('<II',zlib.crc32(raw),len(raw)&0xffffffff)
# one fixed-Huffman block
c=zlib.compressobj(9,zlib.DEFLATED,-15,9,zlib.Z_FIXED)
raw=base64.b64encode(random.randbytes(3_000_000))
# zlib fixed still splits blocks at lit_bufsize; write our own single fixed block of literals
def fixed(raw):
    rev=[0]*256
    for s in range(256):
        code,n=(0x30+s,8) if s<144 else (0x190+s-144,9)
        rev[s]=(int(bin(code)[2:].zfill(n)[::-1],2),n)
    out=bytearray();bb=3;bc=3  # BFINAL=1,BTYPE=1 -> bits 1,1,0
    for b in raw:
        v,n=rev[b]; bb|=v<<bc; bc+=n
        while bc>=8: out.append(bb&255); bb>>=8; bc-=8
    bc+=7
    while bc>0: out.append(bb&255); bb>>=8; bc-=8
    return bytes(out)
small=gzip.compress(b'hi\n',mtime=0)
r=raw[:3_000_000]
open('fixed.gz','wb').write(small+member(fixed(r),r)); open('fixed.raw','wb').write(b'hi\n'+r)
try:
    import deflate
    t=b''.join(base64.b64encode(random.randbytes(57))+b'\n' for _ in range(60000))
    for lvl in (1,6,9,12):
        g=deflate.gzip_compress(t,lvl); open(f'ld{lvl}.gz','wb').write(small+g); open(f'ld{lvl}.raw','wb').write(b'hi\n'+t)
except Exception as e: print('deflate',e)
try:
    import zopfli.gzip
    t2=t[:3_000_000]
    open('zop.gz','wb').write(small+zopfli.gzip.compress(t2,numiterations=1)); open('zop.raw','wb').write(b'hi\n'+t2)
except Exception as e: print('zopfli',e)
