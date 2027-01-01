import subprocess,time,os,math
med=lambda x:sorted(x)[len(x)//2]
for f in('silesia','wd-256.json'):
  r={'base':[],'cand':[],'AA':[]}
  for i in range(31):
    for v in(('base','cand','AA') if i%2 else('AA','cand','base')):
      fd=os.open(f'/root/w/corpus/{f}.gz',os.O_RDONLY);os.posix_fadvise(fd,0,0,os.POSIX_FADV_DONTNEED);os.close(fd)
      s=time.perf_counter();subprocess.run([f'/root/w/t/{v.replace("AA","base")}/release/upigz','-p','4',f'/root/w/corpus/{f}.gz'],stdout=subprocess.DEVNULL,check=True);r[v].append((time.perf_counter()-s)*1e3)
  for v in('cand','AA'):
    l=[math.log(a/b) for a,b in zip(r[v][1:],r['base'][1:])];m=sum(l)/30;sd=(sum((x-m)**2 for x in l)/29)**.5;h=2.05*sd/30**.5
    print('cold',f,v,round(med(r['base']),1),round(med(r[v]),1),'%.3f [%.3f,%.3f]'%(math.exp(m),math.exp(m-h),math.exp(m+h)))
