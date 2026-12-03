---
id: regexp-lookahead-check-execution
kind: hole
about: [RELOOK-ORDER-1, RELOOK-ASSERTION-1, RELOOK-REFERENCE-1, RELOOK-ATOM-1, RELOOK-SET-1, RELOOK-CASE-1, RELOOK-ASSERT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher-lookahead-v2]
---

# Assertion retry, comparison order, and character predicates

The original traces could miss these changes to local retry, comparison, and atom execution.
The class and line-boundary vectors are in [adv-inherited-boundaries.rs](evidence/regexp-matcher-lookahead-v2/adv-inherited-boundaries.rs).
The reference witness isolates reversal of candidate indexing.
Reversing both operands together preserves the aligned pairs, and an observable
difference would require a separate witness, such as an earlier mismatch or an
ordered provider observation.

## Resolution

| Mutants | Retained test | Discriminator |
| --- | --- | --- |
| `S30`, `S32` | `local_retry_keeps_parent_continuation_and_restores_local_cursor` | A child branch consumes input before failing, and its retry must restore the local cursor and preserve the parent continuation. |
| `S24` | `reference_reads_distinct_pairs_in_forward_order` | Capture ab and compare against ab. Reversing the candidate alone compares mismatched pairs. |
| `S25`, `S26`, `S27` | `comparison_provider_receives_ordered_and_identical_pairs` | Log unequal fold-equivalent arguments in their specified order and verify both calls for identical values. |
| `S17`, `S39`, `S41`, `S42`, `c0146ac7a7596160` | `class_consults_in_order_and_complements_each_negation` | Check member and candidate debits, first-hit behavior, inclusive digit endpoint, and member and class negation. |
| `S44`, `S45` | `dotall_and_line_assertions_use_unicode_separators` | Exercise dotAll and the Unicode line separators used by dot and multiline assertions. |

The mutants in the table survived the initial public suite and were killed after adding the retained checks.
See the [Rust test vectors](evidence/regexp-matcher-lookahead-v2/adv-successor-paths.rs), [ported mutation results](evidence/regexp-matcher-lookahead-v2/ported-mutation.txt) and [native Cargo receipt](evidence/regexp-matcher-lookahead-v2/native-cargo-receipt.json).
