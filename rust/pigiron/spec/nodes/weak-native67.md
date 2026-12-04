---
id: weak-native67
kind: behaviour
target: rust
world: open
prefix: WEAK67
depends: [persistent-weak-collections, numeric-global-native66, intrinsic-manifest-v33, intrinsic-metadata-provider]
sources: [upstream:ecma262-weakmap, upstream:ecma262-weakset, upstream:ecma262-weak-key, upstream:test262-interpretation]
---

# Native Script profile 67 weak collections

## Contract

Expose WeakMap and WeakSet through the existing native base Script entry points,
with the guest behavior and explicit continuation boundaries of
[persistent weak collections](persistent-weak-collections.md).
The native host selects the tuple when provisioning a compartment and selects layout 4
when initializing its SQLite store.
Guest construction and point operations run through ordinary Script calls.
Use the existing compiler, metadata provider, [delivery](turn.md),
[heap](heap.md), [store](store.md), [SQLite](sqlite.md) and [meter](meter.md)
interfaces. Foreground qualification uses the existing [wake](vat-wake.md)
bounds, and maintenance follows the existing [reclamation](heap-reclamation.md)
boundary.

| Field | Native base delivery |
| --- | --- |
| Script profile and goal | 67 (`WeakCollections67`), Script 1 |
| Wire header after `PIGIRON\0` | `02 00 43 00 01 00 00 00 00 00 00 00` |
| Checkpoint format | `67` |
| Fuel schedule | `pigiron-script-work-67` |
| Realm manifest | `locked-realm-bootstrap-v33` |
| Backends | Native memory and SQLite `user_version=4` |

## Requirements

- **WEAK67-TUPLE-1** Provision only by explicitly choosing this private base tuple
  on an empty lineage. Authenticate format, manifest, schedule, wire header and
  exact profile grants at the same phase as profile 66, before guest effects or
  profile-sensitive record access. Use wire version 2 with feature mask zero
  and inherit profile 66 grammar, instructions, and operand verification.
  Bind even Code using no weak collection to this profile. Use SHA-256 over
  `pigiron-source-v1\0`, bytes `43 00 01 00`, source unit count as u32 LE,
  then original UTF-16LE units. Neither open nor explicit provisioning may
  relabel or migrate a historical checkpoint. Existing defaults, tuples, and
  previously supported native and browser operations retain their existing
  routes, wire identities and schedule. Candidate consumer invocation,
  browser execution, and transfer export or import fail as unsupported at
  tuple admission before projecting or installing candidate records.
- **WEAK67-REALM-1** Use v33 for all profile-67 provider operations, including
  binding resolution, protected own global descriptors, reflection, ordinary
  construction and inherited prototype lookup. Shared locked objects have
  the v33 identities in each compartment. Their edges and captured and bound
  native references persist via the usual Value, closure and bound-function
  codecs. Each v33 addition encodes as `07 11` followed by its exact canonical
  UTF-8 name, with originating manifest membership validated at authenticated
  native reference fields. Earlier profiles reject these names there and
  preserve historical compact/native encodings.
- **WEAK67-WRAPPER-1** At Heap key `01 || owner:u64`, exact single byte `25`
  denotes a genuine WeakMap and exact single byte `26` a genuine WeakSet.
  All fixed-width integers in the point layout are unsigned big endian, and
  each owner is a nonzero issued heap object ID. Reject trailing bytes and
  reject the new header tags when decoding typed headers under earlier tuples.
  Default internal prototypes are the matching v33 intrinsic prototypes.
  Keep explicit overrides including null, extensibility, descriptors and own
  indexes in the existing ordinary point families. Empty wrappers have no
  membership or companion points. The brands carry no count, mutable summary,
  enumeration state or owner-local sequence. Wrappers use ordinary property and
  prototype semantics, but a persisted role requiring concrete header `01`
  continues to require that exact brand. Receiver discrimination requires at
  most one existing header point probe, only for a heap object candidate.
  Authentic wrong brands fail with TypeError. Malformed selected headers or
  missing records for issued receiver references fail through store validation.
- **WEAK67-KEY-1** Apply the matching brand check first. Derive the key from the
  exact JS identity with these suffix encodings. Reuse inherited admission for
  Value references and never fetch an ordinary key body's object header to
  distinguish brands. In particular callable objects, boxed symbols, bound
  functions and revoked proxies with a heap ID use the heap object form.
  Unissued, unauthorized or syntactically malformed identities in a typed
  input are store failures where the existing origin/role boundary discovers
  them. Foreground access does not independently prove endpoint liveness.

