---
id: script-wire-evolution
kind: registry
target: rust
depends: [aot, aot-artifact, script-wire, script-compartments, script-template-literals, consumer-message-delivery, store, sqlite, browser]
affects: [LANG-PROFILE-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-GATES-1, AOT-RESTART-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, BROWSER-PARITY-1]
---

# Script artifact compatibility after profile 32

## Profile identity and transition

A Script profile names one cumulative language, opcode and verifier revision.
Readers already admit a fixed header per named profile.
The required-features field in Script wire version 1 is redundant with its profile
number. It cannot name a 33rd feature and has never authorized a subset or union.
This registry removes that redundancy from new profiles using wire version 2.
It assigns a wire rule, without registering new language, checkpoint or manifest rows.

| Eligible Script profile IDs | Wire version | Goal | Reserved u16 | u32 at offset 16 |
| --- | --- | --- | --- | --- |
| 1 through 31 | 1 | 1 | 0 | Exact published mask, bits 0 through profile ID minus one |
| 32 | 1 | 1 | 0 | `0xffffffff` |
| 33 through 65,535 | 2 | 1 | 0 | Reserved zero |

Accept only registered rows in each range.
Profile 0, wire version 0, unknown profiles, and unknown versions are unassigned here.
When profiles 31 and 32 are introduced, each publishes its own manifest, checkpoint,
schedule and exact artifact fixtures using the version 1 rule.
Keep the published version 1 headers, source digests, canonical artifact bytes, grant
keys, Code keys, heap records, schedules and manifests byte for byte.
A profile has exactly one wire encoding.
Readers reject wire 2 for a legacy profile and wire 1 for a new profile even when the
remaining fields and body could decode successfully.
Profile 32's all-ones mask denotes that profile alone.

A new row fixes an unused nonzero u16 ID, named Script semantics, instruction and
function metadata schemas, verification bounds, one base checkpoint format, work
schedule, and Realm manifest.
If a profile offers consumer delivery, its fresh-lineage consumer checkpoint and
delivery schedule must also have an explicit row.
The assigned ID binds the row permanently.
Features still gate on their named introduction points in the cumulative Script
profile; the reserved fields confer no capability.
A future non-cumulative goal or a revision that cannot be expressed by these rows needs a
new decision. Exhausting the u16 ID space likewise requires a new decision.
The [ordinary strict arguments registry](script-arguments-object.md) registers the staged
profile 36 row and retains manifest v16.

The [Array reduction registry](script-array-reduction.md) assigns Script profile 53
(`ArrayReduction53`) to the cumulative profile 52 instruction set with
`locked-realm-bootstrap-v23`.
The twelve bytes after the magic are `02 00 35 00 01 00 00 00 00 00 00 00`.
The fresh base tuple uses checkpoint `53` and schedule `pigiron-script-work-53`.
The fresh consumer tuple uses checkpoint `53+consumer-invoke-1` and schedule
`pigiron-script-work-53+consumer-invoke-1`.
Stored references to the two new intrinsic methods resolve to their frozen identities
from this manifest across reopen and typed handoff.
Earlier tuples retain their original intrinsic sets.

The [Unicode property escape registry](script-regexp-unicode-properties.md) assigns
Script profile 54 (`RegExpProperties54`) to the cumulative profile 53 instruction set
and keeps the same intrinsic manifest.
The twelve bytes after the magic are `02 00 36 00 01 00 00 00 00 00 00 00`.
Checkpoint format `54` authenticates schedule `pigiron-script-work-54`.
The consumer invocation format and schedule each append `+consumer-invoke-1`.

The [String.fromCodePoint contract](../nodes/string-from-code-point.md) assigns
Script profile 55 (`StringFromCodePoint55`) to wire 2 and manifest v24.
The twelve bytes after the magic are `02 00 37 00 01 00 00 00 00 00 00 00`.
The base checkpoint and schedule are `55` and `pigiron-script-work-55`.
The consumer invocation tuple appends `+consumer-invoke-1` to each.

The [Array string methods contract](../nodes/array-prototype-to-string.md) assigns
Script profile 56 (`ArrayPrototypeToString56`) to wire 2 and manifest v25.
The twelve bytes after the magic are `02 00 38 00 01 00 00 00 00 00 00 00`.
The base checkpoint and schedule are `56` and `pigiron-script-work-56`.
The consumer invocation tuple appends `+consumer-invoke-1` to each.
Durable references to both callables use their canonical names, including the Array
identity when the method was obtained through the typed-array alias.

