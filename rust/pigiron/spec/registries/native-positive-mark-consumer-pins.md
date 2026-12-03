---
id: native-positive-mark-consumer-pins
kind: registry
target: rust
depends: [native-positive-mark-projection, consumer-message-delivery, consumer-pin-codec, promise-codec, native-reclamation-promise-allocation]
affects: [MARK-EPOCH-1, MARK-ROOTS-1, MARK-EDGES-1, MARK-BUDGET-1, RECLAIM-LIVE-1, RECLAIM-BOUNDS-1, RECLAIM-RACE-1]
---

# Bounded positive paths from live consumer pins

## Admission and authority

This is a prospective extension of the native positive graph for layout 3 and the exact
`58+consumer-invoke-1` tuple.
A live pin is a durable root for an intrinsic resolver.
The first cut selects a pin whose intrinsic Promise is pending with zero reactions and
whose shared resolver gate is Open.
It qualifies the selected storage graph and supplies no invocation capability.
The graph retains explicit blockers for all omitted authority and execution paths.
Positive evidence cannot authorize removal.

Bind a new scratch policy and generation to the existing absolute source path, native
inventory source identity, physical layout and complete committed Head.
Include the embedding's independently enrolled 32-byte consumer lineage separately.
An inventory source ID distinguishes database replacements.
The generation ID identifies one immutable verified projection.
The consumer lineage is the host's protected enrollment for invocation authority.
The checkpoint's lineage record, opaque head consumer bytes, transfer image and pin
serial confer no authority to choose that enrollment.

On a funded attempt verify the exact head and native proof, then read and decode both
protected Root records in its transaction.
Use `pigiron-consumer-pin-codec` for `consumer-invoke-1/lineage` (33 bytes) and
`consumer-invoke-1/issued` (17 bytes).
The record lineage must equal the externally provided enrollment.
A mismatch is an authority conflict. A wrong key, namespace, width, version or required
record absence is corruption.
The positive adapter uses read-only point probes and does not open or bind an execution
group or call pin recovery.
Do not replace the existing positive policy or reinterpret existing blockers, receipts,
bookmarks or frozen generations as pin evidence.
A host wishing to use the pin-enabled policy begins a new bound generation.

## Candidate classification and redaction

During the unbroken logical inventory walk, select Root keys with the exact
`consumer-invoke-1/pin/` prefix, followed by a nonzero 16-byte big-endian serial.
Use `decode_pin_key` and `decode_pin`. The complete key is 38 bytes and the body is 42 bytes.
Under the reserved consumer namespace reject unknown spellings, invalid addresses and
points outside Root space, as the native transfer validation does.
Use a key or length probe before making a selected pin body available to the decoder.
An over-width body is corruption when the width probe is conclusive.
Keep the raw pin body within trusted transient source work.
An invalid reserved key or body does not advance or persist a bookmark for that candidate.

The 42-byte body contains the origin, 16-byte invocation secret, target object identity,
home and resolver kind.
Scratch may stage the canonical Root key or typed serial and coverage state.
Only the verified object identities, typed gate identity and the pin serial may appear in
the recorded witness. Staging may omit the decoded identities until exact verification.
Pin processing must never derive or copy an invocation secret, raw pin body, token or
token-compatible material into scratch, bookmarks, mark queries, diagnostics or evidence.
The complete host-supplied head includes opaque consumer bytes in the private scratch
binding and bookmarks. Preserve their original confidentiality and exact content.
The projection neither interprets those bytes nor sanitizes capabilities the host itself
may have placed in them.
Redact before logging or allowing the result to escape the adapter boundary.
An arbitrary malformed address or body must not enter scratch as an issue key or diagnostic.
The trusted raw inventory and authoritative checkpoint transfer retain their separate
storage contracts. This projection does not change either API into an authority surface.

