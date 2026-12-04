---
id: weak-incidence-projection
kind: behaviour
target: rust
world: open
prefix: WEAKINC
depends: [ephemeron-mark, persistent-weak-collections, weak-native67]
---

# Indexed weak incidence from a committed checkpoint

## Contract

The trusted native adapter builds the weak part of an ephemeron graph from one
pinned profile-67 base checkpoint. The Rust declarations specify the adapter
boundary. The authoritative store supplies source points and the private
workspace holds the projection. This is a native integration contract.
The trusted host calls the projection and seek entry points below only at a
resolved committed boundary with exclusive workspace ownership and no private
group. The input records may contain guest-derived data. Guest Call and
Construct and the production sweep entry point do not invoke these methods.

```rust
pub use pigiron_ephemeron_mark::{
    Binding, Budget, Ephemeron, EphemeronId, NodeId, Progress, Work,
};

#[derive(Debug, Eq, PartialEq)]
pub enum ProjectionError<E> {
    Unsupported,
    Stale,
    Corrupt,
    Unsealed,
    Indeterminate,
    Source(E),
}

#[derive(Debug, Eq, PartialEq)]
pub enum PinProgress {
    Deferred,
    Pinned,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Incidence {
    Deferred,
    Ready(Option<Ephemeron>),
}

#[derive(Debug, Eq, PartialEq)]
pub enum Recovery {
    Deferred,
    Idle,
    Previous,
    Installed(Progress),
}

pub trait WeakIncidenceProjection {
    type Error;

    fn establish_pin(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<PinProgress, ProjectionError<Self::Error>>, Work);

    fn project_step(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<Progress, ProjectionError<Self::Error>>, Work);

    fn next_incidence(
        &mut self,
        expected: Binding,
        guard: NodeId,
        after: Option<EphemeronId>,
        budget: Budget,
    ) -> (Result<Incidence, ProjectionError<Self::Error>>, Work);

    fn recover_projection(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<Recovery, ProjectionError<Self::Error>>, Work);
}
```

The embedding supplies the exact source and private workspace behind
`Binding`. It also supplies the typed identity resolution shared with roots
and strong adjacency. The incidence accessor is the logical seek used by the
marker adapter. The enclosing slice accounts for its physical work.
Only the incidence contribution is certified by a successful build.
The adapter keeps the source pin and the exclusive scratch handle behind the
trait for their required lifetime. A lost pin invalidates that source
capability. Reopening a scratch file alone does not recreate the capability.
Call recovery on an indeterminate handle. It classifies that outstanding
attempt and does not start another install.

## Requirements

- **WEAKINC-BIND-1** — Bind the build and its seals to the lineage, exact
  source instance and committed view, compatibility tuple and physical layout,
  classifier and identity policy, and the scratch instance and format.
  Read candidate, role and pair points from that exact view and keep it
  valid through scratch install. A matching live source pin can keep an old
  committed view after another publication. A source pin on bare layout-4
  SQLite is an uninterrupted source read transaction. If that pin closes,
  including on process restart, report `Stale` on access to that build and
  start new work only with a fresh binding and scratch. Exact head-field
  equality does not restore this pin. A store may reacquire a view only
  with demonstrated non-reusable authoritative source epochs and a read that
  authenticates the epoch and all source point probes in the same view. A
  trusted embedding's lineage token alone is insufficient. This imposes
  no additional revision policy on publishers. Native memory may hold an
  immutable snapshot handle for the build or prove such an epoch. If the
  view is unavailable or either binding differs, return `Stale` before
  using a cursor, recovering for reuse, or returning a row.
