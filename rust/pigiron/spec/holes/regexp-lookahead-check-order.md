---
id: regexp-lookahead-check-order
kind: hole
about: [RELOOK-PARSE-1, RELOOK-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher-lookahead-v2]
---

# First-reference validation and deferred-feature precedence

The original checks permitted reverse traversal of references in this postpass and last-wins deferral.
An earlier example with a valid first reference and an invalid later reference remained in the suite.
The first-deferral vectors are in [adv-inherited-boundaries.rs](evidence/regexp-matcher-lookahead-v2/adv-inherited-boundaries.rs).

## Resolution

| Mutants | Retained test | Discriminator |
| --- | --- | --- |
| `S15` | `invalid_reference_first_stops_the_postpass` | An invalid first reference stops after one ValidateReference even when the later reference is valid. |
| `S13`, `S14` | `mode_domains_and_first_deferred_construct` | A later explicit deferred feature or large repeat bound cannot replace the first deferred construct. |

The mutants in the table survived the initial public suite and were killed after adding the retained checks.
See the [Rust test vectors](evidence/regexp-matcher-lookahead-v2/adv-successor-paths.rs), [ported mutation results](evidence/regexp-matcher-lookahead-v2/ported-mutation.txt) and [native Cargo receipt](evidence/regexp-matcher-lookahead-v2/native-cargo-receipt.json).
