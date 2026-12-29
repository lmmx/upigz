# Fresh contiguous output after #37 (2026-12-29)

## Current State

**HOLD for physical use.** [N38 handoff](../../research/fresh_next/HANDOFF.md)
and [all 26 panels](../../research/fresh_next/data/chosen/report.md).
The selected dcee5fd reduces matched full-kernel instructions by about
10% versus the rebuilt original. Native 10/20T CPU and whole lifetime
are higher than W3 at 1 MiB on this four-CPU VM. No i9 speed verdict.
The original #37 stays INVALID and spent. The new protocol is offline.

### N0 — baseline

Resumed 0c10968 through the exact #37 head 6e1f79a. Keep the
[registration](2026-12-28-i9-pay-once-registration.md) and frozen trees unchanged.
The readback on master f20085f records evidence b506ddfc, **INVALID (MACHINERY)**,
61/167 batches, spent. No partial timings inspected, no comparison, no retry.
Calibration at 9d395291 also invalid. No cause inferred. No queue or production work.

[Local lab](../../research/fresh_next/) uses the eight pinned files, the same executable
for all arms, fresh processes and exact bytes before measurement. The 4-CPU quota
cannot answer the 10/20T speed question. In data/base the 64 MiB allocation alone
costs 3 minor faults vs 16,384 touching one byte per page or filling it. Above
ceil(output/4096), original pay-once costs 2,201/3,642 faults at 10/20T. W3 1 MiB
costs 6,301/6,021 and quarter chunks 6,104/6,344. Most output faults are compulsory.
Target transient storage and duplicated constructor stores first.

Selection rule before successors: parity and bounded safe semantics first. Compare
constructor and total Ir, data writes and live token bytes on deterministic cuts,
then fresh API through release faults, HWM and CPU on both Wikidata sizes at
10 and 20 threads. Prefer reduced constructor and total work across sizes with
no material memory increase. Retain tradeoffs and negative arms, check transfer
separately, never choose by VM elapsed time. No physical verdict.

### N1 — transfer the history allocation

In data/move the replay job takes ownership of the previous history. The next
window resolves into a recycled allocation. This removes one 32 KiB copy per
suffix and one permanent buffer. Limit high-thread slots to t instead of t+1/2.
Five process medians put wd-256 excess faults at 2,979/3,865 vs 3,441/4,092
on original pay-once, wd-64 at 1,950/3,384 vs 2,206/3,723. CPU mixed. Keep as
a space improvement only. All 16 release tests pass. The unchanged constructor
costs 7.093 Ir/B and 0.875 Dw/B on wd8 at 256 KiB, full 10.013 and 1.090.
Next isolate the symbolic ring writes without changing replay.

### N2 — reject geometric suffix expansion

Retained in data/tail and this commit. Record commands without ring stores,
expand the last 128 KiB, double on surviving symbolic bytes until concrete
or at the true origin. The substitution is exact because literal values
cannot carry the marker bit. Continuations rebuild the entire dependency
chain. The 16 tests and exact cut checks pass, but long-lived dependencies
force repeated work. Full wd8 at 256 KiB grows from 10.013 to 16.183 Ir/B
and binary from 19.298 to 24.004. CPU also rises on the large inputs.
Next trade a second Huffman traversal for zero retained commands.

### N3 — zero retained commands

data/again and this commit store only bit boundaries, length and final flag.
Replay decodes the exact interval into its disjoint output, using checked
external history and verifying the ending bit and length. All tests pass.
On wd8/256 the constructor drops to 5.710 Ir/B and 0.397 Dw/B, but full work
rises to 10.614 Ir/B vs 10.013. Binary increases from 19.298 to 20.779.
wd-64 excess faults fall to 899/1,464 and wd-256 to 905/1,772. Keep the
memory frontier, reject as speed successor. Next attack stores in the hot
constructor without paying for another entropy decode.

### N4 — reject initialized token cursors

data/index replaces vector pushes with separate logical cursors over
initialized backing stores and counts output on rewind. Exactness passes.
Full wd8/256 rises from 10.013 to 10.891 Ir/B and 1.090 to 1.229 Dw/B.
Binary also regresses. No useful space advantage over N1. Return to N1
and replace whole-window rewinds with circular addressing.

### N5 — circular symbolic history, routing hold

In data/cyclic the 65,536-element circular history copies only the end
overflow. The source of a wrapped match is at least 32 Ki elements ahead of
its destination. After consuming the high span, offset zero supplies the
remainder including any self-overlap. Full wd8/256 falls to 9.837 Ir/B and
1.043 Dw/B, binary 19.138 and 1.993. Exact cuts and corpus bytes pass.
**Hold** the arm. The retained routing-failure.txt shows one failed parallel
path assertion on three embedded headers, after byte equality. The front
can pass the first candidate before the finder publishes. Fix publication
before considering it. No failed sample removed.

