import gzip,zlib,sys
from concurrent.futures import ProcessPoolExecutor
def m(b):
    c=zlib.compressobj(6,8,31); return c.compress(b)+c.flush()
if __name__=='__main__':
    raw=gzip.open('/root/w/wd-256.gz').read()[:200<<20]
    with ProcessPoolExecutor(3) as p:
        for n,z in(('m64K',65536),('m1M',1<<20),('m8M',8<<20)):
            open(f'/root/w/{n}.gz','wb').write(b''.join(p.map(m,[raw[i:i+z] for i in range(0,len(raw),z)],chunksize=4)))
