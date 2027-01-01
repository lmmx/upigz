# damaged files: H against 0.1.6, 20 workers on a seeming 20 processors
import random,gzip,zlib,subprocess,os
from concurrent.futures import ThreadPoolExecutor
raw=gzip.open('/root/w/silesia.gz').read(40<<20); os.makedirs('/root/w/fz2',exist_ok=True)
def run(v,f):
    p=subprocess.run(['env','LD_PRELOAD=/root/w/cpus20.so',f'/root/w/t/{v}/release/upigz','-c','-p','20',f],capture_output=True);return p.returncode,p.stdout,p.stderr
def case(i):
    r=random.Random(i);parts=[]
    for _ in range(r.choice([1,1,2])):
        n=r.choice([3000000,9000000,20000000]);o=r.randrange(len(raw)-n);d=zlib.compressobj(r.choice([1,6]),8,31);parts.append(d.compress(raw[o:o+n])+d.flush())
    g=bytearray(b''.join(parts));k=i%3
    if k==1:g[r.randrange(10,len(g))]^=1<<r.randrange(8)
    if k==2:g=g[:r.randrange(len(g))]
    f=f'/root/w/fz2/{i}.gz';open(f,'wb').write(g);a,b=run('R',f),run('H',f);os.remove(f)
    return (a[0],a[2])==(b[0],b[2]) and (a[1]==b[1] or (k and (a[1].startswith(b[1]) or b[1].startswith(a[1])))), a[0]
with ThreadPoolExecutor(4) as e:R=list(e.map(case,range(150)))
print('files',len(R),'refused',sum(x[1]!=0 for x in R),'differing',sum(not x[0] for x in R))