The [BigInt object contract](../nodes/bigint-guest-objects.md) assigns profile 57
(`BigIntObjects57`) to wire 2 and manifest v26.
The twelve bytes after the magic are `02 00 39 00 01 00 00 00 00 00 00 00`.
The base checkpoint and schedule are `57` and `pigiron-script-work-57`.
The consumer invocation tuple appends `+consumer-invoke-1` to each.
Manifest v26 resolves the new BigInt intrinsics by name and format 57 admits a
branded object with a dedicated persisted integer value.

The [exact BigInt comparison contract](../nodes/bigint-guest-comparison.md) assigns
profile 58 (`BigIntComparisons58`) to wire 2 and the same locked manifest v26 as profile 57.
The twelve bytes after the magic are `02 00 3a 00 01 00 00 00 00 00 00 00`.
Checkpoint format `58` selects schedule `pigiron-script-work-58`.
The consumer invocation tuple appends `+consumer-invoke-1` to each.
Both tuples retain the profile 57 encoding for BigInts and their wrappers.

## Canonical envelope and digests

Wire 2 uses the existing 56-byte header and all multibyte fields remain little-endian.

| Offset | Bytes | Field |
| --- | --- | --- |
| 0 | 8 | ASCII `PIGIRON` plus zero |
| 8 | 2 | Wire version 2 |
| 10 | 2 | Registered profile ID, at least 33 |
| 12 | 2 | Strict Script goal 1 |
| 14 | 2 | Reserved zero |
| 16 | 4 | Reserved zero |
| 20 | 4 | Exact following body length |
| 24 | 32 | Exact source digest |

The default body remains four u32-length-framed sections in constant, function, import
and code order. A language revision may assign new opcodes or metadata through its
declared schema.
Existing canonically encoded records retain their interpretation.
Inherit limits before allocating or expanding decoded state.
A body is accepted only under its registered profile verifier, including its instruction
gates, canonical boundaries and all metadata checks. Re-encode with the same row and
require byte equality before exposing it as verified Code.
Skip no unknown fields or sections. Both reserved fields must be zero.

Use the existing source digest formula for either wire version.
Hash ASCII `pigiron-source-v1`, one zero byte, u16 profile, u16 goal, u32 UTF-16 code-unit
count, then the unmodified UTF-16LE code units, in that order.
The profile/goal pair still determines a single code context because the wire version
is uniquely determined by the registered profile. The historical domain string describes
this input layout and remains the same.
Hash the entire encoded artifact with SHA-256 for Code addressing and stored identities.
Independent registered profiles produce different source identities for the same text.
Wire 2 keeps the source digest at bytes 24–55, so both grant checks use the same slice.
Source admission and verified identity remain distinct checks.

The Rust profile identity and comparisons must retain the full u16 domain.
Current u8 casts in `ScriptProfile::includes` and transfer gating cannot be used for
extended IDs. Host and guest provisioning, Test262 and browser tooling must parse full
IDs and reject out-of-range or unregistered values without truncation.
The profile registry must be the common authority for selecting encoding and
verification, with closed lookup by exact checkpoint, schedule and manifest tuple for
execution and persistence. Numeric ranges only determine which wire header a row can use.
No arithmetic default can introduce or admit an unregistered profile.

## Admission, cold loads and transfer

Provision each tuple on a fresh lineage.
Opening an existing checkpoint selects its committed format and schedules.
A reader that knows several rows still executes just the lineage's exact base
profile, including when execution is entered through the consumer variant.
Require exact agreement between the artifact row, trusted installation profile, governing
lineage and verified execution profile.
A newer reader may continue a legacy lineage under its original code, manifest and tariffs.
An older reader fails closed on an unknown tuple before dispatch or publication.
An encoding change in a later profile cannot alter an earlier committed lineage.

Keep existing `Code` entries keyed by 32-byte artifact digest and `admit:` and
`admit-guest:` entries keyed by compartment and source digest.
The grant still stores exactly the artifact digest.
Only trusted compiler output can install a source binding.
Verify exact source digest, Code digest and profile during resolution.
Retained closures, template-site references and continuations recover the exact digest
in their existing records and check the governing profile and their verified
entry or opcode offset. Keep administrative open lazy for cold Code and verify it
before the first use. Preserve genuine missing Code and corruption dispositions.

Explicit transfer validates each Code point under its exact governing profile and checks
its digest against the key.
Validate each grant against the existing Code and its source digest.
Check retained references with the existing schema rules and reject cross-profile
Code or grants before destination publication, even if the code body is valid in both profiles.
A lineage export and import under a compatible reader preserves all Code, keys and points.
Do not translate legacy artifacts, recompile their grants, or relabel a checkpoint.

## Fixtures and acceptance

