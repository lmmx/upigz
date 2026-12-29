# First checks on the selection, 5769a8e

`bash bench/fresh_climb/verify.sh NEW_DIR` ran through both test suites
but returned 1 after finding one new Clippy warning in the stored-block
test. The candidate code outside the test module is unchanged in d7a5afc.
Verification and all subsequent timings use the latter revision. No
confirmation was started before this test-only correction.

Also checked all twenty uninstrumented exploration binaries retained
locally with the original branch-counting routine after pricing. The
script first uses the same symbols as #34 and then includes the extra
local crate aliases. Every layout pair has identical branch counts in
each scope and J has at most D/20 crossings, with D positive.

    python3 -I check_layouts.py /path/to/builds r1 r2 r3 r4 r5 r6 r7 r8 r9 r9b

Run the script from the experiment checkout with the retained D and J
executables under each named directory and its inputs.json alongside.
The records branch archives their build logs and digests. They are not
part of the original experiment or the held workstation proposal.