### N6 — wait at the earliest legal split

Initialize the direct target to suffix_start_byte in bits. At that boundary
wait for finder publication under the existing predicate and condition
variable. All finders decrement remaining before taking any token slot.
Zero-window plans are already published. This avoids crossing a valid split
on scheduler delay. data/gate contains all eight input screens, 100 separate
exact source checks, 12 fake-header test invocations and a 40,000-step
cyclic overlap model. All pass. Keep gate and cyclic history together.

### N7 — group literal writes

Group two or three consecutive literals into a single extend and a single
ring slice. data/group passes the full suite. Against N5/6, wd8/256 full
Ir/B improves slightly to 9.753 but Dw/B rises to 1.093. Binary at 19.164
and 2.101 loses both. Reject. Branch simulation is now recorded too. Next
isolate a simpler circular copy at fixed width on N6.

### N8 — reject unconditional 16-symbol lanes

data/lane uses sequential AVX2-width slices at distance >=16. It lowers
wd8/256 full writes to 0.960 references/B but raises work to 10.355 Ir/B
and conditional misses from 0.086 to 0.095/B. Binary loses too. Keep the
fallback-sensitive copy in N6. Try eliminating the per-symbol output
counter and making the cyclic extent static.

### N9 — count laps, fix the ring extent

data/lap keeps the cyclic extent in the type and derives output from
lap base plus cursor. Folding subtracts 65,536 from the cursor and adds it
to the base modulo usize. The initial history cancels at publication.
At wd8/256 constructor 6.582 Ir/B vs 7.093, full 9.502 vs 10.013,
full Dw/B 0.942 vs 1.090. Binary full falls to 18.500 from 19.298.
Keep. Next replace the pending literal counter with an offset difference.

### N10 — use the literal append offset

data/offset derives pending run length from a cursor difference, with the
same continuation and long-run flushing rules. Full wd8/256 goes to
9.106 Ir/B, binary to 17.791. Constructor 6.186 and 12.187 respectively.
Dw slightly above N9, both still below original. Keep. Next sweep smaller
compressed cuts, requiring full Ir/B within 3% of this arm at the existing
geometry, no byte, route or spill errors, enough slots for t, then prefer
lower excess faults without a material (>5%) CPU increase across both
Wikidata sizes. Keep transfer data separate.

### N11 — size and retention frontier

Verified archive SHA-256, absence of complete.txt and #37 pins in
data/spent.json. No sample extraction. data/size contains 32 deterministic
cut processes and the 96–256 KiB high-thread sweep plus unchanged geometry.
192 KiB at 10T and 160 at 20T are the smallest passing both Wikidata CPU
guards and the cut-work guard. wd-256 excess falls from 2,830/3,556 to
1,569/2,809. Slot reservations 4.83/8.14 MB for 60.6/60.7 MB cumulative
suffix tokens. Narrow cuts on heldout-docs 10T and binary 20T cost CPU.
For the next screen bound inflated work per slot only on higher expansion
(hint >=4x compressed span), keep prior cuts elsewhere. Treat the hint as
scheduling only. Recheck both controls, transfer and longer lifetime.

### N12 — combined successor

data/next contains 60 exact preflights, 420 measured decoder calls and 21
output-only probes. All eight files match Python gzip. A separate generated
4 GiB + 123 single member passes at both 10 and 20 threads including real
wrapped ISIZE and hundreds of spill segments. The adaptive geometry uses
only the existing capped hint, never for correctness. Full work on wd8
at 192/160 KiB is 9.113/9.163 Ir/B vs original 9.959/10.013 at wd-256
geometry. Seven-process wd-256 median excess faults 1,574/2,816 vs
3,435/4,118 on pay-once. CPU and wall mixed. No speed claim. Check the
whole process next, including scheduling and the alternate controls.

### N13 — real-grid whole-process check

data/whole contains 23 fresh cases with independent byte checks, compressed
strace logs and full-process Cachegrind summaries. wd-256 at 10/20T uses
10.616/10.785 Ir/B vs W3 12.021/12.030 and 1.054/1.070 Dw/B vs
1.988/1.995. One mremap each vs 191/192. At wd-64, compare only with
the two separate W3 controls. The old PO front ran to completion at 10T
under instrumentation and also on binary. Those are route misses, not
usable contrasts. Simulated conditional misses on the new arm rise vs W3
on Wikidata. Next test masked wide copies with a cold overlap path. Require
lower conditional misses without sacrificing the N12 full Ir and Dw gains.

