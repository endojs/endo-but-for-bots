---
id: regexp-matcher-v1
kind: decision
target: rust
status: convention
affects: [regexp-matcher]
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-compile, upstream:ecma262-regexp-execution]
---

# Native RegExp matcher v1 boundary

## Decision

Build one generated matcher leaf with a normalized prefix-tree interface.
The matcher compiles and runs the supported normalized tree. The native
RegExp frontend owns ECMA-262 grammar, character/escape normalization, flag
syntax and feature classification. It handles invalid flags and syntax before
passing a parser-confirmed deferred construct to matcher admission. If a
bounded frontend cannot fully classify a raw input, a profile admission or
resource outcome may be returned. No syntax error is inferred from a
recognized deferred token alone. Matcher InvalidProgram is a frontend or
artifact-validation fault, not a guest SyntaxError.

Plain and noncapturing grouping lower to their contained term, empty
alternatives to Empty, and ordered concatenation and disjunction lower
to binary Seq and Alt, respectively, left-associated in source order.
A single atom/alternative needs no binary wrapper. Capturing groups retain
a Capture term in opening-parenthesis order. Quantifiers lower to Repeat. For any finite decimal bound above 65535,
check ECMAScript's minimum/maximum ordering in the mathematical domain before
lowering the quantified atom to Deferred(RepeatBound). The frontend completes
grammar and static validation even for a subtree it will replace.
Anchors and word-boundaries to assertion terms. Flags i, m and s select
matching options, u selects the Unicode input/pattern domain, and g, y and
d remain guest operations. Valid v is a frontend profile deferral.
The native frontend needs the exact pinned ES grammar and stage evidence
before the guest profile is promoted.

AOT tracks literal pattern and flag source through native parsing and
frontend admission, independent of runtime guest fuel. Its bounded ingress
build or verify path pays the compile ledger against an ingress budget.
Execution of a validated literal allocates a fresh realm-correct RegExp
through the guest object path. It need not recompile during literal
evaluation. Dynamic RegExp source conversion and flags validation run as
guest operations, and native source scanning, grammar, frontend
normalization and matcher compile consume deterministic guest work.
This leaf specifies the matcher portion of that debit. Before calling it,
the dynamic entry point provides the remaining execution fuel; on exit it
incorporates spent into the same execution balance before applying the result.
Guest input preparation, search/attempt and result projection also consume
their applicable guest ledgers. Exhaustion has the existing engine typed
failure and group rollback semantics. The matcher records physical
reservation failure separately from deterministic fuel and profile limits.
No guest state crosses its boundary. Caching cannot skip logical charges
for the same guest entry point.

The minimum cross-process datum is the original pattern as counted UTF-16
units, with the original accepted flags and an enclosing profile/version
binding. Arbitrary lone surrogates and zero units survive that transport.
Flags carry enough information for guest object flags, including g, y and d.
Native compiled matcher state, pointer offsets, prepared inputs and scratch
need no wire encoding. A reader rebuilds validated derived state from the
source after verifying the enclosing artifact and applying ingress bounds.
The Code, heap and profile readers own framing, byte order, tag assignment
and canonical flag representation. Version 1 pins the event meanings and
resource limits through the executing profile. A different frontend
normalization that changes the tree or the logical charge needs a different
qualification of that profile.

The guest bridge owns UTF-16 lastIndex and result projection, including the
policy for an arbitrary Unicode probe inside a surrogate pair. The leaf takes
only prepared character boundaries and returns only spans in that coordinate
system. The guest policy cannot change a result for an identical leaf call.
Annex B policy is a frontend/profile concern.

## Alternatives

A raw pattern API would require the whole grammar and static validation
boundary in the matcher crate. Persisting executable matcher instructions
requires a new verifier for derived state. Making UTF-16 probes the matcher
coordinate system couples character matching to guest lastIndex projection.
