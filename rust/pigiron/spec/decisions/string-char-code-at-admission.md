---
id: string-char-code-at-admission
kind: decision
target: rust
status: convention
affects: [STRCCA-ABI-1, STRCCA-FUEL-1, STRCCA-REENTER-1, STRCCA-QUAL-1, INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-SHAPE-1, INTRINSIC-STRCCA-API-1]
sources: [upstream:ecma262-string-char-code-at, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Stage charCodeAt as a native successor

## Decision

Use the [native profile 48 tuple](../registries/script-string-char-code-at.md)
with [locked intrinsic manifest v20](../nodes/intrinsic-manifest-v20.md).
Follow the v19 String receiver conversion path and its metering.
Charge position conversion before ToNumber and include the bounded unit read
in that step. Reuse the inherited binary64 and UTF-16 representations.
Earlier tuples retain their original graphs, code, reference codecs and work.
Release selection requires independent qualification.

## Alternatives

Extending a retained manifest would change existing realm shape and accept
additional references in previously authenticated checkpoints.
An adapter-only property would leave normal Script and persistence unsupported.
