---
id: script-reflect-call
kind: registry
target: rust
depends: [reflect-call, intrinsic-manifest-v16, script-derived-class-abi, script-new-target, script-bound-functions, script-wire-evolution, heap-point-records, checkpoint-store, fuel, meter]
affects: [REFLECTCALL-APPLY-1, REFLECTCALL-CONSTRUCT-1, REFLECTCALL-LIST-1, REFLECTCALL-METER-1, REFLECTCALL-COMPAT-1, AOT-FORMAT-1, AOT-VERIFY-1, HEAP-RECORDS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Public Reflect call ABI and work schedule

| Profile | Wire | Goal | Reserved fields | Checkpoint | Delivery schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 35, ReflectCall35 | 2 | 1 | 0 | `35` | `pigiron-script-work-35` | `locked-realm-bootstrap-v16` |
| 35 with retained consumer delivery | 2 | 1 | 0 | `35+consumer-invoke-1` | `pigiron-script-work-35+consumer-invoke-1` | `locked-realm-bootstrap-v16` |

The methods are ordinary callable native values on the existing shared Reflect intrinsic.
They may be extracted, passed, bound, saved and recovered through the existing checked
manifest-name and function representations.
The v16 identity table admits the new native IDs only in the new lineage.
Preserve all earlier tuples, instruction and function encodings, checkpoint and consumer
codecs, native dispatch roles and resource interpretation.
Keep wire-2 source and artifact authentication, including the profile in the source digest.
Check the tuple before interpreting artifact or heap contents on admission, reopen and transfer.
The two entries add no grammar, instructions, function flags, record families, capabilities or
resumable control role. There is no implicit upgrade.

## Dispatch and order

The built-in receiver is unused.
Use the actual incoming argument count, and use undefined for a missing required value.

For apply, check IsCallable(target) first. A false result throws TypeError.
The callable role is the presence of a call method, including guest class constructors
whose own call subsequently throws.
For construct, check IsConstructor(target) first, followed by IsConstructor(newTarget)
when the third argument is present. A false result throws TypeError.
An omitted third argument selects target. Explicit undefined is present and fails.
These role checks inspect internal roles and do not read guest properties.
Additional arguments to the Reflect methods have no role in their algorithms.

Authenticate a distinct effective new target before list acquisition with the inherited
secondary-target proof of native identity or guest constructor provenance, including
bound targets. For a guest constructor, verify the underlying closure’s defining
compartment grant against its authenticated source and artifact, as for derived
construction. Pay its inherited proof debits once. An explicitly supplied target equal
to the primary target still incurs the explicit classification debit. Ordinary dispatch
retains its verification and metering of the primary callee. Reuse the checked construction
path after list acquisition with the same native alias canonicalization as ordinary
construction.

The list input must be an admitted ECMAScript object. Every primitive, including null,
undefined and string, throws TypeError. An admitted function, boxed String or typed-array
view is an object.
Get `length` once on the original object and apply ordinary ToLength once.
Use number-hint coercion and the inherited Number conversion and its guest effects.
NaN, zeros and negative values normalize to zero. Positive finite numbers truncate
toward zero. Positive infinity and larger positive finite values normalize to 2^53 − 1.
Apply the retention bound to the normalized length before narrowing it to a machine index.
Once captured, length remains fixed despite later edits to that property.

For each integer index from zero through length minus one, perform ordinary Get with its
canonical decimal string key and the original object as receiver.
Observe inherited indices, accessors, exotic reads where admitted, holes as undefined
when lookup is absent, and mutations affecting later lookups.
Do not enumerate properties, check presence before Get, consult Symbol.iterator, box a
primitive input or use spread.
Finish all reads before dispatch. Propagate the first guest throw unchanged without reading
later indices or invoking the target.

Call through the normal internal call path with the supplied thisArgument and complete list.
Preserve the exact thisArgument across compartment boundaries, including primitive and null
receivers in a strict guest callee. The callee retains its defining lexical compartment
and ordinary bound and arrow receiver rules.
Construct through the existing effective-new-target dispatch. Preserve the target's guest or
native constructor body, argument and prototype lookup order, return handling, branding and
realm fallback. Only dispatch reads newTarget.prototype, where that constructor's algorithm
requires it. A list getter can change the prototype seen by that subsequent dispatch.
Bound target forwarding prepends captures. It substitutes its underlying target only when
the bound callable is itself the effective new target, as in ordinary construction.
An independently supplied bound new target is forwarded intact.
The caller's compartment and the Reflect object do not replace the guest lexical compartment
or turn the original target into the allocator for a distinct target.
A bound or nested Reflect call follows the same checks.
The inherited call depth boundary still applies. Profile 35 omits the proper tail-call
preparation step of ES2025 Reflect.apply.

## Scratch and work

Each invocation owns a synchronous list whose entire live interval includes dispatch.
Take an inherited call depth slot for the invocation, including callbacks and recursive
Reflect dispatch, and release it when the invocation returns or unwinds.
No point or continuation contains a partially collected list.
A target can use existing native and guest execution transfers, save its ordinary arguments
and return an async result under the inherited rules.

The inclusive per-list cap is 65,536 entries and 8,388,608 canonical Heap Value bytes.
All simultaneous Reflect lists in a delivery share a cap of 131,072 entries and
16,777,216 bytes. Use distinct counters for this scratch and release them on every
normal or abrupt exit. Check the normalized count and projected shared count once after
length coercion, before any indexed Get or count-sized reservation. Reserve that count
through dispatch. Signal uncatchable `reflect-list-elements` for an excessive count.
After each Get, measure and check the projected byte totals before retaining the value.
Signal uncatchable `reflect-list-bytes` if the byte budget would be exceeded.
Use canonical encoded Value width without record framing or traversal of references.
Count repeated values with multiplicity. Keep accounting bounded and constant per retained
entry, independent of reentry depth. Own or root each admitted value for dispatch without
a payload copy charged as constant work. Allocate incrementally rather than from untrusted
length alone.

| Phase | Credits and order |
| --- | --- |
| Native entry | Inherit the ordinary native call entry debit. |
| Role checks | Debit one before each required check. The omitted-new-target path has one constructor check. Inherit any existing authentication debits. |
| Object and length | Debit one before validating the input and beginning length acquisition. Inherit ordinary Get and Number coercion debits. |
| Direct string data | When the length or an indexed Get resolves a data descriptor with a primitive String value, debit one per started 64 UTF-16 code units before handing over the data. Charge own and inherited descriptors, locked native data and synthetic boxed String indices identically. A stored string pays before decoding its UTF-16 payload. A getter returns its already-owned result through ordinary call. |
| Index | Debit one before forming the decimal key and reading the index. Inherit ordinary Get and accessor debits. |
| Retention | Check byte limits after a successful Get, then debit one before retaining that value. |
| Argument handoff | Once every indexed Get and retention succeeds, debit the sum of one credit per started 64 UTF-16 units of each primitive String argument, counted with multiplicity. For apply include its supplied primitive String receiver under the same rule. Take this as one atomic debit immediately before dispatch. |
| Dispatch | Inherit ordinary internal call or checked construct debits and the target's own work. No separate result debit. |

With an ordinary one-target check, the incremental scalar debit excluding entry and
inherited operation costs is 2 + 2n for a complete n-element list.
A supplied valid new target adds one classification debit.
The handoff charge depends only on the incoming values, including a receiver that a
bound or arrow target subsequently ignores.
An abrupt list acquisition incurs no handoff debit.
A direct string datum can incur both the acquisition charge and the handoff charge.
An accessor result incurs only the handoff charge plus ordinary getter execution.
Bound forwarding, formal initialization, nested guest calls and async continuation
execution retain their ordinary schedules.
An explicitly nested Reflect invocation accounts for its own list.
A failed handoff debit leaves the remaining fuel intact under the inherited atomic debit rule.
Guest abrupt completion retains the effects allowed by normal catch and finally rules.
Fuel exhaustion, host failures and resource limits escape guest catch and roll back the
delivery, including staged mutations, jobs and output. Cleanup must allow a clean retry.
