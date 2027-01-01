import zlib,gzip
raw=open('/root/w/corpus/wd-256.json','rb').read()
def mem(b):
    return gzip.compress(b,6,mtime=0)
from concurrent.futures import ProcessPoolExecutor
def part(a): i,n=a; return mem(raw[i:i+n])
with ProcessPoolExecutor(4) as ex:
    for name,n,total in(('m64k',65280,128<<20),('m1M',1<<20,128<<20)):
        open(f'/root/w/corpus/{name}.gz','wb').write(b''.join(ex.map(part,[(i,n) for i in range(0,total,n)],chunksize=16)))
open('/root/w/corpus/small.gz','wb').write(mem(raw[:2<<20])); open('/root/w/corpus/tiny.gz','wb').write(mem(raw[:100])); 