An absent former pin does not emit a root or stage a tombstone.
Serial numbers below the high-water mark can be absent, and a serial gap does not imply
an omitted root.
Every present eligible pin must be enumerated even if the host does not know its serial.
At verification, re-read the exact pin and both protected records from the pinned head.
Check `serial <= issued` with the existing 128-bit codec; a live serial above the maximum
issued serial is corruption.
The allocator can exhaust its width without wrapping.
The projection preserves the issuance and enrollment floors as protocol obligations and
does not infer issuance history or synthesize authority from their values.

## Selected validation bundle

Derive addresses with the runtime key constructors and reuse runtime decoders.
Perform every selected read in the same exact-head native read transaction.
Separate mandatory probes for this slice from future exhaustive graph obligations.

| Role | Required selected evidence |
| --- | --- |
| Origin and home | For each compartment, read `Root/script-global/` plus its eight-byte unsigned ID. The body is a nonzero object ID. Require exactly the bare Ordinary header and the `Root/script-global-identity/` marker byte `01` for that global. Compartment IDs may be zero. Origin and home may differ. |
| Resolver | The target is a nonzero object identity with the exact plain Function header. Decode its 25-byte `Execution/script-resolver/` slots. Require nonzero Promise and gate identities, legal kind and name/length deletion flags, and the same home and kind as the pin. |
| Exclusive function brand | Require absence of the selected closure, constructor marker, method home, bound function header, Promise executor callback, Promise element callback, finally companion and arrow receiver records. Use exact existence probes, including zero-length hits, and avoid reading incompatible bodies. |
| Promise and gate | The Promise identity resolves to the intrinsic Promise object header. Decode the 9-byte state from `Execution/promise/` selector 1 and the one-byte gate from selector 2 at the gate identity. Accept only the checked Pending count of zero and Open gate for this slice. |
| Issuance and empty reaction range | Require the selected heap object identities within the committed `Allocation/object` frontier and the nonzero gate within the separate `Allocation/script-promise` floor. For an eligible pending zero-count Promise seek the first point in its selector-3 reaction prefix range and require absence, including malformed short or long suffixes within the exact prefix range. |

The brand checks mirror the selected requirements in `check_live_pin`,
`Heap::intrinsic_resolver_slots`, `Heap::promise_state` and `Heap::read_resolver_gate`.
They add selected frontier and zero-count membership validation for projection.
Use the runtime `compartment_key`, `global_identity_key`, `object_key` and the key constructors
used by the exclusive intrinsic resolver checker.
The resolver's Promise identity names an object, while its gate uses the Promise scheduler
issuer. Matching numeric bits do not equate these domains.
The brand probes do not enumerate a function's properties or follow a guest hook.
Fail closed on missing selected mandatory records, incompatible companions, corrupt state,
invalid gates, or invalid frontiers.
The runtime caps admitted Pending counts at 1,024; a greater count is malformed.
A well-formed state outside this slice, including a Used gate on a still-Pending Promise, is
a recognized coverage blocker. The selected verifier need not validate its wide dependency
bodies or report the unsupported dependency graph as consistent.

A fully validated candidate contributes a root at the resolver object.
The exact resolver slots contribute a strong edge from the resolver to the intrinsic Promise.
Use the existing injective object node encoding for both.
Retain provenance from the canonical pin serial and the selected origin and home global
bindings in the verified evidence.
Treat the pin record, resolver slot point, Promise state, and gate record as exact
validation or ownership witnesses attached to the selected objects.
The Open gate carries no outgoing guest reference and can be shared.
Record its typed identity separately instead of fabricating an object node or a reference
to the paired resolver. Neither the shared gate nor auxiliary validation links
independently root every object that refers to them.
Do not infer an origin or home registration's complete realm graph from the pin proof.
Leave those inherited coverage obligations visible.
For any unsupported pin in this cut, retain its blocker without staging a root or edge.

## Work and progress

