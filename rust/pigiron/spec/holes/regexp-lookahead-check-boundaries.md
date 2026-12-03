---
id: regexp-lookahead-check-boundaries
kind: hole
about: [RELOOK-PARSE-1, RELOOK-LIMIT-1, RELOOK-BUILD-1, RELOOK-UTF16-1, RELOOK-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher-lookahead-v2]
---

# Inclusive quotas, code-point domains, and UTF-16 edges

The original suite left these edge conditions open to a one-step cutoff change or an incorrect field check.
The separate [trailing quota ruling](regexp-lookahead-trailing-quotas.md) still applies when the root has already closed.

## Resolution

| Mutants | Retained test | Discriminator |
| --- | --- | --- |
| `S02`, `S03` | `class_quota_and_build_boundary` | Accept 1024 members and reject 1025 before inspecting the first member. Check validation and build debits. |
| `S04`, `S05` | `source_unit_quota_is_inclusive_and_precedes_debit` | Accept 1048576 units and reject 1048577 at zero fuel before Decode. |
| `S06`, `S08`, `S09` | `mode_domains_and_first_deferred_construct` | Distinguish Unit and Unicode maxima and reject a range with a legal lower endpoint and an excessive upper endpoint. |
| `S11`, `S12` | `mode_domains_and_first_deferred_construct` | Defer 65536 as a finite maximum or an unbounded minimum. |
| `S18`, `S19` | `unicode_edges_and_cumulative_meter` | Decode DBFF DFFF as the maximal pair followed by a lone DFFF, with offsets 0, 2, 3. |

The mutants in the table survived the initial public suite and were killed after adding the retained checks.
See the [Rust test vectors](evidence/regexp-matcher-lookahead-v2/adv-inherited-boundaries.rs), [ported mutation results](evidence/regexp-matcher-lookahead-v2/ported-mutation.txt) and [native Cargo receipt](evidence/regexp-matcher-lookahead-v2/native-cargo-receipt.json).
