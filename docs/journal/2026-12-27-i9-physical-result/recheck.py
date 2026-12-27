# The independent recalculation behind ../2026-12-27-i9-physical-result.md, as it was run.
# Usage: python3 -I recheck.py RUN_DIR OUT.csv (RUN_DIR is run/ of the unpacked bundle).
import json,math,statistics as S,collections,csv,sys
R=sys.argv[1].rstrip('/')+'/'
rep=json.load(open(R+'report.json')); plan=json.load(open(R+'plan.json'))
rows=[json.loads(l) for l in open(R+'samples.jsonl')]
by=collections.defaultdict(lambda:collections.defaultdict(dict))
for r in rows: by[r['panel']][(r['batch'],r['round'])][r['arm']]=r
def val(r,m):
    a=S.mean(r["api_ms"]); return a+(r['drop_ms'] if m=='drop_inc' else 0)
T={}
def tq(df):
    # 97.5% t quantile by bisection on numeric integral
    if df in T:return T[df]
    c=math.exp(math.lgamma((df+1)/2)-math.lgamma(df/2))/math.sqrt(df*math.pi)
    def cdf(x,n=2000):
        h=x/n;f=lambda t:c*(1+t*t/df)**(-(df+1)/2)
        return .5+h/3*(f(0)+f(x)+4*sum(f((2*i+1)*h) for i in range(n//2))+2*sum(f(2*i*h) for i in range(1,n//2)))
    lo,hi=1,13
    for _ in range(40):
        m=(lo+hi)/2
        if cdf(m)<.975: lo=m
        else: hi=m
    T[df]=lo;return lo
def ci(x):
    m=S.mean(x);h=tq(len(x)-1)*S.stdev(x)/math.sqrt(len(x));return [math.exp(v) for v in(m,m-h,m+h)]
out=[];worst=[]
for p,rs in by.items():
    st=p.startswith('stream')
    for m in (['api'] if st else ['api','drop_inc']):
        keys=sorted(rs); assert all(len(rs[k])==6 for k in keys)
        rec={'panel':p,'measure':m,'rounds':len(keys),'batches':len({k[0] for k in keys})}
        for l in 'DJ':
            aa=[math.log(val(rs[k]['cand-'+l],m)/val(rs[k]['same-'+l],m)) for k in keys]
            cyc=[S.mean(aa[i:i+6]) for i in range(0,len(aa),6)]
            c=ci(cyc); rec['aa_'+l]=c; worst.append((max(abs(c[1]-1),abs(c[2]-1)),p,m,l,c))
            r=[math.log(val(rs[k]['cand-'+l],m)/val(rs[k]['ctrl-'+l],m)) for k in keys]
            rec['ratio_'+l]=math.exp(S.mean(r))
        def comp(a,b):
            x=[S.mean(math.log(val(rs[k]['%s-%s'%(a,l)],m)/val(rs[k]['%s-%s'%(b,l)],m)) for l in 'DJ') for k in keys]
            D=[math.log(val(rs[k][a+'-D'],m)/val(rs[k][b+'-D'],m)) for k in keys]
            cyc=[S.mean(D[i:i+6]) for i in range(0,len(D),6)]
            bt=[S.mean(D[i:i+24]) for i in range(0,len(D),24)]
            c1=S.mean((cyc[i]-S.mean(cyc))*(cyc[i-1]-S.mean(cyc)) for i in range(1,len(cyc)))/S.variance(cyc)
            return S.stdev(D),S.stdev(cyc),S.stdev(bt)*2/S.stdev(cyc),c1,ci(bt),ci([S.mean(x[i:i+6]) for i in range(0,len(x),6)])
        rec['aa']=comp('cand','same');rec['ab']=comp('cand','ctrl')
        rec['minflt']=[S.median(rs[k][a+'-D']['minflt'][0] for k in keys) for a in('cand','ctrl')]
        for a in('cand','same','ctrl'):
            v=[val(rs[k][a+'-'+l],m) for k in keys for l in 'DJ']
            rec['sd_'+a]=S.stdev([math.log(x) for x in v]); rec['med_'+a]=S.median(v)
        # slow tail: share > 1.15 median (cand), and lag-1 dependence within batch, same-arm next round
        med={x:S.median([val(rs[k][x],m) for k in keys]) for x in ('cand-D','cand-J','same-D','same-J','ctrl-D','ctrl-J')}
        for g in('cand','ctrl'):
            pre=['cand','same'] if g=='cand' else ['ctrl']
            fl=[[val(rs[k][a+'-'+l],m)>1.15*med[a+'-'+l] for k in keys] for a in pre for l in 'DJ']
            n=sum(map(sum,fl));tot=sum(map(len,fl));rec['slow_'+g]=n/tot
            nn=sum(1 for f in fl for i in range(1,len(f)) if f[i] and f[i-1] and keys[i][0]==keys[i-1][0])
            nd=sum(1 for f in fl for i in range(1,len(f)) if f[i-1] and keys[i][0]==keys[i-1][0])
            rec['slow_after_slow_'+g]=nn/nd if nd else None
        rec['rss_ratio']=S.median(rs[k]['cand-D']['rss_kb'] for k in keys)/S.median(rs[k]['ctrl-D']['rss_kb'] for k in keys)
        out.append(rec)
worst.sort(reverse=True)
print('worst A/A');[print(w) for w in worst[:6]]
print('intervals',len(worst),'inside',sum(w[0]<.05 for w in worst), 'excluding 1', sum(not(w[4][1]<=1<=w[4][2]) for w in worst))
print('max rss ratio',max((r['rss_ratio'],r['panel']) for r in out))
for r in out:
    if r['slow_cand']>.02 or r['slow_ctrl']>.02 or 'stream-wd-64' in r['panel']:
        print(r['panel'],r['measure'],{k:(round(v,3) if v is not None else v) for k,v in r.items() if k.startswith(('slow','sd','ratio'))})
with open(sys.argv[2],'w',newline='') as f:
    w=csv.writer(f,lineterminator='\n');w.writerow('panel measure rounds batches cand_ms ctrl_ms ratio_D ratio_J sd_cand sd_same sd_ctrl slow_cand slow_ctrl aa_D_lo aa_D_hi aa_J_lo aa_J_hi rss_ratio aa_round_sd aa_cycle_sd ab_round_sd ab_cycle_sd'.split())
    for r in sorted(out,key=lambda r:(r['panel'],r['measure'])):
        w.writerow([r['panel'],r['measure'],r['rounds'],r['batches']]+['%.4f'%r[k] for k in('med_cand','med_ctrl','ratio_D','ratio_J','sd_cand','sd_same','sd_ctrl','slow_cand','slow_ctrl')]+['%.4f'%x for x in r['aa_D'][1:]+r['aa_J'][1:]]+['%.4f'%r['rss_ratio']]+['%.4f'%x for x in r['aa'][:2]+r['ab'][:2]])
b=[json.loads(l) for l in open(R+'batches.jsonl')]
print(b[0].keys()); print(json.dumps(rep['cells'])[:900])

print('--- batch',[ (n,min(v),S.median(v),max(v)) for n,v in (('aa batch/cycle sd x2',[r['aa'][2] for r in out]),('ab',[r['ab'][2] for r in out]),('aa lag1',[r['aa'][3] for r in out]),('ab lag1',[r['ab'][3] for r in out]),('aa cyc sd',[r['aa'][1] for r in out]))])
bw=[(max(abs(r['aa'][4][1]-1),abs(r['aa'][4][2]-1)),r['panel'],r['measure'],r['batches']) for r in out];bw.sort(reverse=True);print('batch-level D aa outside 5%',sum(b[0]>.05 for b in bw),bw[:4])
C={(c['mode'],c['how'],c['corpus'],c['threads'],c['metric']):c for c in rep['cells']}
d=0
P={p['name'] if 'name' in p else i:p for i,p in enumerate(plan.get('panels',[]))}
print(len(C),list(C)[:2],[k for k in list(C) if k[0]!='oneshot'][:1])
for r in out:
    f=r['panel'].split('-'); mode=f[0]; th=int(f[-1]); cor='-'.join(f[2:-1])
    c=[v for k,v in C.items() if k[0]==mode and k[2]==cor and k[3]==th and k[4]==r['measure'] and (mode=='stream' or k[1]==f[1])]
    assert len(c)==1,(r['panel'],len(c)); c=c[0]
    for l in 'DJ':
        d=max([d,abs(c['ab'][l][0]-r['ratio_'+l])]+[abs(x-y) for x,y in zip(c['aa'][l],r['aa_'+l])])
    d=max([d]+[abs(x-y) for x,y in zip(c['ab']['pooled'],r['ab'][5])])
print('largest difference from the scorer',d)
for r in out:
    if r['measure']=='api' and any(x in r['panel'] for x in('source-4','binary-4')):print(r['panel'],r['minflt'],r['med_cand'],r['med_ctrl'])
print('throttle by batch',sorted({b['core_throttles'] if not isinstance(b['core_throttles'],list) else sum(b['core_throttles']) for b in b})[:3], b[0]['core_throttles'],b[-1]['core_throttles'], 'temps', max(x['package_c'] for x in b), S.median(x['package_c'] for x in b))
import itertools
prev=None;h=collections.Counter()
for x in b:
    t=x['core_throttles'];t=sum(t) if isinstance(t,list) else t
    if prev is not None and t>prev[0]:h[prev[1]]+=t-prev[0]
    prev=(t,x['panel'])
print(h)
