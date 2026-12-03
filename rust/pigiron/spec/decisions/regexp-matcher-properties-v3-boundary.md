---
id: regexp-matcher-properties-v3-boundary
kind: decision
target: rust
status: convention
affects: [regexp-matcher-properties-v3]
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-compile]
---

# Unicode property matcher operands and debit schedule

## Decision

Extend the normalized matcher boundary with an opaque Unicode 16 property identity and
an inner complement bit in each property member.
Project a standalone escape as one class with one such member.
The matcher owns the typed terms and uses the pinned immutable property-data dependency.
The existing caller-selected case provider supplies ordered candidate characters in
ignore-case mode.

Accept on the first candidate satisfying the selected membership polarity.
Use the inherited class member order and apply outer bracket negation to the union.
Reuse the range candidate debit schedule for property members.
Keep empty and universal properties in the same consuming path, preserving preparation,
input boundaries, exact fuel and continuation behavior.

The frontend owns source grammar, the exact alias spelling and range endpoint admission.
Profile routing, original source records and guest match projection belong to the
separate guest integration.

## Alternatives

Expanding properties to range members would couple source admission and matching fuel
to Unicode table cardinalities.
A precomputed case closure of the positive property followed by complement would reject
characters accepted by both polarities when their equivalence classes cross a property boundary.
