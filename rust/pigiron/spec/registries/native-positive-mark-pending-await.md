---
id: native-positive-mark-pending-await
kind: registry
target: rust
depends: [native-positive-mark-consumer-pins, native-reclamation-roots, script-async, promise-codec]
affects: [MARK-EPOCH-1, MARK-ROOTS-1, MARK-EDGES-1, MARK-BUDGET-1, RECLAIM-LIVE-1, RECLAIM-BOUNDS-1, RECLAIM-RACE-1]
---

# Positive paths through a pinned pending await

## Admission

This prospective policy adds one selected pending Promise path to the native layout-3
`58+consumer-invoke-1` positive graph.
Use a new scratch policy and generation bound to the same exact source and external consumer
enrollment requirements as the [bounded pin policy](native-positive-mark-consumer-pins.md).
Preserve prior policy results and retain its zero-reaction verifier.
This extension changes no guest codec, funded delivery, transfer admission or invocation authority.

Select the existing eligible intrinsic resolver with an Open gate when its Promise is
Pending with declared count one.
Select the actual reaction at index zero only when both branches are identical
`Resume` actions with the same nonzero continuation and home.
Follow the ordinary async dispatch role only after verifying the mode and plain closure below.
The ordinary await can have a suspended frame with live slots.
This cut uses only the frame's authenticated callee link.
`Then`, multiple reactions, Used gates, settled values, async iterator step and close,
async generator, async arrows, object methods, private captures, captured receivers,
class roles and other dispatch subtypes stay outside this slice.
A structurally valid unsupported candidate retains its blocker and contributes nothing
through this policy.

## Selected evidence

1. Reuse the pin's exact protected-record, resolver, Promise, Open gate, and frontier
   checks except for the prior zero-count range check.
   Let `P` be the 17-byte owner reaction prefix, `K` the 25-byte canonical slot-zero key
   and `U` the exclusive upper bound of `P`.
   Use indexed Boolean existence probes in `[P, K)` and `(K, U)` and require both false.
   This rejects malformed shorter and longer keys, including extensions of `K`, and every
   extra index without returning an unbounded key or body.
   Read exactly `K` and decode it with the current reaction codec and its 52-byte record cap.
   Compare both actions, continuation identities and homes.
   Reject a missing, malformed, mismatched or extra selected member before recording a path.
2. Probe the async-generator dispatch header key before requiring the ordinary active
   marker and Execution header.
   The async-generator dispatcher has precedence at the same numeric ID.
   Keep that lane unresolved and withhold the ordinary path.
   A competing subtype record with ordinary records cannot establish an ordinary role.
   On the ordinary lane, read the exact active Root marker and bounded Execution header.
   Decode the header for the selected profile and establish `PendingReaction(0)`,
   the awaited Promise and reaction home in both directions.
   Check the continuation ID against the scheduler floor and the frame global and
   callee IDs against the object frontier.
   Validate the registered frame home and the matching ordinary global identity.
   The active marker is evidence of this relationship.
3. Verify the header's content-addressed Code and its current grant for that home.
   Classify the verified mode before applying the ordinary Await companion rule.
   For an offset with the close bit set, check the bounded close selector against the verified
   close site, using the runtime's record width, selector and presence rules.
   If selecting this mode requires a pre-copy probe for the selector prefix and record length,
   reuse the existing selector's validation in that probe.
   A verified close or step site is outside this slice.
   Leave an unqualified close selector unresolved. Wrong offsets and definitively malformed
   selected mode evidence fail the proof.
   An ordinary reachable Await requires an absent close companion, checked by exact Boolean
   existence, including zero-length hits. Its presence is an invalid relationship.
4. Require the verified function to be async and non-generator, with no arrow, method,
   inherited home, class role, captured new target or derived receiver.
   Require zero verified private captures with `private_capture_count` for that entry.
   These checks select Code metadata and its verifier indexes. They need no capture body reads.
   Require a bare nonconstructible Function header and the ordinary Script closure with
   matching artifact identity, effective function, home and global.
   Probe for incompatible brands and companions using runtime point keys.
   This includes the method home, class constructor, class member and class-element arrow,
   arrow receiver, new target and derived-arrow capture, compartment or constructible
   marker, bound function, resolver and Promise callback companions.
   These checks need separate fixed-width existence probes because the closure codec
   contains only Code, function, compartment, global and lexical scope identities.
   A valid excluded callable role remains unresolved.
   A forbidden companion on an otherwise proven ordinary role is inconsistent evidence.
   The selected path uses the callee identity in the authenticated header.
   Frame slot contents and complete frame membership are separate obligations.

