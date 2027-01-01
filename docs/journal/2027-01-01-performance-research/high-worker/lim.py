# under ulimit -v, seeming 20 processors: 0.1.6 and H at 20 workers, 0.1.6 at 19
import subprocess,collections,hashlib
from concurrent.futures import ThreadPoolExecutor
want=None
def go(a):
    v,p,mb,i=a
    r=subprocess.run(['bash','-c',f'ulimit -v {mb*1024}; LD_PRELOAD=/root/w/cpus20.so exec /root/w/t/{v}/release/upigz -c -p {p} /root/w/binary.gz'],capture_output=True)
    h=hashlib.sha256(r.stdout).hexdigest()
    return (v,p,mb),('ok' if r.returncode==0 and h=='bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6' else f'exit {r.returncode}')
J=[(v,p,mb,i) for mb in (60,100,200,300,500,700,900,1200,1600,2400,3200) for i in range(12) for v,p in (('R',20),('R',19),('H',20))]
with ThreadPoolExecutor(4) as e: R=list(e.map(go,J))
C=collections.defaultdict(collections.Counter)
for k,o in R: C[k][o]+=1
for k in sorted(C): print(k,dict(C[k]))
