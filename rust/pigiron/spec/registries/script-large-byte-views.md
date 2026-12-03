---
id: script-large-byte-views
kind: registry
target: rust
depends: [script-array-callback-methods, script-binary-views, script-wire-evolution, native-uint8array-hardening]
affects: [LANG-BINARY-1, HEAP-IDENTITY-1, METER-NATIVE-1, METER-BOUNDARY-1, METER-HARDEN-1, PERF-INPUT-1]
---

# Fixed byte views up to 100 MiB

Native Script profile 50 (`LargeByteViews50`) admits a guest fixed ArrayBuffer or
Uint8Array backing allocation of up to 104,857,600 bytes inclusive (100 MiB).
Inherit profile 49 with the following tuple.
The twelve bytes following the PIGIRON magic are `02 00 32 00 01 00 00 00 00 00 00 00`.
The checkpoint and schedule are `50` and `pigiron-script-work-50`, including their
paired `+consumer-invoke-1` forms. Select the reviewed `locked-realm-bootstrap-v21`
manifest. Admit both base and consumer SQLite typed transfer under their exact tuple.
Previously admitted Code and checkpoints retain their own versioned quotas on replay.

Every currently supported constructor path that allocates a fresh backing buffer
applies the new limit, including length, copy and supported initializer paths.
The existing coercion order, resource outcome `view-bytes` and allocation charge of
one credit per started 64 bytes continue to apply. An alias view of a valid range
retains its buffer identity. The backing-page size, syscall payload quota and other
resource budgets are independent of the backing allocation limit.
An initializer that collects guest values before conversion may retain up to 1,048,576
values. This includes iterator collection and the direct Array snapshot inherited from
the predecessor. An excess value or a known oversized snapshot reaches `initializer-values`.
Charge deterministic work for collection and preserve guest conversion order.
The numeric-length, fixed-buffer alias and Uint8Array copy paths consume no such slots.
Copy a Uint8Array in bounded page-sized pieces, including unaligned source views;
the copy has independent storage and zero-filled regions retain their values.
An operation that materializes a snapshot of a view's own keys debits the existing
per-index enumeration charge. If the view contains more than 65,536 indices,
it then reports `own-properties` before constructing any virtual index names.
This temporary key-list bound preserves the full index range previously admitted.
Indexed access, incremental iteration and hardening do not need that snapshot.

## Native qualification

- Exercise the previous 1 MiB qualification range, including 1,048,577 bytes.
  Accept 104,857,599 and 104,857,600 bytes and reject 104,857,601 on direct allocation.
  Check the preceding profile's 65,536 boundary.
  With sufficient execution budget, verify first, page-boundary and last-byte access,
  zero fill, independent copy and overlapping alias behavior through guest code.
  On resource exhaustion verify rollback of earlier writes and queued output.
- Keep the 1 MiB control and exercise an existing 100 MiB view both sparsely
  populated and with all 25,600 backing pages present for the
  [hardening workload](native-uint8array-hardening.md). Compare it with a small
  view on the same size buffer and a small view on a smaller buffer.
  Check fuel, backing-page reads and writes, ordinary descriptors, identity and
  alias visibility both warm and after fresh-process SQLite reopen.
  Validate that a transferred checkpoint resumes with its original byte range,
  alias identity and observable contents.

## Native observations

The [boundary tests](../../tests/large_byte_views.rs) measured 1,638,412 credits
for either length constructor at 100 MiB, including 12 credits of Script overhead.
An independent 100 MiB copy of a sparse view consumed 1,638,414 credits, probed
25,600 source pages and staged the three populated destination pages.
Both base and consumer checkpoints reopened in fresh processes after typed transfer.
The sparse transfer fixture occupied 131,072 and 135,168 database bytes respectively.
The [hardening observations](native-uint8array-hardening.md) separate populating
100 MiB of store pages from hardening its ordinary descriptor graph.

A release build for `wasm32-wasip1` also ran the
[100 MiB sparse guest regression](../../tests/binary_views.rs) using
MemoryStore under Node 22.23.4 WASI. Allocation, boundary and final-byte access,
and alias checks consumed 1,638,555 credits. A second delivery confirmed hardening
identity, nonextensibility, recursively frozen ordinary children and mutable aliased
bytes in 178 credits including the verification. Both reached quiescence.

The [15 focused strict Test262 cases](large-byte-views-test262.tsv) use revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`. Run individual originals using
`--script-profile 50 --case PATH#strict` with the native conformance adapter.
All 15 stopped in the original `sta.js` setup. The separate own-method diagnostic
passed six, stopped eight in `testTypedArray.js`, and reached the VM byte quota
in the 7 PiB allocation case. The selected records matched their profile 49 controls.
