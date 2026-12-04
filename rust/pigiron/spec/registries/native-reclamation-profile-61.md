---
id: native-reclamation-profile-61
kind: registry
target: rust
depends: [native-positive-mark-projection, native-positive-mark-pending-await, native-reclamation-checks, json-guest-family, object-descriptor-guest-family, bigint-guest-operators, script-large-byte-views]
affects: [RECLAIM-COMPAT-1, RECLAIM-BOUNDS-1, RECLAIM-LIVE-1, RECLAIM-DEAD-1, RECLAIM-RACE-1, RECLAIM-DURABLE-1]
---

# First native reclamation candidate

Select exactly SQLite layout 3 and `61+consumer-invoke-1`, with profile `Json61`,
`locked-realm-bootstrap-v28` and `pigiron-script-work-61+consumer-invoke-1`.
This registry specifies the first admission and coverage work for a collector.
Destructive maintenance requires the complete certificate and publication proof below.

## Current gates and first implementation slice

The native store admits this tuple for guest execution and typed interchange.
`SqliteStore::with_committed_read` already checks the full expected Head and the bounded
native RegExp proof in one read transaction.
Transfer validation checks the profile's supported artifact, pin and companion families using
an assembled logical checkpoint.
Those validations establish distinct invariants and have different allowances.
They leave complete collector role coverage open.

The shared layout-3 logical inventory gate in `sqlite/logical_inventory.rs` admits the 56
and 57 pairs and the consumer variants of 58 and 61.
The version 2 logical bookmark APIs use the same gate.
The positive graph, its persistent binding and its selected pin and pending reaction
inspectors separately admit the 58 consumer tuple.
The format 16 whole-input reachability diagnostic and historical scratch receipts retain
their existing admission and meaning.

The first implementation slice admits the single 61 consumer tuple in the shared
layout-3 walk and bookmark gate, using the existing reversible Set mask pack and reader.
The v2 framing already binds the layout, exact format and full Head.
The slice establishes physical enumeration and a fresh-process successor chain.
A v2 bookmark remains a position, so possession of a bookmark or exhaustion from an arbitrary
position supplies no evidence of the preceding points.
The slice leaves all semantic collector obligations open.
The public point verifier and existing positive-graph and scratch gates retain their current
admission. A future collector generation uses its own policy identity.

Start at the record range with no continuation.
In every source transaction check the exact Head, native proof, physical layout and trusted
source/path binding before a selected storage probe.
Walk `pigiron_record`, `pigiron_collection`, then `pigiron_set_mask_pack` in the existing
exclusive physical order.
For a Set spill, the collection pass validates the representative, escape bit and width,
and the pack pass emits the logical point exactly once.
Expand inline slots only through their checked representative and slot identity.
An empty key or empty body is still an emitted point.
Reject malformed physical routing, invalid representatives, orphan spills, duplicate slots
and missing spills, regardless of whether a semantic role will turn out to be live.
A well-routed unknown logical point still appears in the walk.

