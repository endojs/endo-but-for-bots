# Standalone intrinsic-manifest-v20 mutation review

The unmodified suite is the six tests at f20ef9d25c1d4cb95445d2f1799279d570b6195f.
The Rust operator inventory is empty and all 54 independently supplied semantic variants ran.
The official baseline run recorded 37 killed, 1 invalid, 0 timeouts and 16 survivors.
The survivors comprise 13 check gaps, 3 equivalent changes and 0 unpromised changes.
The augmented suite passed 9/9 on the untouched implementation.
The official augmented mutation run killed each of the 14 selected variants.

| Variant | Location | Semantic change | Initial verdict | Classification and held-out proof |
| --- | --- | --- | --- | --- |
| S01 | `src/lib.rs:113` | Forget to reserve the successor identity | killed |  |
| S02 | `src/lib.rs:114` | Invert byte ordering | invalid | Descending sort also violates binary-search preconditions, so rejection yielded no valid test verdict. |
| S03 | `src/lib.rs:114` | Confuse first path segment with canonical identity | killed |  |
| S04 | `src/lib.rs:36` | Lose one retained lift | killed |  |
| S05 | `src/lib.rs:42` | Project retained String to the wrong identity | killed |  |
| S06 | `src/lib.rs:43` | Back-project a novel object as a neighboring method | killed |  |
| S07 | `src/lib.rs:195` | Drop retained prototype edges | killed |  |
| S08 | `src/lib.rs:148` | Drop object-valued own edges | killed |  |
| S09 | `src/lib.rs:152` | Drop getter edges | killed |  |
| S10 | `src/lib.rs:153` | Fill missing setter with getter identity | killed |  |
| S11 | `src/lib.rs:153` | Drop setter edges | killed |  |
| S12 | `src/lib.rs:164` | Drop object-valued globals | killed |  |
| S13 | `src/lib.rs:165` | Confuse the two compartment recipes | killed |  |
| S14 | `src/lib.rs:123` | Change global enumeration order | killed |  |
| S15 | `src/lib.rs:162` | Lose exact spelling of a global name | killed |  |
| S16 | `src/lib.rs:168` | Flip global writability | killed |  |
| S17 | `src/lib.rs:144` | Flip retained own enumerability | killed |  |
| S18 | `src/lib.rs:144` | Flip retained own configurability | killed |  |
| S19 | `src/lib.rs:198` | Flip retained extensibility | killed |  |
| S20 | `src/lib.rs:197` | Use retained call dispatch for construction | killed |  |
| S21 | `src/lib.rs:259` | Assign the String prototype slot to objects without slots | survived | Equivalent. INTRINSIC-STRCCA-ID-1 and INTRINSIC-STRCCA-SHAPE-1 are unchanged. v19 has no scalar slot for String.prototype, so the fallback is None for every callable input. |
| S22 | `src/lib.rs:192` | Insert the owner descriptor one position too late | killed |  |
| S23 | `src/lib.rs:192` | Wire the new descriptor to the owning prototype instead of the function | killed |  |
| S24 | `src/lib.rs:192` | Leave the owner method configurable | killed |  |
| S25 | `src/lib.rs:192` | Make the owner method enumerable | killed |  |
| S26 | `src/lib.rs:192` | Lose the shared new method identity | killed |  |
| S27 | `src/lib.rs:210` | Use ordinary object prototype instead of function prototype | killed |  |
| S28 | `src/lib.rs:213` | Make the new function noncallable | killed |  |
| S29 | `src/lib.rs:214` | Make the new function constructible | killed |  |
| S30 | `src/lib.rs:215` | Leave the new function extensible | killed |  |
| S31 | `src/lib.rs:207` | Use length two from a neighboring String method | killed |  |
| S32 | `src/lib.rs:208` | Use canonical identity as function name instead of the display name | killed |  |
| S33 | `src/lib.rs:207` | Reverse new function own-key order | killed |  |
| S34 | `src/lib.rs:182` | Leave new data properties writable | killed |  |
| S35 | `src/lib.rs:232` | Trim surrounding whitespace in canonical queries | survived | Gap. INTRINSIC-STRCCA-API-1 requires exact UTF-8 names. The whitespace-trimmed lookup accepts ' String'. Augmented failure in `adv-exact-queries::canonical_names_reject_whitespace_and_alternate_spellings`. |
| S36 | `src/lib.rs:232` | Ignore trailing field separators in canonical queries | killed |  |
| S37 | `src/lib.rs:232` | Accept spec-style percent-delimited names | survived | Gap. INTRINSIC-STRCCA-API-1 requires exact UTF-8 names. '%String%' must miss even though the undecorated name is canonical. Augmented failure in `adv-exact-queries::canonical_names_reject_whitespace_and_alternate_spellings`. |
| S38 | `src/lib.rs:232` | Use case-insensitive fallback for canonical queries | killed |  |
| S39 | `src/lib.rs:232` | Use global root qualifier as an alias | survived | Gap. INTRINSIC-STRCCA-API-1 requires exact UTF-8 names. 'globalThis.String' aliases the canonical 'String'. Augmented failure in `adv-exact-queries::canonical_names_reject_whitespace_and_alternate_spellings`. |
| S40 | `src/lib.rs:232` | Interpret a NUL as the end of the input name | killed |  |
| S41 | `src/lib.rs:243` | Traverse prototype chain for an own string query | killed |  |
| S42 | `src/lib.rs:243` | Discard NUL in retained own-key queries outside the new owner | survived | Gap. INTRINSIC-STRCCA-API-1 preserves exact UTF-16 own key lookup. Discarding U+0000 changes a retained owner's 'length\0' query. Augmented failure in `adv-exact-queries::retained_own_keys_reject_normalized_and_symbol_spellings`. |
| S43 | `src/lib.rs:243` | Discard unmatched surrogates in retained own-key queries outside the new owner | survived | Gap. INTRINSIC-STRCCA-API-1 explicitly requires ill-formed UTF-16 misses. Removing an unmatched surrogate admits a retained owner's 'length' with a surrogate appended. Augmented failure in `adv-exact-queries::retained_own_keys_reject_normalized_and_symbol_spellings`. |
| S44 | `src/lib.rs:243` | Fold ASCII case for retained own string keys only | survived | Gap. INTRINSIC-STRCCA-API-1 preserves exact case for every own key, including a retained callable's 'LENGTH'. Augmented failure in `adv-exact-queries::retained_own_keys_reject_normalized_and_symbol_spellings`. |
| S45 | `src/lib.rs:243` | Trim whitespace for retained own string keys only | survived | Gap. INTRINSIC-STRCCA-API-1 preserves exact spacing for every own key. 'slice ' is distinct from the String prototype's 'slice'. Augmented failure in `adv-exact-queries::retained_own_keys_reject_normalized_and_symbol_spellings`. |
| S46 | `src/lib.rs:243` | Allow lookup of an own symbol by its bare string spelling | survived | Gap. INTRINSIC-STRCCA-API-1 distinguishes own symbol and string keys. The String prototype's Symbol.iterator is not matched by the string 'iterator'. Augmented failure in `adv-exact-queries::retained_own_keys_reject_normalized_and_symbol_spellings`. |
| S47 | `src/lib.rs:254` | Traverse prototype chain for an own symbol query | killed |  |
| S48 | `src/lib.rs:269` | Accept a space before an otherwise protected name | survived | Gap. INTRINSIC-STRCCA-ID-1 keeps the predecessor protected-name predicate. ' String' is not the exact spelling of the protected global. Augmented failure in `adv-exact-queries::protected_and_symbol_names_retain_exact_predecessor_queries`. |
| S49 | `src/lib.rs:269` | Treat other protected names as C strings but retain exact String check | survived | Gap. INTRINSIC-STRCCA-ID-1 keeps the predecessor protected-name predicate. A retained protected name such as 'Object' followed by NUL must miss. Augmented failure in `adv-exact-queries::protected_and_symbol_names_retain_exact_predecessor_queries`. |
| S50 | `src/lib.rs:269` | Strip BOM for retained protected names other than the new owner family | survived | Gap. INTRINSIC-STRCCA-ID-1 keeps the predecessor protected-name predicate. A retained protected name such as 'Object' preceded by a BOM must miss. Augmented failure in `adv-exact-queries::protected_and_symbol_names_retain_exact_predecessor_queries`. |
| S51 | `src/lib.rs:8` | Accidentally normalize symbol names in a revision-specific wrapper | survived | Gap. INTRINSIC-STRCCA-API-1 re-exports the predecessor's symbol lookup. ' iterator' must miss even though 'iterator' is a well-known symbol name. Augmented failure in `adv-exact-queries::protected_and_symbol_names_retain_exact_predecessor_queries`. |
| S52 | `src/lib.rs:8` | Add case-insensitive symbol-name fallback | survived | Gap. INTRINSIC-STRCCA-API-1 re-exports the predecessor's symbol lookup. 'ITERATOR' must miss even though 'iterator' is a well-known symbol name. Augmented failure in `adv-exact-queries::protected_and_symbol_names_retain_exact_predecessor_queries`. |
| S53 | `src/lib.rs:114` | Use stable an instead of unstable sort for unique names | survived | Equivalent. INTRINSIC-STRCCA-ID-1 is unchanged. Every canonical byte key is unique by the node's catalogue, so making the sort stable cannot resolve any tie differently. |
| S54 | `src/lib.rs:244` | Clone Copy UTF-16 code units instead of copying | survived | Equivalent. INTRINSIC-STRCCA-API-1 is unchanged. Copying and cloning the same u16 code units give exactly the same iterator of values. |

The gap cases cover exact canonical bytes, exact retained own UTF-16 input, symbol versus string
namespaces, exact protected-name queries and the predecessor symbol lookup.
No finding concerns the original implementation's returned data.
The native VM, codecs, restart and corpus are outside this standalone review.
The mutation inventory does not model partial concurrent publication.
