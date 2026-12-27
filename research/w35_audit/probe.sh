#!/bin/sh
set -eu
cd "$(git rev-parse --show-toplevel)"
rev=cc8d264347bedfdbda8453a08cd823c16d9fecdf
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git archive "$rev" research/integration_candidate/src research/integration_candidate/Cargo.toml \
  research/w5_candidate/src research/w5_candidate/Cargo.toml research/w5_candidate/Cargo.lock > "$tmp/pin.tar"
tar -xf "$tmp/pin.tar" -C "$tmp"
pkg="$tmp/research/w5_candidate"
mkdir -p "$pkg/examples"
cp research/w35_audit/probe.rs "$pkg/examples/audit.rs"
python3 research/w35_audit/witnesses.py "$pkg" >/dev/null
cd "$pkg"
cargo run --quiet --locked --example audit -- empty.gz incomplete.gz below.gz threshold.gz fake_header.gz bad_crc.gz
