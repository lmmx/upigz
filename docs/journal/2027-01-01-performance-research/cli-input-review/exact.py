import subprocess,hashlib,os
Q='/root/w/t/Q/release/upigz';R='/root/w/t/R/release/upigz'
def sh(c,**e):
    p=subprocess.run(['bash','-c',c],capture_output=True,env={**os.environ,**e});return p.returncode,hashlib.sha256(p.stdout).hexdigest()[:12],len(p.stdout),p.stderr.decode()[-150:]
bad=0;n=0
for f in ['binary','wd-256','silesia','m64k']:
    b=sh(f'{R} -c -p4 /root/w/{f}.gz')
    for inj in ['','short','eintr','eio','eof']:
        for p in (2,4,20):
            r=sh(f'LD_PRELOAD=/root/w/inj.so {Q} -c -p{p} /root/w/{f}.gz',**({'INJ':inj} if inj else {}));n+=1
            if r!=b: bad+=1;print('DIFF',f,inj,p,r,b)
    for form in ['cat F | X -c -p4','X -c -p4 < F','X -c -p4 /dev/stdin < F','cat F | X -c -p4 /dev/stdin','X -c -p4 <(cat F)','X -c -p4 F F']:
        g=form.replace('F','/root/w/%s.gz'%f);a=sh(g.replace('X',R));c=sh(g.replace('X',Q));n+=1
        if a!=c: bad+=1;print('DIFF',form,f,a,c)
print('runs',n,'differing',bad)
# a file opened at an offset it shares (macOS and BSD: /dev/stdin and /dev/fd/N are a dup)
open('/root/w/pre.bin','wb').write(b'junkjunk'+open('/root/w/binary.gz','rb').read())
for v,x in (('0.1.6',R),('107',Q)):
    print(v,sh(f'(head -c 8 >/dev/null; LD_PRELOAD=/root/w/inj.so DUPSTDIN=1 {x} -c -p4 /dev/stdin) < /root/w/pre.bin'))