### N14 — mask the non-overlap source

data/masked separates overlap and wraparound from a bounded 16-symbol
copy using the power-of-two ring. At wd8/256 full Bcm/B falls from N12
0.08855 to 0.08500, Dw/B from 0.953 to 0.883, Ir/B 9.106 to 9.139
(still below the original 10.013). Binary improves all three. Keep this
tradeoff. The VM CPU proxy is mixed, notably wd-64 at 20T. Next examine
replay, keeping this constructor fixed. Preserve this point if replay does
not improve total work.

### N15 — reject replay shortcut

data/local specializes short local matches and switches to wide copies
earlier in replay. Full work rises to 9.453 and 18.267 Ir/B on wd8/256
and binary, compared to 9.139 and 17.592 at N14. Keep N14. Check the
selected source with longer runs and actual high-thread process profiles.

### N16 — chosen decoder and full evidence

Restore N14 as next. data/final includes 60 exact preflights, 660 independent
fresh calls, 33 construction probes, 48 fixed-cut and 23 full-process
profiles. Python review_data.py recomputes summary.txt. All candidate
routes keep multiple chunks without spills. The opt-in real wrap test and
a >23-bit literal run ending at maximum distance both pass. Include a
separate hash-checking child for local exactness and future review only.

Across both Wikidata sizes and both thread counts vs W3 1 MiB, simulated
whole-process instructions fall 10.5–14.1% and write references roughly
halve. Excess faults vs PO fall 27–54%. Old PO changes front under
instrumentation on all four, so compare its kernel only at fixed cuts.
VM elapsed and CPU are mixed. Heldout-docs costs more instructions than
W3. Structural candidate only, no timing verdict.

### N17 — offline successor protocol and rehearsal

qualification/PROTOCOL.md defines 26 distinct panels, 20 balanced archive
units, a 4 h ceiling and no adoption authority. The unchanged mibz2
lifecycle and existing grid checker verify synthetic final-only readback.
data/dry has 156/156 exact D/J processes with crossings 2,561/10 across
19,158 branches each. data/synthetic contains invented durations, receipts,
a restart and a separate interruption example. No physical dispatch.
Review and mutation checks follow.

### N18 — prospective budget review

The 20-unit draft passed only 77% of simulated A/A families with 2%
within-batch shared variance. data/design-sweep.json compares even counts
20 through 28 from the W3 prior only. Select 24, estimated 10,398 seconds,
91.1% at 2% shared variance. Retain the retired 20-unit fixture and replace
only the new research plan. The exactness grid is unchanged. New synthetic
final has 46,656 timed positions and requires 24 receipts.

### N19 — make restart evidence explicit

The earlier draft could mistake a stale receipt prefix for the latest
clean yield. Require an independently witnessed current log and the
explicit open trace, with no implicit clean default. Move start ahead
of exactness. Bind machine snapshots, equal-copy hashes, setup, global
order, 351 append-only progress markers per unit and the upstream
completeness record. Require a full 900 s reservation for a new unit.
data/receipts has the entire artificial export including 8,424 markers,
a separate interrupted trace after call 215 of batch one (zero-based),
and an external input example. A separate readback process reproduced
the exact final result digest a7e160bd04ce. No real attempt or adapter.

### N20 — adversarial review

qualification/test_review.py checks all 46,656 ordinal positions without
the schedule generator and compares every original control. All 14 test
groups pass, including restarted reads of the exported synthetic archive,
bad data and stale cursor rejection, incomplete final evidence, biased
and imprecise A/A, a release-cost reversal, separate quarter-control loss
and both outside-load gates. Log in data/review. qualification/REVIEW.md
records the findings. Author review only. Trusted publication, adapter
crash drills, independent review and owner approval remain physical gates.

### N21 — generated member differential

data/differential records 1,408 calls on the identical f72fa5b364f6
release executable. 512 independently generated streams with 1,984
members and 149,547,036 plaintext bytes match the oracle at 10 and 20T
plus 128 low-thread checks. All 256 damaged calls returned explicit
decoder errors (86 CRC, 86 size, 84 input overruns). No byte, length or
member-count mismatches. Exercise fake members in stored blocks, FHCRC,
XLEN up to 65,535, Z_BLOCK and flush transitions, long headers and six
chunk sizes. Keep the inherited strict zlib dynamic-header policy.

### N22 — transfer the symbolic history too