| Identity | Canonical key suffix |
| --- | --- |
| Heap Object | `06` then nonzero Object ID u64 |
| Shared intrinsic Object | `07 11` then the exact v33 canonical UTF-8 name, 1 through 128 bytes |
| ByteOut Object | `07 08` then nonzero enrolled authority ObjectId u64 and authorized operation tag u32 |
| Well-known Symbol | `0b` then the exact admitted Symbol name UTF-8, 1 through 128 bytes |
| Fresh dynamic Symbol | `0c` then nonzero dynamic Symbol ID u64 |

  For shared intrinsic objects, resolve each inherited compact singleton or
  compact Error reference through the existing Value alias decoder, including
  Map, typed-array natives, Object natives, Promise and the Error constructor
  and prototype families, and emit its canonical name form. The long input
  spelling and compact spelling of the same intrinsic select the same address.
  Physical keys with compact suffixes are noncanonical. ByteOut uses its
  inherited authorized identity/tag pair and does not map to the plain Object
  form or to a name. Dynamic Symbols probe only the fixed five-byte
  `Execution/"script-symbol-meta/" || id:u64` point. Check exact width, allowed
  kind and count in 0 through 65,536; kind zero additionally requires count
  zero. Kinds 0 and 1 are fresh and kind 2 gives an inadmissible key. Missing or
  malformed metadata is corruption. The selected metadata probe replaces
  any generic dynamic key validation probe for this operation. Preserve all
  other weak-key rejections and avoid a guest hook, registry read or text read.
- **WEAK67-POINT-1** Use precisely the three Heap point families below.
  The fixed prefix and owner followed by the exact suffix form the complete key.
  The suffix is 3 through 130 bytes overall. A full key is 12 through 139
  bytes, with exactly 18, 23 and 18 for Object, ByteOut and dynamic Symbol
  respectively.

| Heap key | Record |
| --- | --- |
| `1c || owner:u64 || suffix` | WeakMap membership, exact `width:u32` |
| `1d || owner:u64 || suffix` | WeakMap companion, exactly `width` bytes of one canonical profile-67 Value |
| `1e || owner:u64 || suffix` | WeakSet membership, exact byte `01` |

  Width is in 1 through 131,073 inclusive, includes the Value tag and excludes
  the membership header. Undefined is the one byte `00`. Preserve signed
  zero, canonicalize NaN and use inherited ordinary Value encodings, including
  the inherited ordinary writer's compact choices. Preserve arbitrary legal
  String code units, BigInt, and registered Symbol Values in the payload.
  Validate selected membership framing even for has, set, add or delete.
  Get pays the width debit before the bounded companion read and checks
  presence, exact width and Value representation. Has and delete perform
  no logical payload read or decoding. A miss reads no companion. Set does
  not read a previous payload and stages both rows together. Delete of a map
  hit erases both addresses. Duplicate add and absent delete stage neither.
  Whole-image validators, if invoked on an authorized offline validation
  path, also verify exact owner brand, a canonical admissible and issued key,
  valid selected Value and authorized references, and receipt of both
  directions of every map pair. Reject a value-only or membership-only
  map image and wrong-role or malformed records. These checks authorize no
  public candidate transfer. Classify reserved points as typed only within
  the exact admitting format, and keep earlier opaque point behavior.
- **WEAK67-LAYOUT-1** Use layout 4 only for new candidate SQLite files. Inherit
  layout-3 routes and packed Set semantics except for the three new Heap prefix
  routes. Use two independent STRICT WITHOUT ROWID tables
  `pigiron_weak_membership` and `pigiron_weak_value`, with existing logical
  `space` integer and `key` and `value` BLOB column types, all NOT NULL and
  primary key `(space, key)`. Membership owns Heap keys starting `1c` or
  `1e`; value owns Heap keys starting `1d`; each table has a CHECK enforcing
  exactly its partition. Subtract these three routes from the layout-3
  `pigiron_record` predicate, leaving the collection table and mask table
  unchanged. Route every key in the prefix partition, including malformed
  suffixes, by the same predicate for reads, bounded reads, writes, deletes,
  and privileged raw diagnostics. Typed validation is a separate layer.
  Select only the chosen row by full key, with a SQL length guard on bounded
  reads before transferring a BLOB to the runtime. Put/delete keep SQLite's
  normal point semantics for unknown previous payloads. Account for actual
  page traffic, including selected payload-page reclamation on deletion and
  replacement, even when no payload is returned or decoded. No physical
  occupancy of payload keys changes unrelated point routing or guest credits.
  Validate required DDL and complementary routing at open, reject mixed version
  or any unsupported physical/logical pairing, and include both tables in
  empty-lineage verification, WAL, savepoints and backup. Initialize DDL and
  version together. Versions 0 to 3 retain their original schemas, routing and
  opaque representations, with no scan or migration on open.
