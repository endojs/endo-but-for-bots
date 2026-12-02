# Independent intrinsic-manifest-v4 check comparison

The original suite killed 24 of 45 mutants (53.3%), including the only mechanical mutant, and accepted 21 semantic mutants, all classified as requirement gaps. With adv-exact-metadata-queries.rs added, the same source killed all 45 (100.0%). Neither run skipped a mutant, timed out or reported an invalid mutant. No implementation defect was identified.

| Mutant | Location | Requirement and mutation | Result before | Killing check after |
| --- | --- | --- | --- | --- |
| AV4S12 | src/lib.rs:38 | ID-1: bridge String as Object | killed | enumerates_exact_added_and_shared_identities, exact_delta_preserves_every_shared_object_row, string_factory_and_iterator_have_exact_locked_shape |
| AV4S11 | src/lib.rs:43 | ID-1: give introduced identity a projection | killed | enumerates_exact_added_and_shared_identities |
| AV4S33 | src/lib.rs:103 | CLOSED-1: drop predecessor object references | killed | exact_delta_preserves_every_shared_object_row, string_factory_and_iterator_have_exact_locked_shape, ordered_all_global_and_protected_metadata_matches_v3 |
| AV4S31 | src/lib.rs:116 | CLOSED-1: use setter as lifted getter | killed | exact_delta_preserves_every_shared_object_row |
| AV4S32 | src/lib.rs:121 | CLOSED-1: lift a symbol key as a string | killed | exact_delta_preserves_every_shared_object_row, descriptors_are_closed_frozen_and_lookup_matches_exact_keys |
| AV4S44 | src/lib.rs:132 | GLOBALS-1: replace compartment global recipe with constructor | killed | ordered_all_global_and_protected_metadata_matches_v3 |
| AV4S28 | src/lib.rs:162 | SHAPE-1: native methods constructible | killed | string_factory_and_iterator_have_exact_locked_shape |
| 89c1c9bd12962018 | src/lib.rs:198 | Comparison reversal | killed | exact_delta_preserves_every_shared_object_row, string_factory_and_iterator_have_exact_locked_shape, descriptors_are_closed_frozen_and_lookup_matches_exact_keys |
| AV4S30 | src/lib.rs:199 | SHAPE-1: prepend String factory descriptor | killed | exact_delta_preserves_every_shared_object_row, string_factory_and_iterator_have_exact_locked_shape |
| AV4S26 | src/lib.rs:201 | SHAPE-1: factory descriptor points to prototype | killed | exact_delta_preserves_every_shared_object_row, string_factory_and_iterator_have_exact_locked_shape |
| AV4S34 | src/lib.rs:207 | CLOSED-1: drop predecessor prototypes | killed | exact_delta_preserves_every_shared_object_row |
| AV4S29 | src/lib.rs:226 | SHAPE-1: inherit function prototype | killed | string_factory_and_iterator_have_exact_locked_shape |
| AV4S27 | src/lib.rs:231 | SHAPE-1: next descriptor points to factory | killed | string_factory_and_iterator_have_exact_locked_shape |
| AV4S25 | src/lib.rs:232 | SHAPE-1: omit the space in the brand tag | killed | string_factory_and_iterator_have_exact_locked_shape |
| AV4S10 | src/lib.rs:241 | ID-1: reverse byte ordering | killed | adv-exact-metadata-queries::intrinsic_metadata_rejects_noncanonical_utf8_names, enumerates_exact_added_and_shared_identities, exact_delta_preserves_every_shared_object_row, string_factory_and_iterator_have_exact_locked_shape, descriptors_are_closed_frozen_and_lookup_matches_exact_keys |
| AV4S01 | src/lib.rs:255 | ID-1: trim surrounding Unicode whitespace | killed | adv-exact-metadata-queries::intrinsic_metadata_rejects_noncanonical_utf8_names, canonical_lookup_uses_exact_bytes |
| AV4S02 | src/lib.rs:255 | INTRINSIC-V4-ID-1: trim trailing tab | survived, gap | adv-exact-metadata-queries::intrinsic_metadata_rejects_noncanonical_utf8_names |
| AV4S03 | src/lib.rs:255 | INTRINSIC-V4-ID-1: trim trailing BOM | survived, gap | adv-exact-metadata-queries::intrinsic_metadata_rejects_noncanonical_utf8_names |
| AV4S04 | src/lib.rs:255 | ID-1: trim leading BOM | killed | canonical_lookup_uses_exact_bytes |
| AV4S05 | src/lib.rs:255 | ID-1: truncate at NUL | killed | canonical_lookup_uses_exact_bytes |
| AV4S06 | src/lib.rs:255 | INTRINSIC-V4-ID-1: accept lowercased profile name | survived, gap | adv-exact-metadata-queries::intrinsic_metadata_rejects_noncanonical_utf8_names |
| AV4S07 | src/lib.rs:255 | ID-1: accept citation notation as an alias | killed | canonical_lookup_uses_exact_bytes |
| AV4S08 | src/lib.rs:255 | INTRINSIC-V4-ID-1: normalize fullwidth dot | survived, gap | adv-exact-metadata-queries::intrinsic_metadata_rejects_noncanonical_utf8_names |
| AV4S09 | src/lib.rs:255 | ID-1: accept string symbol notation | killed | canonical_lookup_uses_exact_bytes |
| AV4S13 | src/lib.rs:269 | INTRINSIC-V4-SHAPE-1: drop leading BOM from property keys | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S14 | src/lib.rs:269 | INTRINSIC-V4-SHAPE-1: drop trailing BOM from property keys | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S15 | src/lib.rs:269 | INTRINSIC-V4-SHAPE-1: drop leading NUL from property keys | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S16 | src/lib.rs:269 | SHAPE-1: drop trailing NUL from property keys | killed | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys, descriptors_are_closed_frozen_and_lookup_matches_exact_keys |
| AV4S17 | src/lib.rs:269 | INTRINSIC-V4-SHAPE-1: trim trailing spaces from property keys | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S18 | src/lib.rs:269 | INTRINSIC-V4-SHAPE-1: discard leading lone high surrogate | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S19 | src/lib.rs:269 | INTRINSIC-V4-SHAPE-1: truncate property key code units to eight bits | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S21 | src/lib.rs:274 | INTRINSIC-V4-SHAPE-1: ASCII-fold property lookup | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S20 | src/lib.rs:275 | INTRINSIC-V4-SHAPE-1: treat symbol description as string key | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S22 | src/lib.rs:275 | INTRINSIC-V4-SHAPE-1: query inherited string descriptors except prototype known to require own-only | survived, gap | adv-exact-metadata-queries::string_metadata_queries_use_exact_own_keys |
| AV4S23 | src/lib.rs:284 | INTRINSIC-V4-SHAPE-1: query inherited symbol descriptors only for shared IDs (and native functions) | survived, gap | adv-exact-metadata-queries::symbol_metadata_queries_use_exact_own_keys |
| AV4S24 | src/lib.rs:284 | INTRINSIC-V4-SHAPE-1: fallback to first symbol row when species is missing | survived, gap | adv-exact-metadata-queries::symbol_metadata_queries_use_exact_own_keys |
| AV4S39 | src/lib.rs:293 | INTRINSIC-V4-GLOBALS-1: trim whitespace from symbol names | survived, gap | adv-exact-metadata-queries::exact_protection_and_symbol_names_match_v3 |
| AV4S40 | src/lib.rs:293 | GLOBALS-1: trim BOM from symbol names | killed | symbols_keep_exact_predecessor_identities |
| AV4S41 | src/lib.rs:293 | GLOBALS-1: truncate symbol names at NUL | killed | symbols_keep_exact_predecessor_identities |
| AV4S42 | src/lib.rs:293 | INTRINSIC-V4-GLOBALS-1: accept @@-spelled symbol names | survived, gap | adv-exact-metadata-queries::exact_protection_and_symbol_names_match_v3 |
| AV4S43 | src/lib.rs:300 | GLOBALS-1: reverse global recipe order | killed | ordered_all_global_and_protected_metadata_matches_v3 |
| AV4S35 | src/lib.rs:304 | INTRINSIC-V4-GLOBALS-1: protect new constructor spelling | survived, gap | adv-exact-metadata-queries::exact_protection_and_symbol_names_match_v3 |
| AV4S36 | src/lib.rs:304 | INTRINSIC-V4-GLOBALS-1: strip trailing spaces when checking protection | survived, gap | adv-exact-metadata-queries::exact_protection_and_symbol_names_match_v3 |
| AV4S37 | src/lib.rs:304 | INTRINSIC-V4-GLOBALS-1: strip leading NUL when checking protection | survived, gap | adv-exact-metadata-queries::exact_protection_and_symbol_names_match_v3 |
| AV4S38 | src/lib.rs:304 | INTRINSIC-V4-GLOBALS-1: truncate protected-name UTF-16 units | survived, gap | adv-exact-metadata-queries::exact_protection_and_symbol_names_match_v3 |