- **WEAKINC-HEAD-1** — Call `establish_pin` separately before projection or
  seek. This entry point authenticates the existing tuple, layout and exact
  head supplied by the embedding for the expected binding. Issue the pin
  capability only on `PinProgress::Pinned` and keep the same authenticated
  read view live for source point reads. Establishment creates no cursor,
  rows or seal. Successful establishment can be followed by a funded seek
  on an empty scratch workspace, which reports `Unsealed`. A repeated
  matching call on an authenticated live pin returns `Pinned` with zero
  work and no new transaction.
  On an underfunded setup attempt return `PinProgress::Deferred` with work
  already attempted. Retain any tentative read view under the same binding
  until retry or release. A retry can reread lengths and charges those
  attempts again. A lost tentative view reports `Stale` for that binding.
  An initial setup with no tentative view may retry on the same unstarted
  binding. A supported store that reacquires a unique view under
  WEAKINC-BIND-1 does so through `establish_pin` with the same metering.
  `project_step` and `next_incidence` do not establish or authenticate new pins.
  Each setup checks that its expected binding matches the intended handle,
  returning `Stale` on mismatch. Reject an unsupported tuple or layout
  as `Unsupported` upon determining it.
  Precharge the native
  head length read, then precharge observation and comparison of the full
  head using those lengths before materializing variable fields. Include
  format version, optional revision, frontier and opaque consumer bytes.
  SQLite uses encoded byte lengths (`octet_length`), preserves the distinction
  between NULL and empty and accounts for database text encoding and any
  transcoding. It can retrieve encoded text as BLOBs of the reserved widths
  and decode them according to the database encoding. Charge existing schema
  and tuple authentication as applicable, including the bounded RegExp seal
  and dirty-range probes.
  Use the metered path for this head read. A short grant defers
  before transfer of the unfunded fields. Reuse an authenticated live pin
  on later calls. Head fields retain their existing supported domains.
- **WEAKINC-SCAN-1** — Admit the exact profile-67 base tuple on native memory
  and SQLite layout 4 under the existing [native tuple admission](weak-native67.md).
  Reject other tuples or layouts as `Unsupported`.
  A fresh workspace begins before the first Heap `1c` point. Walk the complete
  Heap `1c`, `1d` and `1e` ranges in that order, with one candidate or one
  range boundary per step. Compare full keys in unsigned lexicographic order
  and resume strictly after the last committed candidate. Include malformed
  addresses in the selected prefix. For SQLite, use the primary key
  `(space, key)`, with `space = 1` and inclusive BLOB lower and exclusive
  upper prefix bounds, plus `key > after` when resuming. Read `1c` and `1e`
  in `pigiron_weak_membership` and `1d` in `pigiron_weak_value`. Seek the
  least candidate with `ORDER BY key LIMIT 1`, selecting its key and body
  lengths before materializing fields. Length restrictions apply to
  transferring that candidate, not selecting it. Return `Corrupt` for the
  first candidate with a key length outside 12 through 139 without retrieving
  its key or body. For other unfunded widths return `Deferred` without
  advancing. Seek by full key when validating a companion. The adapter requires
  the authenticated layout-4 table partition as a storage invariant. Admitted
  source writes preserve it, including raw point operations routed through
  the adapter. Out-of-band SQLite file damage or writes bypassing the
  partition constraints are outside this certification. In-partition
  malformed guest-format records remain in scope.
  The memory adapter must provide ordered successor and point seeks over the
  same logical ranges. Neither adapter may sort, preload or scan preceding
  points or unrelated ranges in a quantum. Source rows are visited regardless
  of their apparent liveness.
- **WEAKINC-PAIR-1** — For `1c || owner:u64 || suffix` validate the key, owner,
  and exact four-byte big-endian width before reading the `1d` companion
  with the identical tail. Width is in 1 through 131,073 inclusive. Require
  the companion and exact width, then validate the entire canonical profile-67
  Value, including when it has no graph target. For each `1d` candidate validate
  its key and match the `1c` point with the identical tail and an exact width
  frame agreeing with the candidate length. This reverse pass can use a
  length probe since the forward pass already checked the payload at the
  same immutable head. For `1e || owner:u64 || suffix` validate the key and
  owner and require the exact byte `01`. Missing or malformed companions,
  wrong brands, invalid references and malformed keys or values in these
  ranges are `Corrupt`. Failure leaves the cursor before the candidate.
