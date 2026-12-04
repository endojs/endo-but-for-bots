---
id: proxy-guest-family
kind: behaviour
target: rust
world: open
prefix: PROXY
depends: [reflect-call, object-descriptor-guest-family, proxy-slots, intrinsic-metadata-provider]
sources: [upstream:ecma262-proxy-internals, upstream:ecma262-proxy-constructor, upstream:ecma262-reflect-methods, upstream:ecma262-property-descriptor-conversion, upstream:ecma262-integrity]
---

# Guest Proxy and Reflect

## Contract

The strict-core-v1 release admits Proxy, Proxy.revocable and complete Reflect together.
Use [the pinned ECMAScript edition](../sources.json) for
[Proxy internal methods and creation](https://262.ecma-international.org/16.0/#sec-proxy-object-internal-methods-and-internal-slots),
[essential internal method invariants](https://262.ecma-international.org/16.0/#sec-invariants-of-the-essential-internal-methods),
[Proxy constructor and revocation](https://262.ecma-international.org/16.0/#sec-proxy-objects),
and [Reflect](https://262.ecma-international.org/16.0/#sec-reflect-object).
The [realm](realm.md), [heap](heap.md), [meter](meter.md) and [turn](turn.md)
contracts govern dispatch and persistence.
The shared intrinsic graph, exact source grants, strict Script applicability and
absence of runtime compilation follow the [realm decision](../decisions/realm-capabilities.md).
Release qualification requires the [independent evidence](../registries/proxy-guest-qualification.md).
Existing versioned development profiles retain their defined surfaces and tuple meanings.

## Requirements

- **PROXY-INTRINSICS-1** Install the Proxy constructor and Reflect namespace through
  the authorized locked standard global recipe, with canonical shared identities,
  prototypes, ordered own keys, descriptors, lengths, names and call/construct roles
  derived from the standard and lockdown.
  Apply [INTRINSIC-PROVIDER-STORAGE-1](intrinsic-metadata-provider.md#requirements) to the manifest provider selected
  by this profile.
  Proxy has length 2, throws when called without construction and has no own
  `prototype` property. It does not use newTarget to allocate a wrapper prototype.
  Proxy.revocable has length 2 and lacks construction.
  Both paths require object target and handler, including a revoked Proxy operand,
  and allocate a fresh exotic identity without property access on either operand.
  Fix the presence of the call and construct methods from the target's roles at
  creation and preserve it through revocation and restart.
  The [Proxy slot contract](proxy-slots.md) defines the state transitions.
  Proxy.revocable returns an ordinary object with fresh own data properties
  `proxy` and `revoke` in that order. The fresh revoker is nonconstructible,
  with length 0 and empty name, and returns undefined regardless of receiver and
  arguments. Its first call consumes its link and clears the pair of Proxy
  slots as one logical mutation. Later calls have no effect.

- **PROXY-DISPATCH-1** Use one guest-semantic dispatch boundary for the eleven object
  internal methods and conditional Call and Construct. Ordinary and other exotic
  backends preserve their distinct methods. Raw heap operations remain available to
  storage, verification, GC and native harden.
  Ordinary Get, HasProperty and Set dispatch the respective method of the
  prototype at the point prescribed by the ordinary algorithm, including when
  it is a Proxy. Preserve the original receiver for Get and Set, including when
  Set subsequently asks the receiver for a descriptor or definition.
  OrdinarySetPrototypeOf's cycle check follows raw prototype links only while
  the visited objects have ordinary GetPrototypeOf, with the identity check at
  each visited node preceding the method check. Stop at a nonordinary
  GetPrototypeOf without calling it. Guest recursion across exotic edges is
  metered reentry and can exist in the absence of an invalid stored ordinary cycle.
  Dispatch covers property references (including super), in, delete, assignment,
  coercion, instanceof, calls and construction (including bound functions and
  native callbacks), Object and Reflect APIs, for-in, copy/rest/spread,
  Object.assign, JSON and Array/species consumers. Each consumer uses its
  specified operations, freshness, order and abrupt-completion behavior.
  For-in follows the standard's iterator requirements and its explicit Proxy
  latitude. Copying and filtering key consumers preserve applicable trap-result
  order and perform required subsequent descriptor checks.

- **PROXY-TRAPS-1** For each Proxy internal method, validate revocation, capture
  target and handler, and then use GetMethod on the handler. Trap lookup can
  run inherited accessors or dispatch a handler Proxy. Undefined and null select
  forwarding. Other noncallable values throw TypeError.
  Missing traps forward the same internal method, including the full partial
  descriptor, original receiver, and effective newTarget where applicable.
  Call a selected trap with the captured handler as this. Trap lookup and calls
  may revoke the Proxy or mutate the target. The in-flight operation uses its
  captured references through completion. Each subsequent operation starts with
  a new revocation check. Read target facts only at their prescribed steps
  and through guest internal-method dispatch, including when the target is
  another Proxy. Propagate abrupt completions at the first failing step.
  The following matrix summarizes trap-specific requirements. The pinned
  algorithms determine all operation order and short-circuit conditions.

  | Internal method | Trap and arguments | Result and required invariant |
  | --- | --- | --- |
  | GetPrototypeOf | `getPrototypeOf(target)` | Object or null. A nonextensible target requires the same prototype. |
  | SetPrototypeOf | `setPrototypeOf(target, prototype)` | ToBoolean. A true result on a nonextensible target requires the same prototype. |
  | IsExtensible | `isExtensible(target)` | ToBoolean agrees with target extensibility. |
  | PreventExtensions | `preventExtensions(target)` | ToBoolean. A true result requires a nonextensible target. |
  | GetOwnProperty | `getOwnPropertyDescriptor(target, key)` | Object or undefined. Enforce visibility, compatibility and nonconfigurability, including the nonconfigurable writable-to-frozen edge. |
  | DefineOwnProperty | `defineProperty(target, key, descriptorObject)` | ToBoolean. A true result requires compatibility, including existence, configurability and the nonconfigurable writable-to-frozen edge. |
  | HasProperty | `has(target, key)` | ToBoolean. A false result cannot hide a nonconfigurable own property or any own property on a nonextensible target. |
  | Get | `get(target, key, receiver)` | Any value, subject to SameValue for fixed own data and undefined for a nonconfigurable own accessor without a getter. |
  | Set | `set(target, key, value, receiver)` | ToBoolean. A true result requires SameValue for fixed own data and an existing setter for a nonconfigurable own accessor. |
  | Delete | `deleteProperty(target, key)` | ToBoolean. A true result cannot hide a nonconfigurable own property or any own property on a nonextensible target. |
  | OwnPropertyKeys | `ownKeys(target)` | Ordered, unique String or Symbol keys. Include all nonconfigurable own keys, and exactly the target key set when nonextensible. |
  | Call | `apply(target, thisArgument, argumentArray)` | Any result. |
  | Construct | `construct(target, argumentArray, newTarget)` | Object result required. |

  Invariant violations throw guest TypeError. Preserve field presence on
  FromPropertyDescriptor for `defineProperty`. For `getOwnPropertyDescriptor`,
  obtain the target descriptor after validating the result's outer type,
  test target extensibility at the specified branch, and perform
  ToPropertyDescriptor and completion at their specified points.
  Descriptor conversion may itself invoke guest code.
  Preserve exact SameValue including NaN and signed zero.
  OwnKeys reads array-like length and indices through Get, checking element
  types in order. Check duplicates after list conversion, before observing
  target extensibility and keys. Compare Strings by code units and Symbols
  by identity. Return keys in trap order, independent of target key order.
  Apply and construct allocate fresh ordinary argument arrays for selected traps.

- **PROXY-REFLECT-1** Implement all thirteen Reflect methods, including the
  pinned validation and conversion order, exact receiver and newTarget
  defaulting, and array-like argument list acquisition for apply and construct.
  Use the guest-semantic dispatcher and return Boolean outcomes where specified.
  Consumers with throwing variants translate false according to their own
  algorithms, including strict assignment/deletion and Object defining and
  integrity operations. Object.freeze/seal use SetIntegrityLevel, in particular
  preventExtensions before keys and the per-key descriptor work specified
  for each level. Object.isFrozen/isSealed use TestIntegrityLevel with the
  required extensibility, key and descriptor reads.
  Preserve Reflect.apply/construct's role checks before any list access.
  Authenticate ordinary artifact targets according to the existing invocation
  contract. The early check of a distinct effective newTarget checks its role
  and representation when it is a Proxy, without trap dispatch or walking
  through it to authenticate an underlying artifact. Ordinary and bound
  provenance proofs apply where the checked path enters their corresponding
  callable or constructor roles. A provenance walk through bound functions
  uses the same Proxy boundary when it reaches a Proxy target.
  Execute a selected trap under its own
  checked dispatch. Trapless delegation enters the target's checked dispatch.
  Treat GetFunctionRealm as realm discovery only, including in native
  constructor fallback.

- **PROXY-CLASSIFY-1** IsCallable and IsConstructor use the retained role bits
  without trap dispatch, including after revocation. This preserves callable
  typeof and the relevant Reflect operand classifications.
  IsArray and GetFunctionRealm follow Proxy targets without trap dispatch and
  throw TypeError upon meeting revocation. Preserve IsArray effects in Array
  species, Object.prototype.toString and JSON, and preserve defining compartment
  associations alongside the shared intrinsic identities in realm discovery.
  Callable Proxy Function.prototype.toString follows the native callable fallback
  and the existing source-reflection policy.
  Identity and raw receiver branding remain on the actual object. A wrapping
  Proxy confers no native slots, private fields or compartment evaluation grant.
  The ordinary operations for initializing private elements on a receiver
  continue to apply to that receiver.

- **PROXY-HARDEN-1** Native harden identifies a Proxy from its raw brand during
  two-phase graph preflight, including a callable or revoked Proxy. Reject it
  before reading that node's prototype, keys or descriptors. Visit ordinary
  own data, accessor and prototype edges without invoking guest code.
  Rejection leaves the entire input graph unchanged. Preserve the realm
  contract for incompatible views and endowment-bag validation. A revoker's
  ordinary wrapper can be hardened, with its internal revocation operation
  still available. Native harden follows wrapper property/prototype edges,
  while durable reachability also follows internal authority edges.

- **PROXY-DURABLE-1** Register the canonical successors and their exact compatible
  tuples before admitting the family. Represent dynamically created Proxy and
  revoker instances through versioned record and transfer codecs. A live
  Proxy has strong target and handler edges and a revoked Proxy has neither.
  An unconsumed revoker has a strong edge to its Proxy.
  Account for those references and their removal in logical inventory,
  reachability, mark and projection, and enforce byte and record quotas.
  Validate record shapes, legal roles and references through the lazy point
  record boundary, without guest dispatch or a whole-heap scan.
  Preserve instance identity, roles and revocation across alternate roots,
  checkpoint/reopen and supported transfer. Revocation followed by a guest throw
  retains its preceding effects under the ordinary delivery contract.
  Engine failure before publication follows existing rollback and replay rules.
  Canonical constructor and method identities resolve by manifest reference.

- **PROXY-WORK-1** Charge dispatch, forwarding, trap lookup, role traversal,
  descriptor and target reads, argument/list construction and OwnKeys
  conversion and comparison, including paths without guest instructions.
  Gate reentry depth and aggregate transient scratch across nested operations.
  Root captured target, handler, receiver, newTarget, trap and temporary values
  for their specified lifetimes. Release scratch and roots on all completions.
  Trap callbacks preserve defining compartment and active delivery fuel.
  Use the quiescent checkpoint contract. A supported private mid-delivery
  continuation must retain live captures and progress without replaying
  completed observations.

## Vectors

The [qualification registry](../registries/proxy-guest-qualification.md)
defines required independent guest, storage, resource and conformance observations.

## Decisions

The [native Proxy integration](../decisions/proxy-native-integration.md)
decision applies the existing realm, commit and resource policies.
The [Proxy slot transition](../decisions/proxy-slot-transition.md) decision
defines the typed revocation plan.

## Open questions

Release implementation and qualification are tracked by the requirements above.
