# Local machinery check of the held fresh-only proposal

[Source 2e34f3b](https://github.com/lmmx/upigz/commit/2e34f3b698b51b689b2b57a8cd5640e6f633b26a)
with the [registered inputs and decision](https://github.com/lmmx/upigz/blob/2e34f3b698b51b689b2b57a8cd5640e6f633b26a/docs/journal/2026-12-29-m3a-fresh-qualification.md).
Status **HELD**. The only execution used `just bench-i9-m3a-fresh 1` on the local VM.
No physical attempt, spent marker or release. The two shell renderings in checks
came from `just --dry-run`. The separate identity check without the dry flag
refused with HOLD. The flag check used archived compiler logs and did not
run the original study.

The inherited 58, 29 and 17 tests and the new 8 and 3 tests passed. All 12
exact decodes and 288 measured calls on docs 10T and binary 20T matched
the pinned outputs. There were four warm rounds with 24 discarded calls.
The check completed through the report in 216.57 seconds. **DRY ONLY,
INVALID (A/A)**. Zero of eight copy intervals fit the band. A successful
exit records completion of the dry procedure. No timing decision follows.

## Verify without launching any measured workload

Use the clean source checkout at the linked commit and set H to the
absolute path to this directory in the local evidence checkout. GNU
binutils and the pinned toolchain must be available. The receipt digest is
`cd16dba50bdf4a103f0267f3df36bd55d984ca715ac099e5d27afdda3edb9914`.
Its internal SHA256SUMS digest is
`5c3fd5a9996ec2f883224a3cc08ed2a9c8dd53d34cbbf4e9c12ba6948d1db57a`.

```sh
(cd "$H" && sha256sum -c ../held-dry.sha256)
tmp=$(mktemp -d)
name=20261229T120247Z
tar -xzf "$H/$name.tar.gz" -C "$tmp"
(cd "$tmp/$name" && sha256sum -c SHA256SUMS)
python3 -I bench/physical_fresh/qualification.py replay "$tmp/$name" --dry
tar -xzf "$H/confirm-layouts.tar.gz" -C "$tmp"
cmp "$tmp/validate/inputs.json" "$H/../validate/inputs.json"
python3 -I "$H/layout.py" "$tmp/validate" "$tmp/$name" > "$tmp/layout.json"
diff -u "$H/checks/layout.json" "$tmp/layout.json"
```

[Replay log](checks/replay.txt) includes recomputation with the original
judge. [Layout check](checks/layout.json) compares the independent local
confirmation builds to the recipe's builds. The confirmation archive
contains only the two retained validation executables and their original
inputs.json. Neither needs to be run. The ELF and .text hashes and
absolute .text addresses differ between builds. The .text lengths,
base modulo 32, relative offsets for 135 decoder symbols and the ordered
instruction offsets, lengths and mnemonics for those symbols agree within
each layout. Of 5,467 branches in each layout, 676 in D and 9 in J end
on or cross the 32-byte boundary. This check omits instruction operands,
and does not establish executable identity, identical timings or qualification.