- **WEAKINC-IDENTITY-1** — The owner is a nonzero issued heap object with
  exact Heap header `01 || owner:u64` and body `25` for `1c` and `1d`,
  or `26` for `1e`. Owner and identity components in these keys use
  unsigned big-endian fields. Accept only these canonical suffixes and
  apply the tuple's authority and issued-referent checks.

  | Suffix | Identity resolution |
  | --- | --- |
  | `06 \|\| object:u64` | Issued nonzero heap identity with a valid header of any admitted object brand |
  | `07 11 \|\| name` | Exact v33 admitted intrinsic name, 1 through 128 UTF-8 bytes |
  | `07 08 \|\| identity:u64 \|\| tag:u32` | Authorized ByteOut identity and operation pair, with nonzero identity and its admitted role and home association |
  | `0b \|\| name` | Exact admitted well-known Symbol name, 1 through 128 UTF-8 bytes |
  | `0c \|\| symbol:u64` | Issued nonzero dynamic Symbol, with valid fixed metadata of kind 0 or 1 |

  Decode payload
  references by the ordinary admitted canonical Value rules, including the
  ordinary writer's compact intrinsic spellings. A compact physical weak
  key is malformed. Resolve admissible reference payloads to the same
  `NodeId` as the same canonical typed identity in the strong graph. Keep
  the identity namespaces distinct even for equal numeric payloads. Share
  the same mapping across roots, strong edges, keys and values, including
  compact aliases of manifest identities. Encountering a weak point
  contributes no root, including for a ByteOut. Existing admitted authority
  determines any roots and strong edges of these identities.
- **WEAKINC-ROLES-1** — Validate only the bounded direct predicates below.
  Resolve each nonzero object ID against the exact eight-byte last-issued
  counter at Allocation key `object`. For a heap Object key or Value,
  require its Heap header `01 || id:u64`, at most 265 bytes, and decode
  the exact profile-67 object header. The owner has the more specific brand
  check in WEAKINC-IDENTITY-1. For ByteOut require the issued identity's
  exact Function header byte `04`, the exact eight-byte home at Execution
  key `script-endowment-home/ || identity:u64 || tag:u32`, and an exact eight-byte
  issued global object ID at Root key `script-global/ || home:u64`. The
  global's Heap header must be exactly `01`. Home is the persisted u64 and
  may be zero. The operation tag and home link select authority without a
  scan of exposures or a search of properties.

  Resolve each nonzero dynamic Symbol ID against the exact eight-byte
  last-issued counter at Allocation key `script-symbol`. Require the
  five-byte metadata at Execution key `script-symbol-meta/ || symbol:u64`.
  Its first byte is kind and its remaining big-endian u32 is the 0 through
  65,536 code-unit count. Kind 0 requires zero count and absent text. Kind 1
  requires exact text length, including a present empty text when count is
  zero. Kind 2 is corrupt as a key. For kind 2 as a Value require exact text
  length and require the matching registry point to contain the same exact
  eight-byte Symbol ID. Text is at Execution key
  `script-symbol-text/ || symbol:u64`, and its BLOB length is twice the count.
  A charged length probe suffices for kind 0 or 1. Kind 2 also reads those
  text bytes and seeks Execution key `script-symbol-registry/ || text` using
  the original UTF-16BE code units without Unicode normalization. Charge
  text retrieval, key construction and registry probe, including the maximum
  131,072 text bytes and the 23-byte registry prefix.

  Manifest identities use exact admitted manifest names. The general direct
  role check excludes following object prototypes, own properties, execution
  state, or transitive references, and excludes proving global Symbol registry
  uniqueness or reverse enrollment across unrelated points. Complete inherited
  graph and ownership validation is separate. Failure of any selected
  predicate is `Corrupt`.
- **WEAKINC-INDEX-1** — Emit one row for each validated `1c` pair with a
  graph-bearing Value (Object, Native or Symbol). Use its owner and key
  identities as guards and its payload identity as the target. Other
  canonical Values, the `1d` pass and WeakSet membership add no incidence
  rows. Derive an injective row ID from the source membership address within
  the build by assigning successive unsigned 256-bit big-endian ordinals
  from zero in emission order. Identical endpoints do not merge distinct
  source addresses. Store the same triple under `(guard, id)` for each distinct
  guard, once when the two guards alias. At completion a seek under a guard
  returns the least ID above the exclusive bound, or the first in that
  range without a bound. Empty or exhausted ranges return `None`.
  Use an exact ordered index seek with no full scan. The ordinal fits since
  the number of addresses is bounded by the product of the u64 owner
  space and the finite key identity spaces, including the u64/u32 ByteOut
  pair and finite admitted manifest names.
