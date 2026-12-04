---
id: finalization-native68-cells
kind: behaviour
target: rust
world: open
prefix: FINALIZE68
depends: [weak-native67, intrinsic-manifest-v34]
sources: [upstream:ecma262-finalization-registry-objects, upstream:ecma262-weakref-processing-model]
---

# Native profile 68 FinalizationRegistry cells

## Contract

This candidate unit specifies native construction, registration, unregistration, and their
durable representation for [Persistent FinalizationRegistry](finalization-registry.md).
Expose the constructor and methods through ordinary Script on an explicitly provisioned
native development tuple once ordinary Call and Construct and the durable operations below
are complete.
Use the existing [SQLite](sqlite.md) and [wake](vat-wake.md) contracts.
Default and existing release profiles retain their previous global surfaces.
The release gate requires deterministic cleanup delivery, reachability, replay and qualification.
The immutable v34 manifest also remains queryable by trusted hosts in isolation.

| Field | Opt-in native development candidate |
| --- | --- |
| Script profile and goal | 68 (`FinalizationRegistry68`), Script 1 |
| Wire header after `PIGIRON\0` | `02 00 44 00 01 00 00 00 00 00 00 00` |
| Checkpoint format | `68` |
| Fuel schedule | `pigiron-script-work-68` |
| Realm manifest identity | `locked-realm-bootstrap-v34` |
| Backends | Native memory and SQLite `user_version=5` |

## Requirements

- **FINALIZE68-TUPLE-1** — Select the candidate explicitly on an empty lineage and verify the
  exact grant, format, schedule, manifest, Script goal and header before profile-sensitive
  interpretation or guest effects.
  Inherit profile 67 grammar, bytecode and operand checks with wire version 2 and feature mask
  zero. Compile even independent Code with the profile-68 wire identity and compute its source
  digest as SHA-256 over `pigiron-source-v1\0`, bytes `44 00 01 00`, original source unit count
  as u32 LE, and original UTF-16LE units.
  Retain modes and defaults of profile 67 and every earlier tuple, including historical
  opaque point interpretations. Never migrate a historical checkpoint by changing its stamp.
  Reject crossed pairings of format 68 and pre-5 native SQLite layouts, or SQLite layout 5 and
  any other format. Browser execution, consumer invocation, transfer in either direction,
  and destructive maintenance are unsupported for the cell candidate and fail at their typed
  admission boundaries before access to candidate records or any destructive action.
  Use the existing native base Script entry points after explicit development provisioning.
  Enable its v34 guest surface only when all synchronous operations and persistence in this
  unit work together. Default provisioning never selects the candidate.

- **FINALIZE68-OWNER-1** — At Heap key `01 || owner:u64`, the exact byte `27` denotes the
  registry brand. This is a distinct heap object kind with ordinary property, descriptor,
  extensibility and prototype semantics. Preserve explicit prototype overrides, including null,
  in the existing ordinary point family. Its default link is the v34 FinalizationRegistry
  prototype; the prototype itself is ordinary and unbranded.
  Construction applies FINALIZE-SURFACE-1 in order, including checking callability before
  retrieving the NewTarget prototype, using the ordinary fallback and saving the active
  constructor's realm. Use the exact callable Value with the existing execution context and
  closure references needed for later ordinary Call. The callback record represents the guest
  callable part of the job callback; this candidate only admits the ordinary guest callback
  path with no additional host callback data.
  Construction allocates a normal object ID and stages its owner state and ordinary prototype
  edit in the same operation. It issues no cell ID and invokes no cleanup.
  Recognize a method receiver by at most one object header probe, before any argument work.
  Reject wrong brands, including a Proxy whose target is a registry, with TypeError without
  dispatching any traps. A missing issued header or malformed typed header is a store failure.

