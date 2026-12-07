---
id: native-registered-weak-constructor
kind: registry
target: rust
depends: [native-delivery-accounting, native-delivery]
affects: [IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-QUIESCENCE-1, IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1]
---

# Registered symbols in native weak collection constructors

[CanBeHeldWeakly](https://tc39.es/ecma262/#sec-canbeheldweakly) excludes symbols in the global
symbol registry.
The [WeakMap](https://tc39.es/ecma262/#sec-weakmap.prototype.set) and
[WeakSet](https://tc39.es/ecma262/#sec-weakset.prototype.add) intrinsic adders throw a
TypeError when that predicate is false.
The [strict weak built-in evidence](../../targets/native/evidence/strict-weak-builtins/README.md)
records that the bare intrinsic Array path instead aborts native delivery for these inputs.

## Completion

In an ordinary native delivery, the dense Array path in the WeakMap and WeakSet constructors
must reject a registered symbol at its own position in iteration with a guest TypeError.
Use the same completion and error construction as the existing intrinsic adder for an
inadmissible key or value.
Recognize registration by symbol identity in the global registry, including after restore.
A symbol's description does not establish registration.
Handle the throw through the ordinary guest catch, finally, job-drain and staging rules.
An uncaught TypeError still completes its job and the delivery settles its receipt.
The fallback iterator and custom adder paths retain normal iterator closing and call order.
This change leaves the profile's treatment of unregistered and well-known symbols in weak
positions as before, along with the unmetered and separately cataloged shared-child paths.

## Reader compatibility and evidence

The ordinary adapter's source fingerprint binds the changed execution rule to a fresh
reader profile identity.
Apply the existing [paired-reader policy](native-iterator-ready-surface.md#qualification).
Retain `276c150ae27ab10b45ea648162e77ea01250d6cd` as the historical reader for the comparison.
Build old and new histories separately from identical trusted scripts and catalog inputs.
Reopen each with its matching reader and reject both crossed attachments before any
new input executes or durable state changes.

- After locked boot, cover both dense constructors, the generic iterator path and direct
  adders using a registered symbol.
  Check a catchable TypeError, exactly one finally block and continuation after it.
  Include a custom iterator with a `return` method as an iterator-closing control.
- Include a registered symbol persisted in a previous input, an unregistered symbol with
  the same description, a well-known symbol, another invalid primitive and admitted object
  keys.
  Use the earlier reader's operational refusal and lack of a receipt as the dense-path
  control. Check the corrected dense completion on the matching reader.
- Stage the corrected result and force a failed successor to reconstruct that prefix.
  Require the replayed receipt and output to match, publish the prefix once and check its
  state after a cold reopen.

## Shared-child release gate

The registered-symbol TypeError is also the JavaScript target for shared-child delivery.
The existing `NativeChild` schedule retains the historical dense-path refusal on the
[catalog V1 identity](native-aot-child-delivery.md#identify-the-trusted-catalog-on-reopen).
The rooted and combined child catalog constructors both use `IH-AOT-CHILD-CATALOG-1`.
The child checkpoint binds its root and this catalog digest, whose inputs are the admitted
artifact identities, source strings and grants.
The ordinary adapter's VM-source fingerprint does not version this checkpoint.

Before enabling the corrected completion on the shared-child release route, bind the new
rule to a new child catalog identity and qualify fresh histories under it.
A new digest domain can preserve V1 readers and their execution rule while using the
same artifact and store encodings.
Readers must choose the execution rule from the checkpoint's admitted catalog identity.
Check both identities on resident and indexed child deliveries, including mapped child
calls, reopen and private replay, before qualifying the new release route.

### Catalog selector

Use `IH-AOT-CHILD-CATALOG-2\0` as the successor digest domain for both rooted and
combined catalogs.
Retain V1 as the existing constructors' default and make V2 an explicit catalog admission choice.
The digest still binds the verified artifact identities, exact UTF-16 source units, and child grants
in canonical order.
Keep the existing artifact profiles, limits, checkpoint encoding, and delivery meter.
The shared child runtime chooses the rule from the catalog admitted against the checkpoint before
executing a Script or finalization callback.
The public adapter still binds the live execution-source fingerprint alongside the catalog digest.
An earlier publication retains its matching binary under the paired-reader policy.

Use a mapped child with a symbol stored in its own global to exercise both dense constructors.
The V1 reader must refuse the input operationally, without a receipt or a staged effect.
The V2 reader must complete the TypeError through guest handling, preserve ordered output across
one-short successor replay, and make the result durable through a matching cold reopen.
Exercise synchronous catch and finally through a trusted resident root.
Use the admitted Promise reaction form for the indexed route within the existing combined verifier
surface.
Both crossed profile attachments must refuse before input or mutation.

### Qualification

The earlier [strict Test262 weak built-in evidence](../../targets/native/evidence/strict-weak-builtins/README.md)
uses the standalone D2 delivery entry.
The shared-child qualification admits the focused mapped constructor fixtures described below.
The Test262 subject scripts were not submitted as mapped catalog artifacts, and their child catalog
admission and results were not measured.

The resident rooted fixture places the dense arrays in the child's global bindings from the
trusted root and verifies the mapped constructor calls over those bindings.
The rooted verifier rejected a mapped script with nested array literals.
The combined mapped fixtures use literal arrays and observe TypeError through a Promise rejection
reaction, then a continuation reaction.
These fixtures leave verifier admission unchanged.
The resident trusted root observes the original guest TypeError with `instanceof` and executes
catch, finally, and post-finally continuation exactly once.
Its uncaught control completes with a throw and drains the queued job after finally.
The V2 controls cover same-description unregistered symbols, a well-known symbol, invalid numeric
keys, and admitted objects.
The resident mismatch controls refuse both crossed catalogs and refuse non-strict root entry.

At baseline `1e96b6627`, the resident and indexed mapped V1 witnesses observed operational refusal
for both constructors.
The indexed attempts started after reopening the publication containing the registered child symbol,
and left the head and staged input and output counts unchanged.
The rooted V1 catalog still has digest
`1cd23a35cb0785185a37a22bd3bbd41f2c7bc2db301f589dc9b55baf7ae3a9a7`.

| Indexed combined catalog | Catalog digest |
| --- | --- |
| V1 | `8c1b61c4d671c2bbff0028b4f09c88348621d24d8929f8f1888f59369c9478ac` |
| V2 | `b222f13eb2c21998cf7d830e45b148f3a482264b08013f8f39d9192ad0acc92c` |

The baseline indexed V1 publication profile was
`9e35156c4d7e954dc946180884434a0986ac08dd3446732a23c83e186f3ddfce`.
The qualification build produced V1 profile
`716459ccb0abca674eb7ced104f5c668bb2305f79a49d2b3383b7c2c0a187c72`
and V2 profile
`31b0414aee7226c7d9d3198b9d4d0abf67ee281340d99e027ea2fa370b2d46e6`.
The two qualification profiles reopened their own publications and refused both crossed store
opens and both crossed adapter attachments.
The SQLite bytes and subsequent matching head were unchanged.
Cross-build historical readers follow the existing live source fingerprint policy separately
from this same-build catalog comparison.

The resident rooted V2 catch path used 8,790,112 raw units and 134 whole fuel for each constructor.
The indexed combined V2 WeakMap used 16,710,152 raw units and 254 whole fuel.
WeakSet used 14,382,112 raw units and 219 whole fuel.
Its one-short attempt settled 14,218,552 raw units, replayed the single WeakMap input for
16,710,152 raw units, and spent 1,105,328,101,944 recovery units.
Exact retry left zero fuel and published one batch containing `[1], [2], [3], [4]`.
A fresh attachment observed that batch and repeated the mapped WeakMap check against the
persisted symbol with the original raw receipt and effects `[1], [2]`.

With Rust 1.91.1, the resident catalog and ordinary registered-weak targets passed 10 and 6 tests.
The indexed public authorized-child and ordinary publication targets passed 20 and 1 tests.
The larger qualification legs and the separate paired-reader driver are opt-in.

```sh
cargo +1.91.1 test --offline --locked --manifest-path rust/engine/Cargo.toml \
  -p ironhorse-vm --features deterministic-math \
  --test native_child_catalog --test native_registered_weak_constructor
cargo +1.91.1 test --offline --locked --manifest-path rust/endo/Cargo.toml \
  -p endo --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery --test ironhorse_registered_weak_constructor
```

## Unregistered symbols in the broader strict profile

The [mapped weak built-in ledger](../../targets/native/evidence/strict-weak-mapped-execution/README.md)
records eleven subject throws and four operational refusals involving symbols on the combined route.
The release candidate for broader strict compatibility must distinguish local, well-known and
registered symbols wherever a guest can use a value weakly.
The historical V1 and V2 catalog observations above continue to describe their own readers.
The historical XS oracle cannot establish conformance where its symbol rule differs from
the selected ECMAScript edition.

Use the following guest observations to qualify a successor.

1. Create two fresh symbols with the same description and one symbol from `Symbol.for`
   with that description.
   In both direct calls and constructors, a WeakMap can associate different values with
   the two fresh symbols and a WeakSet can distinguish their membership.
   Deleting one entry preserves the other.
   The well-known `Symbol.iterator` works at each of these entry points.
   Registered keys produce a catchable TypeError from `set` and `add`, an absent result
   from `get`, and false from `has` and `delete`.
   Cover dense and custom iterables, including iterator closing on a throwing adder.
   [Weakly held values](https://tc39.es/ecma262/2025/multipage/executable-code-and-execution-contexts.html#sec-canbeheldweakly)
   · [Keyed collections](https://tc39.es/ecma262/2025/multipage/keyed-collections.html#sec-weakmap-objects)
2. Keep a fresh symbol reachable through an ordinary guest root, a symbol-keyed property,
   or a suspended continuation in separate cases.
   After publication, reopen in a fresh process, explicitly collect, and use the original
   identity in a WeakMap lookup and a WeakRef dereference.
   Check `typeof` and strict equality with the retained symbol.
   A weak entry whose value holds its own otherwise unreachable key cannot keep that
   key alive. Check the implementation's explicit logical collection contract for that case.
   A symbol in the global registry is refused by the WeakRef constructor.
   [WeakRef semantics](https://tc39.es/ecma262/2025/multipage/managing-memory.html#sec-weak-ref-objects)
3. Register a fresh symbol target and a distinct fresh symbol unregister token.
   A matching token cancels the cell across restart and an equal-description symbol
   leaves it registered.
   A registered symbol is refused as either target or token, and registering a target
   as its own held value throws.
   For a surviving registration, drop the last strong guest edge to the target and
   perform the existing logical collection operation.
   A separately submitted notification runs the callback with the held value.
   Repeat notification and verify the committed effects appear once.
   [Registration](https://tc39.es/ecma262/2025/multipage/managing-memory.html#sec-finalization-registry.prototype.register)
4. Pair MemoryStore and fresh SQLite histories for direct and mapped execution.
   Compare a funded input with one-short rollback and exact retry after a staged prefix.
   Compare output order, receipt and next guest observation through reopen, including
   when a freed storage slot is reused for an unrelated object.
   Exercise historical and successor readers on their matching histories and verify
   clean refusal of incompatible histories before publication.

This packet describes a successor qualification target.
A passing local-symbol test requires guest execution of the original assertion.
Report loader refusals, guest failures and missing host hooks separately.
