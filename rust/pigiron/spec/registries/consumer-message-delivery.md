---
id: consumer-message-delivery
kind: registry
target: rust
depends: [turn, heap, realm, aot, meter, store, store-authority, browser, script-exponentiation, script-bitwise, script-boxed-scalars, script-durable-set, script-set-composition, script-native-errors, script-aggregate-error, script-generators, script-async, script-promises, script-compartments, heap-point-records, fuel, promise-codec, promise-jobs, consumer-pin-codec]
affects: [TURN-DELIVERY-1, TURN-ORDER-1, TURN-QUIESCENCE-1, TURN-EFFECT-1, TURN-PUBLISH-1, TURN-REPLAY-1, HEAP-ROOTS-1, HEAP-LAZY-1, HEAP-EXECUTION-1, REALM-CAPABILITY-1, REALM-REENTRY-1, AOT-RESTART-1, STORE-SNAPSHOT-1, STORE-COMMIT-1, STORE-FAILURE-1, STORE-COMPATIBILITY-1, STORE-POINT-LOOKUP-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-RESOURCE-1, METER-BOUNDARY-1, METER-HOST-1, BROWSER-PARITY-1]
---

# Consumer message delivery

A [delivery](../nodes/turn.md) can invoke a retained intrinsic Promise resolve or reject
function with one typed scalar.
The native memory, SQLite and browser IndexedDB adapters use the same pin records.
An invocation executes the installed program through the Rust VM.
The embedding owns any association between a published byte syscall, an external operation
and its later reply.
For example, the consumer can retain a resolver from a configured export name at a quiescent
safe point and transactionally record the association between the issuance receipt and the
outgoing request in checkpoint metadata.
After publication, the consumer can dispatch the byte record and use the association to supply
the trusted origin and published handle when a reply arrives.
Script completion at the host delivery boundary and byte syscall payloads convey no retained
references.

## Compatibility

Select one of these checkpoint formats on a fresh administrative group before provisioning
a compartment.

| Checkpoint format | Base Script profile | Script delivery work schedule | Resolver delivery work schedule |
| --- | --- | --- | --- |
| `21+consumer-invoke-1` | [Number Exponentiation (21)](script-exponentiation.md) | `pigiron-script-work-21` | `pigiron-script-work-21+consumer-invoke-1` |
| `22+consumer-invoke-1` | [Number Bitwise (22)](script-bitwise.md) | `pigiron-script-work-22` | `pigiron-script-work-22+consumer-invoke-1` |
| `23+consumer-invoke-1` | [Boxed Scalars (23)](script-boxed-scalars.md) | `pigiron-script-work-23` | `pigiron-script-work-23+consumer-invoke-1` |
| `24+consumer-invoke-1` | [Durable Set (24)](script-durable-set.md) | `pigiron-script-work-24` | `pigiron-script-work-24+consumer-invoke-1` |
| `25+consumer-invoke-1` | [Set Composition (25)](script-set-composition.md) | `pigiron-script-work-25` | `pigiron-script-work-25+consumer-invoke-1` |
| `26+consumer-invoke-1` | [Native Errors (26)](script-native-errors.md) | `pigiron-script-work-26` | `pigiron-script-work-26+consumer-invoke-1` |
| `27+consumer-invoke-1` | [AggregateError (27)](script-aggregate-error.md) | `pigiron-script-work-27` | `pigiron-script-work-27+consumer-invoke-1` |
| `28+consumer-invoke-1` | [Synchronous Generators (28)](script-generators.md) | `pigiron-script-work-28` | `pigiron-script-work-28+consumer-invoke-1` |
| `29+consumer-invoke-1` | [Promise Combinators (29)](script-promise-combinators.md) | `pigiron-script-work-29` | `pigiron-script-work-29+consumer-invoke-1` |

The initial `NextHead` publishes the exact selected format with the lineage and issuance
records described below.
Open, commit and transfer recognize each complete tuple and preserve its exact format.
The underlying Script profile ID, artifact ABI, feature mask, intrinsics and point record
encodings retain their existing values.
The extended formats use exactly the same closed pin codec and lineage and issuance records.
Parse the complete checkpoint format before using its base profile for the heap, compilation,
admission, and executable verification.
Each plain base format supports Script deliveries with its own schedule.
Consumer ingress requires a registered extended format.
Readers treat unregistered combinations as unsupported.
An existing group cannot switch base profiles or enable the extension.
Existing checkpoints retain their selected format across publication and transfer, including
after the final pin is removed.
Readers that lack support for the selected format return unsupported format before exposing
a snapshot or transfer.

