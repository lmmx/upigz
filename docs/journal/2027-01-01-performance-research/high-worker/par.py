# exactness: every arm, file, contract, worker count, affinity; then damaged and small files against B
import subprocess,hashlib,itertools,random,os,sys,zlib,gzip
from concurrent.futures import ThreadPoolExecutor as P
def run(v,f,m,t,mask='0-3',chunk=None):
    c=['taskset','-c',mask,f'/root/w/drv/{v}/target/release/drv',f,m,str(t)]+([str(chunk)] if chunk else [])
    p=subprocess.run(c,capture_output=True); return p.returncode,hashlib.sha256(p.stdout).hexdigest(),p.stderr[:200]
bad=0;n=0
for f in ['wd-256','silesia','binary','source']:
    want=hashlib.sha256(subprocess.run(['gzip','-dc',f'/root/w/{f}.gz'],capture_output=True).stdout).hexdigest()
    for v,m in itertools.product(['C','A2'],['outs','outf']):
        for t,k in [(2,'0-1'),(3,'0-2'),(4,'0-3'),(10,'0-3'),(20,'0-3')]:
            r=run(v,f'/root/w/{f}.gz',m,t,k); n+=1
            if r[0] or r[1]!=want: bad+=1; print('BAD',v,f,m,t,r)
print('whole files',n,'bad',bad,flush=True)
