set -eu
uname -srm
rustc -vV
cargo -V
gcc --version | head -1
ldd --version | head -1
gzip --version | head -1
python3 -V
grep 'model name' /proc/cpuinfo | head -1
grep Cpus_allowed_list /proc/self/status
for f in /sys/fs/cgroup/{cpu.max,memory.max} /sys/kernel/mm/transparent_hugepage/enabled; do
    printf '%s ' "$f"
    cat "$f"
done
getconf PAGESIZE
git rev-parse v0.1.5^{} v0.1.5:src v0.1.5:Cargo.lock
