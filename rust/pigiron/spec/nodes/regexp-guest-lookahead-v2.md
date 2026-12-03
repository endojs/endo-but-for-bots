---
id: regexp-guest-lookahead-v2
kind: behaviour
target: rust
world: open
prefix: REGUEST
depends: [regexp-profile, regexp-frontend-lookahead-v2, regexp-matcher-lookahead-v2, regexp-case-data, intrinsic-manifest-v18]
sources: [upstream:ecma262-regexp-literal, upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-construction, upstream:ecma262-regexp-execution, upstream:ecma262-regexp-pattern]
---

# Native guest RegExp lookahead and numeric backreferences

## Contract

This is an explicit native development profile of the existing PigIron crate.
The profile selector adds the variant `ScriptProfile::RegExpLookahead44 = 44`.
Exercise it through the Rust surfaces below. The compartment provisioning
function explicitly selects 44 using the store adapter format-selection path:

```rust
pub fn compile_script_for_profile(source: &str, profile: ScriptProfile)
    -> Result<ScriptProgram, CompileError>;
pub fn compile_artifact_for_profile(source: &str, profile: ScriptProfile)
    -> Result<CompiledArtifact, ProgramError>;
pub fn load_artifact(bytes: &[u8]) -> Result<ScriptProgram, WireError>;
pub fn install_for_profile(group: &mut impl StoreGroup, compartment: u64,
    artifact: &CompiledArtifact, profile: ScriptProfile) -> Result<(), ProgramError>;
pub fn create_regexp_lookahead_compartment(group: &mut impl StoreGroup,
    compartment: u64, endowments: &[Endowment]) -> Result<(), StoreError>;
pub fn run_delivery(group: &mut impl StoreGroup, compartment: u64, source: &str, budget: u64)
    -> Result<DeliveryProgress, StoreError>;
```

The [profile 43 ABI](../registries/script-regexp.md) supplies the inherited
guest surface, call order, charges and encodings. The only new admitted
pattern features are positive and negative lookahead and core decimal
backreferences. Residual syntax classification follows REFLOOK, including
the eligible reference with a target in a syntactically checked deferred
body and the earliest remaining deferral. No new guest object, property,
intrinsic, opcode, heap point address, matcher snapshot, or transport field
is introduced.

| Field | Native development value |
| --- | --- |
| Header after `PIGIRON\0` | `02 00 2c 00 01 00 00 00 00 00 00 00` |
| Script goal, wire and manifest | Script 1, wire 2, locked-realm-bootstrap-v18 |
| Base checkpoint and work | `44`, `pigiron-script-work-44` |
| Consumer extension checkpoint and work | `44+consumer-invoke-1`, `pigiron-script-work-44+consumer-invoke-1` |

## Requirements

- **REGUEST-ROUTE-1** — Select the old frontend and matcher under 43 and the
  REFLOOK frontend and RELOOK matcher under 44, using the same pinned Unicode
  16 identifier and case providers. A selected frontend's terms reach only
  its corresponding matcher. Use the selected pair at Script slash scanning,
  source literal admission, Code verification, dynamic construction,
  reconstruction on exec, checkpoint publication and typed import.
  Code verification selects from the decoded header; admission to a store
  additionally checks the header against the store tuple. Heap validation
  selects from the trusted destination checkpoint tuple, including through the
  consumer extension. Never select via source contents, default profile,
  manifest version, or an earlier failed parse. Preserve existing defaults,
  prior tuples, reader behavior and checkpoint contents. The native
  provisioning entry point above explicitly selects 44 and provisions the
  v18 realm. A native reader can recover 44 from the trusted format of a
  compatible persisted head. Reject mismatches between a requested or
  authorized execution tuple and the tuple of the artifact, destination
  or checkpoint before guest work, with the inherited incompatible-tuple
  outcome. Predecessor readers reject 44.
