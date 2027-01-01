set -eu
for i in 1 2 3 4 5 6 7 8; do
  for w in 4 1 10; do
    for n in 96 256; do
      target/owned/pages "$n" "$w"
    done
  done
done