A Script delivery still selects an exact admitted source in an authorized compartment.
The trusted compiler establishes the source-to-artifact binding and the executor verifies
that binding and the artifact's tuple. A missing grant rejects the input. A malformed grant
or artifact fails the group. The executor makes zero compiler calls.
A callable input carries a token and scalar data. A String argument never enters source
admission, compilation, or evaluation.

## Native administrative and delivery API

The following are logical Rust entry points on the exclusive checkpoint group. `Origin`
is a compartment ID from trusted embedding enrollment for that lineage.
The caller supplies this context independently of any external reply, including its token.
The group must carry the enrolled lineage verified when opening the store.

```rust
fn retain_resolver(group, origin: Origin, own_global_name: &[u16], entropy: PinEntropy,
    attempt: &str)
    -> Result<Option<PendingPin>, StoreError>;
fn release_resolver(group, origin: Origin, token: &PinToken)
    -> Result<bool, StoreError>;
fn run_resolver_delivery(group, origin: Origin, token: &PinToken,
    argument: Scalar<'_>, budget: u64) -> Result<DeliveryProgress, StoreError>;

enum Scalar<'a> {
    Undefined,
    Null,
    Boolean(bool),
    NumberBits(u64),
    String(&'a [u16]),
}
```

At an administrative safe point, `retain_resolver` reads the designated own data property
of the origin's global object in the group's staged view. The name is at most 65,536 UTF-16
code units. The selector invokes no guest code and examines no prototype or lexical binding.
A missing compartment or property, accessor, invalid name length, or value outside the
selected resolver brand returns `None` with no changes. Validate the intrinsic resolver
brand and its fixed slots, promise and gate, and home before retaining its exact function
object identity. An ordinary function, bound wrapper, arbitrary native, or raw row identity
cannot be retained through this entry. Malformed selected persisted records fail the group.
Either intrinsic resolver kind can be retained, including a resolver with a claimed gate.

On a successful retain, increment the staged lineage's issuance high-water mark using checked
`u128` arithmetic and stage it with the pin.
The trusted embedding supplies a fresh 128-bit secret from a cryptographic random source through
`PinEntropy`. Entropy and issuance are administrative work outside guest fuel.
An occupied key for the new serial is corruption. An exhausted serial range prevents further
retains. A rejected selection changes neither the pin set nor the mark.

A `PendingPin` identifies the provisional issue to trusted administration and conveys no
`PinToken` or invocation authority.
The embedding supplies the prospective publication revision as `attempt` when retaining a
resolver so recovery can check the original marker against the committed head.
After publication or committed-marker reconciliation confirms the issuance attempt, the trusted
consumer can materialize a token for the live issue from its serial in the authoritative
committed view. Check the original attempt and origin before returning the token. A receipt
from an aborted attempt cannot recover a later issue that reuses the same serial. After the
head advances, the consumer recovers a still-live pin from the serial and origin in trusted
committed consumer metadata. The consumer can persist that metadata in the issuing group
to support recovery across restart. The metadata needs no copy of the secret.
Discard provisional receipts on abort or known failure. The mark rolls back with the group.
A retry can use an unpublished serial again with a fresh secret.
The mark prevents reuse of a published serial even when the last pin is retired.

`release_resolver` at a safe point stages deletion of a matching live pin and returns `true`.
An absent, foreign or unauthorized token returns `false`.
Resolve both pin authority and callable state in the current group view, including the earlier
quiescent prefix. A staged release makes the token unavailable to later deliveries in that group.
Aborting the group restores the prior committed authority, and publishing the deletion retires
the token across restart. Other pins and independent guest references remain valid.
Repeated calls through a live pin run the ordinary resolver gate, which can make an invocation
a no-op.

The native entry has no guest value codec, host coercions, or external object capabilities.
Preserve every non-NaN binary64 bit pattern, including signed zero and infinities. Normalize
all NaNs to `0x7ff8_0000_0000_0000`. Preserve each UTF-16 code unit, including isolated
surrogates. The function kind, home, promise, and gate all come from the checked target.
The caller chooses only the authorized pin and the scalar.

## Lineage, pin records, and transfer

Use the [closed pin codec](../nodes/consumer-pin-codec.md) in `Root` space, with the following canonical byte keys and payloads. Concatenation has no
padding or terminator beyond the literal key prefix. Integers use big-endian order.

