# ab.py PAIRS SECONDS A B cells... ; cell = how:file:threads, how = file | stdin | pipe (output to a pipe)
import sys,subprocess,math,time,os,json
P=int(sys.argv[1]);LIM=float(sys.argv[2]);A,B=sys.argv[3:5]
def one(v,how,f,t):
    f=f'/root/w/corpus/{f}.gz';exe=f'/root/w/t/{v}/release/upigz'
    i=open(f) if how=='stdin' else subprocess.DEVNULL
    o=subprocess.PIPE if how=='pipe' else subprocess.DEVNULL
    s=time.perf_counter();p=subprocess.Popen([exe,'-p',t,'-' if how=='stdin' else f],stdin=i,stdout=o)
    if how=='pipe':
        b=bytearray(1<<20)
        while os.readv(p.stdout.fileno(),[b]):pass
    _,st,ru=os.wait4(p.pid,0);w=time.perf_counter()-s;assert st==0;p.returncode=0
    return w*1e3,(ru.ru_utime+ru.ru_stime)*1e3,ru.ru_maxrss/1024
med=lambda x:sorted(x)[len(x)//2]
def ci(l):
    m=sum(l)/len(l);sd=(sum((y-m)**2 for y in l)/(len(l)-1))**.5;h=2.1*sd/len(l)**.5
    return f"{math.exp(m):.3f} [{math.exp(m-h):.3f},{math.exp(m+h):.3f}]"
for c in sys.argv[5:]:
    a=c.split(':');R=[]
    for i in range(P+1):
        r={}
        for k in((A,B,'AA') if i%2 else ('AA',B,A)): r[k]=one(A if k=='AA' else k,*a)
        if i:R.append(r)
    col=lambda k,j:[r[k][j] for r in R]
    lr=lambda k:[math.log(r[k][0]/r[A][0]) for r in R]
    print(f"{c:22s} {med(col(A,0)):6.1f}->{med(col(B,0)):6.1f}ms {ci(lr(B))} | A/A {ci(lr('AA'))} | cpu {med(col(A,1)):.0f}->{med(col(B,1)):.0f} rss {med(col(A,2)):.1f}->{med(col(B,2)):.1f}",flush=True)
