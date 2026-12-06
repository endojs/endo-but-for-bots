---
id: native-positive-mark-projection
kind: registry
target: rust
depends: [native-logical-inventory-bookmarks, native-projection-verification, native-strong-mark-workspace, bigint-guest-comparison]
affects: [MARK-EPOCH-1, MARK-BUDGET-1, RECLAIM-LIVE-1, RECLAIM-DEAD-1, RECLAIM-BOUNDS-1, RECLAIM-RACE-1, RECLAIM-DURABLE-1]
---

# Native projection into restartable strong marking

## First admitted cut

An offline SQLite adapter constructs an indexed graph of verified positive object paths
from a genuine layout-3 `58+consumer-invoke-1` committed head.
It reports reachability within the supported graph at that head.
The existing marker completes over precisely this graph.
Coverage blockers survive both inventory and marking exhaustion.
The public result distinguishes a witnessed path from the absence of a witness.
This intermediate adapter supplies positive evidence only.
It performs no guest instruction or authoritative write.

Reuse the exact committed-head reader, layout-3 logical inventory and version 2 bookmark.
Admit this tuple explicitly in their shared native admission policy after qualifying its
layout and codecs.
Do not infer support from a numeric profile comparison.
Keep the historical format 16 local fact and receipt wire unchanged.
This adapter has its own application identifier, exact scratch catalog and version.
Ordinary guest delivery and transfer need no knowledge of the adapter or its workspaces.

## Binding and positions

A generation names an exact, immutable tuple of scratch schema and projection policy version,
absolute native source path, host inventory source identity, physical layout, and full committed
head, including format, revision, frontier and consumer bytes.
The trusted host supplies a unique 32-byte generation token for this binding and never reuses
it for a rebuild or a replacement source.
Store and validate the full binding independently of that token.
The token is an identifier and carries no authority.
Use it as the strong marker snapshot identifier only after the corresponding graph is frozen.
A path comparison uses the original absolute spelling.
Replacing a source requires a new source identity, even with identical head bytes.

Initialize a new scratch using the native no-clobber workspace convention.
Start at the inventory beginning with no cursor and no facts.
Only the scratch-owned committed successor chain establishes prefix coverage.
An externally supplied bookmark cannot initialize or advance the chain.
A position includes the work phase, the exclusive inventory bookmark or verification
position, and a generation-local monotone version.
Reject version overflow before any write.
Never reset the version on reopen.
Keep one inventory position, one verification position and a constant number of phase
and coverage summary fields per generation.
Represent unresolved coverage by indexed point records and a checked count, rather than
growing the cursor with in-flight work or copying all issues into a reply.

Treat source reads and scratch publication as separate transactions.
Every acquisition, validation or freeze attempt checks the exact source boundary before
using source evidence, and every scratch compare-and-swap checks the binding and prior
position.
A writer can supersede a coherent source view between these transactions.
Any such staged evidence remains scoped to its original historical head.
A later source-facing operation at that binding fails stale before selecting data.
A frozen graph can support queries about that historical head while the host preserves its
binding. No such query authorizes action against another head.

## Bounded staging and verification

Use primary-key seeks and exact reads. Make each call advance at most one of the following
quanta, with restart between quanta.

1. Restore the committed bookmark and consume one logical inventory successor, including
   a range transition or pack spill audit.
   Classify the one point under the selected profile using the runtime codecs.
   Atomically install the next position together with one typed candidate, an explicit
   recognized edge-free classification, or a durable coverage blocker.
   A duplicate logical point at a different position is corruption. Use the logical key
   as the unique scratch key even when the enumeration order differs from logical key order.
2. After inventory exhaustion, select the least outstanding candidate by an indexed seek.
   Verify its local obligations against the bound source using the same read transaction
   for the candidate and its bounded counterpart probes, as in exact point verification.
   Commit verification disposition and resulting additions to the selected graph atomically.
   Permit a bounded per-source subposition for role families that need several quanta.
   Only install a trusted indexed edge when all checks required for that edge have succeeded.
3. At the end of verification, recheck the binding and exact head and require no unresolved
   pending work. Freeze the graph in a single scratch transaction.
   Retain coverage blockers, including unresolved obligations, in the frozen generation.
   A frozen generation is immutable.
4. Feed its ordered root and outgoing edge seeks to the existing strong mark workspace.
   Keep its mark cursor and pending queue independent of the staging cursor.
   Reopen by the same snapshot identifier and verified frozen generation.

