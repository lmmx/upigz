import random,gzip,zlib,subprocess,os,sys
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0,'/root/w'); 
def run(v,f,m,t,mask,ch):
    p=subprocess.run(['taskset','-c',mask,f'/root/w/drv/{v}/target/release/drv',f,m,str(t),str(ch)],capture_output=True); return p.returncode,p.stdout,p.stderr
raw=gzip.open('/root/w/silesia.gz').read(40<<20)
os.makedirs('/root/w/fz',exist_ok=True)
def case(i):
    r=random.Random(i); parts=[]
    for _ in range(r.choice([1,1,1,2,5])):
        n=r.choice([0,100,70000,400000,1500000]); o=r.randrange(len(raw)-n)
        d=zlib.compressobj(r.choice([0,1,6,9]),8,31,r.choice([1,8,9])); parts.append(d.compress(raw[o:o+n])+d.flush())
    g=bytearray(b''.join(parts)); kind=i%3
    if kind==1: g[r.randrange(10,len(g))]^=1<<r.randrange(8)
    if kind==2: g=g[:r.randrange(len(g))]
    f=f'/root/w/fz/{i}.gz'; open(f,'wb').write(g); out=[]
    ch=r.choice([4096,16384,65536,262144]); t,k=r.choice([(2,'0-1'),(3,'1-3'),(4,'0-3'),(10,'0-3')])
    for m in ('outs','outf'):
        b=run('B',f,m,t,k,ch)
        for v in ('C','A2'):
            x=run(v,f,m,t,k,ch)
            same = (b[0],b[2])==(x[0],x[2]) and (b[1]==x[1] or (kind and m=='outs' and (b[1].startswith(x[1]) or x[1].startswith(b[1]))))
            if not same: out.append((i,v,m,t,ch,kind,b[2][:80],x[2][:80],len(b[1]),len(x[1])))
    os.remove(f); return out
with ThreadPoolExecutor(4) as p: res=[x for l in p.map(case,range(900)) for x in l]
print('cases 900 x2 contracts x2 arms, differing:',len(res)); [print(x) for x in res[:15]]
