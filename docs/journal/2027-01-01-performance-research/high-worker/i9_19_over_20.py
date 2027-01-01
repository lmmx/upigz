# i9, streaming/cli 19 against 20 workers, same batch of the evidence run: paired by round
import json,math,statistics as S
D='/root/w/ev/i9-compete-0-1-5/20261231T232454Z/'
for f in ['wd-256','wd-race','silesia']:
  for c in ['stream','cli']:
    R={}
    for l in open(D+f'{f}-{c}.jsonl').read().splitlines()[1:]:
        r=json.loads(l)
        if isinstance(r,list) and len(r)>5 and r[2]=='upigz' and r[1]==c: R.setdefault(r[3],{}).setdefault(r[0],[]).append(r[4])
    for a,b in ((20,19),(19,18),(17,16)):
        k=sorted(set(R.get(a,{}))&set(R.get(b,{})))
        d=[math.log(S.mean(R[b][i])/S.mean(R[a][i])) for i in k]
        m=S.mean(d);h=2.02*S.stdev(d)/len(d)**.5
        print(f,c,f"{b} over {a}",len(k),f"{math.exp(m):.4f} [{math.exp(m-h):.4f},{math.exp(m+h):.4f}]")
