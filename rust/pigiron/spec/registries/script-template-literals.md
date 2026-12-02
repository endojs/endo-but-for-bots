---
id: script-template-literals
kind: registry
target: rust
depends: [script-promise-combinators, script-compartments, script-wire, script-indexed-descriptors, script-object-methods, script-spread, ecma262-template-lexical-goals, ecma262-optional-punctuator, ecma262-template-tokens, ecma262-template-syntax, ecma262-template-arguments, ecma262-tagged-call, ecma262-template-call, ecma262-template-left-hand-side, ecma262-template-tostring, ecma262-template-toprimitive, ecma262-template-realm, ecma262-template-array-create, ecma262-template-freeze, ecma262-template-parse-node, ecma262-template-grouping, ecma262-template-assignment-target]
affects: [LANG-PROFILE-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, STORE-COMPATIBILITY-1, HEAP-RECORDS-1, METER-SCHEDULE-1, METER-RESOURCE-1, TURN-EFFECT-1, BROWSER-PARITY-1]
---

# Template literals instruction, heap and work registry

## Profile

| Script profile and artifact ABI | Wire | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Template Literals (30) | 1 | 1 | `0x3fffffff` | 30 | `pigiron-script-work-30` | `locked-realm-bootstrap-v14` |

Require bits 0 through 29 exactly. Encode profile `1e 00` at offsets 10–11 and mask
`ff ff ff 3f` at offsets 16–19. Inherit the 56-byte header, exact source digest and
four framed sections. The fresh-lineage consumer variant has checkpoint identifier
`30+consumer-invoke-1`, Script schedule `pigiron-script-work-30` and delivery schedule
`pigiron-script-work-30+consumer-invoke-1`. Use inherited consumer pin and issuance
codecs. Require exact agreement through compilation, verification, grant resolution,
execution, open, commit and transfer, including the consumer variant where applicable.
Give every historical tuple and its original code, manifest, grants, payloads and
meter rows their existing interpretation. Do not relabel or migrate committed history.
There are no new native selectors or manifest changes.

## Source lowering

Use the pinned ECMAScript grammar, including the [left hand side productions and
early errors](../upstream/ecma262-template-left-hand-side.md). The tokenizer switches
between template text and expression lexing at the actual delimiters, with normal
lexical goal, comments, brace and delimiter handling inside the substitution. A dollar
starts a substitution only when immediately followed by an opening brace and outside
an escape. Delimiters contribute no code units to either string. Distinguish literal
CR normalization from the value of an explicit escaped CR. Preserve LS, PS, non-BMP
characters and unpaired surrogates in UTF-16, and preserve exact raw escape spelling,
including hex letter case, leading zeros and continuation backslash.
For braced escapes, accept leading zero digits up to the source length bound.
Use bounded accumulation or saturation to detect values above 0x10FFFF.
A valid braced escape allows surrogate code points and rejects separators. Invalid escape recognition leaves subsequent
delimiters and expansions to the lexical grammar. Line terminators in a template
token are not separators between surrounding syntactic tokens. EOF cannot synthesize
a closing template delimiter.

Use existing parser/source limits and apply inherited depth accounting to every
nested interpolation, tag, and template expression. Count literal segments with
bounded arithmetic. The ES early error applies at 2^32 segments. Source and verifier
bounds make that count unreachable for accepted artifacts. The admission boundary
for other features is inherited, including RegExp, runtime compilation, modules,
optional chaining, class/private syntax, new.target and proper tail calls. Reject
the specified optional-tag early errors even if the prefix would otherwise be an
unsupported optional chain. Grouping ends that chain for this early-error rule, so
`` (a?.b)`p` `` retains the inherited unsupported optional-chaining classification.
Apply the decimal-digit lookahead to `?.` in every lexical context of this profile.
In `` (false?.5:tag)`x` ``, the conditional selects `tag`, which receives the site for `x`.
A complete template or tagged result is never itself a simple reference. It can be the base of a subsequent property reference. Grouping
a tag operand preserves the inherited Reference behavior, including strict identifier,
member, computed, primitive or admitted super receivers. A value-producing tag
operand and a returned tag from an ordinary call both use an undefined receiver.
Do not treat any tagged call as a direct eval.

