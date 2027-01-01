import subprocess,time,math,os,sys
def one(v,f,p):
    s=time.perf_counter();q=subprocess.Popen([f'/root/w/t/{v}/release/upigz','-p',p,f'/root/w/{f}.gz'],stdout=subprocess.DEVNULL);_,st,ru=os.wait4(q.pid,0);assert st==0;return time.perf_counter()-s,ru.ru_maxrss
for f,p in (('wd-256','4'),('silesia','4'),('m64k','4'),('wd-256','2'),('wd-256','1')):
    L=[];M=[]
    for i in range(25):
        r={v:one(v,f,p) for v in (('R','Q') if i%2 else ('Q','R'))}
        if i:L.append(math.log(r['Q'][0]/r['R'][0]));M.append(r['Q'][1]/r['R'][1])
    m=sum(L)/24;h=2.069*(sum((x-m)**2 for x in L)/23/24)**.5
    print(f,p,f"{math.exp(m):.3f} [{math.exp(m-h):.3f},{math.exp(m+h):.3f}] rss {sorted(M)[12]:.3f}",flush=True)
