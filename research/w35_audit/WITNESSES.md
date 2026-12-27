# Separations at the wire and interface (2026-12-27 UTC)

From the repository root run `python3 research/w35_audit/witnesses.py` to print
the small hex inputs. An optional existing directory argument writes the files.
For a local differential check fetch `research/w5-integration-candidate` from
origin if needed, then run `sh research/w35_audit/probe.sh`. It extracts only
the pinned candidate sources and manifests to a temporary directory, compiles
a debug client with the locked dependencies, and removes the directory on exit.
See [the captured stdout](probe.txt). Rust 1.99.1, W5
`cc8d264347bedfdbda8453a08cd823c16d9fecdf`, with its unchanged W3 source
(`ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`). These are finite observations.

* **Path-independent rejection is false.** In the first 31-byte gzip member
  code 65 has length 2 and EOB has length 2. Only paths 00 and 01 occur.
  Kraft mass is 1/2. The precode itself is complete. The absent distance
  alphabet is legal for literals. CRC and ISIZE match A. Append a valid
  two-stored-block member to reach exactly 131072 compressed bytes, the
  smallest selectable high-thread size at the 65536 floor. At three threads
  fresh returns A and 131013 zero bytes. Stream and one-thread fresh reject
  the same bytes. One byte below threshold all tested paths reject.
  W5 `src/lib.rs:174-190,371-383` retains W3 on fresh high-thread.
  In W3 `src/m3a/tokens.rs:772-849` calls `build_opt` and
  `src/fast_bce.rs:75-152,203-204` leaves unused slots invalid but permits
  these assigned paths. W5 `src/repairs/repaired_tables.rs:167-189` and
  Lean `Huffman.validateLens` reject this tree. No decision about the RFC
  status of unused paths is needed to refute parity.
* **Empty input** needs a nonempty public wrapper if the internal zero-member
  fold is used. Both tested W5 modes reject. For **bad_crc.gz** the writer
  receives a byte before rejection. A final error flag does not imply rollback.
* **interior** has a valid final fixed block yielding 06 from bit 0 and a
  valid final fixed block yielding nothing from bit 8. Both end at bit 18.
  A single shortest literal precedes EOB. Ten bits suffice for empty fixed,
  and a nonempty fixed block from empty history needs at least 18 bits.
  Even matching BFINAL and end are insufficient. **chain** has a genuine
  unaligned second start at 10. **needs_history** has the shortest fixed
  reference (length 3, distance 1), rejected on empty history.
* **fake_block** embeds an entire nonfinal dynamic block and final fixed block
  in stored data. **fake_header.gz** embeds an entire independently valid
  member and follows the outer member with another genuine member.
* **dist30/31/32** differ in advertised distance count and trailing run of
  zero lengths. Only symbols 0 and 1 are assigned and neither is used.
  **alias** uses 284 + 31, **normal** uses 285. Both expand to 259 A bytes
  under zlib. These cases separate acceptance conventions from the wire
  tables. Python is a cross-check, never a definition of validity.