- **WEAK67-FUEL-1** Charge the phases below in order, in addition to inherited
  Call or Construct work, property operations, iterator protocol, allocation,
  guest execution and callback invocation. Costs of ordinary operations
  occur at their existing points, once. Additional charges occur before
  the named operation; a reached attempted phase pays even on a throw or
  miss. A cached probe does not remove its debit. The dynamic key validation
  row is the single fixed Symbol metadata debit. Width is computed without
  encoding or copying the payload before charging it; get obtains its width
  from the already metered membership. Stage neither edit before all set
  debits and resource checks pass. Administrative stop does not run
  IteratorClose, catch/finally handlers or later callbacks. An ordinary guest
  throw uses WEAK-CONSTRUCT-1 and prior guest effects follow ordinary completion.
  On a resumed native action, no already-performed stage is repeated or
  double charged.

| Path | Ordered additional costs |
| --- | --- |
| Constructor entry | 1 before NewTarget-present check; if present, ordinary prototype selection; 1 before wrapper allocation |
| Non-nullish iterable | 1 before adder Get and subsequent callable check; 1 before iterator acquisition; 1 before each step attempt including done |
| Each yielded item | WeakMap first checks entry is an Object, then 1 before Get 0 and 1 before Get 1; both kinds then pay 1 before calling the captured adder |
| Method entry | 1 before brand validation; after a successful brand check 1 before key qualification; a dynamic Symbol pays 1 more before its fixed metadata read |
| Eligible method key | 2 before get/has membership probe or 4 before set/add/delete membership probe |
| Map get hit | 1 before checking/using the selected frame for the companion (bounded fixed membership bytes may already have arrived); ceil(width/128) before reading the selected companion |
| Map set | After selected membership validation, ceil(width/128) before encoding or staging either row |

  For a map get hit, apply the separate frame credit before interpreting its
  width, then validate width before payload debit. Has, set and delete
  inspect their selected frame under the fixed probe cost. IteratorClose for
  an ordinary throw uses existing close debits and completion precedence.
- **WEAK67-DURABLE-1** Use one delivery overlay and the existing expected-head
  atomic commit for both weak rows, wrapper/prototype edits, allocation
  counters, output and frontier. The dirty-reference closure enrolls new typed
  endpoints and their necessary staged companions, including cycles, once
  per typed identity; work is against the bounded dirty write set and does
  not inspect prior key bodies solely for retaining them. Seed it from dirty
  references in weak records even if no strong path can reach either endpoint.
  Do not manufacture a root or eagerly open conditional values on wake.
  A staged deletion leaves no new enrollment obligation from the deleted row.
  Local deterministic fuel or quota failure rewinds the current delivery only.
  Operational staging, I/O or rollback failure invalidates the unpublished
  group per the inherited failure contract. Publish atomically or reconcile
  lost acknowledgement from the exact committed marker and output IDs.
- **WEAK67-SWEEP-1** Existing native maintenance returns its unsupported-tuple
  outcome for profile 67 and SQLite layout 4 before it can use a projection
  or open a destructive boundary. A raw logical decoder, partial inventory,
  positive mark, prior proof, or successful foreground access provides no
  removal authority. No cleanup or weak-entry eviction runs within wake,
  delivery or publication. Sweep requires separate qualification of the
  complete typed inventory, conditional graph, proof/source binding and
  bounded atomic removal plan.
- **WEAK67-QUALIFY-1** Compare exact 66 and 67 base tuples under the pinned
  strict Test262 selectors `test/built-ins/WeakMap/**/*.js` and
  `test/built-ins/WeakSet/**/*.js`. Report one official result per strict
  selected case with the original harness and keep first blockers and
  diagnostic replays separately. Include frozen shape, protected global,
  subclass, effective NewTarget, reentrant adder, revoked Proxy, fresh Symbol,
  existing numeric-global and cold Map/Set controls. Compare cold and warm
  point traces from open through commit at 1,024 and 1,000,000 entries with
  otherwise identical fixed-size probes. Apply the inherited wake and dirty
  budgets to each run. Report decoded bytes, logical point and row counts,
  index visits, WAL and teardown work, and fixed size bounds for all non-entry
  roles. Document synthetic scan and repeat-probe controls that the
  instrumentation detects. Unqualified targets remain explicitly unsupported.

## Vectors

Numbers below are native-body additions; inherited work is measured separately.
Hexadecimal spacing only separates fields.

