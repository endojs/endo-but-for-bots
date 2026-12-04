---
id: realm-capabilities
kind: decision
status: decided
affects:
  - REALM-LOCKDOWN-1
  - REALM-COMPARTMENT-1
  - REALM-EVALUATE-1
  - REALM-CAPABILITY-1
  - REALM-REENTRY-1
  - REALM-HARDEN-1
  - REALM-DETERMINISM-1
---

# Compartment authority and deterministic intrinsics

## Decision

The release provides standard strict Script built-ins subject to native Hardened JavaScript
confinement and the deterministic boundaries here.
The manifest enumerates the reachable standard and native confinement intrinsics and their
installed descriptors and links. The API shapes and manifest assignments are engineering choices.

- In `strict-core-v1`, create compartments through host authority or the approved native
  `Compartment` constructor.
  Install one Realm with a shared locked intrinsic graph per isolate.
  Each compartment in that Realm owns a distinct guest global object, global environment and
  evaluation authority.
  The compartment's global-this value is its own global object. Apply ECMAScript global
  environment and declaration rules to that object and the compartment's lexical bindings.
  Provision a distinct frozen `Compartment` constructor reference for each compartment.
  It conveys no authority over an existing compartment.
  The shared `Compartment.prototype` has no own `constructor` property.
  Its frozen `evaluate` method and `globalThis` accessor require a genuine compartment
  receiver and carry no target authority by themselves.
  A compartment's global, lexical environment, and admission table remain compartment
  specific.
  Reuse standard intrinsic identities across the isolate, including Object, Array, Map,
  Set, Promise, Symbol, unshared binary-data intrinsics, and all standard Error constructors
  and prototypes, including RangeError.
  Share the Symbol registry within that isolate. Persist its key-to-symbol bindings and
  preserve registered, well-known and fresh symbol identity as required by references.
  Freeze the reachable iterator, generator, async function and related intrinsic graphs.
  They provide no authority to an instance without its genuine receiver.
  Install protected global properties as immutable own data properties.
  Expose one shared frozen zero-argument `lockdown()` that returns `undefined` on every call.
  An argument passed to `lockdown` throws `TypeError` without changing the intrinsic graph.
  A child does not inherit its creator's properties, references, or admission table.
  Guest-created compartments begin with an empty admission table.
  Host authority may later admit entries to that specific child or explicitly endow it with
  a reference to a separately admitted evaluation target.
- Admit the constructor forms `new Compartment()`, `new Compartment(undefined)`, and
  `new Compartment(endowments)`.
  The endowment record must be a non-callable ordinary object with null or the shared
  `Object.prototype` as its prototype.
  Use only its own data-property descriptors, including non-enumerable descriptors.
  Keys must be string names admitted as binding identifiers by the profile.
  Copy descriptor values by identity into writable, enumerable, configurable global data
  properties.
  Host creation takes explicit unique name-value entries with the same name and authority
  checks.
  Endowments used in persistent turns must also satisfy
  [the turn effects contract](../nodes/turn.md).
  In both paths the protected names are the profile's initial globals plus `eval` and
  `Function`.
  Reject a protected name, an accessor descriptor, a symbol key, an invalid binding name,
  an unsupported argument shape, or excess arguments before creating the compartment.
  For guest construction this is a `TypeError`, and a constructor call without `new`
  is also a `TypeError`.
  The host reports invalid endowments as a configuration rejection.
  No validation step invokes guest accessors, coercions, or host callbacks.
- Expose guest evaluation through a compartment object's `evaluate(source)`.
  Require a genuine compartment receiver and exactly one primitive String argument.
  An invalid receiver, arity, or argument type throws `TypeError` before lookup.
  A borrowed method grants no evaluation authority without a genuine receiver.
  The receiver and its admitted entries are outside the shared intrinsic authority set.
  Neither `eval` nor `Function` is a guest global, and no exposed function constructor,
  alias, prototype link, or endowment may compile a source string.
  The function, generator-function, async-function and async-generator-function prototype
  constructor links that would compile strings expose inert frozen functions.
  Calling or constructing through such a link throws `TypeError`.
  Admitted function syntax continues to create callable objects.
- Resolve source using exact ECMAScript source code units, compile goal, and every
  execution-affecting option.
  Use a canonical content identity for indexing and verify that the admitted key and
  artifact binding match.
  Only the trusted compiler can establish that binding in `strict-core-v1`.
  Preserve line endings and all source code units admitted by the language profile.
  Persist the binding and the target grant across restart.
  A runtime-only process can use the committed grant without access to the compiler.
  Unknown or unauthorized source throws `SyntaxError` before declaration instantiation
  or execution, with the same outcome for both cases.
  Reject an invalid admission artifact at the host boundary.
  A persisted admission with missing or invalid executable bytes is an engine failure.
