---
id: regexp-pattern-extensions
kind: behaviour
target: rust
world: closed
prefix: REEXT
depends: [regexp-matcher]
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-compile]
---

# Native RegExp pattern extensions

## Contract

Close the ES2025 pattern admission domain after the first matching profile
through separately lockable pattern control, Unicode property and Unicode sets
increments. Use the primary ECMA-262 and Unicode 16.0 pins in the roadmap.
The [native successor matcher](regexp-matcher-lookahead-v2.md) specifies positive and
negative lookahead and numeric backreferences.
Its integration retains the other control and Unicode requirements below.
The [Unicode 16 code-point property registry](../registries/regexp-unicode-properties-16.md)
pins the RegExp u-mode membership and alias inputs for REEXT-SOURCE-1.
The [candidate guest property integration](../registries/script-regexp-unicode-properties.md)
tracks the production admission, matcher, durability and conformance gates for REEXT-PROPS-1.

## Requirements

- **REEXT-CONTROL-1** — Match lookaround, numeric and named backreferences, duplicate names and localized modifiers with ES continuation semantics.
- **REEXT-PROPS-1** — Validate exact ES aliases and apply Unicode-mode property and complement semantics from Unicode 16.0 data.
- **REEXT-SETS-1** — Implement v-mode sets, intersection, subtraction, and finite strings with exact case and consumption ordering.
- **REEXT-SOURCE-1** — Freeze byte provenance of all primary Unicode inputs and independently verify table and matcher boundaries.

## Vectors

| Requirement | Independent observation |
| --- | --- |
| REEXT-CONTROL-1 | Reverse-direction lookbehind captures, nonparticipating backreferences and mutually exclusive duplicate names return their specified captures. Scoped flags are restored after the group. |
| REEXT-PROPS-1 | Latin Script and Script_Extensions differ on characters shared across scripts; aliases differing only by spelling case fail admission. Unicode 16 additions match their assigned script. |
| REEXT-SETS-1 | Finite-string atoms with shared prefixes try specified longer choices first; case-insensitive complements distinguish u from v. A complemented property of strings is invalid. |
| REEXT-SOURCE-1 | Independent primary UCD parser verifies normalized ranges, default values, singleton boundaries and all table digests; no platform paths alter match output. |

## Decisions

Release these capabilities in independently checkable increments.

## Open questions

Lock the remaining UnicodeSetsMode inputs before generating its tables.
Track Annex B admission as a separate decision.