Instead of flattening each 64 KiB symbolic suffix, keep its builder with
the pending chunk. Resolve at commit in at most two slices and recycle
the builder before replay. Continue in the same ring even after a thread
change. This removes the saved phi allocation and two continuation
copies. data/held records 18 deterministic cuts and 70 matched fresh
pairs, with the N16 binary separately pinned and ordered first exactly
half the time. All 18 cuts use fewer instructions and writes, with small
increases in simulated conditional misses. wd8/192 full 9.126 Ir/B
and 0.862 Dw/B. Excess faults on wd-256 drop from 1,573/2,806 to
1,412/2,500 and wd-64 from 1,553/2,615 to 1,396/2,449. CPU mixed
within 4% on these four. Binary 20T used more slots and faults in this
sample. Keep for the target. Try a concrete-history fast path next.
N16 plan and evidence remain pinned pending another full review.

### N23 — narrow known concrete lanes

Resolve groups of 16 symbols without predecessor indexing when the bitwise
OR has no marker. Otherwise use exact per-symbol resolution. This skips
nothing on faith. data/concrete shows identical constructor counts within
rounding and lower full Ir/B and Dw/B on all nine cuts. wd8/192 full
9.102 and 0.855 vs 9.126 and 0.862 at N22. Simulated conditional misses
rise by 0.00041/B. The fresh pairs show little target fault change,
CPU from about -1% to +4% across the four. Keep. New scalar comparison
covers 833 combinations including both sides of the lap and overshoot.
The moved continuation also passes. Next inspect how much command and
literal retention can be avoided at a tolerable total cost.

### N24 — inspect retained commands

data/retention counts 638 exact cuts with independent output and tail
checks. Of 9.67M commands on wd-256, only 4.89% repeat the previous
distance. The best of five 24-bit encodings with u32 escapes would save
3.86% of payload vs 4.22% on wd-64. About 47% have no literals.
Eliding the upper byte on just those could save 7.4–7.5%. Try this
variable-width arm and retain only if total work stays within 2% of N23
and both target sizes use fewer faults without losing parity.

### N25 — reject variable-width commands

data/packed includes the exact patch against 579898a and 70 paired
fresh processes per build. The wd-256/10T payload falls from 60,640,628
to 56,148,461 bytes. Target excess falls about 4–5%. The wd8/192
constructor rises from 6.194 to 6.676 Ir/B, full from 9.102 to 10.265.
CPU also increases. Reject by the N24 total-work rule. Next reduce the
initial capacity in high-expansion slots using the census envelope.
Require lower median reservations without over 2% more target faults,
1% more full work or 5% more CPU, and all byte checks.

### N26 — smaller growth estimates

Keep the fixed four-byte commands. In the already selected high-expansion
regime reserve three quarters of the compressed cut plus 8 KiB for
literals and five sixteenths of the cut in commands. Both grow freely.
data/reserve has 18 fixed cuts and 70 balanced pairs. On both target
files reservation falls from 4,833,280 / 8,137,360 bytes to 4,014,080 /
6,717,440 at 10/20T. Payload unchanged. No claim of physical memory
savings from this step. Excess faults within 0.6%, median CPU within
3.1%, full Ir differences at most 102 instructions per process.
Select for lower retained capacity. Next recheck the full candidate,
large deterministic cuts, transfer and all controls.

### N27 — selected a6a0cd4 on the complete screen

data/successor pins this checkout's executables. Keep all 60 exact rows,
900 separate decode/release records, 45 allocation probes, 80 matched
cut profiles and 69 whole-process profiles with their traces. The native
screen ran separately. Only counts and route diagnostics from the later
concurrent profiling and parity jobs are usable. Do not time them. Both
debug and release suites pass. A further 2,304 valid and 512 damaged
calls pass (1,024 streams, 3,968 members). The real 4 GiB + 123 byte
test passes with 361/345 spill segments at 10/20T.

Across four large Wikidata targets, matched constructors use about
12.6% fewer instructions than the PO kernel. Full cuts save 9.0–9.1%.
Native excess faults decrease 32.6–58.7% vs PO. PO whole profiles are
excluded for front drift. Compared separately with W3 1 MiB the three
profile medians use 10.9–14.1% fewer instructions and 52–56% fewer
write references. Against the quarter controls the reductions are
15.3–17.5% and 57–58%. W3 exposes no split telemetry. Branch misses
increase vs 1 MiB. VM CPU and wall are mixed, both 20T wall cases
worse, with no physical speed verdict. The heldout-docs instruction
ranges overlap, and its CPU is higher than W3. selected.py and
comparisons.py reproduce these tables with controls kept separate.

### N28 — repin the reviewed draft and debit publication