| Key | Value |
| --- | --- |
| `consumer-invoke-1/lineage` | Version byte `01`, then the enrolled 32-byte lineage ID |
| `consumer-invoke-1/issued` | Version byte `01`, then the 16-byte issuance high-water mark, initially zero |
| `consumer-invoke-1/pin/` + 16-byte serial | Version byte `01`, 8-byte origin, 16-byte secret, 8-byte target object ID, 8-byte home compartment ID, one kind byte (`00` resolve, `01` reject) |

The opaque native token encodes the 32-byte lineage ID, 16-byte serial and 16-byte secret.
Its fixed 64-byte persistence representation is for the trusted embedding.
The token contains no origin selector or heap identity. A zero serial is invalid.
Construct the point key from the serial and compare the persisted origin and secret to the
trusted origin and token before following the target.

Opening a committed head for execution validates the lineage and issuance records for
existence, exact size and version, and compares the lineage ID with protected consumer
enrollment. An enrollment mismatch is an authority failure. Malformed or missing required
data is corruption. Opening need not scan pins.
A matching invocation reads exactly one pin point from the staged group view with a 42-byte
limit, and checks its exact length, version, nonzero object identity and kind.
Check the origin and home compartment roots and global brands, the resolver's unique intrinsic
brand, its recorded kind and home, the intrinsic promise brand and current state, and the gate
record. A resolver with incompatible function metadata such as a Script closure, method,
bound function, Promise callback or finally wrapper, or compartment constructor is malformed.
Use the existing bounded heap and execution codecs.
Check gate existence and encoding even if the gate has already been claimed.
An absent pin or wrong authority rejects the input. A stale store snapshot is an operational
failure. Malformed selected records fail the group.
The [store authority decision](../decisions/store-authority.md) governs trusted storage
writers and enrollment.