- **REGUEST-INGRESS-1** — Retain grammar-selected slash goals, original UTF-16
  slices, invalid flag-escape handling, and literal opcode 8c with its
  existing framing, branch-target restrictions and stack effects. In the
  source path scan, admit, project and compile each literal, including dead
  statements and dormant bodies. Verify all Code including unreachable
  instructions in the same order, first checking immediate framing and limits,
  then scanning the exact synthesized literal and comparing all spans. Source
  lexical, flag and proven pattern errors are parse SyntaxError through
  the inherited RegExp error path. Unchecked or
  deferred patterns are unsupported. Source resource failures are
  `CompileError::SourceLimit`. Code format rejects malformed framing, spans and
  proven syntax, bounds rejects limits, and incompatible rejects unsupported
  syntax or an incompatible tuple. A verified literal allocates a fresh object
  with original source and flags on each dispatch; it skips dynamic parsing
  and global RegExp lookup.
- **REGUEST-LIMIT-1** — Before parsing, apply the inherited 65,536-byte Script
  source cap. Before copying an immediate apply its nonempty body, 65,536-unit
  body limit and eight-unit flags cap, plus the inherited 1 MiB artifact,
  65,536 aggregate opcode and 8,192 constant limits. Bound leaf work separately
  at 16,777,216 events per source ingestion, per artifact verification and per
  validated heap state/source pair. Each relevant scan, admission, projection
  and matcher compilation shares its respective trusted balance, independently
  of guest fuel. The next event fails before acting. Preserve the REFLOOK depth
  256, 1,048,576-unit source/scan ceiling and output quotas of 1,024 terms,
  64 captures, and 1,024 class members per class with their specified
  precedence. A constructor or exec applies the inherited 65,536-unit
  guest String limits at its existing conversion boundaries. Matcher prepare
  and scratch obey the independent RELOOK quotas and checks, including the
  4,096 pending choices across assertion scopes and 2,049 actions per logical
  state. Matcher allocation remains fallible and bounded.
- **REGUEST-WORK-1** — Source or Code literal work pays Lex as scanned, followed
  by the REFLOOK admission events in order (Flag, Decode, Consume with any
  CompareDigit, CheckReference with any CompareDigit, Emit), Project in
  prefix order, then RELOOK validation including ValidateReference after
  structural validation and before Build. Constructor and heap validation
  use the same admission through build without Lex. Literal dispatch uses the
  inherited allocation and companion charges only. Constructor admission runs
  after inherited observable argument conversions, and before staging the
  RegExp. Its successful build charges the inherited object allocation and
  companion staging. Constructor Flags or Pattern throws guest SyntaxError;
  unchecked and deferred cases stop as unsupported.
  Exec converts input, gets and coerces lastIndex, debits one for its
  immutable header read and ceil(bodyUnitCount/64) for its source read,
  reconstructs (admission, Project, matcher validate and build), then
  prepares input. An out-of-range start still pays prepare and attempts
  nothing. For in-range input run one complete RELOOK attempt at each
  inherited eligible probe, stopping at success or any administrative stop.
  A sticky attempt does not advance on ordinary failure. No separate probe,
  offset, dispatch-to-leaf or canonicalization debit applies. Charge every
  leaf event against the one delivery balance, including all events before
  a failing action, and do not restart the balance at a leaf boundary.
  No shortcut or warm reconstruction may skip the specified debits.
- **REGUEST-RESULT-1** — Preserve brand checks, custom exec, IsRegExp,
  shared v18 intrinsic identities, flags and descriptors, and lastIndex
  Get, coercion and strict Set. A non-stateful exec ignores the coerced
  probe and preserves the raw lastIndex. Stateful success writes the end
  of the full match even for zero width; stateful ordinary failure writes
  positive zero. On success project the full span and each defined capture
  separately through both of its prepared character boundaries. Validate
  that each projected start and end form an ordered span in the full input.
  Copy its original input units, including where a capture ends after the
  full match.
  Undefined captures are own undefined entries in both Arrays. Preserve
  unnamed groups as own undefined and existing descriptor attributes/order.
  The inherited result order is allocation, index, input, full substring and
  entry, groups, each capture substring and entry, indices allocation (d),
  full pair and entry, capture pairs and entries, indices groups, then
  indices on the result. Debit one before allocation, one before each
  data property, and ceil(units/64) before copying input or any defined
  substring. Each defined index pair pays its allocation and two coordinate
  properties before the outer entry. Debit one for a lastIndex Set attempt,
  together with inherited property work. Preserve the 43 interior-surrogate
  development route including unsupported on success at a nonboundary
  starting probe, before lastIndex Set or result allocation. Ordinary attempt
  failure at such a probe follows the inherited sticky failure or search
  advance rules.
