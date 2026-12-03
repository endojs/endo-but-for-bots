---
id: script-bigint-primitive
kind: registry
target: rust
depends: [bigint-guest-primitive, script-string-slice-code-units, script-wire-evolution, intrinsic-manifest-v19, store, sqlite, fuel-balance]
affects: [BIGINT-GUEST-LEX-1, BIGINT-GUEST-CODE-1, BIGINT-GUEST-PRIMITIVE-1, BIGINT-GUEST-COERCION-1, BIGINT-GUEST-BOUNDARY-1, BIGINT-GUEST-STATE-1, BIGINT-GUEST-BOUNDS-1, BIGINT-GUEST-QUAL-1]
---

# Candidate native BigInt primitive ABI

## Routing

| Field | Native development candidate |
| --- | --- |
| Script profile | 46 (BigIntPrimitive46) |
| Header after PIGIRON with NUL | 02 00 2e 00 01 00 00 00 00 00 00 00 |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint | 46 |
| Base work schedule | pigiron-script-work-46 |
| Realm manifest | locked-realm-bootstrap-v19 |
| Consumer invocation extension checkpoint | 46+consumer-invoke-1 |
| Consumer invocation extension work schedule | pigiron-script-work-46+consumer-invoke-1 |

The candidate inherits profile 45 including its manifest and consumer tuple
routing. Authenticate the exact tuple before Code decoding, checkpoint
reference validation, transfer validation or VM use. Base execution uses the
base schedule, with invocation work on the extension schedule where enrolled.
Restrict routing to explicit native development selection. Existing default,
browser, earlier native profiles and their byte encodings remain in service.
Earlier readers reject either new tag in its assigned namespace. Authenticated
new readers reject inconsistent profile, schema, schedule or manifest identity
even when the record contents contain no BigInt. Adoption of a later version
requires its own reviewed version assignment or compatibility contract.

## New encodings

Code constant section tags 01 and 02 already identify Number and String.
Allocate tag 03 to BigInt literal constants. Its bytes are tag 03,
little-endian u32 payload byte length, then the complete canonical representation
payload. The frozen payload encodes sign followed by minimal big-endian
magnitude, with zero encoded as 00. Code admits sign 00 only.
Use opcode 01 with its existing u32 constant index and one-result stack effect.
Existing name and text operands require tag 02 exactly. This allocation leaves
all opcode, metadata and import namespaces untouched. Follow existing full-byte
sorting, uniqueness, referenced-only constants and byte-identical re-encoding.
The source and complete Code digests retain their existing domains.
Validate format and bounds on raw borrowed bytes before runtime representation
allocation. Check every constant and all uses, including unreachable code,
under verifier structural and budget checks independent of compiler assertions.

The Heap Value tag 0d follows allocated dynamic Symbol tag 0c.
Its enclosing Value frame provides the length. Its entire payload uses the
frozen signed representation. The first octet is in the Value namespace,
which is distinct from object kind 0d and the native-reference selector
namespace. Property headers 08, 09 and 0a retain their assigned meanings.
Callers may not infer encoding from a value's host allocation or use a textual
key or floating-point conversion.

| Case | Constant bytes | Value bytes |
| --- | --- | --- |
| 0 | 03 01 00 00 00 00 | 0d 00 |
| 4 | 03 02 00 00 00 00 04 | 0d 00 04 |
| -4 from unary minus | use constant 4 with existing unary minus | 0d 01 04 |
| 128 | 03 02 00 00 00 00 80 | 0d 00 80 |
| 9007199254740993 | 03 08 00 00 00 00 20 00 00 00 00 00 01 | 0d 00 20 00 00 00 00 00 01 |

Reject Value bytes 0d, 0d 01, 0d 02 04, and 0d 00 00 04.
Reject constant entries 03 00 00 00 00, 03 01 00 00 00 01,
03 02 00 00 00 01 04, 03 03 00 00 00 00 00 04, and a declared
payload extending beyond the constant section. An enclosing length that
properly frames 00 04 00 denotes 1024. Verify full record boundaries through the
inherited envelope and digest rules. Independently mutate typed indices,
duplicate entries, order, header and artifact digest, and nested Value fields.

## Width and work

