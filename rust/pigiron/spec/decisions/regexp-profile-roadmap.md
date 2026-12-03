---
id: regexp-profile-roadmap
kind: decision
target: rust
status: open
affects: [REPROFILE-LITERAL-1, REPROFILE-OBJECT-1, REPROFILE-STATE-1, REPROFILE-WIRE-1, REPROFILE-REALM-1, REPROFILE-QUAL-1, REPROTO-STRING-1, REPROTO-DURABLE-1, REEXT-CONTROL-1, REEXT-PROPS-1, REEXT-SETS-1, REEXT-SOURCE-1, REGUEST-RESULT-1]
sources: [upstream:ecma262-regexp-execution]
---

# Strict Script RegExp profile roadmap

## Decision

Stage native RegExp around a separately verified UTF-16 matcher and an
observable interoperable guest profile with literal, constructor and exec
entry points. The successor tuple must bind Code, heap, intrinsic manifest
and work schedule. Carry the existing authority and group rollback semantics
into the successor and qualify independent reopen.

## Alternatives

A literal-parse-only increment would not enable a matching witness or resolve
constructor use. A single release combining pattern control, Unicode sets and
all protocols obscures stage evidence and coupled String work.

## Open questions

Meter guest construction of native regular expressions as built-in work.
The strict profile already excludes optional Annex B syntax, and exhausting a delivery's
budget discards its private effects under the existing turn contract.
The guest projection of a successful Unicode match whose starting UTF-16 offset is the
second unit of a surrogate pair awaits adjudication. The published algorithm uses
inconsistent start and end coordinates for an empty match at that position.
The [TC39 issue](https://github.com/tc39/ecma262/issues/128) proposes using the start
of the containing character. The matcher itself works in character coordinates.
The [successor registry](../registries/script-regexp.md) assigns the proposed Code and heap
tuple and its candidate tariffs. The [native results](../registries/regexp-test262.md)
record the development implementation and its outstanding compatibility gaps.
The [native lookahead development contract](../nodes/regexp-guest-lookahead-v2.md)
retains that handling for successful interior starts.