The initial positive graph includes object targets of named Heap value roots and explicit
object references from validated own data descriptors of selected owners.
For each admitted root target, require the exact target header.
For an admitted descriptor, require the exact source, decoded owner, existing owner header,
decoded object target and existing target header.
The descriptor asserts one positive reference irrespective of its enumerability.
Keep the outstanding own-key index coverage blocker until its agreement is checked.
A missing or wrong-kind participant establishes no edge; distinguish missing evidence from
corruption. Other descriptor and prototype facts may be retained as coverage issues.
Keep canonical intrinsic, endowment and Symbol identities typed in the verifier and outside
the initial object graph.

The BigInt wrapper header and immutable scalar use the existing selected pair verification.
Retain validation of the exact key, companion and allocation frontier in both directions.
The scalar carries no outgoing graph edge and never adds a root.
In the first cut record this companion association as a verified ownership witness attached
to the object node, queried by the exact companion key and owner mark.
An invalid or missing pair cannot yield the ownership witness.
Every other unselected family, including consumer pin and active async families, is a
coverage blocker even if it looks unrelated to the selected graph.

## Identity and adjacency

A node in the initial object graph is exactly 32 bytes.
Byte 0 is `01`, bytes 1–23 are zero, and bytes 24–31 are the object's canonical nonzero
big-endian identifier.
Reject any other encoding.
The object identifier can be recovered exactly, and unequal admissible object identifiers
have unequal encodings.
Root rows have primary key `node`. Edge rows have primary key `(source, target)`.
Distinct validated references may yield the same edge and do not need duplicate rows.
The verifier still accounts for each source point and its obligations.
The adapter exposes the least strict successor of the supplied bound using these indexes.

In later coverage versions use separate explicit domains for additional fixed-width
identities. Preserve complete canonical identity bytes and type within each domain.
Use an indexed exact-key dictionary and a unique checked ordinal if a canonical identity
does not fit. Persist both mapping directions within the binding.
A hash or truncated digest alone cannot serve as an injective mapping.
Never reuse a node's meaning within a generation.

## Metering and failure

Each source and scratch slice takes caller-supplied record-operation and logical-byte
allowances and returns actual work. An allowance with either dimension zero defers without
storage work. For nonzero allowances charge exact-head and layout proofs, bookmark restore
and capture, source read and decode, scratch width probes, binding and position comparisons,
candidate keys, blocker counters and index read/write attempts before issuing the work.
Charge repeated probes and copies. Admit widths before materializing variable records.
Use checked widths and counters. Report native statement counters separately.
Mark transitions use the existing marker grant plus any adapter work outside its interface.
Never count source acquisition, scratch setup or restart validation as free mark work.

Document and test a graph-size-independent operation grant for each supported quantum.
For indivisible variable-width data, document a sufficient grant in terms of the encoded
binding, position and selected record widths or use a further bounded subposition.
Meter any size discovery. On success only a constant number of rows and bounded indexed
seeks are needed for the initial cut. Disk footprint scales with scanned points,
verified root and edge rows, and marks and pending work.
No call gathers an unbounded list of candidates, edges or blockers.
Bound initialization, restart, issue inspection and finalization separately.

On deferral, an operational error, corruption, or a known failed CAS, publish no partial
advance or trusted fact.
If the scratch transaction outcome cannot be determined, surface the typed indeterminate
outcome and require reopening to establish its durable position before retry.
A corrupt row or malformed owned record blocks promotion even if no positive path reaches it.
A structurally valid unsupported point may be staged as a blocker without becoming a root.
When enough funds are available a stable finite supported scan advances finitely to freeze,
with unresolved coverage still inspectable. It can complete a strong mark of the selected
graph even with blockers.

## Path to complete consumer coverage

The first cut qualifies one native storage adapter and a limited set of role proofs.
Completing the latest consumer graph requires extension in the following order.
Use the [native root and edge inventory](native-reclamation-roots.md) as the role authority
and exact current writers and codecs as the checkpoint authority.
The format 16 evidence provides candidate rules for comparison.
Requalify them under the exact current ABI.

- **Consumer authorities and realm registrations.**
  The [bounded consumer pin extension](native-positive-mark-consumer-pins.md) specifies the
  first selected pin subset, enrollment and redacted evidence.
  Reuse the runtime pin codec, registration lookup, resolver slots, gate checks and enrollment
  and issuance reads.
  Enumerate pins without prior serials.
  Validate exact issuance provenance, origin and home, resolver kind, promise and gate.
  Preserve live authority and enrollment/issuance floors, including after pin retirement.
  Validate guest and host realm roots and registration, brand, and global identity agreement.
