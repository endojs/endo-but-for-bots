---
id: regexp-property-data-v1
kind: decision
target: rust
status: convention
affects: [REPROP-DATA-1, REPROP-ALIAS-1, REPROP-QUERY-1]
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-compile]
---

# Lock Unicode code-point property data independently

## Decision

Use the exact ECMA-262 property spellings and the Unicode 16.0.0 data,
extraction rules and fingerprints in the [property registry](../registries/regexp-unicode-properties-16.md).
The reviewed registry SHA-256 is
`e0a46fa93c453d97b9a7daef3a9057716d09337fabfda7ac29d00c69fda33f3e`.
Update the digest and review the generated provider when the registry changes.

Use immutable raw code-point sets behind revision-local identities.
This lets Unicode property data qualify independently of the matcher and the guest UTF-16
projection policy.
Later frontend and matcher contracts bind the property operation, complement and folding order,
and work schedule to their own execution revision.

## Alternatives

Host Unicode libraries can vary by version and expose looser aliases than ECMAScript permits.
Expanding each property's ranges into individual matcher class operands would make source
quotas and matching work depend on the size of an offline Unicode table.
