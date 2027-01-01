# shared position, as on macOS: what is decoded, and what is left for the next reader
import subprocess,hashlib
a=open('/root/w/binary.gz','rb').read();s=open('/root/w/source.gz','rb').read()
open('/root/w/two.bin','wb').write(s+a)
E="LD_PRELOAD=/root/w/inj.so DUPSTDIN=1"
for name,c in {'after a member':f'(head -c {len(s)} >/dev/null; {E} X -c -p4 /dev/stdin) < /root/w/two.bin','then cat':f'({E} X -p4 -c /dev/stdin; cat) < /root/w/two.bin','named twice':f'{E} X -c -p4 /dev/stdin /dev/stdin < /root/w/two.bin','one worker':f'({E} X -p1 -c /dev/stdin; cat) < /root/w/two.bin'}.items():
    r=[]
    for v in 'RQ':
        p=subprocess.run(['bash','-c',c.replace(' X ',f' /root/w/t/{v}/release/upigz ')],capture_output=True);r.append((p.returncode,hashlib.sha256(p.stdout).hexdigest()[:10],len(p.stdout),p.stderr[-80:]))
    print(name,'same' if r[0]==r[1] else 'DIFF',r)
