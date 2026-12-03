---
id: regexp-matcher-physical-scratch
kind: hole
about: [REMATCH-SCRATCH-1]
found-by: adversary-checks
class: outside-contract
status: resolved
applied: [regexp-matcher]
---

# Distinguish live continuation limits from physical vector lengths

Three changes to the native arena's reference counts survived the public contract checks.
An independent source review identified leftover arena slots in the altered versions.
The matcher specifies limits on live choices and continuations and fallible storage growth.
The exact capacity of a native vector and equality of those capacities between two calls
are outside the public contract.

## Resolution

Classify these three mutations as unpromised physical storage behavior.
Keep the representation-specific measurement so that a change in this implementation can be
investigated without assigning its vector layout to every implementation.
The [native observer](evidence/regexp-matcher/native-scratch-observer.rs) measures the
largest observed vector length during an attempt using a collection test double.
It prepares the input before turning on observation and checks the complete returned span.
The actual byte footprint and physical allocator behavior are outside this measurement.

| Implementation | 64 mandatory repetitions | 4,096 mandatory repetitions |
| --- | ---: | ---: |
| Reviewed implementation | 3 | 3 |
| `83f7159d3b93bf9d` | 129 | 8,193 |
| `150e996a5208036d` | 192 | 12,288 |
| `575d59924d92967b` | 66 | 4,098 |

The [native results](evidence/regexp-matcher/native-scratch-observations.txt) show each
altered implementation fails this representation-specific regression test.
For reproduction, materialize the selected mutation with `specgraph mutate regexp-matcher
--materialize ID DIR`, compile the observer with Rust 1.91.1 `--edition=2024 --test`,
and run its `scratch_collection_length_stays_stable_across_repetition` test with
`PIGIRON_REMATCH_CANDIDATE` set to that checkout's `gen/regexp-matcher/src/lib.rs`.