- **FINALIZE68-POINTS-1** — Use the following canonical typed records, with unsigned big-endian
  fixed-width fields and no trailing bytes. Owner is a nonzero issued heap object ID.
  Cell is a nonzero, vat-wide registration ordinal with the allocator defined below.
  Same-sized records for distinct registrations retain distinct addresses.

  | Heap key | Value |
  | --- | --- |
  | `1f || owner:u64` | Version byte `01`, active constructor's realm identity u64, callback width u32, callback Value |
  | `20 || owner:u64 || cell:u64` | Version byte `01`, target width u8, target suffix, token width u8, token suffix, held width u32 |
  | `21 || owner:u64 || cell:u64` | Exactly `held width` bytes of one canonical profile-68 Value |
  | `22 || owner:u64 || token width:u8 || token suffix || cell:u64` | Exact byte `01` |

  Realm identity uses the admitted native compartment identity, including the native base realm
  where applicable, and authorizes the same realm and Code references as ordinary guest calls.
  The saved callback width is 1 through 130 inclusive. Check its exact width, canonical
  encoding, callability and reference authorization at the typed owner boundary.
  No callback or held Value is copied by cloning a referent into the record.
  The held width is 1 through 131,073 inclusive and uses inherited ordinary Value writer
  choices, with v34 membership for native references.
  The four v34-only native names use the inherited long canonical encoding `07 11` plus
  the exact UTF-8 name, with admission by authenticated profile and by reference role.
  Guest dispatch of the new constructor and methods requires explicit development provisioning
  of this tuple. Earlier tuples reject the new names in typed Value fields.

  Use the WEAK67-KEY-1 identity family with the v34 manifest for weak suffixes.
  In particular, normalize compact intrinsic spellings to the canonical name for matching,
  retain the ByteOut authority and operation pair, and qualify a dynamic symbol using its
  fixed metadata point without describing or consulting the symbol registry.
  Target width is 3 through 130 inclusive in this increment.
  Token width zero means absent and carries no suffix or index point. Present token width
  is 3 through 130 inclusive. The explicit length delimits the indexed token, even if the
  canonical bytes of one token are a prefix of another.
  This increment only admits active targets. Cleared targets, cleared tokens, eligibility
  indexes and cleanup job records require a separately admitted successor format.
  Preserve the active-cell format and its meaning under 68 even after the successor exists.
  Any admission of existing cell state into that successor requires an explicit, separately
  specified conversion boundary.

  Store the last issued cell ID in Allocation at the exact ASCII key `finalization-cell`,
  as a nonzero u64. Absence means no identity issued. Increment via checked addition.
  Exhaustion fails without allocating or editing cells. Do not recycle committed IDs or
  infer order from a row scan. Rollback rewinds speculative issuance and any memoized counter.
  The counter is allocator metadata. All four Heap families are ordinary typed guest data;
  indexes carry neither an independent lifetime nor any strong reachability.
  From each live registry, trace the realm and callback references and each registered
  held Value as strong edges. Neither target nor token nor an index roots an endpoint or
  owner. Identity enrollment on publication is independent of the strength of an edge.

- **FINALIZE68-OPS-1** — Register uses FINALIZE-REGISTER-1, including the exact order of
  receiver, target, SameValue of target and held value, and optional token checks.
  Omission and explicit undefined both omit the token. Use exact identity without guest
  dispatch or reading an unrelated object body. Preserve the admitted held Value, including
  registered Symbol, undefined and aliased objects. A target may equal its token.
  Compute the held width and charge it before encoding or copying the held payload.
  Stage the allocator edit, cell, held companion and optional token index together.
  Never check for duplicate tuples. Return undefined.

  Unregister uses FINALIZE-UNREGISTER-1. Seek only the exact key prefix
  `22 || owner || token width || token suffix`, then advance by unsigned byte order on
  the last key, including staged edits at the current boundary.
  Read at most one bounded index row per advance, including the final miss. Validate its
  exact key, marker and the matching bounded cell frame, including the complete token and
  issued cell identity. For each hit delete the cell, held companion and token index.
  The operation reads no held payload, even on a hit. If checking the companion's presence
  and width during deletion, use an exact-key metadata-only probe.
  An empty matching range returns false with no edits. Otherwise remove all matches and
  return true only after the range is exhausted. No enumeration through owners, global cells,
  unrelated tokens, or held values is permitted. Internal advancement may suspend under the
  existing native execution work boundary. No partially completed operation is guest-visible.

