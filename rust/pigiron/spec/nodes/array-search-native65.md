---
id: array-search-native65
kind: behaviour
target: rust
world: open
prefix: ARRSEARCH65
depends: [array-search, regexp-guest-modifiers-v4, intrinsic-manifest-v31, intrinsic-metadata-provider]
sources: [upstream:ecma262-array-forward-search, upstream:ecma262-array-backward-search, upstream:ecma262-array-search-from-index, upstream:ecma262-array-search-strict-equality, upstream:ecma262-array-search-same-value-zero, upstream:ecma262-reflect-array-like-length, upstream:ecma262-reflect-to-length, upstream:test262-interpretation]
---

# Native Script profile 65 Array search

## Contract

Admit the [Array search algorithms](array-search.md) via ordinary Script Call on
the explicitly selected native base tuple. Use the [v31 metadata](intrinsic-manifest-v31.md) for guest shape and canonical reference lookup.
Retain profile 64 scoped RegExp and all its other grammar, bytecode and work.

| Field | Native base delivery |
| --- | --- |
| Script profile and goal | `65` (`ArraySearch65`), Script `1` |
| Wire header after `PIGIRON\0` | `02 00 41 00 01 00 00 00 00 00 00 00` |
| Checkpoint format | `65` |
| Fuel schedule | `pigiron-script-work-65` |
| Realm manifest | `locked-realm-bootstrap-v31` |
| Point and physical layouts | Profile 64 layouts, including SQLite layout 3 |

Source authentication uses the existing SHA-256 frame with domain
`pigiron-source-v1\0`, profile and goal bytes `41 00 01 00`, count of UTF-16
code units as u32 little endian and original UTF-16LE code units.

## Requirements

- **ARRSEARCH65-PROFILE-1** Provision explicitly on an empty native memory or
  base SQLite lineage, or reopen the exact persisted tuple. Authenticate format,
  schedule and manifest before accessing profile-sensitive state. Bind source
  authentication, Code and grants to the exact Script profile, even when a Script
  never accesses a revised method. Reject substitutions in either direction.
  Preserve profile 64 scoped RegExp selection, encodings and work. Preserve
  retained routes and default selection. Reject candidate consumer invocation,
  logical typed transfer and browser admission.
- **ARRSEARCH65-SHAPE-1** Reflect all three canonical edges and their frozen
  function metadata from v31. Lookup, descriptors, aliases, extraction and binding
  use the same existing callable identity mechanism. The trio has distinct
  dispatch. In 64 all three own edges are absent and retained neighbors keep
  their ordinary behavior and relative key order. Leave the paired typed
  array prototype's method inventory and Array Symbol.unscopables surface at
  their inherited scope. Borrowing an Array search method uses the receiver's own
  or inherited exotic internal methods through generic Call.
- **ARRSEARCH65-CALL-1** Apply ARRSEARCH-ENTRY-1, ARRSEARCH-START-1,
  ARRSEARCH-VISIT-1 and ARRSEARCH-EQUAL-1 to every native invocation, including
  previously saved and bound references. The length is captured once before
  fromIndex conversion. Omission and explicit undefined select different
  lastIndexOf starting points. HasProperty and Get remain separate live operations
  for the index methods. Includes uses Get even for a hole. For a terminal
  integer-indexed miss, the index methods skip the absent element and includes
  compares the resulting undefined. Preserve first abrupt completion and the
  accepted effects of a guest throw caught by the caller.