- **WEAKINC-SEAL-1** — A successful quantum atomically installs its cursor,
  next ordinal and any index writes in scratch. Each successful candidate
  returns `More`. Exhausting `1c` or `1d` advances to the next range and
  returns `More`. Exhausting `1e` atomically seals the projection and returns
  `Complete`. A matching funded call on a sealed build returns `Complete`
  without edits. A matching accessor before seal returns `Unsealed` even
  for a populated range. On interruption or failed install, reopening the
  private workspace exposes the entire old or new quantum. A definitive
  failure leaves the old cursor, ordinal, rows and seal state intact.
  Adapter operational errors surface as `Source` with their original error.
- **WEAKINC-RECOVER-1** — Reserve both an install and one bounded reconciliation
  attempt before issuing the scratch install. Identify the old and attempted
  new quantum by a fixed-size transition token committed atomically with
  cursor, ordinal, entries and seal. Reconcile an ambiguous reply with an
  independent scratch probe after proving that the original writer can no
  longer commit. Use a bounded attempt to close or exclude the writer.
  If the writer cannot yet be excluded, keep the handle quarantined.
  If the token confirms the new quantum, return its original
  successful progress. If it confirms the old quantum, return the original
  `Source` error. If neither can be established, return `Indeterminate` and
  quarantine the handle. A quarantined handle cannot use scratch or serve
  any row through projection or seek. Pin establishment, projection and
  seek apply the quarantine precedence in WEAKINC-BUDGET-1.
  `recover_projection` reserves one bounded reconciliation probe. If
  underfunded it returns `Recovery::Deferred` with zero work. Otherwise it
  accounts for the attempted check, returns `Recovery::Previous` or
  `Recovery::Installed` with original progress on resolution and lifts
  quarantine. An expected binding different from the recorded attempt
  returns `Stale` with zero work and retains quarantine. A matching handle
  without an outstanding attempt returns `Recovery::Idle` with zero work
  once funded. Unresolved recovery returns `Indeterminate` and retains
  quarantine. Recovery only determines the outcome of the private commit.
  It can resolve that outcome after losing a source pin but does not restore
  that pin. Reuse requires the source binding to pass WEAKINC-BIND-1.
  After process restart, an atomic scratch state is eligible only after
  excluding a future commit by the old writer and independently
  reestablishing the source under WEAKINC-BIND-1.
- **WEAKINC-SEEK-1** — After the zero-budget and quarantine checks, reserve
  at least (2 operations, 258 logical bytes) before doing accessor work.
  Otherwise return `Incidence::Deferred` with (0,0). On a funded attempt
  charge (1,65) for checking the live pin and scratch binding and seal.
  Mismatch or lost pin returns `Stale`. A matching unsealed build returns
  `Unsealed`. Neither seeks the index. A matching sealed workspace charges
  (1,193) for the attempted index seek, including hit, miss and error.
  The seek charge covers the 32-byte guard, 33-byte optional bound and
  128-byte candidate. Return `Incidence::Ready` with the optional row.
  The enclosing maintenance slice reserves these resources before letting
  the marker call the accessor. Count shared logical probes once and
  account for additional native work before it is attempted. Live pin
  establishment is separately funded under WEAKINC-HEAD-1.