Use logical unsigned counters and checked arithmetic before narrowing to a
native index. The source remains capped at 65,536 UTF-8 bytes. Use digits
directly with the selected radix and accumulate exact limbs after full lexical
validation. Let d be the digit count without separators. Reserve
L = ceil(4*d / 32) u32 words, an upper bound under every accepted radix.
Trust-boundary compilation prepays d + L + L*ceil(d/9) work units for decimal
conversion, or d + L for linear binary/octal/hexadecimal bit packing into words.
A conforming decimal strategy uses blocks of at most nine digits and bounded
word multiply-add per block. In addition to inherited compiler bounds, limit
total literal conversion credits per source to 60,000,000. This bound permits
every syntactically legal BigInt token within the existing source bound and any
combination thereof under that bound. Source preparation and standalone
verification are host admission work. Guest dynamic evaluation retains
grant-only routing.

For a static BigInt name, share the same lexical and radix conversion checks.
Then fold the exact mathematical integer to its decimal String in the compiler.
Emit the existing String name and constant form, including at class and
destructuring sites. The source spelling cannot include a sign there.
Computed names stay on the runtime path.
Prepay the decimal rendering bound from a separate per-source
75,000,000-credit pool. With d digits, reserve L words as above and let
D = max(1, ceil(4*d*30103 / 100000)) and C = ceil(D/9).
The conservative reservation is 4*L + L*C + 4*C + 2*D, covering scratch,
division, chunks and UTF-16 output. For a spelling of n = d + 1 bytes including the suffix, L <= (n + 6)/8
and C <= (4*30103*n)/(9*100000) + 1.
The total of n is at most 65,536, the total of n squared is at most
65,536 squared, and each n is at least 2.
Substitute these bounds into the sum of reservations to obtain less than
75,000,000 credits, including rounding on every spelling.
Check the exact rendered width before creating the String and apply inherited
String, Code and decoded text limits. Standalone verification checks the
ordinary String operand and inherits the existing source binding checks.

The tagged Value limit is 131,073 bytes. BigInt magnitude can occupy 131,071
bytes and payload 131,072 bytes. The same payload ceiling applies to the Code
constant entry. Inherit Code limits of 1 MiB encoded, 8,192 constants and
65,536 instructions, and the decoded text budget. Add a separate
1,048,576-byte budget for BigInt decoded literal operand occurrences, counting
the four-byte-rounded magnitude plus one sign byte per reference. Deduplication
and borrowed representations do not change this budget. Account across the
whole artifact. Check the bound before any operand expansion, with an
independent bounded framing and operand-use pass or its equivalent. The
verification order rejects invalid framing, type and bounds before accepting
the artifact, including with a valid enclosing hash.

Use one additional credit per logical byte processed at each listed BigInt
boundary, on top of inherited fixed instruction and operation charges.
The additional tariffs apply only where a BigInt participates as
specified below. A delivery processing only predecessor types retains its
inherited tariffs and resource limits.

| Boundary | Additional debit |
| --- | --- |
| Verify executable Code | Once per distinct artifact per delivery, prepay expanded BigInt decoded occurrence width before expansion and canonical reconstruction. Inherit artifact byte prepayment for authenticated loading. Reset logical paid state across deliveries even if physical caches persist. |
| Literal push and signed result | Prepay one tagged Value width per BigInt literal pushed or unary minus result produced. |
| Same-type equality | Prepay the sum of both tagged widths, including different signs or lengths and representation aliases. Width-insensitive type and truth classification uses inherited fixed fuel. |
| BigInt Map search | For a BigInt search key, prepay one tagged width before canonical key materialization and one full requested entry key width for the point probe. A miss has no selected body debit. |
| Selected durable read | For a selected point with a BigInt in its key or body, prepay one full selected enclosing record body width before body copy and one tagged width per BigInt body occurrence before canonical validation or decode. Use either same-view size plus fixed field/tag probes, or a single bounded read with a pre-copy debit callback. Verify exact size, tuple, overlay, tombstones and revision. A backend must establish the bound before copying to VM memory. |
| Record write | Prepay one tagged width per encoded BigInt occurrence and one full key-plus-body width per staged point containing a BigInt in key or body. Map insertion with a BigInt key includes the entry and order points. A deletion qualifies for this debit when the removed record contains a BigInt in its key or body, with staged tombstone body width zero. |
| Decimal rendering | With L the actual magnitude word count, prepay 4*L scratch bytes before copying, L work credits before each divide-by-10^9 pass, a four-byte retained chunk debit before recording each remainder, and one credit per UTF-16 output byte before creating the result. Zero directly emits one digit. Count the sign and exact digit width before final output creation. Limit the result to 65,536 UTF-16 units. |

