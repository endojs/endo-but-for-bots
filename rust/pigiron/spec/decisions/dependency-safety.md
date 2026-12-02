---
id: dependency-safety
kind: decision
status: decided
affects: [RUST-SAFE-1, RUST-BOUNDARY-1, sqlite, BROWSER-EXECUTE-1]
---

# Safe Rust and native SQLite

## Decision

PigIron forbids unsafe code in all its own Rust, including generated source, adapters, and
test and build targets.
The owner permits a reviewed third-party in-process Rust binding to SQLite's C API.
Before enabling the native feature, record the exact binding, underlying FFI dependency,
SQLite library source, versions, enabled features, required unsafe boundary and review.
The exception covers the reviewed binding stack. Other dependencies retain the existing rule.
The browser core builds with native SQLite linkage disabled.

## Alternatives

A separately hosted adapter may implement the same logical contract.
Its deployment and communication costs are an embedding choice.