| ID | Probe | Expected | Requirements |
| --- | --- | --- | --- |
| T1 | Compile `0;` under explicit 66 and 67; cross grants, flip one tuple field, attempt browser, consumer and transfer modes, and open 66 with a 67 grant | Headers differ by one profile byte and source digest differs; crossed combinations fail before guest effects. Prior same-tuple routes and defaults remain valid | WEAK67-TUPLE-1 |
| R1 | Bare and global constructor lookup, reflection, protected endowment, cross-compartment lookup, save captured and bound methods then reopen | Identical native identity per constructor or method, exact v33 graph, protected installation, and successful reopened dispatch | WEAK67-REALM-1 |
| K1 | Owner 1 indexed by heap ID 2, store undefined, then use the same key in a separate WeakSet owner 3 | Map membership `1c 0000000000000001 06 0000000000000002` -> `00000001`; map companion has identical tail and prefix `1d` -> `00`; set membership `1e 0000000000000003 06 0000000000000002` -> `01` | WEAK67-WRAPPER-1, WEAK67-KEY-1, WEAK67-POINT-1 |
| K2 | Write with compact Map `07 01`, read with `07 11 4d6170`; repeat for compact Error `07 0f 01` and TypeError; compare heap ID, fresh symbol ID and an enrolled ByteOut authority of the same numerical ID | Aliases hit one address using only the exact name spelling. The three other admitted typed identities produce distinct addresses | WEAK67-KEY-1 |
| K3 | Probe an absent-description symbol, a present-empty symbol, a registered symbol, malformed selected metadata and forged or proxied receiver | First two eligible and distinct. Registered key is rejected without membership read. Bad metadata is storage failure before membership. Forged or proxied receiver yields TypeError with zero key or trap probes | WEAK67-WRAPPER-1, WEAK67-KEY-1 |
| P1 | Exact wrapper and membership headers, zero or oversized widths, missing or mismatched map payload, extra byte in Set header, wrong owner and isolated companion | Correct records round-trip, has validates fixed frame without selected payload access, get detects missing or mismatched companion. Offline complete validation detects owner and pair violations. A layout-3 raw Heap key starting `1c` retains its original physical route | WEAK67-POINT-1, WEAK67-LAYOUT-1 |
| F1 | Ordinary object-key get hit with undefined, get miss, registered-symbol has, object-key set of undefined, object-key add and delete, and wrong receiver | Native debits 6, 4, 3, 7, 6, 6 and 1. Exact and one-short variants isolate each reached action, including before dynamic metadata, membership, frame and payload | WEAK67-FUEL-1 |
| F2 | Map set/get with encoded widths 127, 128, 129 and 131,073, e.g. String values with 63, 64 and 65,536 units for odd widths and a legal BigInt for 128 | Payload debits 1, 1, 2 and 1,025; get never materializes payload before charging. One-short grants fail before the unfunded action | WEAK67-FUEL-1, WEAK67-POINT-1 |
| F3 | Call without new, construct with nullish iterable, construct from one map entry and normal done, and execute a constructor whose adder throws with instrumented iterator return | Debits 1, 2 and 9 in first three scenarios, excluding the entered adder's own method costs. Abrupt Call closes once and keeps the original throw; a fuel stop rolls back prior effects and invokes no close | WEAK67-FUEL-1 |
| D1 | Seal a delivery storing a wrapper, weak-only new key and value, and conditional value's cyclic companions. A second delivery changes an entry then exhausts fuel, followed by exact retry | Earlier sealed points survive; failed edits, output, allocations and frontier disappear. Successful retry seals once and the dirty-only write set validates with no extra root | WEAK67-DURABLE-1 |
| D2 | Kill native SQLite writer between each physical pair edit, before durable commit and after durable commit before acknowledgement; reopen fresh process. Repeat with operational failure in a later unsealed delivery and with a previously sealed delivery retained | Old complete head before durability, new complete head and same marker/output IDs after durability; neither head has half a pair. Operational failure discards the entire unpublished group | WEAK67-DURABLE-1, WEAK67-LAYOUT-1 |
| S1 | Ask existing maintenance to sweep profile 67 with a stale or positive-only proof; compare head and every scoped point | Unsupported, with no edits, proof use, frontier change, new marker or output | WEAK67-SWEEP-1 |
| Q1 | Compare the strict selectors in both profiles and run both cold sizes including read miss, replacement, delete hit and duplicate add, with equal selected operands | Stable prior controls, independently reported official results, equal logical work and guest fuel, point-bounded reads, clean duplicate and miss, and measured physical access within existing budgets | WEAK67-QUALIFY-1 |

## Decisions

The [native admission](../decisions/weak-native67-admission.md) fixes private
profile selection and unsupported routes (WEAK67-TUPLE-1, WEAK67-REALM-1,
WEAK67-SWEEP-1).
The [native layout](../decisions/weak-native67-layout.md) fixes the typed address
and physical separation (WEAK67-WRAPPER-1, WEAK67-KEY-1, WEAK67-POINT-1,
WEAK67-LAYOUT-1, WEAK67-DURABLE-1).
The [trial tariff](../decisions/weak-storage-work.md) sets the work charges
(WEAK67-FUEL-1).

## Open questions

The [release gate](../decisions/weak-native67-release.md) leaves browser,
consumer and typed transfer admission open (WEAK67-TUPLE-1), and
[reclamation certification](../holes/weak-reclamation-certification.md)
defines the remaining prerequisite for WEAK67-SWEEP-1.