Code accounting is logical per delivery even when a program is already admitted,
cached, or recovered through an authenticated closure. ToNumber rejection and
unimplemented behavior pay inherited evaluation and dispatch costs.
Selected read probes may inspect only bounded framing or fixed metadata.
For records with multiple length-framed Values, an indexed or iterative fixed
field probe may establish BigInt presence and sizes without returning Value
bodies. A pre-copy callback can establish presence and sizes within the same
store view. A prepaid full-body read is valid once the selected point is known
to contain BigInt. Other selected points use the inherited tariff, including
ordinary points in a delivery that also works with BigInt.
Decode predecessor Values with their inherited tariff.
Check same-view inconsistency or an oversized stored record as corruption.
Logical generation and retention limit failures use resource exhaustion.
Use existing native host failure handling for physical allocator or I/O failure.
Apply checked native transfer validation to all tagged locations, including
embedded Map key Values and continuation state. Transfer preserves the original
budgets, IDs and authorization and validates before publishing.

Retaining a new logical BigInt occurrence in an argument, operand,
result or completion slot, or live continuation prepays one tagged width,
including when physical storage is shared.
Temporary ownership transfers within an instruction keep a single occurrence.
Use inherited capacity and lifetime rules for slots and staging.
Apply individual expansion, width and scratch bounds before variable work.
There is no separate cumulative processed-byte quota. Repeated bounded reads,
copies, updates and conversions debit fuel on each occurrence, and retry from the
same checkpoint with more fuel can complete them.

## Point boundary witnesses

For fixture magnitude M of length 131,071, use 80, then 131,069 zero bytes,
then 01. The signed nonnegative Value is 0d 00 followed by M. The canonical
entry key is 03, then the inherited eight-byte Map identity and eight-byte
generation start, then that Value, for 131,090 bytes. For ordinal zero and
maximum-width selected Value, the entry body is eight zero ordinal bytes
followed by the Value, for 131,081 bytes. The order key has 25 bytes and
its body has 131,073 bytes.
The two key-plus-body staging debits for this insert total 393,269 credits
before other applicable phases. Qualify oversized peer M with one more
interior zero, which requires the same 32,768 limbs and fails both inline
Value and Code payload limits. Test with a native typed fixture constructed
without reaching a new arithmetic path. Use a root or another independently
admitted Value location to obtain the wide key in guest Script.

For an isolated lookup phase with a 4n key and a selected 4n value, additional
BigInt key canonicalization, point probe, selected body read and import debits
are respectively 3, 20, 11 and 3. A miss carries the first two.
If the selected entry instead holds M, those debits are 3, 20, 131,081
and 131,073. Add inherited execution or retention cost separately.
For the 4,096 unrelated-key stress case, make each magnitude 4,095 bytes
with first byte 80, the final two bytes the big-endian counter 0 through
4,095, and all intervening bytes zero. Setup can use typed transfer or
multiple committed deliveries under the tuple. A selected 4n lookup must
deliver the same trace with or without these entries. Independently inject
a selected body that disappears after the size probe, a noncanonical body, and
an oversized body. Require the specified corruption boundary in each case. Exercise exact size preflight
against private staging, tombstones, rollback and expected revision.

The [format 56 SQLite regression](../../tests/bigint_collection_fuel.rs) compares narrow and
2,048-byte BigInt magnitudes in two-entry collections.
It checks Map entries and keys, Set entries, deletion, and union at measured exact fuel.
A one-credit-short attempt leaves the committed transfer image and outbound history unchanged.
Retrying in the same group returns the original first entry or completes the intended mutation.
A second SQLite reopen checks the resulting cursor or collection state and the single committed
output.

## Native development failure

Apply the unsupported outcome specified by the behaviour node when admitted
evaluation first reaches an unimplemented BigInt branch. Preserve the earlier
evaluation, coercion and completion rules and roll back the active delivery
before returning control to the consumer.

## Subsequent native milestones

The [native arithmetic candidate](script-bigint-arithmetic.md) takes the
basic arithmetic and update increment under a separate tuple.
Before admitting additional numeric operators, specify their ToNumeric dispatch,
arithmetic-leaf use or new qualified algorithm, exact semantic errors,
allocation, scratch, result bounds, and debit ordering after guest coercion.
Exponentiation, wide signed shifts and unbounded bitwise operations require
additional algorithms. Mixed comparison, explicit conversions, wrappers,
JSON and binary views retain their roadmap criteria. New intrinsic identities
require their own manifest changes. No further wire or profile reservations
are made here.
