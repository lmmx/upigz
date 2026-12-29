#!/usr/bin/env bash
# From the source checkout with Rust 1.99.1 and the pinned dependencies
# in the local cache. Supply a new absolute output directory.
set -euo pipefail
out=${1:?directory}
[[ "$out" == /* ]] || { echo "Supply a new absolute path" >&2; exit 2; }
mkdir "$out"
P=research/m3a_repaired
m=$P/Cargo.toml
base=fb898e19659262cd5211a8b9c82a7a3371572540
git rev-parse HEAD "HEAD:$P" >"$out/commits.txt"
git diff --exit-code HEAD -- "$P" .cargo rust-toolchain.toml
git diff --exit-code "$base" -- research/integration_candidate "$P"/src/{stream,tables,tokens}.rs \
    bench/physical bench/physical_w5 bench/physical_m3a .just/i9-m3a.just \
    bench/i9-m3a.frozen bench/i9-m3a-digest.sh
rustc -vV | tee "$out/toolchain.txt"
cargo fmt --manifest-path "$m" --check
test "$(bash bench/i9-m3a-digest.sh)" = "$(awk '$1 == "machinery" {print $2}' bench/i9-m3a.frozen)"
cargo build --release --locked --offline >"$out/root-build.txt" 2>&1
target/release/upigz spectest 50 >"$out/spec.txt" 2>&1
tail -4 "$out/spec.txt"
for mode in release checked; do
  flags="-C target-cpu=x86-64-v3"; cases=1000; seed=1
  if [[ "$mode" == checked ]]; then flags+=" -C debug-assertions -C overflow-checks"; cases=500; seed=2911; fi
  echo "$mode $flags M3A_CASES=$cases M3A_SEED=$seed"
  RUSTFLAGS="$flags" M3A_CASES="$cases" M3A_SEED="$seed" cargo test --release --locked --offline --manifest-path "$m" -- --show-output >"$out/$mode.log" 2>&1 || { tail -28 "$out/$mode.log"; exit 1; }
  grep -E 'valid,|refused|test result:' "$out/$mode.log"
done
mkdir "$out/baseline"
git archive "$base" .cargo rust-toolchain.toml research/integration_candidate "$P" | tar -xf - -C "$out/baseline"
cargo clippy --all-targets --locked --offline --manifest-path "$out/baseline/$m" --message-format=json >"$out/base.jsonl" 2>"$out/base.txt"
cargo clippy --all-targets --locked --offline --manifest-path "$m" --message-format=json >"$out/current.jsonl" 2>"$out/current.txt"
python3 - "$out" <<'PY'
import collections,json,sys,pathlib
out=pathlib.Path(sys.argv[1])
def lints(key):
    codes=collections.Counter()
    for r in map(json.loads,(out/(key+'.jsonl')).read_text().splitlines()):
        if r["reason"]=="compiler-message":
            msg=r["message"]
            if msg["level"]=="warning":
                codes[(msg["code"]["code"] if msg["code"] else '-',msg["message"])]+=1
    (out/(key+'.warnings')).write_text(''.join(f'{n} {code} {msg}\n' for (code,msg),n in sorted(codes.items())))
    return codes
orig=lints("base")
now=lints("current")
print(f'Clippy diagnostics, base {sum(orig.values())}, selected {sum(now.values())}')
if now-orig: raise SystemExit(f'additional warnings {now-orig}')
PY
