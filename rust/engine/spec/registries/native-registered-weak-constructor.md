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