Qualification draft four pins a6a0cd47d907f11f2c270b36da2b3a0a7a2c7edb
and keeps all 26 comparisons and the N18 prospective design. New
data/dry passes 156/156 exact checks. D/J crossings 2,548/11 out of
19,233 each. data/receipts is synthetic. Its readback separately
reproduces digest f999315a2708. N16 and N19 fixtures are retained.
The new ledger checks quiet probes, outside load from raw child counters
and total occupancy through archive verification, including overlap
and budget guards. Never form contrasts before the whole A/A gate.
Report each primary control group as well as each individual cell.
All 15 review groups pass in data/review-n26. No dispatch authority.

### N29 — upstream restart drill

qualification/upstream.py loads mibz2's exact cooperative.py from
cb1d3f1b and checks the byte identity of grid and lifecycle. Local-only
synthetic panel views exercise recover with no fetch, records, verify
and verify_bundle. data/review-n26/upstream.json records all 23 restart
indices across 26 projections. All 282 restored partial panel records
are byte-identical. All 624 final panel records verify. Four negative
transport cases fail closed. The aggregate design needs its own trusted
adapter and retains HOLD. No shared runner edited.

### N30 — replay progress from disk at interruption boundaries

qualification/drill.py writes 8,424 markers and all 24 synthetic archives
through the create-once writer. Twelve fresh-reader snapshots in
data/review-n26/drill.jsonl cover a spent start, partial work, recovery
from an intact archive without remeasurement, clean yields and missing
final publication. Only the last snapshot exposes the verified final
digest f999315a2708. The drill models a local journal under exclusive
custody. A real adapter still requires an independent crash and lock
review. No physical activity.

### N31 — verify nonconstant intervals and the neutral control case

The new analytic fixture checks paired logs, two-sided Student intervals
with 23 degrees of freedom, within-batch layout pooling, both halves, and
equal uncertainty for equal batch effects across panels with different
round counts. A neutral PO cell produces HOLD with nine gains even
though the full W3 group advances. All 16 synthetic review groups pass.
See data/review-n26/statistical-tests.log. The plan and selected
decoder remain unchanged.

### N32 — smaller physical history, separate space frontier

data/compact contains a patch against N26. A 33,280-symbol lap leaves
512 symbols between the cursor and any previous-lap source. Even a
258-symbol match is shorter. The new 67,204-byte array saves 64,512
bytes per live builder. The paired excess faults fall 11–13% across
all four primary cases. All 19 tests pass. Replacing the index mask by
conditional subtraction increases wd8/192 constructor Ir/B from 6.1944
to 6.3967 and full from 9.1016 to 9.3041. Transfer instructions also
rise. Keep as a memory alternative and retain N26 for the joint work
goal. frontier.py checks identical cuts, capacity, length and payload.
Next try a vector source condition using the minimum safe dependency
distance rather than the full length, initially on N26. Keep only if
constructor and full work decrease on both cuts and transfer does not
lose over 1% in total instructions or 5% in CPU.

### N33 — admit long overlapping matches on the exact vector tail

The next 16-symbol load is valid whenever distance is at least 16 and
the source span is physically contiguous. Its last dependency precedes
the destination. The exact final load starts at n−16, at most the
number of symbols already produced by the preceding 16-symbol stores.
Keep the wrapped and short-distance path. Unlike N8 the initial store
is unrolled and the final partial group ends exactly at n.

Against the matched N26 recompile in data/compact/control, data/lanes
shows lower Ir in all 18 constructor and full profiles. wd8/192
constructor 6.1944 → 6.0988 and full 9.1016 → 9.0060. Write counts
essentially flat. CPU is mixed with the largest rise 4.0% on binary
20T. All 19 release tests pass. Keep provisionally and next check
every valid length/distance pair at both target thread counts.
N26 and its existing protocol remain pinned until that review.

### N34 — every length and distance pair in the parallel suffix

overlaps.py writes 64 valid gzip streams with 1,113,137,151 output
bytes including 1,094,713,344 match bytes. For each of 10 and 20T all
8,388,608 length and distance pairs reach the suffix. The latest front
ends at 81,920 bytes with the first pair after 131,072. All 128 calls
match the generator and Python gzip, including 2,694 false start
recoveries. Independent exact replay checks 1,615 cut boundaries.
data/overlaps retains descriptors and SHA-256 pins. No time comparison.
Next combine the N32 guard with N33 to see if the space savings can
fit within 1% of N33 full work on the three small profiles per file.

### N35 — guarded lap with vector overlap

data/guard uses a single borrow to correct the physical source and the
N33 dependency rule. The patch includes both changes against N26. This
narrows the N32 penalty. Full Ir on wd8 is still 1.52% above N33 at
all three sizes, beyond the 1% work guard. Keep as a smaller-memory
point only. The paired primary excess faults are again lower. Next
test the same vector dependency argument for 32-byte local output
replay, keeping the early history and exact tail phases unchanged.
Require lower full Ir, no increased writes or more than 1% extra
conditional misses on either wd8 or the transfers, and unchanged parity.

