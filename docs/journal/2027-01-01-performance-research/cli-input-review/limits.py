# address-space limits: launches that fail, 0.1.6 (R) and 107 (Q)
import subprocess,collections
from concurrent.futures import ThreadPoolExecutor
S='LD_PRELOAD=/root/w/cpus20.so'
cases={'64k members':'-c -p P /root/w/m64k.gz','64k members then wd-256':'-c -p P /root/w/m64k.gz /root/w/wd-256.gz','binary':'-c -p P /root/w/binary.gz','one chunk':'-c -p P --chunk-kib 100000 /root/w/wd-256.gz'}
def go(a):
    c,p,mb,v,i=a
    r=subprocess.run(['bash','-c',f'ulimit -v {mb*1024}; {S} exec /root/w/t/{v}/release/upigz {cases[c].replace("P",str(p),1)} >/dev/null'],capture_output=True)
    return (c,p,mb,v),(0 if r.returncode==0 else r.stderr.decode().strip()[-60:] or r.returncode)
J=[(c,p,mb,v,i) for c in cases for p in (4,20) for mb in (60,80,100,120,140,170,200,300,450,600,800,1000) for v in 'RQ' for i in range(4)]
with ThreadPoolExecutor(4) as e:R=list(e.map(go,J))
T=collections.defaultdict(list)
for k,o in R:T[k].append(o)
for (c,p,mb,v),o in sorted(T.items()):
    if v=='R':
        q=T[(c,p,mb,'Q')]
        if any(o) or any(q): print(c,p,mb,'0.1.6 fails',sum(map(bool,o)),'| 107 fails',sum(map(bool,q)),set(o+q)-{0})
print('launches',len(R))