- **WEAKINC-BUDGET-1** — With zero in either budget dimension return
  the entry point's `Deferred` with zero work before any source or scratch
  access. With a positive grant, check quarantine first in `establish_pin`,
  `project_step` and `next_incidence`. A quarantined handle returns
  `Indeterminate` with zero work even if the pin was lost, the binding
  differs, or the positive grant is below the seek reservation.
  Otherwise `project_step` requires a matching authenticated live pin
  before scratch access. A missing, tentative, lost or mismatched pin
  returns `Stale` with zero work. For `next_incidence` apply WEAKINC-SEEK-1.
  For `recover_projection` reserve the reconciliation probe before checking
  for a matching outstanding attempt as specified in WEAKINC-RECOVER-1. Within a step,
  precharge attempts including misses, failures and cached reads. A positive
  short grant may defer with work already attempted and no cursor, ordinal,
  row or seal edit. Before transferring a variable field, bound its width
  with a charged length or bounded seek operation. Enforce the applicable
  key, frame and payload caps before allocation or decode. A malformed
  oversized field can be rejected using its length, without retrieving its
  body. Count source/head reads, frame and identity probes, key and Value
  bytes, workspace reads and writes including both incidence entries,
  and native record work under the enclosing accounting contract. Each
  adapter documents a sufficient operation allowance independent of input
  cardinality and fanout, and a sufficient byte allowance based on the
  fixed weak-point bounds and exact binding and validation record widths,
  including variable head fields at pin establishment. Charge the work
  required to determine any dynamic allowance. Each sufficient grant covers
  its operation at the selected head, including pin setup or retry,
  reciprocal validation, private install, reconciliation and seal as
  applicable.
  SQL projection and transfer guards bound application processing.
  Separately report SQLite tree and overflow page visits, actual encoded
  and decoded bytes, retries and index depth in adapter qualification
  under the
  [maintenance accounting contract](heap-reclamation.md). In the absence of
  interruption and errors, a stable valid source with `N` weak points takes
  `N + 3` successful projection steps starting with empty scratch after
  pin establishment.
- **WEAKINC-SCOPE-1** — The projection changes only private maintenance
  scratch. It executes no guest code, changes no guest charges, and writes
  no authoritative points, head, output or marker. The existing production
  sweep, exchange and admission outcomes remain in force. A sealed empty
  or populated index certifies only these three weak prefix ranges and
  their selected role checks. Full roots, inherited graph and companion
  coverage, source-bound marking, and any publication or deletion plan
  require separate qualification.

## Vectors

All cases use Heap points at the matching profile-67 base tuple and fresh
scratch unless stated. Integer fields are big-endian. `M(o,k)`, `V(o,k)`
and `S(o,k)` are the exact prefixes `1c`, `1d` and `1e`, followed by
the eight-byte owner and the given suffix. `O(n)` and `Y(n)` are suffixes
`06` and `0c`, respectively, followed by the eight-byte ID. Owners have
their required brand and all stated identities and Values are valid unless
the vector changes them. Map frames give the width of the corresponding
Value. A row `i:(o,k,v)` uses ordinal `i` and the canonical NodeIds for the
named identities. Use sufficient grants except where specified. Establish the pin with its
separately funded entry point before operating on scratch, unless a vector
exercises setup itself.