### N36 — exact 32-byte output lanes

data/replay includes a patch against N26 incorporating N33. It copies
local matches with distance at least 32 in whole vectors ending with
an exact last vector when the length exceeds 32. All tests pass.
Compared with N33, full wd8/192 write references fall 6.74% but
instructions rise 1.18% and conditional misses 0.74%. Instructions
rise on both transfers too. Reject. Next try fixed-width copy_within
through the final vector in the existing interior margin. Keep the
same N35 work and branch guards.

### N37 — use the interior padding

data/interior uses fixed-width copies for the last local group too,
within the proven 314-byte minimum remaining output space. All tests
pass. Full wd8/192 Ir/B falls from 9.0060 to 8.9719 with 6.74% fewer
writes, but conditional misses increase 1.56%. Binary full Ir also
increases 0.34%. Reject under the N35 guard. Avoid amplifying actual
bytes stored by issuing even more speculative copies. The patch
includes N33 and applies against N26. Next isolate a redundant write
of the initial marker prefix in each new builder. Require fewer writes
and instructions at build and through release with no route change.

### N38 — seed the symbolic prefix once per start

The worker constructor allocates fully initialized zero storage. Each
new chunk seeds its own 32,768 symbolic entries in start_held, including
the first. Continuation keeps the previous contents intact. Standalone
CyclicHistory::new still supplies the seeded ring. data/seed shows
exactly 2,049 fewer write references and 4,332–5,124 fewer instructions
in every single-worker build and full process vs N33. Small effect, no
measurable fault reduction claimed. Stable signatures across all seven
paired cells. All 19 tests pass. Select this combination for the final
structural and parity screen. Its patch includes N33 against N26.

### N39 — selected dcee5fd on the complete screen

[Per-control tables](../../research/fresh_next/data/chosen/report.md)
and raw records in data/chosen supersede N27 for this decoder. All
60 exact rows, 900 fresh immediate-release calls, 45 allocation probes,
80 fixed profiles and 69 full-process profiles are retained. The native
screen ran alone. Only structural counts and route checks from instrumented
runs are used. Exact release and debug checks, 4 GiB + 123 at both
thread counts, 2,304 generated valid calls and 512 damaged calls pass.
All 8,388,608 match pairs again reach the parallel suffix at both counts.
measure.sh documents the local reproduction. No i9 work.

Relative to the rebuilt PO kernel with identical target cuts, constructor
Ir falls 13.9–14.0%, full Ir 9.95–10.07%, constructor Dw 25.6–25.7% and
full Dw 20.7–20.9%. The native total minor fault decrease vs PO is
2.3–6.1%. Subtracting the nominal output page count gives 33.1–58.9%.
The selected arm's maximum is below PO's minimum in all four primary
fault populations. routes.py retains every observed split. Exclude all
PO simulated whole comparisons for split drift.

Against W3 1 MiB on those four, median process Ir drops 11.8–15.1%,
Dw 52.3–56.5%, HWM 13.2–17.0%. Simulated conditional misses increase
7.5–12.5%. Separate wd-64 quarter comparisons show 16.0–18.5% lower Ir
and 56.7–58.8% lower Dw. All six instruction ranges separate. Binary
Ir falls but binary 20T faults increase vs PO. Heldout-docs Ir ranges
overlap, median +1.3% vs W3, conditional misses +58%. Native CPU and
life are worse vs W3 full on all four primary cases. At 20T life is
also worse vs PO. Select on the declared structural criteria only,
with no timing or production verdict.

### N40 — reviewed comparative draft 5 for dcee5fd

The plan digest is a703aa754665a9dc9cd2afe0abd098701915ee6e2a8fbf3c02395854c46b997c.
Dispatch and adoption are false. Keep the 24 balanced research units
and separate controls. Warmup order now rotates too. Record actual
compressed identity even when two streams decode identically. Recompute
outside load and refuse irrecoverable gates before later units. Validate
elapsed time between milestones and expose verified charges, allowance,
last receipt and unsealed time separately. See qualification/REVIEW.md.

Both local D/J preflights pass 156/156. Crossings 2,550/11 of 19,232
branches each. The second adds compressed size and final input rehash.
Six original PO rows have different kept chunks, no selected row.
All 19 review groups pass. Both artificial chains verify independently
and all four crossed setup or witness substitutions fail. New final
synthetic result digest 774cfe82759e. Both the upstream recovery and
the 8,424-marker file drill pass at the new identity. data/dry-n26
and data/receipts-n26 preserve draft 4. No physical approval or run.

