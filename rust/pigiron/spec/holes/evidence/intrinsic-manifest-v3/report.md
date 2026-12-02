# Intrinsic manifest v3 check adversary evidence

## Baseline blind suite

The pinned Rust graph ran 47 semantic alternatives using two jobs.
It generated zero comparison, assignment, and Boolean mutants for this source.
The revised blind-suite campaign killed 37 alternatives and left ten check gaps.
The canonical before-and-after runs used the same `semantic-mutants.json` and are recorded
in [before-port.json](before-port.json) and the
[final mutation record](../../../../gen/intrinsic-manifest-v3/mutation.json).
The first draft included two panic-inducing edits, which were rewritten and rerun against both suites.

| Mutant | Line in src/lib.rs | Requirement and fault | Killing check |
| --- | ---: | --- | --- |
| V3S04 | 224 | INTRINSIC-V3-ID-1: Intrinsic lookup trims trailing space | `adv-exact-lookup::intrinsic_lookup_rejects_padding_and_unlisted_prefixes` |
| V3S05 | 224 | INTRINSIC-V3-ID-1: Intrinsic lookup strips leading BOM | `adv-exact-lookup::intrinsic_lookup_rejects_padding_and_unlisted_prefixes` |
| V3S46 | 225 | INTRINSIC-V3-ID-1: Intrinsic lookup accepts nonempty prefixes | `adv-exact-lookup::intrinsic_lookup_rejects_padding_and_unlisted_prefixes` |
| V3S39 | 285 | INTRINSIC-V3-SHAPE-1: Own string lookup discards trailing BOM | `adv-exact-lookup::own_lookup_keeps_string_and_symbol_namespaces_distinct` |
| V3S47 | 285 | INTRINSIC-V3-SHAPE-1: Own string lookup admits prefixes one code unit short | `adv-exact-lookup::own_lookup_keeps_string_and_symbol_namespaces_distinct` |
| V3S38 | 286 | INTRINSIC-V3-SHAPE-1: Own string lookup matches symbol descriptions | `adv-exact-lookup::own_lookup_keeps_string_and_symbol_namespaces_distinct` |
| V3S35 | 305 | INTRINSIC-V3-GLOBALS-1: Symbol lookup accepts dotted guest description | `adv-exact-lookup::well_known_symbol_lookup_rejects_unlisted_spellings` |
| V3S36 | 305 | INTRINSIC-V3-GLOBALS-1: Symbol lookup accepts prefixes | `adv-exact-lookup::well_known_symbol_lookup_rejects_unlisted_spellings` |
| V3S41 | 333 | INTRINSIC-V3-GLOBALS-1: Protection strips leading BOM | `adv-exact-lookup::protection_rejects_padding_and_legacy_aliases` |
| V3S42 | 333 | INTRINSIC-V3-GLOBALS-1: Protection adds `constructor` to the protected names | `adv-exact-lookup::protection_rejects_padding_and_legacy_aliases` |

## Final campaign

The original unit passed all 14 checks with `adv-exact-lookup.rs` added.
The revised full campaign killed all 47 semantic alternatives with zero invalid runs,
timeouts, survivors or unrun cases.
Each gap was also materialized via the pinned command and checked independently.
The same added test file passed against the unmodified crate and produced an assertion verdict
against each of the ten materialized variants.
See `independent-verdicts.txt` and the individual `independent-V3S*.txt` records.

```sh
tool=rust/pigiron/.specgraph/workflow/tools/specgraph.ts
node "$tool" --root rust/pigiron check intrinsic-manifest-v3
node "$tool" --root rust/pigiron mutate intrinsic-manifest-v3 --jobs 2 \
  --extra spec/holes/evidence/intrinsic-manifest-v3/semantic-mutants.json
```