The table pins native compiler results for ASCII `1;` in existing profiles as controls.
Legacy golden bytes must come from their existing compiler, including for profiles 31
and 32 when those profiles are assigned.

| Profile | Source SHA-256 | Code SHA-256 |
| --- | --- | --- |
| 1 | `35126210a4356f35d79808317296ae59d02a5a7b995cd69378ccd9db08552e51` | `b4098dde9759d28431962d9ec04ff36943778b2fdbe3c62bb3354cb014f9a8cc` |
| 29 | `0cad7f9480c8916da97bfc4616de3313738d0438747097e7187120d1318f8e06` | `c9c27f713a8b04477019c7034b0e6ea59c0982971d8aa2a758734678589ae6e5` |
| 30 | `1c1f092283a6ecd130a793d3ff9f103aaf714691d2dfb805584f1e192af119dc` | `77b3e6995b4cffedab0a2f2a7d222d45096f241259d414995b2fb4e45937e30d` |

This envelope fixture uses an isolated test row at ID 33 and the existing protected
body for `1;`. It demonstrates an envelope change independent of any language extension.
A production reader with no registered ID 33 must reject the fixture.
With the test row registered, read the bytes without source and reproduce them exactly.
The Code identity is
`81d4fa3e7bc90967100c2ff116a664277ee86697f7e0785897a098e4e187df5b`.

```text
50 49 47 49 52 4f 4e 00 02 00 21 00 01 00 00 00
00 00 00 00 55 00 00 00 0c aa 61 61 d5 b8 68 64
37 8d d4 e6 c0 40 ab 71 b0 74 29 3b c9 95 85 c9
01 4f c1 b5 c9 81 4a 39 0d 00 00 00 01 00 00 00
01 00 00 00 00 00 00 f0 3f 20 00 00 00 01 00 00
00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 01
00 00 00 00 00 00 00 00 00 00 00 00 00 04 00 00
00 00 00 00 00 14 00 00 00 3e 00 00 00 00 00 00
00 00 00 00 00 00 01 00 00 00 00 2e 2f
```

1. Run native compiler and runtime fixtures first. Cover wire 1 with profile 32's
   exact header `01 00 20 00 01 00 00 00 ff ff ff ff`,
   wire 2 with the first registered row, and a test-only ID above 255.
   Reject version/profile swapping, changed goals or reserved fields, unknown IDs,
   added or truncated sections, and metadata invalid for the registered row.
   Mutate every header field independently, retaining exact body bytes where applicable.
2. Run native SQLite cold restart with independently committed predecessor and new
   lineages. Record each original head, allocation frontier, code and grants. Exercise
   ordinary admissions, durable closures and suspended frames with the newer runtime,
   then compare committed outcomes and predecessor charges with their original readers.
   An older reader must reject the new lineage and leave its frontier untouched.
   Test the governing plain and consumer variants.
3. Attempt install, grant resolution, closure loading and explicit transfer in both
   cross-profile directions, including a forged grant that points to an otherwise
   valid artifact and a correct artifact digest paired with the wrong source digest.
   Require failure before execution or publication and leave prior grants and records intact.
4. After native acceptance, run the same fixture bytes through Wasm verification.
   Open the same old and new tuples via IndexedDB, exercise cold loads, and transfer
   both ways between SQLite and IndexedDB with exact digest and frontier comparisons.
   Reject unknown profiles at both the Wasm and host persistence boundaries.

## Alternatives

A larger fixed mask delays the ceiling and still duplicates the named profile.
An extensible mask needs new size, canonicality and negotiation rules for capability
combinations that PigIron has not committed to support.
Using wire 1 with a zero-mask escape would reuse a field with a different meaning.
An explicit new wire version makes that difference visible before body decoding while
retaining all existing offsets and codecs.

## Profile 58 checkpoint evidence

The [native comparison checkpoint fixture](../../tests/bigint_comparisons_checkpoint.rs)
starts separate processes, persists a suspended call with boxed integer operands and
saved coercion hooks, then compares resumed execution and typed store transfer.
The browser driver uses the fixture names `bigint-comparisons` and
`consumer-invoke-bigint-comparisons`.
Optimized native Rust and Chrome 158 agreed on both transfer directions and the ordered
outbox. The base fixture used 427 credits for setup, 819 to settle and 146 for verification.
The committed output batches contained `[119]`, then `[8, 120, 121]`, then `[122]`.
The consumer reply used 2,070 credits and emitted byte 42.
A grant of 818 credits for the base settlement or 2,069 for the consumer reply preserved
the previous checkpoint and outbox. Replaying at the measured cost produced the control result.
