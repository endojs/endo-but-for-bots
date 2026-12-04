---
id: numeric-global-native66
kind: behaviour
target: rust
world: open
prefix: NUMGLOBAL66
depends: [numeric-prefix, intrinsic-manifest-v32, array-search-native65, intrinsic-metadata-provider]
sources: [upstream:ecma262-numeric-global-predicates, upstream:ecma262-parse-int-prefix, upstream:ecma262-parse-float-prefix, upstream:ecma262-number-parser-identities, upstream:ecma262-numeric-global-coercion, upstream:ecma262-numeric-global-tostring, upstream:ecma262-numeric-radix, upstream:ecma262-string-numeric-value, upstream:ecma262-leading-trim, upstream:test262-interpretation, upstream:hardenedjs]
---

# Native Script profile 66 numeric globals

## Contract

Admit the four v32 numeric globals and the Number parser properties on a new
explicit native base tuple using ordinary Script lookup, Call and reflection.
An ordinary successful call returns a primitive Boolean or Number as specified
below.
The global property, the parser's Number property and the canonical function
itself have the locked shapes given by v32.
The profile retains the existing eval and dynamic Function exclusions.

| Field | Native base delivery |
| --- | --- |
| Script profile and goal | `66` (`NumericGlobals66`), Script `1` |
| Wire header after `PIGIRON\0` | `02 00 42 00 01 00 00 00 00 00 00 00` |
| Checkpoint format | `66` |
| Fuel schedule | `pigiron-script-work-66` |
| Realm manifest | `locked-realm-bootstrap-v32` |
| Point and physical layouts | Profile 65 layouts, including SQLite layout 3 |

## Requirements

- **NUMGLOBAL66-TUPLE-1** Authenticate the exact format, schedule and manifest
  before profile-sensitive state access.
  Allow explicit provisioning on initially empty native memory or base SQLite
  lineages and exact-tuple reopening.
  Preserve the existing default and all earlier accepted routes and tuples.
  Candidate browser execution, consumer invocation and logical typed transfer
  reject.
  Bind compiled Code and grants to profile 66 independently of which names
  compiled source accesses.
  Use the SHA-256 source frame with domain `pigiron-source-v1\0`, profile and
  goal bytes `42 00 01 00`, UTF-16 unit count as u32 little endian and original
  UTF-16LE code units.
- **NUMGLOBAL66-SHAPE-1** Bootstrap and reflect v32 via the existing protected
  global, binding and intrinsic provider paths.
  Direct binding, global property, own descriptor value, and extraction yield
  the same callable identity. The parser's Number property is another edge to
  that object. Each predicate is distinct from the corresponding non-coercing
  Number method. The shared canonical native identities are visible across
  compartments, while each compartment has its own global and property
  records.
  New on any function throws ordinary guest TypeError before coercion.
  Apply frozen descriptor and protected-name behavior to all existing routes,
  including mutation, compartment endowments and global declarations.
  Ordinary function-local lexical scope follows inherited binding semantics.
- **NUMGLOBAL66-PREDICATE-1** Apply ordinary ToNumber once to argument zero,
  with omission denoting undefined.
  Propagate the first abrupt completion.
  Number-hint ToPrimitive uses ordinary property access and hook invocation.
  A primitive String requires a whole StringNumericLiteral, allowing empty
  post-trim input and the standard unsigned binary, octal and hexadecimal
  forms. BigInt and Symbol cause TypeError.
  Return true from isNaN exactly for NaN and from isFinite exactly for a
  finite result, including either signed zero. Both ignore receiver and other
  arguments after ordinary Call has evaluated them.
- **NUMGLOBAL66-PARSE-1** Apply abstract ToString once to argument zero, with
  omission denoting undefined, and trim only the leading units specified by
  NUMPREFIX-TRIM-1.
  Object conversion uses string hint and ordinary Get and Call. A Symbol
  primitive causes TypeError, while BigInt converts to its decimal String.
  ParseFloat then applies NUMPREFIX-FLOAT-1 with no radix conversion.
  ParseInt performs ToInt32 on argument one after string conversion and leading
  trim, including for an empty or invalid prefix. Omission supplies undefined.
  Use ordinary number hint and ToNumber during radix conversion. Nonfinite
  Numbers and signed zeros become zero, other Numbers truncate toward zero,
  reduce modulo 2^32 and map the result to the signed i32 range.
  Then apply NUMPREFIX-INTEGER-1. Extra arguments and the receiver have no
  effect after ordinary Call evaluates them. Propagate the first abrupt
  completion.
- **NUMGLOBAL66-WORK-1** In addition to inherited Call costs, debit one before
  the first abstract conversion.
  Retain existing metering for guest hooks and ordinary ToNumber operations
  and for primitive Number and BigInt formatting. Borrow an input String
  or retain one converted String under the existing value and scratch
  limits. A borrowed primitive String incurs no copying cost.
  Before scanning a parser input, debit ceil(original UTF-16 unit length / 64).
  This prepares one leading trim scan and the bounded passes over the remainder.
  ParseInt next debits one before radix conversion and its existing work,
  then debits 16 for integer prefix selection and conversion.
  ParseFloat next debits 64 for its decimal prefix selection and conversion.
  Debit these fixed parser costs even on empty or invalid input and before
  starting the corresponding conversion work.
  Exhausted fuel uses the administrative stop path, unwinding effects, outputs,
  jobs, allocations and replay frontier for the entire delivery.
  A caught ordinary conversion throw follows the existing guest completion
  path and retains prior accepted effects.
