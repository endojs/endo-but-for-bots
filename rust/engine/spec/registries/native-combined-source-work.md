---
id: native-combined-source-work
kind: registry
target: rust
depends: [native-array-sparse-source-work, native-array-item-attributes, native-sort-s1, native-typed-sort-t1]
affects: [IH-ARR-SOURCE-1, IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-ROLLBACK-1]
---

# Qualify discovery and sorting in one native delivery profile

The [sparse-source baseline](native-array-sparse-source-work.md) found two direct
named-property walks plus a guard whose physical work depends on cache warmth.
The next integrated catalog must select the S1 Array sort schedule, the T1
TypedArray sort schedule and an explicit discovery schedule together.
Bind all three definitions to the catalog used during admission, execution,
publication and private replay.
Require one mixed delivery and one replay to exercise all three under that
identity before claiming integrated coverage.

## Source observations

Maintain the intrinsic iterator and descriptor semantics in
[the source vectors](native-array-item-sources.md).
An explicitly installed accessor can be the intrinsic function itself or can
return that function. Ordinary Get and subsequent call distinguish those cases.
Preserve receiver and call order, prototype shadowing and any change in length.
Preserve sparse early backing admission and capture of all values before
coercing the first one. Identify iterator fallback separately when it collects
an internal list and forwards it to the constructor.

Measure the logical work of iterator readiness, method lookup, eligibility,
shadowing, capture and cleanup separately. Track actual polls across their
boundaries. Check funded, exact and refused conversions on the same durable
seed with the named-property cache cold and warm.
The receipt and the first fuel refusal must agree.
Use the existing sparse and compact seeds at 0, 32, 128 and 512 unrelated
names. Include early hits, misses, large names, and an unrelated object with
the same numeric spelling as the hole.

## Index name classification

A named slot can be an Array index only if its string key spells the canonical
unsigned decimal representation of a value from zero through 4,294,967,294.
The forward entry and reverse symbol lookup must agree on the key ID.
Treat the candidate length as a byte count in the existing encoding.
At most ten bytes can spell a canonical index.
Inspect the stored length before hashing or decoding any name longer than ten
bytes. Check canonical spelling and the numeric limit before doing the reverse
lookup. This bounds the length of the hash input and any text validation for
one classification in both walks.
Table probe count and the number of named slots visited remain separate costs.
Exercise long ASCII and non-ASCII keys, leading zeros, the two unsigned boundary
values, missing and mismatched IDs, and classification after restoring the
same symbol layout.

## Pending intrinsic name classification

