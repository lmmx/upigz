# What owns a page

The unit of ownership is still the **byte slice**. A virtual page is not a Rust
object and does not grant access to other jobs' bytes.

* The allocation remains the original fallible initialized Vec. Before the worker
  scope, take an immutable reborrow of the remaining suffix. Skip the bytes to the
  next 2 MiB boundary (zero if aligned). Round the remaining length down to whole
  pages. A saturating subtraction and the minimum of two pages ensure the slice
  exists. Bounds and indexing use the slice, never a reconstructed pointer.
* Advice is restricted to that complete interior on Linux x86-64. The pinned
  dependency's safe advise_hugepage uses a page-aligned MADV_HUGEPAGE hint.
  No access to the bytes, lifetime extension, allocator replacement or dependency
  on a successful syscall. Its FFI is in the dependency, like the allocation
  helper is in bytemuck. Neither mmap nor munmap APIs are used. The call returns
  before the shared state can distribute destinations. The pages object retains
  only a page number and optional synchronization metadata. No advice is issued
  by the direct decoder or streaming route.
* For each direct replay, split_at_mut has already carved exactly the committed
  length in output order. Intersections are visited at offset zero then each
  following virtual boundary, stopping strictly before len. The wrapped page
  index below the interior is too large for get, as is any page beyond it. On
  this target a Rust slice has length at most isize::MAX, so the last increment
  of at most 2 MiB cannot overflow usize. Each Once closure can write only one
  initialized u8 in its own destination. The value is provisional like any
  pre-existing contents. Replay overwrites it before legal history or CRC use.
  Waiting on the same page cannot depend on an unstarted job. The executing
  closure takes no other lock or gate. The original alarm and scoped joins apply.
* Initialization outside the returned prefix is never driven by an ISIZE-derived
  list of stores. A forged large hint can increase virtual space as before. On
  demand a huge page can still back up to just under 2 MiB beyond the last live
  byte, and kernel compaction can stall. The returned vector is not necessarily
  shrunk. Advice can persist on a reused allocator mapping. This is a platform
  consequence to review, not a hard physical-memory guarantee.
* The shared variant requests at most 2048 Once values per stretch, 8192 bytes
  at four bytes each, fallibly. If refused it behaves like plain advice. No
  gate survives the scope's enclosing pipeline call. The hint-only variant has
  no gates. Both leave worker count, worker stacks, token cap, live summaries,
  scratch lifetime, spill stitching, finder recovery, history reset and trailer
  checks unchanged. As in 0.1.5, pathological inputs can form large single
  chunks, an underestimated hint can require spill buffers, and the runtime may
  abort on thread startup under address-space pressure. There is no new claim of
  a universal RSS bound or infallible thread startup.

## A resource consequence outside the slice proof

The argument above covers aliasing, byte access and logical allocation.
It is insufficient for the memory contract. [Measured growth](GROWTH.md)
shows how the same Vec capacity can cost an additional whole resident
output, or turn a successful decode into a memory error. This is a reason
to reject the change even with correct Rust ownership and exact bytes in
unrestricted tests.
