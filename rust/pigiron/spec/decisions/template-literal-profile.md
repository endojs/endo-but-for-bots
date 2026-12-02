---
id: template-literal-profile
kind: decision
target: rust
status: convention
affects: [LANG-PROFILE-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, AOT-GATES-1]
sources: [upstream:ecma262-template-realm, upstream:ecma262-template-syntax, upstream:ecma262-template-parse-node]
---

# Template literal release and site representation

## Decision

Admit ES2025 template syntax at the existing untrusted Script admission and verifier
boundaries. Use profile, checkpoint and schedule 30 and the manifest already locked
for 29. Inherit the fixed Call and operand-stack ceilings, String bound and checked
source and artifact limits. Use explicit String conversion and one final concatenation.
Reuse ordinary continuation operands and point-based Array descriptors.

PigIron has one Realm per isolate and compartment-local admission authority. The
immutable verified Code artifact and its unique TemplateObject instruction represent
a compiled Parse Node. Repeated evaluation of an admission reuses the same artifact
instance. Fresh ECMAScript parses produce separate parse instances. A lineage-local
point key combines exact artifact digest, function number and function-relative
instruction offset. Populate it lazily and
durably and keep it within the existing atomic delivery boundary.

## Alternatives

Keying by the cooked or raw content would make distinct Parse Nodes share object
identities. Keying by compartment would give a single Realm multiple registries.
Keying by AST addresses or transient verifiers would lose identity on cold reload.
Adding a dedicated continuation format would require additional restore validation
for information already carried by ordinary operands. Using repeated concatenation
would charge or copy an increasingly long prefix for each substitution.
