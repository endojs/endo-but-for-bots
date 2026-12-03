---
id: regexp-lookahead-frontend-roadmap
kind: decision
target: rust
status: convention
affects:
  - REEXT-CONTROL-1
  - REFLOOK-GOAL-1
  - REFLOOK-LEX-1
  - REFLOOK-FLAGS-1
  - REFLOOK-PATTERN-1
  - REFLOOK-ESCAPE-1
  - REFLOOK-CLASS-1
  - REFLOOK-CONTROL-1
  - REFLOOK-REFERENCE-1
  - REFLOOK-UNCHECKED-1
  - REFLOOK-DECIMAL-1
  - REFLOOK-NORMAL-1
  - REFLOOK-PROJECT-1
  - REFLOOK-WORK-1
  - REFLOOK-LIMIT-1
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-construction]
---

# Frontend and routing roadmap for lookahead and numeric references

## Decision

The [native frontend contract](../nodes/regexp-frontend-lookahead-v2.md) defines
lookahead and numeric reference admission. Preserve the
strict lexical goals, raw UTF-16 source, flags and invalid-versus-unchecked
classification. Define admission for both lookahead bodies and decimal
references, including capture counting in syntactically checked deferred
bodies, whole-body numeric eligibility and decimal comparison charges.
Directly quantified lookahead is a grammar error in the core grammar,
while a valid grouped assertion can normalize into a Repeat with a
LookAhead child. Continue to check numeric syntax inside character classes
according to the core grammar.

The frontend contract must pin prefix normalization, slot conversion,
source-order deferral and the Emit and Project actions. Compare it against
the locked frontend on the shared domain and include malformed grammar,
over-quota capture counts, forward references, deferred lookbehind mixed
with numeric references, and direct versus grouped quantification.

After both leaves have independent native evidence, a separate integration
specification must select and verify a coherent frontend, matcher and case
provider at literal admission, dead Code verification and constructor
compilation. It must map work debits onto the guest balance, preserve the
distinction between ordinary failure and administrative termination, and
project each defined capture through the character-to-unit boundary map
independently of the full match span. Profile selection and registry changes
belong to that integration specification.

## Alternatives

Parsing within the matcher would combine grammar classification with the
typed tree boundary. Routing either successor leaf in isolation would leave
the guest without evidence for the normalized representation and its
corresponding fuel schedule.

## Native qualification

The [frontend qualification review](../holes/evidence/regexp-frontend-lookahead-v2/review.md)
records 22 public Rust tests, five residual public mutation gaps and their auxiliary probes.
The [native profile 44 integration](regexp-guest-lookahead-development.md)
selects the frontend and matcher for guest admission and execution.
The [qualification registry](../registries/regexp-test262-lookahead-v2.md)
records the native conformance, restart and checkpoint results.
