---
id: promise-codec-boundaries
kind: hole
about: [PROMISE-CODEC-DECODE-1, PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-JOB-1, PROMISE-CODEC-WORK-1]
class: check-gap
status: resolved
applied: [promise-codec]
found-by: adversary-checks
evidence: [spec/holes/evidence/promise-codec/before-port.json, spec/holes/evidence/promise-codec/semantic-mutants.json, spec/holes/evidence/promise-codec/witness-results.tsv, spec/holes/evidence/promise-codec/independent-probe.rs, spec/holes/evidence/promise-codec/native-qualification.json, gen/promise-codec/mutation.json]
---

# Promise decoder work and boundary identities

The original eleven native checks distinguished 47 of 53 semantic mutations.
Two surviving decoders gave the wrong error for malformed records with zero suffixes.
Three mutations changed a legitimate zero compartment or maximum completion identity.
The sixth performed a linear scan of the unused suffix while returning the expected error.

## Resolution

Four new checks exercise the error precedence, exact identities and bounded suffix work.
The work check compares batches of identical native calls on short and long inputs.
Timing detects the injected full scan. The fixed-width parsing paths provide the evidence
for the byte bound, including on inputs longer than either timed fixture.
All fifteen checks pass and distinguish all 53 mutations on the unchanged production code.
A separate native probe compares the wire grammar on one million deterministic byte inputs,
including checks of typed records, individual tag positions and record lengths.