### N41 — end-to-end offline audit

qualification/verify.py rechecks the unmodified registration, all
nine frozen hashes, the original machinery digest and crate trees,
source scope, all seven archived patches, ten paired summaries, six
matched screens, N16/N26 tables, N38 controls, split ranges, preflight
records and protocol pins. The lanes and seed patches reproduce their
respective committed sources byte for byte. data/audit/complete.json
records a passing deep audit with the local eight files, N38 binary
hashes, sealed archive identity and inventory, checked mibz2 transport,
synthetic restart drills and all 19 review groups. No collection.

The unchanged repository also passes its own release spectest 50
with 99 block starts and 56 short histories. See the project build log
including its ten existing dead-code warnings. The first root build
needed CMake. A temporary 3.31.6 installation in /tmp supplied it.
This separate check covers the project decoders. The selected
research decoder's own evidence remains in data/chosen.

### N42 — owner handoff and review manifest

[The handoff](../../research/fresh_next/HANDOFF.md) records the
structural selection, adverse results, limitations and the exact
boundary of an independent review for the i9. Predecessor trees and
registration, production, queue and tags are untouched. Author review
only. No adapter clearance or physical run.

The [manifest](../../research/fresh_next/qualification/review_manifest.json)
pins 1,392 files below the lab, excluding itself. SHA-256 over the
canonical path and file hash map is
`ca543a4edc3b7c4b66f9d4085128d44c461c4c733b0d9d21bc76e293930b2b2b`.
The full offline verification with binary, corpus, original archive
identity, mibz2 and synthetic checks repeats data/audit/complete.json
byte for byte. All 19 review groups, 64 relative documentation links,
owned-package Rust formatting and 32 Python lint and formatting checks
pass. The unmodified upstream lifecycle is excluded from reformatting.

### N43 — separate checkout and rebuild

A clean clone of the remote branch at 42573546 passes the normal and
deep checks. One extra newline in a disposable copy of the raw native
file correctly blocks the audit. Restored before rebuilding. The
[new checkout](../../research/fresh_next/data/rebuild/) has a different
path and an empty build directory. All 60 untimed byte comparisons and
156 preflight arms pass. Only PO routes change, seven on local checks
and four on D/J. Default crossings 2,546 versus 2,550, aligned 11 in
both. All binary hashes differ.

[Every profile](../../research/fresh_next/data/rebuild/comparison.json)
of the four target geometries × two stages × two decoders reproduces
the original compressed identity, length, command and literal counts,
cuts, peak token and capacity. The largest whole-process count drift
is 267 instructions and 48 writes. The largest change in relative
reduction is below 0.000005 and 0.000094 percentage points respectively.
Simulation of conditional misses moves by up to 0.026 points. No native
timing contrast. The updated manifest covers 1,421 files. Next test
whether path remapping alone gives equal binaries across both roots.
Keep the existing fixtures frozen regardless of outcome.

### N44 — reject source-prefix remapping as a binary identity check

The [two cold builds](../../research/fresh_next/data/remap/) share
the compiler, crate trees and logical source prefix. The absolute
source and build directories differ. Only the cuts .text matches.
No whole ELF matches. Default crossings 2,527/2,531, aligned 11/11.
This is a binary reproducibility test, with disassembly only.
Do not replace measured binaries with a path-remapped build.
Next hold the absolute source location fixed, start with independent
empty target directories, keep the original rustflags, and require
byte-for-byte equality against each N38 executable and layout.

### N45 — reproduce the selected binaries with independent cold targets

Holding the absolute source location and original flags fixed, two
separate empty target directories with offline Cargo reproduce all
N38 ELF hashes, including both preflight layouts. D/J 2,550/11 of
19,232 in each build. [Results](../../research/fresh_next/data/cold/result.json)
and raw logs in data/cold. No decoder execution. The handoff now
identifies the source location as part of a future dry receipt.
These builds share a host, toolchain and cache. No portability claim.
Next review the full-grid resource cost, decision relevance and
prospective false-loss sensitivity against cheaper designs without
consulting partial data or changing the locked comparison.

### N46 — the nominal transfer veto is too sensitive to noise

[Decision review](../../research/fresh_next/qualification/DECISION.md)
records the causal relevance and budget of all 26 panels. The synthetic
planning file data/decision/risk.json uses a W3 prior and invented
effects only. With 5% primary gains and neutral transfers, 4,441 of
7,488 passing trials have at least one transfer loss flag. A primary-only
design lacks the transfer checks. Halving all transfer rounds passes
A/A only 5,141 times in 8,000. Keep draft 5 on HOLD. No observation
or decision from the i9.

