import sys,os,random,subprocess,time,zlib,struct,hashlib
sys.path.insert(0,'/root/w/py')
import deflate,zopfli.gzip,gzip
seed=int(sys.argv[1]); end=time.time()+float(sys.argv[2]); R=random.Random(seed)
S=open('/root/w/silesia','rb'); W=open('/root/w/wd-256','rb')
def data():
    k=R.choice('swrbz'); n=int(10**R.uniform(0,6.6))
    if k=='s': S.seek(R.randrange(0,200_000_000)); return S.read(n)
    if k=='w': W.seek(R.randrange(0,260_000_000)); return W.read(n)
    if k=='r': return R.randbytes(n)
    if k=='b': return bytes(R.choices(b'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijkl',k=min(n,1500000)))
    return bytes(n)
def member(d):
    e=R.randrange(6)
    if e==0: return gzip.compress(d,R.randint(0,9),mtime=0)
    if e==1 or (e==2 and len(d)>700000): return deflate.gzip_compress(d,R.choice([1,3,6,9,12]))
    if e==2: return zopfli.gzip.compress(d,numiterations=1)
    c=zlib.compressobj(R.randint(1,9),8,31,R.choice([1,8,9]),R.choice([0,0,1,2,3,4])); o=b''
    if R.random()<.4:
        st=R.choice([5000,100000,700000])
        for i in range(0,len(d),st): o+=c.compress(d[i:i+st])+c.flush(R.choice([zlib.Z_SYNC_FLUSH,zlib.Z_FULL_FLUSH]))
    else: o=c.compress(d)
    return o+c.flush()
V={v:f'/root/w/t/{v}/release/upigz' for v in sys.argv[3].split(',')}
n=bad=0; p=f'/tmp/fz{seed}.gz'; counts={}
def run(v,a):
    r=subprocess.run([V[v] if v!='ref' else '/root/w/t/base/release/upigz',*a,p],capture_output=True,timeout=60); return r.returncode,hashlib.sha256(r.stdout).digest() if r.returncode==0 else None,len(r.stdout) if r.returncode==0 else None,r.stderr
while time.time()<end:
    k=R.choice([1,1,2,2,3,5,30]); raw=[data() if k<30 else data()[:60000] for _ in range(k)]
    g=b''.join(map(member,raw)); mut=R.random()<.35
    if mut:
        g=bytearray(g)
        m=R.randrange(3)
        if m==0: g=g[:R.randrange(len(g))]
        elif m==1:
            i=R.randrange(len(g)); g[i]^=1<<R.randrange(8)
        else: g+=R.randbytes(R.randint(1,40))
    open(p,'wb').write(g); n+=1
    ref=run('ref',['-p','1'])
    if not mut: assert ref[0]==0 and ref[1]==hashlib.sha256(b''.join(raw)).digest()
    for v in V:
        t=R.choice([2,3,4,10,20]); a=['-p',str(t)]
        if R.random()<.4: a+=['--chunk-kib',str(R.choice([16,64,256,1024]))]
        try: r=run(v,a)
        except subprocess.TimeoutExpired: r=('HANG',)
        b=run('ref',a)
        if r!=b:
            counts[v]=counts.get(v,0)+1
            if counts[v]<=3: os.makedirs('/root/w/fail',exist_ok=True); q=f'/root/w/fail/{v}-{seed}-{n}.gz'; open(q,'wb').write(g); print(v,a,'mut' if mut else 'VALID',q,len(g),'got',r[0],r[2:] ,'want',b[0],b[2:],flush=True)
print(seed,n,'files',counts)
