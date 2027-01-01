import subprocess,os
M=1<<20
cfg={'whole':(1<<40,1<<40),'4-32':(4*M,32*M),'4-16':(4*M,16*M),'8-16':(8*M,16*M),'2-64':(2*M,64*M)}
for f in('wd-256.json','silesia'):
  for t,c in((2,1024),(4,1024),(4,256),(10,256)):
    R={k:[] for k in cfg}
    for i in range(9):
      ks=list(cfg); ks=ks[i%5:]+ks[:i%5]
      for k in ks:
        e=dict(os.environ,W0=str(cfg[k][0]),W1=str(cfg[k][1]))
        R[k].append(list(map(int,subprocess.check_output(['/root/w/t/probe/release/examples/drv',f'/root/w/corpus/{f}.gz',str(t),str(c)],env=e).split())))
    med=lambda x:sorted(x)[len(x)//2]/1000
    print(f,t,c,' '.join(f"{k}: read {med([r[0] for r in v]):.0f} str {med([r[1] for r in v]):.1f} find {med([r[2] for r in v]):.1f} |" for k,v in R.items()),flush=True)