- **FINALIZE68-LAYOUT-1** — Initialize SQLite schema and version 5 together on an empty
  lineage. Inherit the layout-4 partitions except for Heap prefixes `1f` through `22`.
  Route `1f`, `20` and `22` to `pigiron_finalization_cell` and `21` to
  `pigiron_finalization_held`. Use STRICT rowid tables with the inherited
  non-null `space` integer and `key` and `value` BLOB columns and primary key
  `(space, key)`. SQLite keeps this unique key and its private rowid in a separate
  index so seeking by registration identity does not compare another registration's
  held payload. A rowid has no guest identity or ordering role.
  Give each table a CHECK enforcing exactly its partition and subtract that
  partition from `pigiron_record`. Exact prefix routing applies even to malformed suffixes.
  Bound the physical key before insertion into the registration index. The longest
  token index key occupies 148 bytes (one family byte, eight owner bytes, one width
  byte, at most 130 token bytes and eight ordinal bytes). A held key occupies 17 bytes.
  Enforce the corresponding maxima in the table CHECKs so ordinary writes cannot
  place oversized keys on overflow pages in these indexes.
  Layout 5 takes both tables into account on empty-lineage verification, open DDL validation,
  backup, savepoints and WAL publication. Bound returned BLOBs in SQL before transferring
  them to the runtime, and use composite primary-key seeks for the exact token range, merged
  with staged writes and tombstones without scanning another range.
  Apply analogous ordered bounded access in memory. Track actual index visits and selected
  overflow-page costs even when an old payload was never loaded. Require zero acquisitions
  of an unrelated held value's overflow pages on seeks, selected length probes and deletion.
  An exact DDL check rejects the superseded experimental WITHOUT ROWID shape.
  Earlier layouts keep their
  routing, open behavior and DDL.

- **FINALIZE68-WORK-1** — Inherit ordinary Call, Construct, prototype access, allocation and
  Value handling costs. For this trial the additional native-body debits are as follows.
  Debit each reached phase before doing its work, including a miss, bad brand or rejected
  input. Cached probes pay the same price.

  | Phase | Debit |
  | --- | --- |
  | Constructor entry before NewTarget and callability checks | 1 |
  | After prototype selection, before staging owner allocation and state | 2 |
  | Method entry before receiver check | 1 |
  | Each reached target or token qualification | 1 |
  | Each dynamic Symbol qualification before metadata access | 1 |
  | Register after validation, before allocation-counter access and cell edits | 4 without token, 5 with token |
  | Register before encoding or copying held Value | ceil(held width / 128) |
  | Unregister before each bounded seek, including the first and terminal seek | 2 |
  | Unregister before validating and staging deletion of a matched cell and companions | 4 |

  Determine canonical held width under the inherited bounded Value framing before the payload
  debit. Unregister charges matching work and updates only. Apply inherited byte quotas
  before staging and preserve deterministic fuel and quota accounting on retry.
  Exercise the tariff through normal candidate Script construction and calls.

