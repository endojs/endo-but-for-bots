---
id: promise-combinator-manifest-lookups
kind: hole
about: [INTRINSIC-V14-ID-1, INTRINSIC-V14-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v14]
evidence: [spec/holes/evidence/intrinsic-manifest-v14/before-port.json, spec/holes/evidence/intrinsic-manifest-v14/exact-port.json, spec/holes/evidence/intrinsic-manifest-v14/post-port.md, gen/intrinsic-manifest-v14/mutation.json]
---

# Exact manifest query inputs

Twelve [mutants](evidence/intrinsic-manifest-v14/before-port.json) introduced lookup
aliases or admitted incorrect keys while passing the six original native checks.
The independent witnesses cover identity names, exact own string keys, symbol names
and protected names. Each witness passed against the original native manifest.

## Resolution

Four ported checks rejected all twelve lookup changes.
When a required canonical identity was missing, the byte-for-byte port reported a
helper error. The [verdict correction](evidence/intrinsic-manifest-v14/post-port.md)
records why that observation fails a manifest assertion.
The [final native replay](../../gen/intrinsic-manifest-v14/mutation.json) killed 47 of the
55 mutants. All eight survivors reproduced the specified behavior.
