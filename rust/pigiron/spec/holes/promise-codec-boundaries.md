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

The standalone witness results record the first adversarial run.
The four permanent regression checks are in
[adv-checkpoint-boundaries.rs](../../gen/promise-codec/check/adv-checkpoint-boundaries.rs).

| Cargo check | Original survivors killed |
| --- | --- |
| `adv-checkpoint-boundaries::invalid_gate_tag_precedes_trailing_bytes` | S41 |
| `adv-checkpoint-boundaries::queue_suffix_is_trailing_data` | S49 |
| `adv-checkpoint-boundaries::reaction_job_compartment_and_completion_boundaries` | S51, S52, S53 |
| `adv-checkpoint-boundaries::gate_rejection_work_is_independent_of_suffix_length` | S50 |

The work check compares batches of identical native calls on short and long inputs.
Timing detects the injected full scan. The fixed-width parsing paths provide the evidence
for the byte bound, including on inputs longer than either timed fixture.
All fifteen checks pass and distinguish all 53 mutations on the unchanged production code.
A separate native probe compares the wire grammar on one million deterministic byte inputs,
including checks of typed records, individual tag positions and record lengths.