The [ordinary M3 measurements](../../targets/native/evidence/m3/README.md#intrinsic-installation-during-a-sparse-conversion)
observe a pending suffix of names introduced by `JSON.parse` in the same
delivery on both stores.
Each irrelevant name was copied, visited in the global-binding loop, and
examined once for each of the 18 suffix dependency spellings.
Computed-property assignment is a control that completes installation before
the source iterator guard.

Classify only the original pending interval for all 18 suffix dependency
spellings. A single bounded-byte classification per name can record which
dependency groups fire. Fixed-spelling reverse queries can answer the same
tests when the relevant spellings each have a unique ID.
Keep the fixed dependency group order and the original phase boundaries:
suffix dependency tests observe the interval before expansion, and global
installation can observe the newly appended dependencies.
Use the enabled boot global roster and include the primitive globals and
`globalThis`. Create candidate globals in their original order.

Irrelevant names, including those in a mixed suffix, need no owned name copy,
per-dependency suffix scan, or standard global binding attempt.
If classification examines names, check their stored byte lengths before
inspecting contents, with the byte limit derived from the fixed spellings.
The classification does not hash or decode arbitrary pending name text.
Count suffix row visits, fixed-spelling lookups and bounded bytes examined
separately. The installer still evaluates its table-wide triggers and
prototype, accessor, and other special branches.
Measure that work independently, including any cold vocabulary setup.
A symbol-keyed branch reserved for full linking remains full-only.

Rejection advances consideration of the name by its existing table position.
Keep the append order, assigned IDs, create-only binding semantics, allocation
order, and exact install floor of the prior installer.
In particular, names appended by the installer can themselves be pending at
the next invocation. Keep that suffix and restore the prior floor on an
interrupted installation under the existing retry rules.
The prototype floor is machine-wide. Per-environment catch-up still considers
admitted older global IDs and respects binding history, the environment filter,
and the extensibility of its global object.
An optimization that skips this catch-up needs an independent proof that the
current environment owes no binding.
Retain the existing snapshot representation and derive any transient index
from restored state and the enabled rosters.
A repeated spelling can occur in the suffix even though its reverse entry
points to an older ID. Preserve the positional dependency test and first-ID
global semantics for those accepted tables.
Preserve the existing binding-history repair for an own global already
present without a history marker, including an ordinary name.
Integer-ID probes can discover those candidates independently from standard
global creation. Count those probes and any fallback separately.
An earlier name can still enable a table-wide hook when its implicit or
cached lookup ID is absent.

Compare the following outcomes against the original installer and record
physical visits independently of fuel:

- Replay the 0, 1, 32 and 128 JSON-name cases on MemoryStore and reopened
  SQLite. Include short ASCII, long ASCII, long non-ASCII, and a lone surrogate.
  Compare empty, wholly irrelevant and mixed suffixes, with relevant names
  before and after irrelevant names. Count pending name copies, suffix
  dependency visits, global attempts and bytes presented to name lookup.
- Trigger collection protocol installation with `union` or `groupBy` and
  promise dependencies with `catch`, `finally`, or `resolve`.
  Keep the trigger out of the program symbol atom until runtime.
  Check resulting properties and independently compare appended names and
  the persisted floor after each install invocation and after reconstruction.
- Restore an accepted name table with a dependency trigger on both sides of
  the floor and with an implicit key absent. The positional dependency test
  still fires, while property lookups continue to use the first ID.
- Compare property identities, attributes and key order for a prototype
  method, native data, a well-known symbol constant, and a string accessor
  installed through its owning constructor guard.
  Cover Intl, a concrete TypedArray constructor, Date, and the Error stack
  hook in profiles where they are enabled.
  Recheck deletion or replacement after a subsequent relevant install.
- Check two environments sharing the prototype floor, with distinct global
  binding filters and edits, including a global bound only in the sibling.
  Check a restored pending suffix, the existing legacy migration, and retry
  after a host allocation refusal during relevant installation.
  Compare the next unrelated and relevant names after recovery to detect
  a changed floor or allocation order.

## Mixed delivery and replay control

Use the [frozen mixed input](../../targets/native/evidence/m3/mixed-source-control.tar.gz)
as a control for the integrated schedule.
The seed stages eight alternating one-unit strings, eight descending Uint32
values and a two-element Array.
Place 0, 32, 128 or 512 unrelated names on its receiver or on an intermediate
prototype, and pair each sparse source with a compact source.
Keep the measured entry identical across seeds.
The entry sorts both staged inputs and converts the retained source.
It emits four bytes of value 1, four of value 2, the values 0 through 7,
then 7 and 0.

The S1 increment is 1,572,864 raw units for 32 moves, 16 comparison dispatches,
32 decoded units and 16 prepaid pairs.
T1 charges 1,294,336 raw units for eight collects, 28 comparisons, 28 shifts,
seven placements and eight writes. Ordinary execution already charges 131,072
raw units for collection on that input. Its T1 increment is therefore 1,163,264.
Both increments together add 2,736,128 raw units before any new discovery charges.
A combined-catalog receipt must add the independently calculated discovery
charges to those increments and to the ordinary delivery debit.

Check the ordered discovery work against a manifest of owners, indexed data and
named slots. Keep installed names and prototype visibility identical between
cold and warm runs, and verify the actual lookup activity in both.
Exercise a fully funded mixed delivery, an exact budget, the first refusal and
private replay on both stores. A control that removes payment for a visited
owner must still produce the expected bytes at high fuel and fail the work check.

## Intrinsic lookup and readiness

The baseline installer searched function metadata for the abstract TypedArray
constructor even when the pending names are ordinary JSON keys.
The full link also searched for the TypedArray tag getter and three species
getters. Function-table capacity and live guest function count must not
determine the number of metadata lookup requests in the integrated profile.
Measure the requests with the same inputs and different numbers of unrelated
retained closures. Check identity and presence in the restored metadata before
using a cached boot coordinate. Include the case where the metadata is absent.
Preserve the canonical Array and TypedArray iterator aliases and full-link
accessor attributes, including in a program that never spells `values`.
Check partial linking after deletion and replacement.

Count property lookup, cache construction, creation and property placement
separately from intrinsic identity selection.
Cursor traversal must charge the same logical visits across cache states,
including short-circuited misses, early hits and nearer-owner shadow checks.
Record which path handles duplicate spellings and incomplete global histories.
Include its work in the integrated profile's accounting for admitted images.

## Remaining qualification work

Compare authoritative lookup work with the cold cost of cache construction.
A deterministic walk that charges per owner and per examined slot is one
candidate. A faster lookup must still cover its cold work without changing the
receipt with cache warmth.
Keep the declared source length fixed while varying names and prototype depth.

Freeze the accounting for pending name classification, reachable intrinsic
installation, and global catch-up before assigning a price to the complete
guard.
The [combined discovery trial](native-combined-discovery-trial.md) specifies sparse capture
scratch, admission, lifetime during nested coercion, and cleanup on interruption.
Measure aggregate scratch and reconstruction reserve across all three features.