- **NUMGLOBAL66-STATE-1** Encode each added intrinsic value as bytes `07 11`
  followed by its exact unqualified canonical UTF-8 name. Enforce v32 membership
  at all originating-tuple boundaries, including authenticated lazy reads,
  publication and reopen.
  Reject the four names under v31 and earlier, and reject qualified parser
  paths as encodings in every tuple.
  Apply this rule only to native reference fields defined by the originating format.
  Preserve historical point-key comparisons, including a Core Map keyed through the
  host heap API by the canonical Object intrinsic.
  A later format assigning meaning to a point family does not reinterpret opaque data
  stored in that family under a historical format.
  Retain earlier canonical encodings, relative descriptor order and aliases.
  Persist fresh lookup, captured and bound references through established
  layouts, with no parser state persisted.
- **NUMGLOBAL66-QUALIFY-1** Independently qualify the closed parser and manifest
  leaves before porting guest integration.
  Compare profiles 65 and 66 on identical pinned Test262 strict selectors:
  `test/built-ins/{isFinite,isNaN,parseInt,parseFloat}/**/*.js`,
  `test/built-ins/Number/{isFinite,isNaN,parseInt,parseFloat}/**/*.js` and
  the exact files `test/built-ins/Number/{parseInt,parseFloat}.js`.
  Include the pinned staging SM parser cases already recorded in the String
  charCodeAt registry. Re-run the prior Array search and Promise selector
  controls that reported missing numeric globals. Keep official cases with
  unmodified harness apart from diagnostic replays and record first blockers
  per profile with immutable corpus, selector and adapter identifiers.
  Retain results for the immediate 65 baseline and unchanged scoped RegExp
  and Array search behavior and work.

## Vectors

Use exact input values in the two named profiles, fresh deliveries unless noted.
Check signed zero with the reciprocal and NaN with self-inequality.
For work deltas, count from the start of the new native body and report
inherited Call, hook and ordinary conversion costs separately.

| Witness | Expected | Requirements |
| --- | --- | --- |
| Same strict source under both profiles and grants in both directions, including one source with no intrinsic call | Distinct authenticated headers and source digests, successful exact grant, crossed grants and single-field tuple substitutions fail before guest effects | NUMGLOBAL66-TUPLE-1 |
| Four new bare and global property lookups, Number parser edges, descriptors and saved references | 65 has no four roots or two Number own keys. 66 reflects exact v32 names, lengths and flags with parser alias identity. Protected endowments and writes fail, alternative receiver and extra values are ignored, and New rejects without running coercion hooks | NUMGLOBAL66-SHAPE-1 |
| `isNaN()`, `isNaN('0x')`, `isNaN('0x10')`, `isFinite('0b10')`, `isFinite(null)`, `isFinite('-Infinity')`, `isFinite('-0')`, `isFinite('12x')` | true, true, false, true, true, false, true, false | NUMGLOBAL66-PREDICATE-1 |
| Call each predicate with an object recording the hint and returning `'0'`, then with Symbol and BigInt primitive arguments | Logs one `number` hint for each object invocation; result false for isNaN and true for isFinite. Both primitives throw TypeError from each predicate. Number's static predicates return false for the object without touching hooks | NUMGLOBAL66-PREDICATE-1, NUMGLOBAL66-SHAPE-1 |
| ParseInt input has an exotic primitive hook logging its hint and returning `'\ufeff-0XfZ'`; radix object logs its hint and returns 4294967312.75 | Logs `string` then `number`, returns -15. Throw a sentinel from the first hook and the radix hook stays untouched. Return the empty String from the first and throw from the radix hook, which still runs | NUMGLOBAL66-PARSE-1 |
| `parseInt(123n, 10)`, `parseInt('08', Infinity)`, `parseInt('10', -4294967294)`, `parseFloat('1e+')`, `parseFloat(-0)`, `parseFloat('-0')` and both parsers with Symbol input | 123, 8, 2, 1, positive zero, negative zero, then TypeError for each Symbol | NUMGLOBAL66-PARSE-1 |
| Ordinary string-hint fallback with a callable toString returning an object and valueOf returning `'12'`; Number-hint fallback with reversed callable order and the first returning an object | Exact invocation order and one final conversion. Removing the two usable primitive results produces TypeError. Callable Proxy hooks use their normal traps with the original receiver | NUMGLOBAL66-PARSE-1, NUMGLOBAL66-PREDICATE-1 |
| Pre-existing primitive Strings of lengths 0, 1, 64, 65 with inert original args and no radix | Parser-specific native debits 18, 19, 19, 20 for parseInt and 65, 66, 66, 67 for parseFloat. Include a parser-call delivery with a mutation in its radix or string hook and calibrate exact and one-short grants per phase independent of hook and Call cost | NUMGLOBAL66-WORK-1 |
| Caught guest sentinel after prior mutation, native fuel stop before radix hook, and native fuel stop after successful radix hook | Catch keeps the first mutation. Fuel stops are not catchable and leave no durable mutation, queued job, output, allocation or frontier advance. Retry with enough fuel succeeds once | NUMGLOBAL66-WORK-1 |
| Store raw, captured, bound, and cross-compartment aliases of all four references on memory and SQLite, then reopen including fresh SQLite process | Canonical equality, exact names, expected results. Misspelled and qualified encodings and new names in authenticated v31 records reject before publication | NUMGLOBAL66-STATE-1 |
| Common strict Test262 selectors and diagnostic controls | One official outcome per selected strict case per profile with original harness. Changed and unchanged control evidence recorded under the immutable identities, and diagnostics counted separately | NUMGLOBAL66-QUALIFY-1 |

## Decisions

The [native admission decision](../decisions/numeric-global-native66-admission.md)
fixes the new tuple, frozen bindings and qualification boundary.
The [numeric conversion decision](../decisions/numeric-global-conversion.md)
fixes exact prefix conversion and metering.

## Open questions

Formal qualification of the native development profile is pending.