- **ARRSEARCH65-WORK-1** Apply ARRSEARCH-WORK-1 and the exact phase sequence
  in the [search work schedule](../registries/array-search-qualification.md#candidate-work).
  Borrow the original search operand retained by ordinary Call. Keep a captured
  length up to 2^53 − 1 and a bounded cursor within that range. Charge each
  reached point operation and equality before its scheduled work, independent of
  sparse backing or cache state. Use the accepted String and BigInt width
  charges. Access no candidate key on zero length or an out-of-range start.
  Roll back failed delivery effects, outputs, jobs, allocations and replay
  frontier through the existing administrative stop path.
- **ARRSEARCH65-STATE-1** Use bytes `07 11` followed by the exact canonical
  UTF-8 name for the new intrinsic Values. Every earlier canonical name keeps
  its encoding and alias relationships. Validate intrinsic references at all
  originating-tuple boundaries, including authenticated lazy reads, and reject
  the new names under v30 or any earlier manifest. Validate exact tuples at
  publication and reopen. The base format selects its schedule and manifest.
  Ordinary publication retains previously published immutable Code. A raw deletion
  carries no [retirement proof](heap-reclamation.md) for outstanding grants,
  closures or activations. Discarding an unpublished installation in a group is
  permitted when no retained grant depends on it.
  Persist completed ordinary values and captured or
  bound references through the existing point layouts. Search traversal state is
  invocation-local with the existing depth, scratch and value limits.
- **ARRSEARCH65-QUAL-1** Qualify the pure v31 leaf independently of the native
  integration. Verify the native vectors below and the [required guest and durable
  vectors](../registries/array-search-qualification.md#required-guest-vectors).
  Run a fresh common-selector comparison of profiles 64 and 65 on the pinned
  427 strict Array search cases, preserving unmodified harness results and
  separate own-method diagnostic results. Keep the historical 63 accounting.
  Rerun the full Promise diagnostic shard and the three specifically named
  Promise controls in the qualification registry. Record each changed outcome
  and first remaining blocker with the profile, adapter digest and immutable
  corpus and selector identifiers. Keep retained scoped RegExp regression results.

## Vectors

Use exact Script strings under authenticated profiles. In the table, let `A`
be Array.prototype. Compare results in independent deliveries unless the row
calls for a replay or a single trace.

| Native witness | Input and expected result | Requirement |
| --- | --- | --- |
| Tuple and retained control | Compile the same strict modifier-free Script under 64 and 65. Compare headers and independently compute both source digests. Each runs on its own explicit tuple. Crossed artifacts and isolated manifest, format or schedule substitutions fail before guest effects. Run a scoped RegExp from 64 and its equivalent under 65 for equal result and work. | ARRSEARCH65-PROFILE-1 |
| Canonical shape | In 65 compare each own descriptor value with ordinary lookup of A.includes, A.indexOf and A.lastIndexOf. Require distinct functions, exact name and length, and three false descriptor flags. Reflect ordered own keys and attempt construction. In 64 each lookup is undefined and none of the keys occur in the descriptor inventory. | ARRSEARCH65-SHAPE-1 |
| Inherited holes | Use a receiver of length 3 with own undefined at 2 and inherited nonenumerable undefined at 1, leaving 0 absent. Borrow indexOf(undefined) for 1, lastIndexOf(undefined) for 2 and includes(undefined) from 0 for true. Replace index 0 with an inherited getter that records its receiver and throws a unique sentinel. All three searches starting at 0 propagate it. | ARRSEARCH65-CALL-1 |
| Start conversion and captured length | On `[7, 0, 7]`, lastIndexOf(7) yields 2 and lastIndexOf(7, undefined) yields 0. On a receiver with a length getter and a fromIndex object, trace length before number-hint conversion, then only reached indices. Mutate length during conversion and traverse using the original bound. For zero length a throwing fromIndex hook stays untouched. Run positive and negative infinity and finite extremes in both directions as in AS-03. | ARRSEARCH65-CALL-1 |
| Integer-indexed boundary | Put a Uint8Array of length one at an intermediate prototype, with 7 at index 0 and a higher ordinary prototype with data at index 1. Give the receiver own length 2. A start at 1 misses for both index methods even when searching for inherited data or undefined. Includes(undefined, 1) returns true. IndexOf(7, 0) returns 0. Check the typed array owners acquire none of the three own methods. | ARRSEARCH65-CALL-1, ARRSEARCH65-SHAPE-1 |
| Maximum bound and work | Own data at key `9007199254740990` on a null-prototype receiver of length `9007199254740991` takes one reached candidate from that forward start and from an omitted backward start. Return the exact Number index. After start the scalar own hit takes three credits. Independently confirm a null-prototype hole takes two for each index method, and compare sparse exact and short grants, width boundaries and accepted prefixes as in AS-08 and AS-09. | ARRSEARCH65-CALL-1, ARRSEARCH65-WORK-1 |
| Persistence and alias validation | Persist all three methods with global, hidden object, bound and captured aliases on each native base store. Confirm equality to fresh lookup after warm and SQLite fresh-process reopen. Re-run normal calls and a rollback and retry. Forge a misspelled name and a canonical new name in a predecessor image. Authentication and reference validation reject both without publication. | ARRSEARCH65-STATE-1, ARRSEARCH65-WORK-1 |
| Corpus accounting | For 64 and 65 retain one official strict result per case in each of the three pinned directories, independently of each own-method diagnostic replay. Retain the Promise shard, controls and scoped RegExp results for both. | ARRSEARCH65-QUAL-1 |

Use independent direct guest traces and persisted reopen evidence for these
vectors. Derive the expected results from the cited operations and the locked
predecessor contracts.

## Decisions

The [native admission decision](../decisions/array-search-native65-admission.md) fixes the
new tuple and preserves the open guest boundary. The [traversal decision](../decisions/array-search-admission.md) fixes reuse of live point operations.

## Open questions

Qualification results and any subsequent route admission remain open.
