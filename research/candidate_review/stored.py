import sys,os,random,subprocess,zlib,gzip
sys.path.insert(0,'/root/w/py'); import deflate
R=random.Random(5); d=R.randbytes(40_000_000)
S=open('/root/w/silesia','rb').read(20_000_000)
mix=b''.join(R.randbytes(700_000)+S[i*700000:(i+1)*700000] for i in range(28))
def z(b,l,m=8): c=zlib.compressobj(l,8,31,m); return c.compress(b)+c.flush()
def gz(b): return subprocess.run(['gzip','-6n'],input=b,capture_output=True).stdout
F={'gzip random':gz(d),'zlib0 random':z(d,0),'zlib6 m9 random':z(d,6,9),'libdeflate6 random':deflate.gzip_compress(d,6),'gzip mix':gz(mix),'libdeflate6 mix':deflate.gzip_compress(mix,6),'zlib0 silesia20':z(S,0),'libdeflate mix x2':deflate.gzip_compress(mix,6)+deflate.gzip_compress(S,6)}
for n,g in F.items():
    open('/tmp/st'+str(os.getpid())+'.gz','wb').write(g); want=zlib.crc32(gzip.decompress(g)); o=[]
    for v in sys.argv[1:]:
        for t in (2,10):
            bad=0;e=b''
            for _ in range(1):
                r=subprocess.run([f'/root/w/t/{v}/release/upigz','-p',str(t),'/tmp/st'+str(os.getpid())+'.gz'],capture_output=True)
                if r.returncode or zlib.crc32(r.stdout)!=want: bad+=1; e=r.stderr[-22:] or b'SILENT'
            if bad: o.append(f'{v} t{t} {bad}/3 {e}')
    print(n,len(g),o or 'all ok',flush=True)