- **FINALIZE68-DURABLE-1** — Use the native delivery overlay, deterministic delivery
  rollback, group abort and expected-head publication from WEAK67-DURABLE-1.
  Enroll the role-typed closure of dirty candidate references and necessary dirty
  companions, with cycle handling and independent accounting for each typed identity.
  Enrollment does not make a weak endpoint a root. A selected record's missing companion,
  width mismatch, invalid identity or wrong record role discovered at its validation boundary
  is a store error. Treat malformed records encountered during a seek as errors.
  Never treat a detected corruption as an unregister miss.
  On an authorized complete-image check, validate issuer bounds, distinct global cell IDs,
  canonical Value and identity roles, owner presence and exact brand, and both directions of
  every owner/state, cell/held and token-index relationship. Require exactly one token index
  for each token-bearing cell and none for a tokenless one. This diagnostic authority does
  not admit public transfer. On wake, validate the tuple and selected records only. No wake,
  register or unregister performs a whole-image check or walks a registry's unrelated cells.
  Deterministic failure rewinds the current delivery's edits, allocation, frontier and output,
  preserving earlier sealed deliveries. Use inherited group invalidation for operational
  staging or rollback failures and reconcile an indeterminate commit against its exact marker.

## Vectors

| Requirement | Probe | Expected |
| --- | --- | --- |
| FINALIZE68-TUPLE-1 | Compile the same Script for 67 and opt-in 68, cross every tuple field independently, compare the candidate and prior guest globals and try browser, transfer, consumer and maintenance admission. | Distinct header and digest, failure at crossed admission, constructor and methods only on opt-in 68, and no unsupported side effects. |
| FINALIZE68-OWNER-1 | Invalid callback with trapping NewTarget; valid callable with prototype-getter effects; construct with a null explicit override, harden a wrapper and change its prototype where allowed; pass a revoked Proxy as receiver. | Exact validation order, saved active constructor realm and callback identity, ordinary prototype behavior, and early Proxy brand rejection without traps. |
| FINALIZE68-POINTS-1, FINALIZE68-OPS-1 | Register the same tuple twice in one owner and once in another, interleave a tokenless cell, and use a well-known symbol and a similarly prefixed intrinsic name as separate tokens. | Distinct global cell IDs in append order, exact token ranges, and preservation of all nonmatching cells and their aliases. |
| FINALIZE68-OPS-1, FINALIZE68-WORK-1 | Compare invalid receivers, invalid target, target-equals-held, registered-symbol token, fresh-symbol token, target-equals-token and held undefined. Check exact and one-short grants. | Validation and charges follow reached phases, no reads for unreached phases, no coercion, and undefined survives as a one-byte payload. |
| FINALIZE68-LAYOUT-1, FINALIZE68-OPS-1 | Compare cold register, unregister miss and unregister two-hit runs with 1,024 and 1,000,000 unrelated cells, including a large unread held payload among matches. | Equal logical work for equal operands and matches, bounded selected index and cell reads, no held payload transfer and measured physical work within native budgets. |
| FINALIZE68-DURABLE-1 | Reopen after staging ordinary wrapper effects and publishing duplicate cells with aliased holdings and cyclic callback closure state. Exhaust unregister during its second match; retry; interrupt publication before commit and after commit before acknowledgement. | Exact identities and order survive reopen; exhaustion restores both matches; reopen observes one complete checkpoint and retry reconciles its marker. |
| FINALIZE68-DURABLE-1 | Inject malformed cell and index records, missing companions, wrong owner brands and duplicate cell IDs across owners. | Selected violations are store failures and both directions of each pair are checked by the authorized complete-image checker. |

## Decisions

The [release behavior](finalization-registry.md) governs the native operations.
The [consumer-scheduled cleanup decision](../decisions/finalization-delivery.md) governs activation.
The [commit boundary](../decisions/commit-boundary.md) governs atomic editing and publication.
The [SQLite key index decision](../decisions/finalization-sqlite-key-index.md) records
the measured reason for the registration table layout.
This engineering reservation establishes the candidate identities.

## Open questions

The [native successor](finalization-native69-cleanup.md) reserves clearing records and
distinct collection and finalizer inputs.
The [eligibility kernel](finalization-eligibility-order.md) defines the private job cursor.
Release qualification under FINALIZE-LIVE-1 through FINALIZE-BOUNDS-1 remains open.
