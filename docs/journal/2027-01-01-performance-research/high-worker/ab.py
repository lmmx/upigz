# ab3.py PAIRS cells...  cell=file:mode:threads:mask ; arms B, b (B again, the control), C, A2, in rotating order
import sys,subprocess,math,os,json,random
P=int(sys.argv[1]); arms=['B','b','C','A2']
def one(v,f,m,t,k):
    v={'b':'B'}.get(v,v)
    p=subprocess.Popen(['taskset','-c',k,f'/root/w/drv/{v}/target/release/drv',f'/root/w/{f}.gz',m,t],stdout=subprocess.PIPE)
    o=p.stdout.read();_,st,ru=os.wait4(p.pid,0);assert st==0
    return int(o)/1e6,(ru.ru_utime+ru.ru_stime)*1e3,ru.ru_maxrss/1024
med=lambda x:sorted(x)[len(x)//2]
T={12:2.201,16:2.131,24:2.069,40:2.023}
C=[c.split(':') for c in sys.argv[2:]];R={tuple(c):[] for c in C}
random.seed(7)
for i in range(P+1):
    for c in C:
        o=arms[:]; 
        if i%2==0: random.shuffle(o); last=o
        else: o=last[::-1]
        r={v:one(v,*c) for v in o}
        if i: R[tuple(c)].append(r)
def ci(x,a,b):
    l=[math.log(r[b][0]/r[a][0]) for r in x];m=sum(l)/len(l);h=T[len(l)]*(sum((y-m)**2 for y in l)/(len(l)-1)/len(l))**.5
    return f"{math.exp(m):.3f} [{math.exp(m-h):.3f},{math.exp(m+h):.3f}] cpu {med([r[b][1]/r[a][1] for r in x]):.3f} rss {med([r[b][2]/r[a][2] for r in x]):.3f}"
for c,x in R.items():
    print(':'.join(c),f"B {med([r['B'][0] for r in x]):.1f}ms")
    for a,b in (('B','b'),('B','C'),('B','A2'),('C','A2')): print(f"   {a}->{b:3s}",ci(x,a,b))
open('/root/w/ab.jsonl','a').write(''.join(json.dumps([c,x])+'\n' for c,x in R.items()))