Use one funded source quantum for a selected bundle.
The fixed bundle performs at most 25 selected probes beyond native head, layout and
proof admission. It reads the pin, lineage and issuance, at most six origin and home
points, target header and slots, eight exclusions, Promise header/state, gate, two
allocators and one empty reaction range.
Reuse any repeated exact read only if the chosen logical accounting charges each
required use consistently.
There is no per-pin loop over reactions, scopes, properties, values or artifacts.

Each exact point read uses the guarded native selector and its fixed record cap.
Reserve the probe and its input key before issuing it, including for absent or
excluded records. Charge admitted selected bodies before materializing them, and
prepay the full point examined by the codec before decoding.
The current plain point probe charges nine fixed logical bytes plus the lookup key
and admitted body. A decoder charge adds an operation and the namespace, key and
body widths. An existence or prefix seek pays its table selection and key bounds
and one Boolean result, with no copied body.
The implementation documents the concrete maximum bytes and operations for the
fixed 25-probe bundle, including fixed source envelope and decode costs and the
bounded indexed range proof. Report that bound separately from the head and
catalog proofs, variable binding and bookmark widths, and scratch CAS/install costs.
The next-quantum grant includes all these costs before work is issued and is
independent of pin count, resolver fanout, and reaction or value width.
Report native statement counters separately. A range proof uses a primary-key
seek for the selected prefix and LIMIT 1. It must not scan or return reaction bodies.
SQLite pager traversal, schema parsing and locking differ from the logical budget.

A zero allowance on either dimension defers with zero charged work.
Deferral, stale head, conflict and corruption yield no partial graph result.
Scratch compares its binding, prior position and exact candidate before atomically
installing the root, edge, redacted selected witnesses and disposition.
An indeterminate install requires reopening scratch to settle its durable position.
A coherent read can become historical between source and scratch transactions.
A newer head or different source lineage cannot inherit the prior witness.
Graph freeze and MarkSource behavior use the existing bound historical policy.
No pin is invoked during any maintenance quantum.

## Extending beyond zero reactions

A positive pin graph must eventually cover all well-formed live resolver states.
A Used gate is still a valid durable pin relationship. Preserve it and its resolver's
paths when that state is qualified. A pending Promise can have a Used gate while
adopting another value; gate state alone cannot diagnose settlement.

For a settled Promise, validate the nonzero fulfilled or rejected Value identity
against the scheduler floor, then select its exact
`Execution/script-promise-value/` companion under the runtime Value cap of 131,073
bytes. Use separate charged width/selection and decode/role quanta if the proof
cannot fit in one grant. Validate object and endowment targets under the exact
profile and retain distinct typed Symbol and intrinsic obligations.
Scalar data carries no guest edge.
Check settled reaction absence in a bounded prefix seek before recording a complete
settled Promise role.
For a funded indivisible value, document a sufficient grant in terms of its encoded
width and decode operations. A short grant cannot copy a value that exceeds its remaining allowance.

For a nonempty Pending count, persist an exclusive next reaction index under the same
generation and evidence candidate.
The [selected pending await policy](native-positive-mark-pending-await.md) specifies a
single-reaction successor that proves one callee path before expanding general fanout.
Its two-sided Boolean range proof bounds malformed keys and its Code phase has a separate
verifier-work admission gate.
Use one exact index or one bounded prefix successor per quantum.
Require the declared sequence with no omissions, invalid addresses, out-of-range
extra entries or duplicates. Validate both action branches through their actual
typed routing, including handlers, intrinsic or generic capability, continuation,
gate and Promise/Script associations as applicable.
Verify source/owner relationships and exact code and frame layout before using the
frame slots as graph edges.
Bind every retained subposition to the same pin and Promise state, and publish a
completed dependency proof only after all required checks.
Keep a durable blocker for any unqualified action or Value family even when the pin
header and resolver pair are valid.
Use restartable subpositions for wide Value bodies or compiled artifacts where a
single guarded read and funded decode cannot establish the selected proof.
Complete consumer coverage also requires independent realm, heap object and
scheduler family coverage. Neither this slice nor extending the pending range
alone satisfies the promotion conditions of the main positive graph.