Reuse [the inventory meter](native-logical-inventory.md#allowance), including both allowances,
separate catalog counters, guarded materialization and bounded index probes.
The [profile 61 physical fixture](../../tests/current_logical_inventory.rs) charges twelve
operations for each selected point and spill audit and eleven for each range transition and
exhaustion.
The [bookmark fixture](../../tests/current_logical_bookmarks.rs) checks exact and one-short
capture and restore allowances at seven positions and restores each twice in a fresh process.
Retain the sufficient-grant rule in terms of encoded head, binding, continuation, source key
and selected value widths.
Deferral supplies no successor. A new head, source identity, path or physical layout makes a
continuation stale through the existing admission rules.
The source remains read-only. No inventory state is required by ordinary open, wake or transfer.

## Writer and record-family ledger

The entries below scope the census for the exact tuple.
Expand each row to exact typed key patterns and all admitted record tags before declaring
semantic coverage. Use current runtime writer and decoder pairs, then audit the transfer
validators as a second inventory of reserved families.
The abbreviated writer paths are relative to the Rust package's `src/` directory.
The [Heap and Allocation point census](native-reclamation-heap-61.md) resolves
those two namespaces to typed keys and record tags.
The [Execution point census](native-reclamation-execution-61.md) resolves the Execution
namespace to typed addresses, owner roles, codecs and cross-point proof obligations.

| Namespace and durable families | Current writers and codec entry points | What the collector must discharge |
| --- | --- | --- |
| Root, consumer enrollment, issuance and pins | `vm/consumer_pins.rs`, `vm/consumer_delivery.rs`, consumer pin codec and `store/transfer.rs` | Verify protected lineage against independent host enrollment, issuance floor, serial and origin, resolver, home, gate and Promise in the compatible committed state. Retain legitimate authority and issuance after retirement. Validate the full reserved namespace. |
| Root, named Heap values, realm/global, guest registrations and authority | `heap.rs`, `heap/compartment.rs`, `vm/realm.rs` and `vm/compartment.rs` | Decode all root values under the exact profile. Verify guest and host roles, registrations, global identity markers, realm/brand reciprocity, and typed endowment identity, home and authorized operation. A heap-looking tag in opaque consumer bytes is outside the guest graph. |
| Root and Execution, schedulers, Promise state and active suspensions | `heap/promise.rs`, `heap/continuation.rs`, `heap/promise_finally.rs`, `heap/promise_aggregate.rs`, `heap/promise_combinators.rs`, `heap/async_from_sync.rs`, `heap/async_generators.rs` and `vm/async_functions.rs` | Cover active roots, saved completions and their dynamic subtypes, headers/slots, result capabilities, Promise values and gates, scheduler work records and iterator-close/finally associations. Prove exact bounded range membership and reverse associations, including quiescence and inactive record ownership. |
| Heap and Execution, brands, own descriptors and validation companions | `heap.rs`, `heap/property.rs`, `heap/property_index.rs`, `heap/boxed_scalar.rs`, `heap/bigint_wrapper.rs`, `heap/string_object.rs` and `heap/regexp.rs` | Classify header tags, prototype overrides, extensibility and array length. Validate own-key order and forward/reverse index and enumerable companions, accessors and data, scalar brands and RegExp header/source/lastIndex ownership. Intrinsic references use the exact manifest and have no heap target. |
| Heap, Execution and Allocation, Symbols | `heap/symbol.rs`, `heap/property.rs`, `heap/value.rs` and `vm/symbols.rs` | Verify typed dynamic Symbol identity, description, registration, reverse registry ownership and issuance. Registered symbols are roots where specified. Include Symbols carried by keys, descriptors and stored execution values. |
| Code, root admissions and Heap/Execution callables, scopes and classes | `vm/closures.rs`, `vm/bindings.rs`, `program_wire.rs`, `heap/arguments.rs`, `heap/bound_function.rs`, `heap/method_home.rs`, `heap/arrow_new_target.rs`, `heap/classes.rs`, `heap/derived.rs`, `heap/private_classes.rs` and `heap/template_literals.rs` | Match admitted grants and retained artifacts to exact profile, code/site/layout and required brands. Validate lexical and captured values, callable/receiver and scope references, private names and elements, class/builders, and template-site identity. An admission may root Code before it has been run. Meter artifact validation and range work explicitly. |
| Root, Heap and Execution, generator and partial-expression state | `heap/generator_transfer.rs`, `heap/async_generators.rs`, `heap/spread.rs`, `heap/continuation.rs`, `heap/expression_transfer.rs` and matching VM writers | Account for activation, request and frame slots, in-flight builder records, and saved operands and resume-site ownership. Prove any delivery-local family excluded from committed storage by the current writers and quiescence checks. |
| Heap and Execution, collections, iterators and binary data | `heap/indexed_map.rs`, `heap/set.rs`, `heap/map_iterator.rs`, `heap/array_iterator.rs`, `heap/string_iterator.rs`, `heap/for_in.rs`, `heap/bytes.rs` and `vm/iterators.rs` | Verify entry/order/mask relationships and tombstones, live cursor dependencies and secondary references. Verify view header to backing buffer identity, brand and bounded range, then page ownership, index and width. Keep all live backing companions including sparse-page semantics. The layout's pack frame check alone carries no Set membership evidence. |
| Allocation, all monotone frontiers | `heap.rs`, the family allocators and typed issuance codecs | Enumerate the exact frontier keys and authorized namespaces. Validate bounds against typed references and preserve all committed monotone floors, including unused issued identifiers. |
| Physical/protocol records outside logical inventory | `sqlite.rs`, `sqlite/regexp.rs`, `sqlite/transfer.rs` and `store/transfer.rs` | Bind physical routes and proof/seal. Preserve format, input frontier, consumer bytes, output batches and IDs, history, retirement and dispatch duties. Treat byte-only outputs as opaque. Prove bounded publication work independently of assembled-image transfer validation. |

The predecessor deltas inform the census.
Profile 59 uses existing Number and primitive and boxed BigInt record families for operator
results, with its admitted Code and suspension forms checked by the exact profile.
Profile 60 writes ordinary descriptor records and own-key companion records through the
existing property writer. Bulk descriptor conversion scratch does not persist.
Profile 61 adds the distinct frozen manifest identities `JSON`, `JSON.parse` and
`JSON.stringify`. Use the same profile-aware Value decoding anywhere an identity can persist.
JSON results, callback values and published outputs belong to their existing families.
JSON parse and stringify work buffers are delivery-local; qualify that absence by the actual
publication and error paths. The 100 MiB inherited backing quota requires a durable
view/range and page ownership policy, with work split by exact point rather than buffer size.

## Semantic coverage and promotion boundary

A future collector's scratch policy binds the generation to source identity, absolute path,
layout, full Head and protected host enrollment.
Atomically stage each successful inventory successor and its typed disposition.
Keep the logical typed key unique even when the walk is in physical range order.
Use explicit dispositions for pending proof, verified edge/root, verified owned companion,
verified edge-free or protocol role, and unresolved unsupported role.
Keep graph reachability and companion ownership distinct.
An unknown role, unfinished cross-point proof, or malformed source anywhere prevents promotion.
A source recognized by one codec still owes all of its forward and reverse obligations.
Fanout, declared slot ranges, artifact bytes and page ranges need bounded indexed subpositions.
Freeze only the complete verified graph and retain the independent mark cursor.
Existing positive-only graphs and receipts supply no complete certificate.

Require one unbroken physical census, zero unknown or unresolved roles, complete typed
root and companion validation, immutable adjacency and completed marking for that generation.
Revalidate the binding and full current head under the consumer's exclusive publication
boundary before any authorized deletion.
Derive removals only for proved dead owners and
their exclusively dead companions, with funded exact comparisons and a validator-safe
publication plan.
The first deletion may use a fixed-size, closed family with all of its records proved.
Support for arbitrary dead components requires a separately qualified bounded publication
strategy preserving valid exposed snapshots.
Use a unique revision and existing reconciliation for indeterminate publication.
See [promotion and eventual reclamation](native-positive-mark-projection.md#promotion-and-eventual-reclamation)
and [native reclamation qualification](native-reclamation-checks.md).

## Qualification of the first slice

- Publish and reopen a genuine 61 consumer checkpoint with protected enrollment, a pending
  resolver pin and Await frame, retained JSON native references and executable Code, indexed
  Map records, and a Set workload with inline slots.
  Establish expected typed keys and values independently with the existing coherent SQLite
  transfer export and fixture assertions about physical representatives.
  In a separate physical fixture at the same tuple, use layout-routed writes to seed escape
  values and empty keys and bodies, with an independently listed set of expected points.
  This fixture tests the route and makes no assertion of valid guest Set semantics.
- Resume across each physical range and within a multi-slot representative in a fresh
  process.
  Compare each typed key and value, including the expected physical transitions,
  and prove one emission per spilled value.
- Require exact and independently one-short operation and byte allowances at plain, range,
  pack, spill and bookmark quanta. Include a guarded large value and unrelated row growth.
  Test malformed representatives, duplicate or absent spills and wrong routes independently.
  Where native proof admission rejects the edited fixture before the selected probe, exercise
  the physical failure in a separate walker fixture.
- Verify stale revisions, changed head fields, lineage replacement, physical layout change
  and truncated bookmarks. Recheck rejection of base 61 and the skipped 59 and 60 tuples at the
  shared walk and bookmark gate, and historical behavior for admitted inventory tuples.
  Reopening the old positive workspace, finishing a positive mark, transferring, or exhausting
  a v2 walk can never yield permission to delete from this tuple.