- **Pending async and Promise state.**
  The [selected pending await policy](native-positive-mark-pending-await.md) traces one
  eligible pin through a real ordinary Await Resume reaction to its verified plain closure.
  Frame slots, other callable and suspension roles, and Code verification whose maintenance
  work lacks a proven bound stay recorded as coverage obligations.
  Reuse current selected scope and Value slot decoding and historical site, reaction, capability,
  allocation and frame membership rules.
  Admit exact active-root/header pairs.
  Validate verified artifact and grant, callee, home, slot layout and cardinality, awaited
  Promise, matching reaction, capability, gates and saved completion.
  Validate all scheduled subtype and finally paths, quiescence, sequence bounds and reverse
  associations.
  Unreferenced records still require a safe validity and ownership classification.
- **Ordinary objects, wrappers and descriptors.**
  Reuse the profile-aware header, descriptor and accessor checks in 55 and 56 and the BigInt
  companion checks in 57.
  Validate mutable prototype overrides and integrity state, complete own-key order and reverse
  indexes, array length and element state, ordinary and exotic brands, inherited and default
  prototypes, StringData and boxed scalar families.
  Preserve each owned validation point and validate profile-specific sizes and absence rules.
- **Dynamic Symbols, intrinsics and endowments.**
  Reuse canonical manifest name admission and typed dynamic Symbol metadata.
  Verify description, registry, allocation/issuance and identity provenance.
  Registered symbols are roots under their contract.
  Validate endowment identity, home, operation association and authority under their typed role.
- **Callables, scopes, classes and Code.**
  Reuse format 16 closure, scope, registration and code rules and current artifact decoders.
  Cover admitted and retained code, functions, bound and captured values, arguments and aliases,
  class state and live builder links, private-name and private-instance ownership, scoped and
  lexical bindings, and cached template-site identities.
  Bind effective code/layout and trusted grants.
  Validate retained iterator, async generator and generator activation state and exact owners.
- **Collections, iterators and binary storage.**
  Reuse the native packed Set logical walk and spill checks, and historical indexed Map,
  iterator and buffer probes.
  Verify all current logical entry and order codecs, active membership and iterator dependencies,
  tombstone behavior and required order/provenance.
  Verify view/backing ownership, bounded pages and Array/String/Map/Set and for-in iterator state.
  Qualify weak fixed-point work only for a tuple admitting weak collections.
- **Protocol records, floors and physical routing.**
  Reuse layout-3 bounded native inventory, committed head proofs and transfer invariants.
  Account for every namespace and ordered physical range including unknown, empty or corrupted
  families; classify protocol data and retained outbox/history under their own storage interfaces.
  Keep committed compatibility, authority floors, output/retirement series and dispatch rights
  under the existing consumer boundary.
  Canonical scalar data carries no guest edge.

Extend the role schema using finite, bounded checks. Split fanout, range membership and
wide artifact verification where exact checks cannot fit an indivisible advancing quantum.
For graph completion record cross-record obligations separately from malformed and
unsupported records; a recognized point alone does not discharge a cross-record obligation.
Require forward and reverse ownership agreement, exact membership where declared by a
count or boundary, and verified typed targets conditioned on active roles.
An unresolved record without a positive path still prevents a complete negative result.
Qualify source role exhaustiveness per admitted tuple from actual writer and decoder
inventories, corruption fixtures, transfer validation, and genuine checkpoint walks.
A replay that succeeds despite an unchecked family is insufficient coverage evidence.

### Promotion and eventual reclamation

A complete mark certificate requires an unbroken inventory scan, zero unsupported or
unresolved roles, complete root and companion validation, immutable verified adjacency
and a completed mark traversal under the exact same generation.
Verify the current authoritative head under the consumer's exclusive boundary before
offering the certificate for maintenance.
Check absence of a partial private group and expiration of any earlier ambiguous
publication under the existing authority contract.
A changed head, changed source identity, incomplete proof or unknown classification
invalidates use for deletion. An old graph can remain a historical diagnostic.

