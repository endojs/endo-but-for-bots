---
id: async-generator-profile
kind: decision
target: rust
status: convention
affects: [ASYNCGEN-GRAMMAR-1, ASYNCGEN-REQUEST-1, ASYNCGEN-DELEGATION-1, ASYNCGEN-REALM-1, ASYNCGEN-VERIFY-1, ASYNCGEN-RESTART-1, ASYNCGEN-METER-1, ASYNCGEN-COMPAT-1, ASYNCGEN-QUAL-1, INTRINSIC-V17-ID-1, INTRINSIC-V17-SHAPE-1]
sources: [upstream:ecma262-async-generator-grammar, upstream:ecma262-async-generator-objects, upstream:ecma262-async-generator-iterator]
---

# Native async generator profile

## Decision

Select one cumulative strict Script row, 41, with native function, object and
request kinds. Use locked intrinsic manifest v17 and preserve the profile 40
row, including its abstract adaptor. Queue work uses the inherited Promise
FIFO, and every generator has its own point-keyed FIFO of requests. Durable
continuations and drain callbacks have verified ownership and retain the
home and active context. No new host scheduling authority is required.

The ABI fixes the tuple, combined function flags, byte and point layouts,
request bound, private handler and activation identities, and work schedule.
The v17 manifest fixes the eight frozen identities and their cycles. The
official qualification registry keeps original harness results and diagnostic
twins separate. Implementation and qualification are pending; preserve prior
lineages and select a fresh default only after the release gates pass.

## Alternatives

A separate scheduler would introduce a second ordering and recovery domain.
Replay on wake can repeat accessors, calls, and settling actions. Emulated
intrinsics would introduce guest-observable shape and authority differences.
