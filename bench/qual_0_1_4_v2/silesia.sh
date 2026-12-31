#!/usr/bin/env bash
# Build the Silesia corpus as one reproducible tar and one gzip -6 -n member matching protocol.py.
set -euo pipefail
export LC_ALL=C
url=$1
work=$2
out=$3
curl -sSfL --retry 3 --connect-timeout 30 --speed-limit 1000 --speed-time 60 "$url" -o "$work/silesia.zip"
echo "0626e25f45c0ffb5dc801f13b7c82a3b75743ba07e3a71835a41e3d9f63c77af  $work/silesia.zip" | sha256sum -c --quiet
mkdir "$work/files"
python3 -I -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$work/silesia.zip" "$work/files"
cd "$work/files"
tar --format=ustar --mtime=@0 --owner=0 --group=0 --numeric-owner --mode=0644 -cf ../silesia.tar -- *
gzip -6 -n -c ../silesia.tar > "$out"
