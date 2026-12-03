---
id: optional-chains-and-logical-assignment-test262
kind: registry
target: rust
depends: [optional-chains-and-logical-assignment, script-optional-chains-and-logical-assignment-abi, private-class-elements-test262, test262]
affects: [CHAIN-GRAMMAR-1, CHAIN-EVALUATE-1, CHAIN-ASSIGN-1, CHAIN-VERIFY-1, CHAIN-RESTART-1, CHAIN-COMPAT-1, CHAIN-METER-1, CHAIN-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, LANG-PROFILE-1]
---

# Native optional chain and logical assignment qualification

## Official inventory

Use the [case table](optional-chains-and-logical-assignment-test262-cases.tsv) for revision
`380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Select every strict Script record with either original metadata tag,
`optional-chaining` or `logical-assignment-operators`.
Record a case carrying both tags once, with both matching tags in ASCII order.
Retain inherited exclusions and unclassified records, including their reasons.
For other records put `unexecuted` in the selector column.
Use the original path with `#strict`, sorted in ascending ASCII order, and include
the negative phase and type when present or `evaluate` for positive cases.
Record includes in their original order, mark absent fields with a hyphen, and use
TSV with a header and final LF.

The table has 167 cases, 164 selected and three excluded for `test262-host-capability`.
The table SHA-256 is `8defd89a54d6d63fb2f187077955d9c1ea8c7fb83bc46fc94a42feca24a72539`.
The selected ID list SHA-256, including a final LF, is
`3dc2cffca31bc2e5c14c7f28df8e67f05080f891a33687025454a443acce5cf1`.
The 103,719-case original native profile 38 report used for this inventory has SHA-256
`af719bc5b465625be901d03306cabccb9a1886071b4bb5ac712db773ec4e89d6`.
Its selector SHA-256 is `04f46536338252102bd81ec012e3671d9e57ebffea5816f9b9a025c4fae9c43f`.
Its selected focused rows contain 13 passing parse negatives, 25 unimplemented
parse negatives, 74 unimplemented evaluation cases and 52 harness errors.
These are predecessor classifications.

Run original bodies and includes under the full official native harness in
profiles 38 and 39 with the same runner and selector bytes.
Compare focused and full releases and exercise explicit retained profile 38.
Classify each changed outcome by execution phase and exact cause, including
changes outside the tag-based shard.
In particular inspect untagged optional/delete cases and tests whose early
errors can precede otherwise unsupported syntax.
Record diagnostic harness runs separately and use direct native witnesses for
behavior the original full harness could not reach.
Supplemental Wasm evidence follows review of native official and direct results.

Selected official cases include these witnesses, whose stable IDs are in the table.

| Requirement | Test262 filename under its original table path |
| --- | --- |
| CHAIN-GRAMMAR-1 | `punctuator-decimal-lookahead.js`, `parenthesized-optionalexpression.js`, `early-errors-tail-position-op-template-string-esi.js`, `grammar-private-field-optional-chaining.js` |
| CHAIN-EVALUATE-1 | `optional-call-preserves-this.js`, `short-circuiting.js`, `super-property-optional-call.js`, `private-field-after-optional-chain.js` |
| CHAIN-ASSIGN-1 | `lgcl-or-assignment-operator-namedevaluation-function.js`, `cpn-obj-lit-computed-property-name-from-assignment-expression-coalesce.js` |

## Native Test262 results

The Darwin arm64 release adapters used the pinned corpus and a five-second timeout per case.
The profile 38 predecessor, profile 39 candidate and retained profile 38 mode used
identical runner and selector policy bytes with SHA-256
`b22b42e8eb652610e59cec4c0a16f4a69a8d256dc2050efda0a1422fe587ffd7`.
The predecessor and candidate adapter digests are
`b75486d5e0f8589f893e2d715746eaa4f3b8a21c36e06098194976ecb94b19da` and
`81696317a2cc080ab3e0c8cbfb30be7352beb754a6819311b750052893c0dd5b`, respectively.
The candidate input manifest contains 435 paths and has SHA-256
`0d063faee5d0de3ae8fb8d86accdc9c808d3362985bac7461c2bbb2d624c3cbb`.

