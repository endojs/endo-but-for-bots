---
id: object-enumeration-guest-family
kind: behaviour
target: rust
world: open
prefix: OBJENUM
depends: [proxy-guest-family, intrinsic-manifest-v30, intrinsic-metadata-provider, object-descriptor-guest-family, fuel-balance]
sources: [upstream:ecma262-object-entries, upstream:ecma262-object-values, upstream:ecma262-enumerable-own-properties, upstream:ecma262-create-array-from-list, upstream:ecma262-object-built-in-metadata, upstream:ecma262-ordinary-own-property-keys, upstream:ecma262-object-constructor-boxing, upstream:test262-interpretation]
---

# Native Object entries and values

## Contract

Expose `Object.entries` and `Object.values` together for opt-in native development
on the [reserved successor](../registries/object-enumeration-qualification.md#native-development-reservation)
to the [Proxy and Reflect candidate](../registries/proxy-native-profile.md).
The increment adds two static native methods using the existing strict Script call
surface, intrinsic Array semantics, and already admitted internal methods.
The predecessor manifests and checkpoint tuples retain their original meanings.

## Requirements

- **OBJENUM-INTRINSIC-1** Give `Object.entries` and `Object.values` distinct
  canonical identities. Each is a nonextensible function with prototype
  `Function.prototype`, native call, absent construct and no scalar slot.
  Its only own properties are length 1 and the unqualified name, in that order.
  Install each method on the existing Object constructor as a data property.
  Apply inherited lockdown attributes to the constructor's rows and to each method's
  length and name. Insert `entries` after `defineProperty` and `values` after
  `setPrototypeOf` in the v29 Object own-key order. Lift all inherited identities
  and metadata without changing their canonical encodings or existing relative order.
  Preserve the global recipes, protected-name predicate and Symbol inventory.
- **OBJENUM-INPUT-1** Apply ToObject to the first argument. An omitted argument,
  undefined or null throws a guest TypeError. The method does not consult its receiver,
  extra arguments or global bindings. Call-site evaluation still follows Script order.
  An existing object identity remains the target. Primitive Strings expose one
  enumerable indexed property per UTF-16 code unit, including lone surrogates.
  Other admitted primitives have no enumerable own properties. Elide private
  wrappers only with equivalent observations, fuel, quota and store outcomes.
  Preserve allocator advancement and failure boundaries of the inherited route.
- **OBJENUM-KEYS-1** Take one ordered `[[OwnPropertyKeys]]` snapshot after ToObject
  and before the traversal's first descriptor query. Preserve ordinary index,
  creation and exotic order, and a Proxy's validated trap-result order. No later
  additions extend this list. Preserve exact UTF-16 spelling and Symbol identity.
  Skip Symbol entries before the traversal's descriptor query, including on Proxy.
  Trap-invariant queries within `[[OwnPropertyKeys]]` still follow the inherited rules.
- **OBJENUM-VISIT-1** For each snapshotted String in order, observe its current
  `[[GetOwnProperty]]` result. If absent or nonenumerable, continue. Otherwise perform
  Get on the original target with that same target as receiver. For a Proxy, dispatch
  each internal operation independently, with its normal trap selection, forwarding,
  receiver, revocation and invariant rules. The descriptor's reported data value
  cannot substitute for Get. Inspect a redefined or recreated key at its original
  position, with its current descriptor and Get result. Stop at the first abrupt
  completion and propagate it without further traversal or an outer Array result.
- **OBJENUM-RESULT-1** Append each exact Get value to the values list. For entries,
  form a fresh Array of length two at each eligible visit, with the String key at
  index 0 and the Get value at index 1. After all visits complete, return a fresh
  dense Array of values or entry Arrays in the collected order, including a fresh
  Array for an empty result. All result Arrays have the executing Realm's intrinsic
  Array prototype and ordinary writable, enumerable, configurable own indexed data
  elements. Create the elements directly. Neither public Object or Array methods,
  constructor or species hooks, iterators, nor inherited setters participate.
- **OBJENUM-WORK-1** Apply the deterministic schedule and retention rules in the
  [qualification registry](../registries/object-enumeration-qualification.md).
  Bound key reads and temporary values through the inherited point and Proxy
  boundaries. Inspect an ordinary target's descriptor presence and enumerability
  without reading a skipped value's payload. A Proxy observation keeps the full
  trap conversion and target invariant semantics even when only enumerability is
  consumed. Visit byte and String indices with bounded reads for the current index.
  Use existing engine-stop rollback for quotas, fuel and store failure. Preserve
  normal guest throw handling, including effects already performed by a getter or trap
  when the caller catches its throw.
- **OBJENUM-DURABLE-1** Persist the new callable Values by their exact canonical
  intrinsic names under the admitting manifest. Validate at all existing profile-aware
  decode boundaries. Earlier tuples cannot decode these names as callable identities.
  Use existing Array and property records for completed results, and existing Value
  encodings for elements and references. Snapshot, native activation and collection
  scratch are delivery-local. The increment needs no new wire instruction, persistent
  scratch record or resumable enumeration cursor.
- **OBJENUM-QUAL-1** Qualify first through native entry points with independently
  derived order, effect, resource, persistence and compatibility checks. Run the
  original pinned Test262 selection with strict accounting and document unrelated
  blockers separately from body results. See the
  [qualification registry](../registries/object-enumeration-qualification.md).
- **OBJENUM-PROFILE-1** Use the reserved base tuple only after explicit native
  candidate selection on empty-lineage provisioning or exact persisted-head
  reopen. Match the checkpoint format, schedule and Realm manifest before reading
  profile-sensitive records. Bind compiled source, grants and Code to the exact
  candidate Script profile and reject mixed tuples, predecessor artifacts presented
  as candidate artifacts, and candidate artifacts presented for predecessor execution.
  Preserve existing default routing and earlier base and consumer tuples.
  Use the closed v30 metadata provider and qualify its retained storage in the
  integrated native adapter under INTRINSIC-PROVIDER-STORAGE-1.

## Vectors

- On a null-prototype source with keys inserted as `z`, `01`, `4`, `2`, `b` and
  a Symbol, visit the enumerable Strings in order `2`, `4`, `z`, `01`, `b`.
  With an inherited accessor, a nonenumerable poison getter and an enumerable
  getterless accessor, verify that only eligible own keys contribute and the
  getterless accessor contributes an actual undefined element.
- An early getter deletes a pending own property with an inherited namesake,
  hides another pending property, replaces a third, and adds a new key. Skip the
  deleted and hidden keys. Read the replacement at the third key's original
  position. Do not visit the new key. Independently cover deleting and recreating
  a pending key and making an initially hidden snapshotted key enumerable.
- Have an extensible Proxy report `["b", symbol, "2", "a"]`. For the traversal, expect
  descriptor then Get for `b`, descriptor only for an absent `2`, and descriptor then
  Get for `a`. Have the Get trap return values distinct from the descriptor's value
  and check its receiver. In a separate extensible target with a configurable own
  key, have the descriptor trap delete that key and report it as configurable and
  enumerable. With no Get trap, the later Get reaches the inherited getter with the
  original Proxy as receiver. Observe trap-selected order and revocation during a
  visit. Throw a sentinel from a descriptor trap or getter and
  verify exact identity, preserved caught effects, and zero later traversal calls.
- Compare empty and repeated results for freshness, pair identity, Array prototypes
  and exact indexed descriptors. Enumerate sparse Array and Arguments objects,
  a String with surrogate code units and a Uint8Array subview. Include exact typed
  values, shared object references, Symbol and BigInt values, and canonical method
  introspection after cold reopen.
- Check both methods with omitted, null and undefined arguments, primitive boxing,
  extracted calls, extra arguments and failed construction. Verify that Object keys
  and descriptor-only queries retain their own call behavior by comparing accessor
  and Proxy event logs on the same sources.
- Compile the same Script for the predecessor and the candidate. Provision each
  profile explicitly and run its own artifact. Exchange the artifacts and reject
  both mismatches before execution. Run the candidate on a warm native isolate
  and after SQLite reopen in a fresh process. Exercise a saved callable from
  equivalent committed state and compare outcomes and debit order.
  Reject a candidate head with either the predecessor manifest or schedule
  substituted (OBJENUM-PROFILE-1).

## Decisions

Use the inherited [prototype override decision](../decisions/prototype-overrides.md),
[Proxy integration boundary](../decisions/proxy-native-integration.md) and
[fuel model](../decisions/fuel-model.md).
The [enumeration admission decision](../decisions/object-enumeration-admission.md)
records the candidate policy.

## Open questions

Release selection, consumer delivery, browser execution and typed transfer require
their own admission and evidence. Settle the work policy in the
[enumeration admission decision](../decisions/object-enumeration-admission.md)
before release.
