import gzip,zlib,sys
def mem(d):
    c=zlib.compressobj(6,8,31);return c.compress(d)+c.flush()
raw=gzip.open('/root/w/silesia.gz').read()
open('/root/w/m64k.gz','wb').write(b''.join(mem(raw[i:i+65536]) for i in range(0,96<<20,65536)))
