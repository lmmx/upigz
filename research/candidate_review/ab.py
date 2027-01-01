# ab.py PAIRS A B cells...   cell = kind:file:mode:threads ; kind r=downstream release, s=ship v3, c=cli
import sys,subprocess,math,time,random,resource,os
P=int(sys.argv[1]);A,B=sys.argv[2:4]
T={**{i:2.2 for i in range(4,31)},}
def one(v,k,f,m,t):
    f=f'/root/w/{f}.gz'
    if k=='c':
        s=time.perf_counter(); p=subprocess.Popen([f'/root/w/t/{v}/release/upigz','-p',t,f],stdout=subprocess.DEVNULL); _,st,ru=os.wait4(p.pid,0); w=time.perf_counter()-s; assert st==0
        return w,ru.ru_utime+ru.ru_stime,ru.ru_maxrss/1024
    p=subprocess.Popen([f'/root/w/drv/{v}/'+('t/release/drv' if k=='r' else 'tv/ship/drv'),f,m,t],stdout=subprocess.PIPE); o=p.stdout.read(); _,st,ru=os.wait4(p.pid,0); assert st==0
    return int(o.split()[0])/1e9,ru.ru_utime+ru.ru_stime,ru.ru_maxrss/1024
med=lambda x:sorted(x)[len(x)//2]
C=[c.split(':') for c in sys.argv[4:]];R={tuple(c):[] for c in C}
for i in range(P+1):
    for c in C:
        o=(A,B) if i%2 else (B,A); r={v:one(v,*c) for v in o}
        if i: R[tuple(c)].append((r[A],r[B]))
for c,x in R.items():
    l=[math.log(b[0]/a[0]) for a,b in x]; m=sum(l)/len(l); sd=(sum((y-m)**2 for y in l)/(len(l)-1))**.5; h=2.1*sd/len(l)**.5
    print(f"{A}->{B} {':'.join(c):24s} {med([a[0] for a,_ in x])*1e3:7.1f}->{med([b[0] for _,b in x])*1e3:7.1f}ms ratio {math.exp(m):.3f} [{math.exp(m-h):.3f},{math.exp(m+h):.3f}] cpu {med([b[1]/a[1] for a,b in x]):.3f} rss {med([a[2] for a,_ in x]):.0f}->{med([b[2] for _,b in x]):.0f}",flush=True)
