---
id: regexp-case-data-v1
kind: decision
target: rust
status: convention
affects: [regexp-case-data]
sources: [upstream:ecma262-regexp-compile]
---

# Unicode data for the matcher provider

## Decision

Use the extraction algorithm, versions, hashes, bounded lookups and output vectors in the
[Unicode 16 registry](../registries/regexp-unicode-16.md).
The reviewed registry has SHA-256
`f3d44abae1672e1348aaabe8f63abcb9bdaeb4535a9a77aa1a6c85f7e387581e`.
Updating that contract requires a corresponding revision of this decision and review of
the generated provider. Runtime lookup is independent of the compiler's Unicode version.

## Alternatives

Rust standard-library casing follows the Rust toolchain's Unicode revision and its
string-level API does not express both canonicalizations required by ES2025.