Only after that promotion, derive candidate removals from unmarked typed owners and
their exclusively dead companions.
For any successor admitting pending cleanup, also exclude the full
[storage retention set](native-reclamation-roots.md#storage-retention-between-logical-inputs)
before planning removals.
Enumerate candidate records with a durable cursor and compare exact expected values or a
stronger admitted validity proof before staging removal.
Keep shared points, protocol state and monotone frontiers unless their separate
contracts expressly permit removal.
Build and validate a bounded deletion plan in private storage.
For movement across packed rows, prove that every surviving logical slot, representative,
escape record and native route remains valid.
For dead cross-referencing families or cycles require either independently valid bounded
publications or a qualified bounded visibility change over privately prepared work.
The existing store supplies no authority to assume a multi-row deletion is safe merely
because its records are unmarked.

Publication is a separate, consumer-authorized expected-head operation under
[the native reclamation boundary](../decisions/native-reclamation-boundary.md).
Use a unique consumer publication identifier and reconcile uncertainty by the existing
marker protocol. Every exposed intermediate state must satisfy native checkpoint and
transfer validators. Preserve the format, input frontier, consumer bytes, retained
outbox, retirement state, wake behavior and deterministic delivery outcomes.
Prove this before enabling any removal for that tuple.
The positive adapter and its scratch crash recovery are testable without this authority.

## Qualification and implementation split

- **Source admission and staging.**
  Reopen a native layout-3 `58+consumer-invoke-1` checkpoint produced by real guest
  execution with a live resolver pin, a parked async frame, a reachable wrapper, and
  reachable and unreachable object cycles.
  Select a guest-produced object with an explicit named Heap root through the trusted host.
  Use genuine packed Set points to exercise all physical ranges.
  Test exact and one-short grants, interrupted transactions, duplicate protection,
  indexed bookmark/issue seeks, head ABA across new lineage identity, and stale checks.
- **Local roles and verification.**
  Reuse named-root and own descriptor obligations with the selected manifest, and select
  the BigInt codec under the admitted storage policy rather than copying it.
  Check cases with an absent or malformed target, malformed owner, orphan or oversized
  scalar, coverage blockers, and deferred bytes.
  Verify that a scalar and a reverse-validation record never create a root.
- **Graph adapter and restart evidence.**
  Verify its exported node mapping and ordered, duplicate-free successor queries using
  independently counted logical work and native statement counters.
  Run the existing marker with caller-supplied grants, reopen both workspaces, compare
  positive witnesses with independent exact guest point reads, and preserve unresolved
  coverage across mark completion.
  Test a much larger unrelated inventory and large fanout without increasing per-slice
  logical operation bounds.
  Compare the guest head, entire committed point image, retained outbox and real resumed
  delivery against an untouched control to prove this cut publishes no changes.
- **Coverage expansion and publication review.**
  Qualify live consumer pins first, then active async/Promise relationships, and then
  every remaining family and its ownership checks listed above.
  Use positive, unreachable, malformed and stale cohorts for each exact tuple.
  Independently review certificate eligibility, removal grouping, bounded visibility
  installation, and consumer commit reconciliation before enabling destructive progress.

## Native evidence for the first positive paths

The `positive_quantum` test starts from a genuine profile 58 consumer checkpoint.
It funds three consecutive inventory positions exactly, repeats each with either budget
one unit short, and checks the durable position after reopening the scratch database.
Each scratch method uses at most 20 operations.
Opening uses at most 19, initialization 17, and a verification transaction 13.
A sufficient scratch byte allowance per method is 8,192 plus the scratch path length,
twice the combined binding fields, twice each old and new bookmark length, and four
times the larger of the selected and bound key lengths.
The fixed allowance covers the catalog declarations and fixed fields.
An inventory step additionally pays for the source proof, restoration and capture of
one bookmark, one logical inventory step and one classification of the returned point.
A verification step instead pays for the selected candidate and its target obligations.
The byte grant therefore depends on selected field widths.

The native `positive_mark` test closes and reopens both scratch databases in a separate
process against a consumer with a retained outbox, live resolver and parked async frame.
The first root transition used 16 projection operations and 1,032 logical bytes plus
eight marker operations and 421 marker bytes.
A seek within a two-edge and a 130-edge fanout used six operations, 519 logical bytes
and 104 SQLite VM steps in both cases, with zero full scans, sorts or automatic indexes.
The marker distinguished a reachable cycle and owned BigInt payload from an omitted
object with an equal BigInt value.
All 440 unresolved coverage issues survived mark completion.
The guest head, committed points, retained outbox and subsequent delivery matched a
separate control.
The marker setup envelope budgets 16 operations for open and 20 more for creation,
plus 1,024 bytes and the marker path for fixed catalog, snapshot and cursor checks.
SQLite internal page traffic is outside those logical allowances.

Reproduce both native fixtures with
`cargo test --locked -p pigiron --features native-sqlite,conformance-cli --test positive_quantum --test positive_mark`.