- **REGUEST-ATOMIC-1** — After charging the spent prefix, map leaf Fuel to
  the inherited fuel stop and source, depth, program, input, scratch or
  reservation exhaustion to the corresponding `regexp-source`,
  `regexp-depth`, `regexp-program`, `regexp-input`, `regexp-scratch` or
  `regexp-allocation` host route. Unsupported and administrative errors
  are neither ordinary matcher failure nor catchable guest throws. Do not
  search again, write a failure reset, or construct a result on those routes.
  Discard unpublished effects through the existing delivery boundary,
  including earlier hooks or state writes, the consumer pin transition and
  staged output. An invariant failure in frontend projection, matcher
  execution or stored pattern reconstruction uses the inherited engine
  failure path. Exact fuel must succeed when the last charged operation
  leaves zero and no further work is due. An ordinary guest throw preserves
  existing completion and effect handling.
- **REGUEST-DURABLE-1** — Keep 43's brand, immutable state/source and property
  layouts, live edges and absence of compiled state from the store.
  Validate source/flags pairs under the exact checkpoint profile in import
  and in changed-owner publication. A previously validated owner's ordinary
  lastIndex update does not recompile its unchanged pattern for validation.
  Preserve a transactional cold-open proof, including proof invalidation
  for out-of-band writes even when bytes are restored. Open verifies it
  without enumerating owners or patterns, with the proof query included in
  storage work measurements. Logical import still validates its whole image.
  Preserve aliased instances and intrinsics, object-valued lastIndex and
  dormant literal Code across reopen. Failed validation has no guest effects.
- **REGUEST-QUAL-1** — Qualify with native compiler, wire loader, SQLite and
  consumer transport through their normal entry points. Complete the
  [qualification](../registries/regexp-test262-lookahead-v2.md) and its
  retained tuple verification. Profile 44 remains development-only.

## Vectors

Each Script snippet is ordinary strict Script. Backslashes in the code
are source notation. Test all leaf boundaries on fresh balances, including
at the complete event count and with surplus. Execute guest outcome and
rollback vectors through verified artifact installation and delivery.

```js
var a = /(?=(a))\1/dgu;
var b = new RegExp("(?=(a))\\1", "dgu");
var x = a.exec("a");
var y = b.exec("a");
```

**REGUEST-ROUTE-1, REGUEST-INGRESS-1, REGUEST-WORK-1, REGUEST-RESULT-1.**
Under 43 the literal's valid pattern is unsupported at source admission,
and the constructor separately stops as unsupported after conversions.
Under 44 the two distinct RegExp objects share the v18 prototype. Both
exec results are distinct, length two and contain `["a","a"]` with index
zero, input `"a"`, own undefined groups and two distinct index pairs
`[0,1]` in each result. Both lastIndex values become one.
The literal immediate is `8c 09 00 00 00 03 28 00 3f 00 3d 00 28 00 61 00
29 00 29 00 5c 00 31 00 64 00 67 00 75 00`.

- Ingress pays 14 Lex, then 3 Flag, 9 Decode, 9 Consume, CheckReference,
  CompareDigit, 5 Emit, 5 Project, 5 ValidateTerm, ValidateReference and
  5 BuildTerm, for 58 events. Verification pays the same event list on
  the reconstructed token. Dynamic constructor and durable validation
  omit Lex, for 44 events. The dynamic constructor's RegExp-specific
  allocation and staging add three credits. Literal dispatch spends
  those three credits without the 58 events.
