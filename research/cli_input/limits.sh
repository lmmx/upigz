#!/usr/bin/env bash
# Launches under a limit on address space: how each build ends. limits.sh REPEATS
for v in base cand; do
  ok=0 err=0 abort=0 wrong=0
  for f in wd-256.json silesia; do for p in 4 20; do
    want=$(/root/w/t/base/release/upigz -p 4 /root/w/corpus/$f.gz | cksum)
    for m in 200 260 300 400 500 700 900 1200 1600 2500; do for _ in $(seq "$1"); do
      got=$( (ulimit -v $((m << 10)); exec /root/w/t/$v/release/upigz -p $p /root/w/corpus/$f.gz) 2>/dev/null | cksum; exit "${PIPESTATUS[0]}"); s=$?
      if [ $s = 0 ]; then [ "$got" = "$want" ] && ok=$((ok + 1)) || wrong=$((wrong + 1))
      elif [ $s = 1 ]; then err=$((err + 1)); else abort=$((abort + 1)); fi
    done; done
  done; done
  echo "$v: decoded $ok, clean error $err, aborted $abort, wrong $wrong"
done