### Official focused runs

| Exact 164 selected strict IDs | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 38 | 13 | 0 | 52 | 99 |
| Profile 39 | 38 | 0 | 120 | 6 |

All 38 parse negatives report parse-phase SyntaxError before harness evaluation.
The 25 newly passing cases comprise 13 optional-chain grammar errors and 12 invalid
logical-assignment targets.
The latter cover strict `eval` and `arguments` and literal and call targets
for all three logical operators.

The 120 admitted evaluation cases reach a runtime TypeError in the original `sta.js`
after `assert.js` completes and before the test body runs.
The strict assignment to `Test262Error.prototype.toString` meets a non-writable
inherited property in the locked realm.
Sixty-eight of those cases previously returned unimplemented before harness execution.
Six evaluation cases remain unimplemented under independent admission rules.
Three require BigInt literals, one requires indirect eval and one requires asynchronous iteration.
The sixth is a combined member-expression case that first encounters a named async
function expression and also contains an async generator and a regular expression.

### Official full and retained runs

| Full inventory of 103,719 records | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Predecessor profile 38 | 1,853 | 2 | 27,024 | 9,284 |
| Candidate profile 39 | 1,880 | 2 | 27,110 | 9,171 |
| Retained profile 38 on the candidate | 1,853 | 2 | 27,024 | 9,284 |

