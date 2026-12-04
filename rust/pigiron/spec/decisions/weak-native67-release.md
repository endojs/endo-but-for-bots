---
id: weak-native67-release
kind: decision
status: open
affects: [WEAK67-TUPLE-1, WEAK67-QUALIFY-1]
---

# Weak collection release and exchange admission

## Decision

The profile 67 base contract admits private native execution. Release
distribution, browser execution, consumer extension and typed transfer
remain outside that admission.

## Alternatives

- Qualify targets independently, with distinct exact tuple admissions and
  regression checks for all supported state routes.
- Qualify a common delivery and exchange tuple after demonstrating identical
  point validation, replay, resource and durability behavior.