Before the next simulation, fix the criteria at the end of the review.
Test a one-sided familywise lower bound plus a 5% noninferiority
guard and two targeted reductions in rounds against the full design,
using a fresh seed. Retain nominal signals and require sensitivity to
a single regression on any transfer. Preserve all earlier artifacts.

### N47 — prospective protection and schedule choice

[Counts](../../research/fresh_next/data/decision/guards.json) come
from 8,000 artificial trials per design and metric correlation at
fresh seed 2026122947. The review criteria select halving transfer
rounds only through W3 prior SD 0.07. Full coverage, 1,476 timed and
156 warmups per unit. Estimated 134.30 minutes for planned work,
down from 173.30. Both correlations pass the A/A, false loss, joint
advancement and individual protection checks. A +5% regression on D
alone blocks at least 98.1% of A/A-passing trials for each transfer
and metric. A +2% regression can still pass frequently. The distinction
between nominal warnings, familywise losses and uncertain upper bounds
must be explicit. All primary conditions remain unchanged. No timing
evidence. Preserve draft 5 and implement the selected alternative
under a new, disabled registration identity.

### N48 — reviewed draft 6 and fresh receipt chain

[Plan](../../research/fresh_next/qualification/plan.json) and
[protocol](../../research/fresh_next/qualification/PROTOCOL.md)
select the N47 schedule. Independent review and authority to spend a
workstation attempt remain outstanding. The registration digest is
`d1d46e00542d6317f378be326fa547619b507497b188675f95e5e0b03c46f80c`.
The upstream lifecycle refused a local schema 3 projection before
fixture creation. Keep its schema 2 unchanged and version the research
policy separately. All earlier plans and fixtures remain at their own
revisions. The offline audit also checks the draft 5 copies against
50c7d4e. The original #37 remains spent and INVALID.

The same selected binaries pass two new 156-call local D/J grids.
One PO control's chunk count moved. Both artificial chains verify
and all swapped witnesses and setups fail. [Results](../../research/fresh_next/data/review-v6/)
include 23 passing review groups, all 35,424 positions checked
independently, 6,552 durable markers, 12 interruption snapshots
and 282 byte-identical upstream restorations across 26 views. The
complete synthetic result digest starts 9909aea0622d. The full
offline audit passes.

The 4,000-trial independent-family simulation predicts 91.0% A/A
passage at 2% shared variance. At 5% the rate falls to 65.8%. A
persistent 1% log shift still passes 16.7% of trials versus 4.2%
under draft 5. Reduced cost comes with this limitation. All nominal
transfer warnings remain in the output, including on ADVANCE.
These calculations concern an offline design only.

### N49 — retest zero-token replay with the selected constructor

[The interval patch](../../research/fresh_next/data/modern/interval.patch.gz)
applies to N38. Keep the final ring, live continuation, ownership,
schedule, contiguous result and validation. Remove both token vectors
and decode each verified compressed interval again at replay. The
predeclared comparison requires exact parity, fewer full instructions,
at most 1% more full simulated conditional misses on the target and
transfer cuts, lower target faults and at most 5% more target CPU.

[Matched records](../../research/fresh_next/data/modern/summary.json)
use a separate clone of 99b3acf, the same source path and flags for both
builds, 20 profiles per build and ten balanced pairs on seven cells.
Both binaries matched all seven native split signatures throughout.
The native pairs ran separately from instrumentation. Constructor Ir falls
23.9% on the four Wikidata geometries. Full writes fall 30.2–30.7%,
but full instructions rise 7.8–8.2% and conditional misses 38–39%.
Total native faults fall 1.2–7.1% and CPU rises 21.7–25.5%.
All transfer cuts lose full instructions too. Keep the lower-memory
alternative and reject it for the joint goal.

All 19 exact candidate descriptors, the regular release suite and
4 GiB + 123 at 10 and 20 threads pass. The same 1,024 generated streams
give 2,304 correct calls and 512 explicit rejections of damaged data.
The overlap screen requires a nonempty decoded suffix with no tokens.
All 8,388,608 legal match pairs reach it at both counts. The 1,615
boundary checks match. The audit reapplies this patch, checks the
records against the selected routes and reproduces the decision.
The 23 review groups pass. Historical drill counts in the review now
identify their drafts. The [manifest](../../research/fresh_next/qualification/review_manifest.json)
covers 1,582 files with digest
`29b38935cbb4b8e2f476139546be747c49556eedf5e6f1fcb84fe99c5f1aabc1`.

Stop at N38 for structural selection and draft 6 for independent
review. No change to #37 or its invalid disposition, no workstation
request, no production change and no speed verdict.