- The exec leaf sequence is the 44 reconstruction events followed by one
  prepare Decode and the 16 attempt events below. Fuel 58 at reconstruction
  entry stops before RefPair; 59 stops before Accept; 60 stops before
  the matcher Emit; 61 returns the match. The exec RegExp-specific
  total is 84 credits: two metadata reads, 61 leaf events, one before
  lastIndex Set, and 20 building the result. Inherited dispatch,
  conversion, property and Code-load debits remain additional.

```text
Start Init Visit Visit LookEnter Visit Visit Read Compare Save
LookPass Visit RefSlot RefPair Accept Emit
```

| Requirements | Input and expected observation |
| --- | --- |
| REGUEST-INGRESS-1 | `if (false) { /(?=a)*/u; }` and `function dormant() { return /(?=(a))\2/; }` each reject with parse SyntaxError in both profiles. A dead valid `/(?=(a))\1/dgu` is unsupported in 43 and accepted in 44. Cold Code verification independently rejects duplicated flags, bad numeric targets, truncated immediates and a branch into the immediate. |
| REGUEST-INGRESS-1, REGUEST-LIMIT-1 | Constructor pattern `(?=` + 256 further `(?=` openers + 257 closing parentheses returns the host depth limit after 1,028 Decode and 771 Consume. One less leaf fuel stops before that Consume. Put the same body between slashes for a source-limit rejection and Code Bounds. A 65,537-byte ASCII Script fails its outer cap even when the opening token is lexically invalid. |
| REGUEST-RESULT-1 | `/(?=(.))/dgu.exec("\uD83D\uDE00")` yields length two, result[0] empty, result[1] the two-unit String, index 0, indices[0] [0,0] and indices[1] [0,2]. The instance lastIndex stays positive zero. Capture 1 is a distinct index pair. |
| REGUEST-RESULT-1 | `/(?!(a)b)\1a/d.exec("a")` yields full `"a"` and own undefined capture and indices entry. `/\1(a)/d.exec("a")` yields full and capture `"a"` with both spans 0..1. `/(?=(a\|ab))\1c/.exec("abc")` returns null, establishing atomicity after the first assertion choice. |
| REGUEST-RESULT-1 | On `"abc"`, `/(?:(?=(abc)))a/` and `/(?:(?=(abc))){1,1}a/` each capture `"abc"` with full match `"a"`. The corresponding `?` and `{0,1}` quantifiers give an own undefined capture with the same full match. Use branded exec for these native vectors. |
| REGUEST-WORK-1, REGUEST-RESULT-1 | `/(?=(s))s\1/diu.exec("\u017Fs")` matches the two input units with capture `"\u017F"` and indices `[[0,2],[0,1]]`. Without u, the same input gives null. |
| REGUEST-RESULT-1 | Start at 1 for `/(?=(.))/duy` on a supplementary character encoded by two units. A success at this containing-character attempt returns unsupported. The otherwise identical sticky `/(?!.)/uy` fails ordinarily and resets lastIndex from 1 to 0. |
| REGUEST-ATOMIC-1, REGUEST-DURABLE-1 | Use the successful `a` specimen above in the native restart and consumer qualification below, with an output before exec and another on success. At one short, the pinned head, points, resolver pin, lastIndex and public outbox remain byte-equal to the starting snapshot. At exact budget verify the two ordered outputs and final checkpoint on both warm and restarted deliveries. Probe the short traces at LookEnter, LookPass, RefPair and matcher Emit to reject fallback or premature publication. |

## Decisions

[Native development routing](../decisions/regexp-guest-lookahead-development.md)
selects the tuple and scope (REGUEST-ROUTE-1, REGUEST-QUAL-1).
The [RegExp roadmap](../decisions/regexp-profile-roadmap.md) supplies the
inherited development handling of interior Unicode starts (REGUEST-RESULT-1).

## Open questions

The existing owner decision on successful interior-surrogate starts could
change REGUEST-RESULT-1. No additional owner choice is needed to test the
explicit development tuple.