A valid pin is an explicit [heap root](../nodes/heap.md#requirements) for its function and
through the function for its promise and gate. Reachability includes any other persisted
state reachable by ordinary heap rules. The stage and publication paths must keep reachable
new allocations even if the setup property has already been cleared. A retired pin key is
absent. The issuance mark persists after retirement.
Retired pins cease to retain their targets. Optional
[native heap maintenance](../nodes/heap-reclamation.md) preserves every independently
authorized path and the issuance mark.

Extend the [logical checkpoint transfer](browser-checkpoint.md) at its existing maintenance
safe point. Use canonical lowercase hex of the 32-byte lineage ID in the image's `lineage`
field. Match it against the consumer's enrollment and the lineage record.
Apply the existing authority, compatibility, retained revision and batch checks.
Before activation, validate all reserved points in the transferred view, including the issuance
mark. Reject duplicate keys, reserved prefixes in other namespaces, unknown keys under
`consumer-invoke-1/`, wrong key or value sizes or tags, zero pin serials, serials above the
issuance mark, and inconsistent origin, target, home, promise or gate references.
Transfer the issuance mark with the rest of the checkpoint.
The existing authoritative handoff governs activation and prevents a stale image or backup
from restoring retired authority. An independent fork requires a different lineage and
cannot inherit existing pin authority in this increment.

### Native SQLite maintenance transfer

SQLite captures the head, all logical points, and the retained outbox in one read transaction.
Each outstanding nonempty batch has a small SQLite metadata record containing its original
publishing head and its relative publication order.
Publish that record and the batch atomically, and delete both on the same authorized retirement.
The current head already has its own metadata record, even when its batch is empty or retired.
Use indexed operations on changed metadata during publication and retirement.
Older formats do not acquire this table or require a migration.

In a SQLite export, history is a chain of the outstanding batch heads, any history retained
from an imported image, and the current head, in publication order.
Each retained parent identifies the preceding retained head; the oldest retained head has
a null parent.
An omitted revision has no batch represented in this export, and a retained parent link does
not assert that the two heads were consecutive publications.
The trusted consumer still owns revision uniqueness, dispositions, and source freeze and
destination activation under the authoritative handoff.

SQLite import validates the supplied retained chain and all other interchange records before
publishing the original head, frontier, logical points, and batches to a fresh inactive store
in one transaction.
SQLite preserves the original batch IDs, publishing heads, and the supplied retained history.
Explicitly authorized retirement may remove a retained history entry and its associated batch.
An uncertain publication outcome requires checking the destination after the writer has
settled before retrying import or activating that destination.
The harness maintenance API uses the combined `native-sqlite` and `browser-cli` features.

## Execution and metering

Begin a delivery with an empty runnable queue. Validate authority and the target, materialize
the scalar, and invoke the selected resolver in its persisted home with an undefined receiver.
Share the checked resolver dispatch with the ordinary call path, including call-depth accounting
and the ordinary call and gate debits. The entry's frame has no Script code and its active
Script association is `Bound(None)`. There is no synthetic admission or active Script record. Drain the existing FIFO, including runnable continuations and jobs
enqueued during the drain. Resume saved frames with their persisted code, compartment and
Script association under the existing rules. Jobs newly queued by ingress carry no active
Script association from the host. Unresolved promises and suspended continuations can remain
at quiescence.

Report invocation fuel under the resolver delivery work schedule for the exact checkpoint
format in the compatibility table. All amounts are checked `u64` fuel units. Debit the following under one delivery budget and discard the
delivery on exhaustion without applying the failed debit.

| Units | Debit before |
| --- | --- |
| 1 | Dispatch: check the fixed token, enrolled lineage and trusted origin scope, including a nonzero issuance serial |
| 1 | Read the selected pin, check its origin and secret, and validate its serial against the staged issuance mark |
| 1 | Read and check the bounded origin compartment root and global brand |
| 1 | Validate the target function brand, resolver slots and kind |
| 1 | Read and check the resolver's promise brand and gate record |
| 1 | Validate home and empty queue and prepare the initial home frame |
| 1 | Inspect the scalar variant and fixed fields, including String length |
| String length in UTF-16 code units | Read or copy String contents into a VM value |

The fixed admission debits follow the order in the table and apply before work even if records
are cached or the origin equals the home. Abort on the first failed check or debit. Reject
wrong authority and absent pins without a frontier advance. Use the existing `Rejected`
status for such inputs. A String over 65,536 code units fails `ResourceExhausted` with resource
`consumer-string-units` after the fixed scalar debit, before the dynamic debit or allocation.
A zero-length String has zero dynamic charge. The total ingress debit before calling the
resolver is 7 units for a non-String or empty String and `7 + n` for `n` admitted code units.
Rust slice construction and embedding-side payload limits are host work. No guest reader or
decoder is invoked during ingress materialization.

After ingress, the guest schedule supplies the ordinary resolver call and gate debits,
settlement, queued job and frame restoration debits, execution and byte syscall costs. For a
persisted closure or continuation code load absent in the logical delivery-local code cache,
add 1 unit before the bounded length lookup and one unit per artifact byte before reading or
verifying the artifact. Reuse the existing 1 MiB artifact maximum and full digest and tuple
verification. Length and content must belong to the same group view. Charge this first-load
sequence even with a warm backend or shared host cache. A logical delivery-local cache hit
has no first-load debit. A nested `Compartment.evaluate` keeps its separate explicit grant
and verification debits. When called during this delivery, preflight the bounded artifact
length before the existing byte debit and read the bytes after that debit. Keep the verified
program in the delivery-local cache for later closure and continuation loads. The artifact
loader's verifier limits and physical I/O are separate host controls. Measure reads, decoded
bytes and SQLite index work separately from replay fuel. Ordinary open and invocation require no live-root inventory or heap traversal.

## Rollback and publication

Ingress and all guest execution share the same rollback boundary. Fuel or deterministic
resource exhaustion discards resolver gate claims, promise and continuation changes, jobs,
allocations and staged byte syscalls for that delivery. Preserve the group's earlier quiescent
prefix and leave the input unconsumed. After fuel exhaustion, the consumer can retry the same
ordered input, origin, token and scalar with a larger budget. For a fixed resource limit, input
disposition remains with the consumer. A storage or engine error invalidates the group.
Guest completion supplies no host value or output record.

The consumer decides when to publish at a safe point. Publish the consumed frontier, heap,
execution, issuance mark, pin changes, ordered syscall batch, and consumer data atomically
under the [store contract](../nodes/store.md) and [checkpoint vocabulary](checkpoint-store.md).
On known failure the group exposes none of its changes.
After lost acknowledgement, reconcile the original marker before any retry or batch dispatch.
The committed frontier skips published inputs on recovery and retained output keeps its
original IDs, order and bytes.

## Conformance vectors

- Admit one setup Script that creates a pending Promise, places its resolve function in an own
  global data property, and starts an async function awaiting the Promise. Stage a pin from
  that property, then clear it in a separate staged Script delivery and publish the group.
  Neither output is present at setup quiescence. Cold-reopen SQLite in a runtime-only process
  and deliver Number `42` through the pin. Require two one-byte syscalls with payloads `2a` and
  a fixture constant in that order. Repeat through a retained reject function and a saved
  rejection handler. For cross-home coverage, have a guest child create a resolver and start
  an async function awaiting its Promise. Use
  [authorized guest evaluation](script-compartments.md) to return the resolver within JavaScript
  and have the parent put it on its own global. Retain through the host-known parent origin. Verify that a reply resumes the saved child frame with its
  original globals and Script association. Reject a lexical-only name, accessor, ordinary
  function and bound wrapper without running guest code.
- On a fresh `22+consumer-invoke-1` SQLite checkpoint, save an async continuation whose
  first operation after the await applies a Number bitwise operator to the reply.
  Cold-reopen and invoke the retained resolver with a typed Number. Verify the bitwise
  result in the published bytes and the profile 22 resolver delivery work schedule.
- Check fixed ingress thresholds with Number, empty String, a String containing isolated
  surrogates, and lengths 65,536 and 65,537. Include negative zero, positive and negative
  infinity, and distinct NaN bit patterns. Compare the exact scalar debit and the one-unit-short
  boundary, including resource priority at the fixed scalar debit. A String containing valid
  source text produces only a String argument. An already-resolved pin still consumes exactly
  the scheduled ingress, call and gate work.
- Stage an earlier quiescent input, then exhaust a reply after its first staged syscall and
  before its second. Check that the earlier prefix survives, the resolver remains callable
  in the original pending state, and neither reply output nor frontier advances. Retry the
  exact reply with adequate fuel and compare state, fuel, frontier and ordered records against
  an uninterrupted run at that budget. Lose the publication acknowledgement, reopen,
  reconcile the marker, and verify that batch recovery returns the original IDs and bytes
  without reexecuting the published reply.
- Reject an absent, guessed, foreign, retired or unauthorized token. Verify that an opaque
  pending receipt conveys no token before publication or after a failed attempt, including
  after a retry reuses the rolled-back serial. Lose the issuance publication acknowledgement
  and recover the original live handle using committed consumer metadata after reconciliation.
  A staged release blocks a later delivery in the group. Abort the release and check that
  the live pin works again.
  Remove and re-pin through an independent reference and verify the old token stays invalid.
  Inject malformed pin or target records and require group failure, including an invalid gate
  behind an otherwise valid pin. Reject this format in an older reader before opening a head.
- Hand off an authoritative pending checkpoint in both
  native-to-browser and browser-to-native directions, resume using the same trusted token
  and origin, and compare output, fuel and frontier. Reject conflicting enrollment, wrong
  layout or dangling pin links, duplicate keys, pin serials above the issuance mark, and
  activation of an earlier image that contains a retired pin. Verify that a retired token
  stays invalid after transfer and that a new retain advances the imported issuance mark.
- Compare native SQLite cold invocation with a small baseline and one million unrelated
  persisted guest objects. Hold the profile, selected graph, input, budget and publication
  decisions fixed. Measure logical reads, decoded bytes and writes separately from index pages.
  The reply stays on the selected graph and checkpoint records. Warm and cold runs consume
  identical fuel and produce identical output.

## Implementation evidence

The native adapters support the profile 21 through 24 formats.
The profile 23 native test compares a suspended wrapper and bound method in a fresh
SQLite process against the same execution on a continuously open store.
The profile 24 native test uses the same ingress to clear and repopulate a checkpointed
Set from a resumed job. A saved entries iterator observes the new self-reference and a
previously completed iterator remains done. The fresh-process and continuously open
SQLite runs agree on all stored point records, fuel, frontier and published output.

The [native SQLite fixture](../../tests/consumer_sqlite.rs) retains the child's resolver,
releases the guest references used for setup and resumes an await in a fresh process.
It compares the published syscall batch and checkpoint against uninterrupted execution,
including retry after fuel exhaustion and reconciliation on both sides of SQLite publication.
The scale case repeats the reply with 1,024 and 1,000,000 unrelated Map entries.

The [cross-backend fixture](../../browser/consumer-transfer.test.mjs) transfers published
resolver authority between SQLite and IndexedDB in both directions.
Each destination reopens its store before invoking the resolver.
The fixture checks the payload, fuel, frontier, output identity and pin retirement.
