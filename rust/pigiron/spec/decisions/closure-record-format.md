---
id: closure-record-format
kind: decision
status: convention
affects: [CLOSURE-RECORD-HEADER-1, CLOSURE-RECORD-SCOPES-1, CLOSURE-RECORD-BOUNDS-1]
---

# Retained closure point format

## Decision

Keep the existing [Script execution schema](../registries/script-execution.md).
The artifact's own frame encodes integer operands little-endian.
The separate persisted closure value encodes integer fields big-endian.
The number of ordered capture IDs is determined by the point value's byte length, and
the delivery applies the published 256-scope quota.
An independent codec checks byte validity and leaves reference consistency and authority
to the VM that owns the containing checkpoint.

## Alternatives

A length field would duplicate information from the point envelope.
Checking the artifact and scope graph in the codec would require storage and mix byte validity
with authority.
