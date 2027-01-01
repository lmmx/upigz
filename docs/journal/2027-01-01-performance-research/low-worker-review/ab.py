import subprocess,time,sys,math
P=int(sys.argv[1]);med=lambda x:sorted(x)[len(x)//2]
V=sys.argv[2].split(',')
for c in sys.argv[3:]:
  f,t=c.split(':');r={v:[] for v in V}
  for i in range(P+1):
    for v in(V if i%2 else V[::-1]):
      s=time.perf_counter();subprocess.run([f'/root/w/t/{v}/release/upigz','-p',t,f'/root/w/corpus/{f}.gz'],stdout=subprocess.DEVNULL,check=True);w=time.perf_counter()-s
      if i:r[v].append(w*1e3)
  for v in V[1:]:
    l=[math.log(a/b) for a,b in zip(r[v],r[V[0]])];m=sum(l)/P;h=2.15*(sum((x-m)**2 for x in l)/(P-1)/P)**.5
    print(c,V[0],round(med(r[V[0]]),1),v,round(med(r[v]),1),'%.3f [%.3f,%.3f]'%(math.exp(m),math.exp(m-h),math.exp(m+h)),flush=True)