Reproduce in a private PigIron copy with its generated dependency closure and Node dependencies available.
Run the following in the PigIron root before and after porting the independent check.

```sh
node .specgraph/workflow/tools/specgraph.ts --root . mutate intrinsic-manifest-v4 \
  --jobs 3 --extra spec/holes/evidence/intrinsic-manifest-v4/semantic-mutants.json --rerun
```

The generated Cargo package declares no features. The target uses Rust 1.91.1 with
the default feature selection and the generated Cargo lockfile. The SHA-256 of
the predecessor unit's reviewed `gen/intrinsic-manifest-v3/lock.json` was
`8cb6678921d8e3461e1035a656e9b05ed0957f0a78ff6716c001e7c1c8af79d9`.
The paired original and mutant AV4S23 assertion is recorded in representative-pair.txt.

The original gaps fall under ID-1 (UTF-8 variants), SHAPE-1 (UTF-16, inherited and absent symbol queries), and GLOBALS-1 (protected-name and symbol spelling variants). The mutations exercised inherited descriptor edges but did not cover guest dispatch, realm view selection or StringData runtime behavior. The v3 lookup excludes all additions in the added check. All still-earlier views require a separate integration probe because the isolated v4 Cargo unit directly depends on v3 only.

## Browser host imports

The original metadata package passed the native checks but introduced the
`wasi_snapshot_preview1.random_get` import when linked for the browser.
A fresh independent check compiled a consumer for `wasm32-wasip1` and inspected
its actual import table. Running the [import check](../../../../gen/intrinsic-manifest-v4/check/checks.rs)
against the original source produced exit code 42. Red-first recorded one assertion
failure and eleven passing checks before the implementation changed.
The revised manifest stores its rows in canonical name order. Independent builds of
the updated probe reported only `fd_write`, `environ_get`, `environ_sizes_get`, and
`proc_exit`. Real Chrome also ran both VM transfer and Test262 fixtures.

The updated campaign rejected 46 of 46 mutations, including a request for a random
hash seed during initialization. The enumeration mutation reverses only the public
ID sequence so each canonical identity remains independently queryable.
The original evidence uses the pre-change mutation definitions from commit `6e7796eeb`.
