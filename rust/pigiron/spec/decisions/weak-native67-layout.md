---
id: weak-native67-layout
kind: decision
status: needs-owner
affects: [WEAK67-WRAPPER-1, WEAK67-KEY-1, WEAK67-POINT-1, WEAK67-LAYOUT-1, WEAK67-DURABLE-1]
---

# Weak collection points use separate membership and value indexes

## Decision

Use Heap object header values 25 and 26 and key prefixes 1c, 1d and 1e
for WeakMap membership, WeakMap value and WeakSet membership respectively,
all hexadecimal. Frame map values using the selected membership's exact
four-byte big-endian width. Frame Set membership with byte 01. Make all
shared intrinsic key identities name-backed regardless of the input Value
spelling. Route typed weak prefixes in SQLite user_version 4, retaining
layout 3's original schema and routing under its own discriminator.
Separate membership and selected value into dedicated covering primary-key
indexes. Keep both indexes in the same expected-head durability boundary.

Reason: the prior Heap point catalog uses binary families 01 through 1b,
with additional ASCII families starting `script-`. Proxy and revoker
extend the object header catalog through 24. The new assignments preserve
every earlier typed address and distinguish user data in earlier formats
by its existing origin. A membership probe materializes only the selected
fixed-width header. The companion index confines payload traffic independently
of wake paths and allows bounded Value admission before transfer into guest memory.

## Alternatives

- Reuse the shared layout-3 record table. Unrelated point paths can traverse
  pages populated by weak keys and selected payloads, and the same physical
  discriminator would identify different routing.
- Put framed Values inline with membership. A backend would need to prove
  it can seek or update a selected header without materializing or examining
  that Value.
- Reuse ordinary intrinsic Value writer encodings as weak key bytes. The
  canonical name and a compact alias could lead to different physical rows
  when a valid reference preserves its source encoding.