| ID | Input or condition | Expected | Requirements |
| --- | --- | --- | --- |
| W1 | Empty source, establish the pin with a separate sufficient grant. Query for guard O(1) before the first projection step, then drive to seal. | Setup reports Pinned with no scratch edits. The funded seek reports Unsealed with (1,65), then projection reports More, More, Complete. The sealed seek returns Ready(None) with (2,258). | WEAKINC-HEAD-1, WEAKINC-SCAN-1, WEAKINC-SEAL-1, WEAKINC-SEEK-1 |
| W2 | M(1,O(2)), V(1,O(2))=O(3), M(1,O(1)), V(1,O(1))=O(4), M(1,O(5)), V(1,O(5))=00, S(2,O(5))=01, feed points in reverse insertion order | Ten steps. Seek O(1) returns 0:(O(1),O(1),O(4)), then 1:(O(1),O(2),O(3)), then None. Seek O(2) returns only row 1. Seek O(5) returns None. | WEAKINC-SCAN-1, WEAKINC-PAIR-1, WEAKINC-INDEX-1, WEAKINC-BUDGET-1 |
| W3 | Separately remove V, remove M, make M width one less than V, replace the recorded owner with brand 26, or give S the body 0100 | Each build reports Corrupt before seal. Removed M fails during 1d. Removed V and mismatched width fail during 1c. Wrong owner fails during the affected M and bad frame during S. | WEAKINC-PAIR-1, WEAKINC-IDENTITY-1, WEAKINC-SEAL-1 |
| W4 | Separate cases with a lone key byte 1c, a 140-byte key beginning 1e, a compact Map suffix 0701, or Y(2) as a key with kind 2; compare kind 2 as a payload with authorized provenance | Corrupt for each malformed or inadmissible key. Oversized key needs no body. The registered payload case emits one row with the registered Symbol target. | WEAKINC-SCAN-1, WEAKINC-PAIR-1, WEAKINC-IDENTITY-1, WEAKINC-BUDGET-1 |
| W5 | M/V for owner 1 with keys O(2), Y(2), ByteOut(2,5), intrinsic Map, and well-known Symbol iterator respectively; each payload is compact Map `0701` | Five rows with IDs 0, 4, 1, 2, 3 respectively. All five key identities differ and every payload target equals the canonical Map key NodeId. The Map seek returns its single row 2. | WEAKINC-IDENTITY-1, WEAKINC-INDEX-1 |
| W6 | Keep the source pin live and stop a two-distinct-guard scratch candidate after the first staged incidence write and before commit. Reopen scratch and retry. Separately lose acknowledgement after a commit while retaining the source pin. | The first reopen has no installed incidence, candidate advance or ordinal advance. Retry installs ordinal zero under both guards once. For the second case successful reconciliation returns More and completes both entries exactly once. | WEAKINC-INDEX-1, WEAKINC-SEAL-1, WEAKINC-RECOVER-1 |
| W7 | Resume after one committed step with a new current head on a current-head-only source, a replaced lineage with the same head fields, or different scratch. Separately request profile 66/layout 3. | Stale for each resume, before cursor use. Unsupported for profile 66/layout 3. No source change, seal or row is returned. | WEAKINC-BIND-1, WEAKINC-SCAN-1, WEAKINC-SCOPE-1 |
| W8 | Grant (0,1) or (1,0), then an allowance that fits the width probe but falls one byte short of a 131,073-byte Value read (`05` followed by 65,536 UTF-16BE NUL units), then a sufficient grant | First two defer without access. Width probe is charged, payload is deferred before transfer and the cursor remains at the same position. Funded retry validates the whole matching pair and advances. The authoritative inventory, head and output are identical after all calls. | WEAKINC-PAIR-1, WEAKINC-BUDGET-1, WEAKINC-SCOPE-1 |
| W9 | Publish a head replacing V(1,O(2))=O(3) with O(4) after the candidate frame read. Run once with a source retaining the exact old pin, and once with a source that loses it before install. | A retained pin completes the step using O(3), with every seek and probe on the old head. A lost pin returns Stale, with the old cursor, ordinal and index unchanged. | WEAKINC-BIND-1, WEAKINC-SEAL-1 |
| W10 | Compare M/V at key O(2) for owner 1 with a matching 131,074-byte width and body, and a matching two-byte Value `0500`. | Both report Corrupt during 1c. The oversized width is rejected before transferring V. The second body is read and fails Value validation before any edit. | WEAKINC-PAIR-1, WEAKINC-BUDGET-1 |
| W11 | On one layout-4 lineage pin head A with frontier 5, consumer `00` and V(1,O(2))=O(3). Close the source pin, publish B with V(1,O(2))=O(4), then reuse revision A with the original head fields and keep O(4). Reopen with the old scratch. | Equality of format, revision, frontier and consumer does not restore the pin. Even a sealed old accessor reports Stale and a resumed build installs nothing. A fresh pin, binding and scratch see O(4). | WEAKINC-BIND-1, WEAKINC-SCOPE-1 |
| W12 | Establish a fresh pin at a valid head with a 262,144-byte consumer BLOB and non-ASCII revision, in separate UTF-8 and UTF-16LE SQLite files. In each file give enough operations and fund the length probe but reserve one serialized byte less than the actual complete head transfer. Retry establish_pin with sufficient funds on the same tentative view. | Defer with the charged length probe and zero head body bytes materialized. The full grant verifies the unchanged complete head, including consumer and exact text. There is no new head-width limit. | WEAKINC-HEAD-1, WEAKINC-BUDGET-1 |
| W13 | WeakMap Value Y(2), with last-issued 2, metadata `02 00000001`, text `d800`, and registry point under raw suffix `d800` with value u64(2); replace registry value with u64(3), remove text, or use an empty spelling and exact empty text with count zero and registry value u64(2). | Original and empty-spelling cases emit one row. The wrong backlink and missing text cases fail before emission. No Unicode normalization or guest registry enumeration. | WEAKINC-PAIR-1, WEAKINC-ROLES-1 |
| W14 | WeakMap ByteOut key with identity 2, tag 5, Function header `04`, home u64(0), root for home 0 selecting object 3, global header `01`, and object frontier 3. Separately change header 2 to `16`, remove tag 5's home, replace global header `01` with `25`, or reduce frontier to 2. | The original emits one row for a graph-bearing Value. Each change fails with Corrupt before emitting. A home under a different operation tag cannot satisfy the check. | WEAKINC-IDENTITY-1, WEAKINC-ROLES-1 |
| W15 | Seek from a valid sealed projection with grant (1,258), then (2,257), then (2,258) for a matching row, then (2,258) for the same guard after the final row. Repeat a full grant on an unsealed matching build and on a stale binding. | Both short grants defer with (0,0). Hit and miss each report (2,258). The unsealed and stale results each report (1,65), without an incidence seek. | WEAKINC-SEEK-1, WEAKINC-SEAL-1 |
| W16 | Force scratch commit reply and the reserved reconciliation probe to fail. Compare actual committed and rolled-back outcomes. Then try another project or seek, an underfunded recovery, a funded recovery with the probe still failing, and a final funded successful recovery. | First result Indeterminate, project and seek return Indeterminate without using scratch, and short recovery defers without a probe. The failed probe keeps quarantine. Final recovery returns Installed(More) with both rows or Previous with neither. Underfunding the reconciliation reserve before the original install issues no scratch write. | WEAKINC-RECOVER-1, WEAKINC-BUDGET-1 |
| W17 | Put a valid WeakSet point after a 140-byte key beginning `1e 00` in its range. In a separate SQLite fixture attempt to insert a `1d` row into the weak membership table through a writer enforcing the declared constraints. | The oversized key is the first candidate; only its lengths reach the application before Corrupt. Search does not skip to the valid row. The wrong-table insert fails the partition constraint. | WEAKINC-SCAN-1, WEAKINC-BUDGET-1 |
| W18 | WeakSet with Y(2) and a valid symbol frontier. Test kind 0 with absent text, kind 0 with an empty text point, kind 1 with count zero and a present empty text point, kind 1 with count zero and no text, and kind 1 with count one and a three-byte text. | Only the first and third cases pass. Neither emits a row. Text lengths suffice for the role check, with no text body or registry read. | WEAKINC-ROLES-1, WEAKINC-INDEX-1 |
| W19 | Start pin establishment with zero budget, then with enough to open the view and read lengths but not transfer the head. From the tentative state try project and funded seek. Retry setup with sufficient funds. Separately lose the pin while a scratch attempt is quarantined, then try seek with zero and with positive short grants, and resolve the scratch outcome. | Zero setup defers with (0,0); tentative project yields Stale with (0,0) and funded seek yields Stale with (1,65). Setup retry authenticates the same view. For the quarantined handle zero seek defers and positive seek returns Indeterminate, each with (0,0). Recovery may identify the commit outcome, after which funded seek reports Stale with (1,65). | WEAKINC-BIND-1, WEAKINC-HEAD-1, WEAKINC-RECOVER-1, WEAKINC-SEEK-1, WEAKINC-BUDGET-1 |

## Decisions

Use an exhaustive private weak-prefix walk and two-guard incidence index
under [weak incidence workspace](../decisions/weak-incidence-workspace.md)
for WEAKINC-BIND-1, WEAKINC-HEAD-1, WEAKINC-SCAN-1, WEAKINC-PAIR-1,
WEAKINC-ROLES-1, WEAKINC-INDEX-1, WEAKINC-SEAL-1, WEAKINC-RECOVER-1,
WEAKINC-SEEK-1 and WEAKINC-BUDGET-1. The same decision places the
integration at the native, trusted host boundary and explicitly includes
guest-derived record validation (WEAKINC-IDENTITY-1, WEAKINC-SCOPE-1).

## Open questions

- The full shared identity policy, inherited strong classifier and root inventory
  must separately qualify for the same binding under
  [weak reclamation certification](../holes/weak-reclamation-certification.md)
  (WEAKINC-IDENTITY-1, WEAKINC-SCOPE-1).
- Release and exchange admission remain under
  [profile-67 release](../decisions/weak-native67-release.md) (WEAKINC-SCOPE-1).