A missing required record, inconsistent selected owner or malformed addressed record
fails the selected proof.
Keep the existing corruption and unresolved distinctions of the native positive adapter.
Other unsupported families stay visible even when an independently validated path exists.

## Published evidence and its limits

Atomically install the existing resolver root and resolver-to-Promise edge for a fully
selected pin, plus an edge from the Promise object to the frame's callee object.
Attach a typed witness for the pin serial, reaction index, continuation and exact verified
header role. Keep the object node encoding and adjacency ordering unchanged.
The active marker and continuation are relationship witnesses and add no independent root.
Coalescing the same edge reached through several pins preserves each pin's provenance.
Reuse all inherited pin secret redaction.

Keep explicit durable blockers for unverified frame slots and frame layout completeness,
result capability and reply Promise, scheduler and reverse exclusivity, and the wider
Code, closure, realm and object roles.
The selection supplies a positive path through a real reaction at the frozen head.
It makes no claim that the parked frame can resume, that all roots and edges were identified,
or that a missing mark permits reclamation.
The [promotion boundary](native-positive-mark-projection.md#promotion-and-eventual-reclamation)
still requires a separate complete certificate and current-head authorization.

## Funded work and restart

Keep inventory redaction, exact-head admission and the inherited scratch compare-and-swap.
Separate fixed pin/reaction/header validation and variable Code/closure verification into
bounded verification quanta.
The fixed quantum can durably stage a typed subposition for the outstanding selected role.
Bind it to the pin candidate, generation, full head, enrolled lineage, Promise state,
slot-zero reaction and exact frame identity.
This stage installs no root, edge, or completed witness.
Reopening uses only the scratch-owned committed subposition.
Recheck the expected source and candidate before dependent reads and compare the prior
scratch position before atomic installation.

Use bounded source point and prefix probes, and reserve each charged selection before work.
Under the existing local point and prefix tariffs, the reaction checks add at most
four operations and 268 logical bytes. Two Boolean range probes cost at most 52 bytes each.
The exact reaction read and decode cost at most 86 and 78 bytes.
This subtotal excludes the prior pin bundle, continuation, native admission and scratch work.
The closure codec bounds its own decode to a 52-byte header and up to 256 eight-byte
scope IDs, 2,100 bytes total.
With the 23-byte closure key, the read and decode debit at most two operations and
4,256 logical bytes under the same tariffs.
Neither the closure decoder nor the selected role visits those scope objects.

The current Code decoder has several independent structural ceilings.
The encoded artifact and expanded operand-decoding allowance are each 1,048,576 bytes.
The whole artifact has at most 1,024 function-table entries including Script,
8,192 constants and 65,536 decoded operations.
The protected-flow pass shares 1,048,576 charged state insertions, requeues,
String-layout join steps and close captures across function bodies.
Operand and saved completion dimensions are limited to 1,024 slots each.
BigInt operand expansion has a 1,048,576-byte aggregate width limit.
RegExp literal verification uses a shared 16,777,216-event allowance.
These are specific limits in `decode_artifact_with_bigint_debit`,
`encode_with_proofs` and their selected verifier helpers.
The final aggregate check of decoded operations runs after decoding each body.
An invalid next body can therefore perform up to the per-body decode ceiling before
the aggregate check rejects it.
Any verifier grant must account for invalid input paths as well as admitted artifacts.
They do not establish a bound in maintenance operations or logical bytes for the full
verification call. In particular, function-table validation, name and ordered-map work,
structural scans, unwind path traversal, private and class indexing, hashing, canonical
re-encoding and the materialization of the selected suspension layout are separate work.
The ordinary callee predicate does not constrain the rest of a shared artifact.
Use the verified offset and opcode lookup without collecting frame layouts when selecting
only the site and callee relationship, or charge the selected layout materialization separately.

For an artifact of width `W`, reserve two operations and `74 + 2W` logical bytes
for the guarded Code point read and its input decode charge under the existing tariffs.
Add the exact-head, layout, width discovery, grant and closure reads, bounded role
probes, scratch comparison and installation charges for that quantum.
Before enabling the Code phase, add a separately established verifier operation/byte
bound, including the work beyond input decode listed above.
A sufficient advancing grant is the checked component-wise sum of those maxima.
This total is independent of unrelated inventory, Promise fanout and frame slot widths.
An admitted byte cap, measured fast case, or BigInt-only debit does not justify the
full Code phase.
Without a proven deterministic bound or fully precharged resumable verifier for the
selected artifact, retain a durable Code verification blocker and publish no witness.
Report source logical operations, logical bytes and native statement counters separately
from scratch state and installation costs.

On insufficient grant leave the attempted quantum's committed scratch position unchanged.
The fixed validated subposition is reusable across retries at the same head.
Stale source, changed lineage, conflicting scratch position, or corruption installs no
completed path.
After an indeterminate scratch install reopen to determine whether that exact quantum
committed before retrying.
A newer head after settlement or pin retirement requires a new bound generation.
An old frozen witness can describe its historical head and carries no current authority.

## Qualification

- Use an actual pinned resolver and a parked ordinary async function awaiting its Promise.
  Remove the otherwise independent guest reference to the awaited Promise and verify the
  resolver, Promise and selected callee path from the specific pin.
  Compare each witness with an independent exact source read and keep the omitted blockers
  visible after a complete selected-graph mark.
- Perturb count, index, key width, the second branch, root marker, owner, awaited identity,
  home, frontiers, competing subtype header, close companion, Code bytes and grant, Await site,
  callee kind and closure independently.
  Use real async iterator step and close activations to distinguish unsupported modes from
  a stray close companion on an ordinary Await.
  Exercise malformed keys on both sides of slot zero without returning their bytes.
  Exercise excluded callable roles and each selected ordinary-brand existence probe.
  Exercise a correct but unsupported `Then` and an ordinary frame with uninspected wide
  slot bodies.
  Prove that neither unsupported candidates nor slot bodies create a path.
- Interrupt before and after each scratch installation, reopen with exact and one-short
  allowances in both dimensions, and verify one completed witness with no duplicate edge.
  Compare Code artifacts of equal encoded width but different verification shapes, including
  control-flow joins and artifact siblings outside the selected function.
  Include a replaced source, changed enrollment, stale head, and settlement or
  retirement in a later generation.
  Verify unchanged source image, outbox and resumed guest execution against an untouched
  control.

## Qualified native reaction inspection

`SqliteStore::inspect_pinned_pending_resume` is a standalone read-only diagnostic.
It uses the expected committed head, external enrollment and canonical pin serial in one
native source transaction.
Its selected outcome returns the Promise, continuation and home from a matching pair of
Resume branches after checking issuance.
A missing pin and an unsupported state or reaction have distinct outcomes from a stale
head, conflicting enrollment and malformed evidence.
This API supplies only the first selected relation. It does not read the continuation,
verify Code, open a scratch generation, add a root or edge, or substitute for the graph's
promotion boundary.

Beyond committed-head admission and its native proof, the full diagnostic needs at most
45 operations and 2,366 logical bytes.
This replaces the prior verifier's empty-range check of one operation and at most 44 bytes
with the four-operation, 268-byte selected reaction bound.
The existing zero-reaction positive policy continues to use its original check and tariff.
The native cross-compartment fixture with an actual parked async function used exactly
53 operations and 27,533 logical bytes including admission.
At that grant the diagnostic selects the reaction, and either dimension one short defers.
The selected source reads used 779 SQLite VM steps, with zero source data full-scan steps,
sorts or automatic indexes.
The valid maximum-width pair of Then branches uses 53 operations and 27,569 logical bytes
and reports unsupported.
Malformed range members and over-width reaction bodies fail before any unbounded copy.
The fixture also checks reinspection against the retired head and rejection of the stale
pre-retirement head.
