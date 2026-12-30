#!/usr/bin/env bash
# silesia.sh URL WORK DEST.gz GZIP: the Silesia corpus as one tar, one gzip member, the same bytes every time.
set -euo pipefail
export LC_ALL=C
curl -sSfL --retry 3 --connect-timeout 30 --speed-limit 1000 --speed-time 60 "$1" -o "$2/silesia.zip"
echo "0626e25f45c0ffb5dc801f13b7c82a3b75743ba07e3a71835a41e3d9f63c77af  $2/silesia.zip" | sha256sum -c --quiet
mkdir "$2/files"
python3 -I -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$2/silesia.zip" "$2/files"
cd "$2/files"
# (the glob's order, fixed by LC_ALL, is the tar's)
tar --format=ustar --mtime=@0 --owner=0 --group=0 --numeric-owner --mode=0644 -cf ../silesia.tar -- *
"$4" -6 -n -c ../silesia.tar > "$3"
