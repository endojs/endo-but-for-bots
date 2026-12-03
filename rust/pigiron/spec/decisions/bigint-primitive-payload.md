---
id: bigint-primitive-payload
kind: decision
target: rust
status: convention
affects: [BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1]
sources: [upstream:ecma262-bigint-arithmetic]
---

# BigInt primitive payload convention

## Decision

The [native representation](../nodes/bigint-representation.md) uses a sign octet
and minimal unsigned big-endian magnitude inside an externally framed region.
The sign octet and top magnitude byte suffice to check canonicality.
Output windows translate between byte and arithmetic views using exact lengths.
Native checks qualify this convention independently of its adoption in guest
formats.

## Alternatives

A little-endian limb dump would bind byte order and padding to the arithmetic
representation. Minimal two's complement requires sign extension rules and can
require a carry through the magnitude during conversion. A length inside the
payload would duplicate the framing used by heap Values and variable-width Code
constants.
