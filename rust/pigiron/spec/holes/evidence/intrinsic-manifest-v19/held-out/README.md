# Independent held-out checks

These are the full source files supplied by the independent held-out author.
The standalone lock registers five of their tests under `gen/intrinsic-manifest-v19/check/`.
The other two remain here in the author’s original submission. The original observer already checks
inherited predecessor scalar slots, and the trailing-BOM mutation changes canonical
UTF-8 lookup, which the canonical-lookup test covers.

| Initial survivor | Ported test |
| --- | --- |
| V19A05, V19A23 | `canonical_lookup_keeps_all_boundary_bytes` |
| V19A06 | `retained_iterator_aliases_are_not_canonical` |
| V19A18 | `canonical_method_ids_are_not_protected_globals` |
| V19A19 | `utf16_queries_consume_units_after_nul` |
| V19A21 | `inherited_symbol_names_use_exact_registry_spelling` |
