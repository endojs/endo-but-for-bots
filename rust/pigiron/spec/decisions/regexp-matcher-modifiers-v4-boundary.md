---
id: regexp-matcher-modifiers-v4-boundary
kind: decision
target: rust
status: convention
affects: [REMSCOPE-PARSE-1, REMSCOPE-LIMIT-1, REMSCOPE-BUILD-1, REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2, REMSCOPE-UTF16-1, REMSCOPE-ORDER-1, REMSCOPE-CAPTURE-1, REMSCOPE-REPEAT-1, REMSCOPE-ATOM-1, REMSCOPE-PROPERTY-1, REMSCOPE-PROPERTYWORK-1, REMSCOPE-SET-1, REMSCOPE-ASSERT-1, REMSCOPE-CASE-1, REMSCOPE-WORK-1, REMSCOPE-SCRATCH-1, REMSCOPE-STORAGE-1, REMSCOPE-ASSERTION-1, REMSCOPE-REFERENCE-1, REMSCOPE-TERMINATE-1]
sources: [upstream:ecma262-regexp-compile, upstream:ecma262-regexp-pattern]
---

# Scoped RegExp matcher operand and debit schedule

## Decision

Represent a modifier group as one unary term with the typed modifier prefix
operand.
Validation and construction charge the ordinary term events in prefix order.
Bind the updated options to the operations in the child subtree during construction.
Execution charges Visit to enter the scope and leaves the continuation, cursor and
captures in place as it transfers to the child.
The ordinary limits account for the scope in the term count and for its
descendants according to their tags.
The existing mode, capture numbering, event vocabulary and scratch bounds apply
throughout the tree.
For inputs containing no scope tag, preserve the predecessor's typed term behavior,
including rejected programs and exact event sequences.
The scope operation uses the existing decoding, validation order, predicates,
capture semantics, and failure precedence throughout its subtree.

## Alternatives

Erasing scope terms after copying options onto consuming and asserting operations
would remove their Visit events and decouple execution fuel from the scope tags of
the normalized tree.
Pushing flag state on entry and restoring it on each continuation would bring scope
unwinding into matching, choice restoration and assertion resolution.
A lexical binding keeps one deterministic debit at each scope tag and preserves
the storage quotas for continuations and saved choices.