- Native harden visits ordinary own data and accessor descriptors, including all symbol
  keys, and follows prototype edges.
  Visit descriptor getter and setter functions without calling them.
  A Map instance has separately persistent, mutable native entry slots under the
  [persistent map contract](../nodes/persistent-map.md).
  Harden the wrapper and its ordinary descriptor and prototype graph without visiting
  entry slots.
  The caller still needs a genuine Map receiver for its native entry operations.
  Exclude Map instances themselves from the manifest-certified traversal shortcut.
  Harden present Array descriptors and keep absent indices absent.
  Apply the wrapper policy to Sets, weak collections and other objects with internal state.
  Freezing a RegExp freezes its ordinary `lastIndex` property, while freezing a Date
  leaves its internal time value mutable through standard Date methods.
  Harden ArrayBuffer and Promise wrappers without visiting backing bytes or Promise state.
  Existing references still convey byte mutation and settlement authority, respectively.
  Harden typed-array wrappers that can become nonextensible by freezing their ordinary own
  descriptors and recursively hardening descriptor values, accessors and the prototype.
  Indexed elements retain ECMAScript integer-indexed descriptors and mutable byte contents.
  An empty fixed-length view can be completely frozen. A hardened nonempty view remains
  observably unfrozen under `Object.isFrozen`, and `Object.freeze` retains its standard
  catchable `TypeError`.
  The hardening work registry distinguishes ordinary descriptor traversal from byte work.
  Before mutating descriptors, check the graph for Proxies and for typed-array views whose
  ECMAScript internal method cannot prevent extensions, including views over resizable buffers.
  Reject either with `TypeError` without invoking traps or changing the input graph.
  Outside native harden, Proxy and typed-array operations follow ECMAScript.
- Ambient clocks, randomness, host process and browser APIs, and shared-memory coordination
  are outside the release.
  Omit `Intl`, `SharedArrayBuffer`, `Atomics` and `WeakRef` from Script globals and
  exclude paths to those facilities through intrinsic aliases or endowments.
  Include WeakMap and WeakSet with standard weak collection semantics.
  The [heap contract](../nodes/heap.md) governs their persistence.
  The release also requires [FinalizationRegistry](../nodes/finalization-registry.md)
  with distinct replayable logical GC and cleanup inputs from the trusted consumer.
  Collection runs to completion without guest calls.
  Eligible finalizers leave a quiet vat asleep until the consumer calls cleanup.
  Admission remains pending.
  Omit `Math.random` and `Date.now` from the installed surface.
  A Date call without `new`, or a Date construction with no argument, throws
  `TypeError`. Explicit Date construction, parsing and UTC access remain available.
  Use UTC for local-time operations. Accept the standardized date-time string format
  and required round trips. Leave implementation-dependent parsing extensions disabled.
  Use fixed deterministic implementations for available locale-sensitive methods and
  implementation-approximated numeric operations. Portable compatibility requires
  agreement on their observable choices within ECMAScript's allowed behavior.
  Use little-endian element storage for typed arrays across targets. Preserve explicit
  DataView endian arguments and their ECMAScript defaults.
  Run the first profile's Promise jobs under the deterministic delivery scheduler.
  The VM drains runnable jobs through delivery quiescence, including jobs appended by earlier jobs.
  A job return or throw completes that job according to ECMAScript.
  Preserve pending work and callback and continuation authority across committed checkpoints.
  Preserve runnable ordering in any supported private mid-delivery capture.
  Guest errors created by the engine use the shared intrinsic error prototypes.
  An unspecified engine-created message reads as the empty string.
  Guest error objects have no engine-provided stack, platform error text, or host diagnostics.
  The approved Error constructors preserve explicitly supplied messages using ECMAScript
  string conversion and property semantics.
  Host-only diagnostics remain outside the guest error object and the replay comparison.
  Explicit host capabilities use the corresponding input and effects contract.

## Alternatives

- Supply opaque authorized artifact tokens to guest evaluation.
  This simplifies lookup and changes the conventional guest call surface.
- Allow a child to inherit selected source admissions by explicit delegation from the
  creator.
  This requires an authority that can delegate each admission and rules for revocation.
- Cross selected boundaries by copying hardened data or using a membrane.
  This requires defining object identity, callback behavior, and round-trip references for
  that boundary.
- Admit selected exotics and proxy traps under an explicit hardening policy.
  This requires meter rules for reentry and a documented account of internal mutability.

## Sources

- hardenedjs
- ecma262
- ecma262-realm
