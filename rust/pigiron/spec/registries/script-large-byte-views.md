---
id: script-large-byte-views
kind: registry
target: rust
depends: [script-array-callback-methods, script-binary-views, script-wire-evolution, native-uint8array-hardening]
affects: [LANG-BINARY-1, HEAP-IDENTITY-1, METER-NATIVE-1, METER-BOUNDARY-1, METER-HARDEN-1, PERF-INPUT-1]
---

# One MiB fixed byte views

Native Script profile 50 (`LargeByteViews50`) admits a guest fixed ArrayBuffer or
Uint8Array backing allocation of up to 1,048,576 bytes inclusive.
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

## Native qualification

- Exercise 65,537, 1,048,575, and 1,048,576 bytes and reject 1,048,577 on direct
  allocation. Check the preceding profile's 65,536 boundary.
  With sufficient execution budget, verify first, page-boundary and last-byte access,
  zero fill, independent copy and overlapping alias behavior through guest code.
  On resource exhaustion verify rollback of earlier writes and queued output.
- Use an existing 1 MiB view with all 256 backing pages populated for the
  [hardening workload](native-uint8array-hardening.md). Compare it with a small
  view on the same size buffer and a small view on a smaller buffer.
  Check fuel, backing-page reads and writes, ordinary descriptors, identity and
  alias visibility both warm and after fresh-process SQLite reopen.
  Validate that a transferred checkpoint resumes with its original byte range,
  alias identity and observable contents.