Lower a no-substitution untagged template as one String constant load. For an
untagged substitution template load its leading cooked String, then for each
substitution lower the expression as a Value, emit TemplateToString and load the
next cooked String. Emit TemplateConcat with the number of segments. This accumulates
ordinary protected stack prefixes via the inherited lowering and verifier discipline.
All user coercion is complete before concat executes. Invoke the existing abstract
ToString path, with GetMethod for Symbol.toPrimitive and its exact String hint, or
ordinary conversion in toString then valueOf order. A Symbol primitive cannot use
the special behavior of the String constructor. Preserve exact throws from Get or
Call. Internal temporary concatenation has no guest getter, iterator or coercion.

Lower the tag to the inherited Call receiver/callee pair, then emit one TemplateObject
instruction, push the substitution Values left to right and emit fixed Call with
arity equal to the segment count. The pair is determined before any cache access or
argument effects. The template object is materialized even when the tag is later
found noncallable. A later substitution may reenter the same site and observes its
already staged entry. Tag completion is exactly the ordinary Call completion. In
`` new tag`str`(x) ``, the tag call runs first, and the result is subsequently constructed
by ordinary syntax. Calls through bound or endowed tags follow their existing capability
and call paths.

## Instructions and verifier

All instruction immediates below are unsigned little-endian u32. Check metadata even
for unreachable instructions. Reject these opcodes under every predecessor tuple.

| Hex | Instruction | Immediate and effect |
| --- | --- | --- |
| `6e` | TemplateToString | None. Consume one ordinary Value. Apply abstract ToString and push the String on a normal completion. Guest throws route from the post-consume state. |
| `6f` | TemplateConcat | Segment count n, at least two. Consume 2n−1 Strings in order, beginning and ending with literal text. Push one ordinary String without guest conversion. |
| `70` | TemplateObject | Segment count n, at least one. Follow it with n adjacent pairs of cooked and raw constant indices, cooked first. Push one ordinary Array Value. |

The raw index always refers to a String constant. A cooked index either refers to a
String constant or is exactly `ff ff ff ff`, meaning Undefined. Count every present
index toward constant use and the inherited decoded string-operand code-unit bound.
Do not add a constant kind or section. Reject zero or overflowing counts, wrong constant
kind, invalid sentinel use, out-of-range indices, truncated pairs and noncanonical
instruction boundaries. Segment count cannot exceed 1,022 for TemplateObject or 512
for TemplateConcat, before any lower bound imposed by the enclosing live operand
prefix. Those are induced by the 1,024-slot frame and the respective tagged call pair
or 2n−1 untagged parts. Compiler resource rejection uses the inherited bounds category.
Existing smaller source, constant, artifact and work limits still apply. The trusted
source admission binding establishes that a verified plan belongs to this exact
source and preserves its spelling and site structure.

Count abstract String refinement only as validation metadata on ordinary Values.
Constant loads of a String, TemplateToString and TemplateConcat yield known Strings.
At a join retain the refinement only at positions that are known Strings on every
incoming edge. Dup and stack moves preserve refinements, while ordinary operations
conservatively produce unknown Values unless their result is one of those listed.
Require known Strings for the entire consumed slice of TemplateConcat. Suspend and
resume with the same existing frame shape, preserving refinements on retained slots
and treating any new normal-resumption Value as unknown. Validate the types of
refined retained slots at restore before guest execution. Verification applies
the inherited stack floors, capacity, saved-completion and exception routing to
all new operations. TemplateObject and TemplateConcat introduce no guest abrupt edge.
Engine failures have the inherited uncatchable path.

No suspension occurs inside a template instruction. An Await or Yield in a substitution
uses the existing suspension protocol, retaining the ordinary tag, receiver, cooked
Array and prior argument Values, or retained Strings in an untagged template, as
applicable. Await rejection, Yield throw and Yield return route through inherited
unwind and finally handling. Subsequent resume does not execute the template object
instruction or repeat any earlier argument or conversion. Template source requires
neither a template continuation codec nor a runtime parser.

## Realm cache and heap

A cache entry is a private persistent Realm root in Execution space. Its key and
value are fixed:

| Key | Value |
| --- | --- |
| ASCII `script-template-site/` + 32-byte exact Code artifact digest + function index u32 big-endian + function-relative TemplateObject opcode offset u32 big-endian | Nonzero cooked Array object ID u64 big-endian. Exactly eight bytes. |