## Qualification and implementation tickets

1. **Enrollment and redacted acquisition.**
   Expose a separate pin-enabled binding and native exact protected-record probe.
   Add a guarded inventory acquisition route for the reserved keys before their
   bodies cross into Rust. Persist only the canonical candidate key or typed serial
   and safe issue tags.
   Test wrong lineage with the same inventory source token, malformed enrolled records,
   opposite namespace, unknown key, zero/overlong serial and oversized body.
   Use a recognizable fixture secret. Assert that no scratch row, durable bookmark,
   issue, error or public diagnostic carries it or recoverable token material.
   Exercise deferral and restart around admission and before the staging CAS.
2. **Selected resolver proof.**
   Reuse the pin, resolver, Promise and gate codecs without invoking the consumer
   runtime. Extract exact existence/address helpers for exclusive resolver branding.
   Check the selected fixed probe and byte bounds, and use statement counters for
   the bounded reaction range.
   Test throwaway copied checkpoints with below-floor issuers, wrong home or kind,
   missing global brand, malformed slots, wrong Promise header, missing or malformed
   gate, each incompatible companion (including empty payload), and unexpected
   reactions even when the Pending header count is zero.
   An unsupported Pending count or settled state produces a blocker rather than
   an inferred unreachable object. Test at the production bounded count and wide
   Value cap so unsupported verification branches never select those bodies.
3. **End-to-end positive marks and retirement.**
   Use a genuine fresh layout-3 profile 58 consumer vat.
   The trusted host retains a guest-created resolver, publishes, removes its last
   independent guest property while preserving the pin, and publishes again.
   Prove the resolver and Promise positive through this pin and verify the
   selected Open gate witness after restart.
   Include distinct origin and home and a second independently rooted resolver.
   In follow-up generations, retire the pin and verify the serial is absent, the
   issuance floor persists, and no root is attributed to that serial. Preserve
   any alternate guest path or other live pin to the same target.
   An old frozen generation may still show the historical path.
   Reuse of the pre-retirement expected head, wrong independently enrolled lineage,
   and same-path replacement with a new inventory source ID cannot certify the
   current generation.
   Compare exact and one-short grants, forced scratch interruption and restart,
   ordered graph lookup, and unchanged native committed image and outbox against
   an untouched control.
4. **Promise coverage expansion.**
   Implement settled companion and bounded nonempty reaction passes independently.
   Report coverage gains separately, including used gates and resolving adoption.
   Qualify full pinned resolver states before any complete consumer graph claim.

## Qualified native evidence

The focused source-verifier tests compare a resolver created in one compartment and
retained by another against its independent guest identity.
They exercise unsupported Promise states, malformed or incompatible companions,
oversized rows, stale head, wrong enrollment, exact grants and each one-short dimension.
Beyond committed-head admission the selected verifier needs at most 42 operations and
2,142 logical bytes: 16 selected point reads and decodes, eight exact absence probes,
one reaction range seek and one layout check.
The observed cross-compartment case including admission used 50 operations and
27,345 logical bytes, with 737 SQLite VM steps and zero source data full-scan steps,
sorts or automatic indexes.
This excludes inventory, bookmark handling and the scratch install.

Native tests reopen the scratch and marker in separate processes, once while the pin
is live and again at a new head after retirement.
Only the live pin contributed its resolver root and Promise edge.
The retired pin left its issuance floor intact and the remaining blockers persisted.
Two-mebibyte malformed protected rows failed before their contents entered a funded
inventory step. Their failed positions survived reopening.
An injected scratch provenance-write error rolled back the selected root and edge.

Run `cargo test --locked -p pigiron --all-features --lib sqlite::positive` and
`cargo test --locked -p pigiron --all-features --test positive_mark --test positive_quantum`.
