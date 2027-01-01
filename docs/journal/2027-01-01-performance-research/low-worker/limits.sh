v=$1; ok=0; err=0; ab=0
for f in wd-256 silesia m8M; do for m in stream fresh cli; do for l in 120 200 300 400 500 700 1000 2500; do for i in 1 2; do
 if [ $m = cli ]; then (ulimit -v $((l*1024)); exec t/$v/release/upigz -p 2 $f.gz >/dev/null 2>$v.err); r=$?; else (ulimit -v $((l*1024)); exec drv/$v/tv/ship/drv /root/w/$f.gz $m 2 >/dev/null 2>$v.err); r=$?; fi
 if [ $r = 0 ]; then ok=$((ok+1)); elif grep -qiE "OutOfMemory|out of memory|cannot allocate" $v.err && [ $r -lt 128 ]; then err=$((err+1)); else ab=$((ab+1)); echo "$v $f $m $l rc=$r $(head -c 200 $v.err)"; fi
done; done; done; done; echo "$v decoded $ok clean-oom $err other $ab"