Use function index zero for the Script. The checkpoint's Realm scope is inherent in
the store lineage and supplies the Realm part of the key. Neither runtime compartment
nor closure ID contributes. Under AOT admission, each exact verified artifact digest
names one compiled Script instance per Realm. Re-execution invokes that instance
without ParseText. Recompiling identical bytes with the same profile and compiler
produces the same artifact digest and does not provision a second instance when
admitted again. An operation that invokes ECMAScript ParseText afresh would create
new Parse Nodes even for identical text. Runtime source compilation remains outside
this profile. Identical template text at different bytecode positions or in a
different artifact has different sites. Even if two source texts differ only in a
comment, their exact source digests are in their headers, so their Code digests
and sites differ.
The key is exactly 61 bytes: 21 bytes of prefix and 40 of payload.
For a digest of bytes `00` through `1f`, function 1, instruction offset 42 and
cooked object ID 258, the suffix is
`000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f000000010000002a`
and the value is `0000000000000102`.

A distinct isolate starts with its own Realm registry even if source and artifact
are identical. Compartment grants and function home still determine authority. The
cache grants no additional evaluation or access to another compartment's global.

On a miss allocate cooked first and raw second using existing intrinsic Array records
with segment-count length. Fill both Arrays in ascending index order, cooked then raw
at each index, using direct own-descriptor writes, including an Undefined cooked entry.
Freeze raw, define cooked's own raw property, freeze cooked and then stage the site
point, all without guest callbacks. Constructing exact descriptors and integrity
records directly is equivalent to freezing already-installed own properties. The
result has the shared intrinsic Array prototype and ordinary Array identity. Use
inherited Array metadata, index and named descriptor, and integrity encodings.
The cache keeps both Arrays live through the cooked reference and its raw edge.
Subsequent references follow ordinary guest heap semantics. Cache staging is visible
inside the active delivery and committed with all other state. A failed delivery
does not advance allocation, publish outputs or retain staged site points. Guest
abrupt completions follow existing catch and publication rules.

On an ordinary hit, read the single canonical site point, verify its width, nonzero
ID and cooked Array kind, and return that reference. Array contents use inherited
lazy point validation when read. Cold open and wake never enumerate the cache.
For explicit transfer import, validate every new key and value, ensure the referenced
verified Code entry is a TemplateObject, validate both Array kinds, distinct identity,
intrinsic prototypes, integrity, own keys and lengths, and compare descriptor shape
and index payloads to the decoded template operands. Distinct cache sites cannot
share either Array. Missing Code or object references and invalid metadata fail
import before publication. Legacy checkpoint tuples reject this key family. Restore
and import do not evaluate any tag or substitution to repair missing state.

## Work and limits

Inherit the dispatch debit, allocation and canonical data limits, property and callback
semantics, and rollback. The following supplement other instruction and guest-call
debits. Costs named here cover the internal operation and are not duplicated by
routing it through a guest-visible Array constructor, property or freeze method.

| Operation | Supplementary logical credits and order |
| --- | --- |
| TemplateToString | Inherited abstract conversion charges, with no template-specific surcharge. |
| TemplateConcat | Sum length with bounded arithmetic and reject above 65,536 UTF-16 units before reserving output. Then debit 1 + (2n−1) + ceil(total units / 64) before allocating or copying the result. Visit each part in order and copy its units once. |
| TemplateObject lookup | 1 before point lookup, then 1 before checking the cooked kind on hit. |
| TemplateObject miss | 1 before allocating cooked and 1 before allocating raw. For each index, debit 1 + ceil(cooked units / 64) before the cooked write and then 1 + ceil(raw units / 64) before the raw write. Undefined has zero units. Then debit 1 each before freezing raw, defining raw, freezing cooked and staging the cache point, in that order. |

The per-segment String bounds are inherited and verified before execution. Precheck
enclosing operand capacity, source and code bounds with the inherited logic. Live
template Values and suspension slots count against existing quotas. No work charge
depends on process, compartment locality, physical cache warmth or Store backend.
A hit checks a constant number of points and does not scan site descriptors or compare
raw/cooked strings. Miss costs and final concatenation are linear in part count and
code units. All arithmetic uses domains large enough for the bounds before narrowing.

For one untagged substitution with Strings of lengths one, two and one, concat charges
five credits excluding instruction dispatch. For a one-segment tagged miss with cooked
and raw Strings of length one each, the surcharge is eleven credits including lookup.
With Undefined and a two-unit raw String it is ten. A hit costs two. Use exact/one-short
budgets at each stage and compare the same committed frontier after retries.
