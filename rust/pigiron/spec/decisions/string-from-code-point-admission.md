---
id: string-from-code-point-admission
kind: decision
target: rust
status: convention
affects:
  - STRFCP-REENTER-1
  - STRFCP-WORK-1
  - STRFCP-ROUTES-1
  - STRFCP-MANIFEST-1
  - STRFCP-ABI-1
  - STRFCP-QUAL-1
  - INTRINSIC-FROM-CODE-POINT-ID-1
  - INTRINSIC-FROM-CODE-POINT-LIFT-1
  - INTRINSIC-FROM-CODE-POINT-SHAPE-1
  - INTRINSIC-FROM-CODE-POINT-QUERY-1
  - INTRINSIC-FROM-CODE-POINT-GLOBALS-1
sources: [upstream:ecma262-string-from-code-point, upstream:ecma262-string-utf16-encode-code-point, upstream:ecma262-integrity, upstream:hardenedjs, upstream:test262-interpretation]
---

# Stage String.fromCodePoint as a native successor

## Decision

Use the candidate profile 55 tuple in the
[String integration contract](../nodes/string-from-code-point.md) and the
[cumulative v24 manifest](../nodes/intrinsic-manifest-v24.md).
Keep the output invocation-local so guest hooks use ordinary reentry, error
propagation, turn finalization and replay.
Following the inherited fromCharCode tariff, use one pre-conversion credit
per argument for constant local work, here at most two UTF-16 units.
Check output width only after each successful valid conversion, so observable
coercion and error precedence remain well defined at the quota boundary.
Keep dispatch-list and output limits independent.
The locked canonical name and descriptor give extracted methods the same durable
reference paths as their retained predecessors.
Require native qualification on pinned original Test262 and track harness
diagnostics separately from official outcomes.

## Alternatives

Estimating output width from the argument count would change observable hook
order and reject inputs that fit the UTF-16 limit.
Adding the property to v23 would change the authenticated graph and native
reference allowlist for retained profiles.
An adapter-only helper could advance a diagnostic without qualifying the
actual guest property, coercion or replay.
