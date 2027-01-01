# every 4 MiB of address space near the edge: does the new one fail where 0.1.6 doesn't?
B=/root/w/atk/target/release/drv; f=/root/w/corpus/$1.gz
for m in stream fresh; do for t in 2 4; do for l in $(seq $2 $4 $3); do
 for v in base lead; do r=$( (ulimit -v $((l<<10)); timeout 30 $B $v $f $m $t 2>&1); echo "rc$?"); eval "$v=\$(echo \$r)"; done
 [ "$base" = "$lead" ] || echo "$1 $m -p$t $l MiB: base[$base] lead[$lead]"
done; done; done; echo "$1 done"
