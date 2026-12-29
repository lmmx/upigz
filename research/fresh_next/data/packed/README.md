Rejected N25 variant. Apply variant.patch.gz at the repository root on a
disposable worktree of 579898aefe6eb04764160df9ba8efa4b79487b4e using
`gzip -dc /path/to/variant.patch.gz | git apply -`. The patch preserves
the tests and the separate PO arm. Build fresh_next and cuts separately.
Use the normal work.py procedure with CUTS=160,192,256 on wd8, binary
and heldout-docs. The paired screen uses the unpatched N23 executable as
concrete and this build as packed. A command with no literals uses three
bytes. The flag in bit 23 is clear for a fourth byte holding a nonzero
literal count, or zero for a literal-only command. One byte of padding
per slot allows the final four-byte load.