The inventory includes 64,942 exclusions and 614 unclassified records in each run.
All case records match between the predecessor profile 38 run, the retained profile 38
run and the original profile 38 inventory report.
The 113 profile 39 changes include 93 focused records and 20 records outside the shard.
Two untagged parse negatives now recognize direct and parenthesized call expressions
as invalid logical-assignment targets.
Eighteen evaluation cases previously returned unimplemented and now reach the same
`sta.js` TypeError.
They comprise 14 SpiderMonkey iterator or Proxy cases with untagged optional operators
and four staging expressions that cover class heritage, a super element, TDZ access
under delete, and logical assignment with a computed key.
The untagged staging `optional-chain.js` remains excluded as a sloppy Script.
The staging exponentiation case with optional-chain delete remains unclassified
under the inherited runtime-compilation applicability policy.
The two unchanged Unicode 17.0 positive cases still receive parse SyntaxError under the
inherited Unicode 16.0 identifier tables.
See [the predecessor's results](private-class-elements-test262.md#native-test262-results).

The full predecessor, candidate and retained reports have SHA-256
`2f3a4c32718df95f60731900de88fe6af4d09f141affbb5b54ac807090c7b9ee`,
`f5bf8580c0bb29e5e994536d6c4d50d8ed3f29e175a9c77d33127cf6765a6068` and
`3b8bd1e5ca85824825ddf168fd5245937d47e21eaa883a2492a50aa083cbd80e`, respectively.
The complete changed-case ledger has SHA-256
`4f9e25bc03e2ca2547937862d1012f359b9909ee6696956b525740ec7cb2fa31`.

### Separate own-method diagnostic

| Exact 164 selected strict IDs | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 38 | 65 | 0 | 0 | 99 |
| Profile 39 | 157 | 1 | 0 | 6 |

The diagnostic defines an own `toString` method in `sta.js`.
Profile 39 completes 119 original evaluation bodies and repeats the 38 parse passes.
The six cases above remain unimplemented.
The remaining evaluation case, `member-expression-async-identifier.js`,
assigns to the locked `Promise.prototype` and fails to signal async completion.
Direct native controls reproduced the prototype-write TypeError in both profiles
and observed successful profile 39 await of optional chains without prototype mutation.

## Direct native vectors

Run each in a fresh locked strict Script environment. Compare values, observable
effect order and exception kinds.

| Observation | Script | Expected |
| --- | --- | --- |
| Decimal lookahead and falsy receiver | `const a = true; [a?.3:4, (0)?.toString(), false?.valueOf(), ''?.length];` | `[0.3,"0",false,0]` |
| Contiguous skip and grouped call | `let s = ''; const n = null; const x = n?.[(s += 'k', 'm')](s += 'a').p; try { (n?.m)(s += 'b'); } catch (e) { s += e instanceof TypeError ? 't' : 'f'; } [x,s];` | `[undefined,"bt"]` |
| Receiver, single getter and ordinary call failure | `let s = ''; const o = { get m() { s += 'g'; return function (x) { return this === o && x; }; }, bad: 0 }; const a = (o?.m)?.(...[3]); try { o.bad?.(s += 'a'); } catch (e) { s += e instanceof TypeError ? 't' : 'f'; } [a,s];` | `[3,"gat"]` |
| Grouped tag and template identity | `` let first; const o = { t(strings, x) { const prior = first; first = strings; return this === o && (!prior || prior === strings) && x; } }; function f(x) { return (o?.t)`a${x}`; } [f(1),f(2)]; `` | `[1,2]` |
| Delete reference without terminal get | `let s = ''; const o = { get x() { s += 'g'; } }; const a = delete (o?.x); const b = delete (null?.[(s += 'k', 'x')]); const c = delete o?.x?.(); [a,b,c,s,Object.getOwnPropertyDescriptor(o,'x') !== undefined];` | `[true,true,true,"",false]` |
| Private call, brand error before argument | `let s = ''; class C { #m(x) { return this.#v + x; } #v = 2; f(o) { return (o?.#m)?.((s += 'a', 3)); } } const c = new C(); const a = c.f(c), b = c.f(null); try { c.f({}); } catch (e) { s += e instanceof TypeError ? 't' : 'f'; } [a,b,s];` | `[5,undefined,"at"]` |
| Canonical Symbol property and single conversion | `let s = ''; const p = Symbol('p'); const key = { [Symbol.toPrimitive]() { s += 'k'; return p; } }; const a = { get [p]() { s += 'g'; return 0; }, set [p](v) { s += v; } }; const v = (a[(s += 'e', key)] ||= (s += 'r', 'w')); [v,s];` | `["w","ekgrw"]` |
| Null receiver before key conversion | `let s = ''; const key = { toString() { s += 'k'; return 'p'; } }; try { null[(s += 'e',key)] ??= (s += 'r',1); } catch (e) { s += e instanceof TypeError ? 't' : 'f'; } s;` | `"et"` |
| Different super base changed during key and RHS | `let s = ''; const a = { get x() { return 9; }, set x(v) { s += 'a'; } }; const b = { get x() { s += this.id; return null; }, set x(v) { s += this.id + v; } }; const o = { id: 'o', f() { return super[(Object.setPrototypeOf(o,b), { toString() { s += 'k'; return 'x'; } })] ??= (Object.setPrototypeOf(o,a), s += 'r', 7); } }; Object.setPrototypeOf(o,a); [o.f(),s];` | `[7,"koro7"]` |
| Private accessor write and method short-circuit | `class C { #v = null; get #p() { return this.#v; } set #p(x) { this.#v = x; } #m() {} f() { const a = this.#p ??= 2, b = this.#p &&= 3, c = this.#m ||= 0; let err; try { this.#m &&= 9; } catch (e) { err = e instanceof TypeError; } return [a,b,c === this.#m,err,this.#v]; } } new C().f();` | `[2,3,true,true,3]` |
| Nested roles and anonymous names | `const a = {}, b = {}; let f; const v = (a.x ??= b.x ??= function () {}); f ??= () => 1; [v === a.x && v === b.x,v.name,f.name];` | `[true,"","f"]` |

Assert parse-phase SyntaxError in unreachable code for direct and grouped
optional assignment, prefix and postfix update, pattern and loop-head targets,
bare optional `new`, ungrouped tags across line breaks, `super?.x`, `super?.()`,
`super.#x`, undeclared optional private names, and grouped deletion of a terminal
private name with a nullish receiver.
Supply positives for grouped constructor and tag calls, an ordinary target outside
grouping, private access under a public terminal delete, declared escaped private
names, and unbound optional callable Values following a comma.
Cover valid parameter initializers, class discovery keys, inherited async functions
and generators separately and preserve their existing syntax gates.

## Persistence, verifier and fuel witnesses

- **CHAIN-RESTART-1** Park selected optional key and spread arguments on an
  admitted await or yield, then reopen in a fresh SQLite process.
  Retain the selected base or callee and effective receiver through the wait.
  Alter the originating property while parked and prove the original callee runs
  with the original receiver.
  Compare the nullish path, which creates no corresponding suspension.
- **CHAIN-RESTART-1** Park each of ordinary, super and private logical assignment
  inside the surviving RHS after a getter records one effect.
  Nest one logical reference within another and park in the inner RHS.
  Change the ordinary property and super home prototype in a distinct delivery
  while parked. The resumed writes use the saved base, canonical String or Symbol,
  receiver and private authority.
  Record one getter and one key conversion before park, zero on wake, and one
  setter on successful wake.
  Repeat with rejected await and injected generator throw and return, including a
  finally block. Check abrupt completion retires the abandoned write roles.
  Exercise explicit native Memory/SQLite transfer in both directions, with storage
  reads bounded independently of unrelated keys. Include near-limit operand
  depth with a live literal, spread or binding-pattern builder.
- **CHAIN-VERIFY-1** Independently encode a valid branch of each mode and its
  producer, setter and join. Test mode 9, truncated immediate, target at a
  non-boundary and target outside the entry. Mutate the predecessor, setter,
  canonical role, private ordinal, owner, derived receiver kind, arm-entry edge
  and exact joined operand layout. Jump directly into the private getter with a
  different saved receiver beneath its input. Repeat malformed shapes behind an unconditional
  jump. Include a valid nested site and a valid disconnected site as controls.
  Mutate saved arity, PC, receiver authority and a canonical key to a non-key
  Value. Reject before guest reentry.
- **CHAIN-COMPAT-1** Check immutable ordinary and retained-consumer profile 38
  artifacts with the original tariffs across reopen and transfer.
  Reject altered profile, schedule, checkpoint and Realm combinations and new
  instruction bytes under 38. Check profile 39 branches can reopen only under the
  selected tuple.
- **CHAIN-METER-1** Replay exact and one-short fuel for skipped and surviving
  optional chains and all three logical operator conditions on each target kind.
  Exercise a skipped spread iterator and skipped RHS host callback, a computed
  key with guest conversion, and a resumed nested write.
  Compare ordered outputs, storage writes and fuel consumption across native
  uninterrupted and cold runs. Inject store failure during write and check
  atomic rollback and clean replay. Confirm unrelated stored keys do not affect
  selected wake reads or cost.

Additional native controls exercise the inherited branch and super operations.

- In a derived constructor before `super()`, attempt both
  `super[(trace += 'k', 'x')] ??= 1` and `super[(trace += 'c', 'm')]?.()`.
  Both throw ReferenceError and the trace stays empty. After binding the receiver,
  exercise a write through a super setter and observe its actual receiver and value.
- Use an unresolved identifier as an optional callee. It throws ReferenceError
  before an argument runs. An absent optional callee property skips that argument.
  An ordinary method named `eval` invoked optionally receives its base object.
- Construct valid and invalid artifacts with 256 and 257 combined protected
  regions, and 1,024 and 1,025 operand slots. Repeat with unreachable code.
  Include a large sequence of non-nested sibling sites within both limits.

## Complete native qualification

The all-features Rust test run at `32ff09b08b0b7ffc6f7e2f359b353ca8a4603759`
passed 957 tests with 28 ignored entries.
The log SHA-256 is `1837cf4f718b58c8ef2c321de4154b0320d161d308eb9ce9eb012145b7ac166d`.
The cold SQLite fixture used 134 logical reads (7,143 bytes), 116 returned records
(7,356 bytes), 3,838 SQLite VM steps, zero full-scan steps and 68 guest credits
for one object-key Map hit at both 1,024 and 1,000,000 entries.

With one or 1,024 unrelated properties, an optional read took 24 credits, 53 logical
reads and 1,573 SQLite VM steps. A logical write took 25 credits, 64 logical reads
and 1,881 SQLite VM steps at both scales. Neither operation scanned the table.

After the native suite passed, the Chrome 158 roundtrip matched the native SQLite
oracle in both transfer directions. The retained consumer emitted byte
83 at 868 credits.
