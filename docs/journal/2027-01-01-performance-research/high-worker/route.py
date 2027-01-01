import subprocess,re,hashlib,collections
S='LD_PRELOAD=/root/w/cpus20.so'
def threads(v,p,shim,f='wd-256'):
    e=['env']+([S] if shim else [])
    r=subprocess.run(['strace','-f','-qq','-e','trace=clone3,clone','-o','/tmp/st']+e+[f'/root/w/t/{v}/release/upigz','-c','-p',str(p),f'/root/w/{f}.gz'],stdout=subprocess.PIPE)
    return sum('CLONE_THREAD' in l and '= ' in l for l in open('/tmp/st')),hashlib.sha256(r.stdout).hexdigest()[:12],r.returncode
print('threads started (finder + pipeline), digest, exit')
for shim in (1,0):
    for v,p in (('R',20),('R',19),('H',20),('H',19),('H',16),('R',16),('H',24),('R',24)):
        print('20 processors' if shim else '4 processors ',v,p,threads(v,p,shim))
