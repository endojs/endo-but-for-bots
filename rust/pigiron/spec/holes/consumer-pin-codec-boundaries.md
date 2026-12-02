---
id: consumer-pin-codec-boundaries
kind: hole
about: [PIN-CODEC-RECORD-1, PIN-CODEC-KEY-1, PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1]
class: check-gap
status: resolved
applied: [consumer-pin-codec]
found-by: adversary-checks
evidence: [spec/holes/evidence/consumer-pin-codec/before-port.json, spec/holes/evidence/consumer-pin-codec/semantic-mutants.json, spec/holes/evidence/consumer-pin-codec/witnesses.rs, spec/holes/evidence/consumer-pin-codec/witnesses.log, spec/holes/evidence/consumer-pin-codec/independent-probe.rs, gen/consumer-pin-codec/mutation.json]
---

# Exact pin formats at sparse field boundaries

The six original native checks detected 22 of 41 semantic mutations.
The other 19 each change a public encoding or an acceptance decision specified by the node.
For example, a 44-byte record with two trailing zeroes must be rejected.
A record with a zero secret and maximum home remains valid.
An issuance counter of 2^64 must preserve its high word.

## Resolution

Five additional native checks exercise those inputs and the remaining recorded witnesses.
Each witness passes against the original codec and fails against its corresponding mutation.
All 11 checks pass on the unchanged production source and distinguish all 41 mutations.
The independent probe also compares 200,000 cases for each of the four record types
and exercises wrong lengths at eight offsets with inputs up to eight MiB.
